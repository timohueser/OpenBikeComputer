//! The on-device router over the navigation graph of a hostile map: the tables parse, then a
//! route plan and a detour around the route it wrote, each stepped once per pass as the board's
//! ride loop steps them.

use obc_elevation::{ElevationSource, TerrainElevation, DEFAULT_TILE_SLOTS};
use obc_formats::io::{ByteSink, Error, SliceSource, WindowSource};
use obc_formats::obcr::RouteSourceKey;
use obc_reader::{MapCache, MapTables, NavTileCache, Reader};
use obc_route::nav::Objective;
use obc_route::{BikeType, Corridor, NavPlanner, NavScratch, RouteIndex, RouteReader, Step};

use crate::{Input, Source};

/// The seeds read 13 % of what they hold.
const FACTOR: u64 = 4;
/// The board steps a plan until it ends or the rider cancels; the harness cancels here. A search
/// pass fills at most `NAV_MISSES_PER_STEP` chunks, so two plans of this many passes stay inside
/// the read budget unless one pass reads without bound.
const PASSES: u32 = 16;
/// The A* table: small, so that a mutated graph fills it and the search climbs its ε ladder.
const NODES: usize = 32;
const ROUTE_CAP: usize = 64 * 1024;

/// Bits of the options byte, above the bike type in bits 0..2.
const RAW_FROM: u8 = 1 << 2;
const RAW_TO: u8 = 1 << 3;
const ASSISTANT: u8 = 1 << 7;

/// The produced route in memory.
struct Sink(Vec<u8>);

impl ByteSink for Sink {
    fn write(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if self.0.len() + bytes.len() > ROUTE_CAP {
            return Err(Error::TooLarge);
        }
        self.0.extend_from_slice(bytes);
        Ok(())
    }

    fn patch_at(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Error> {
        let at = offset as usize;
        self.0.get_mut(at..at + bytes.len()).ok_or(Error::BadOffset)?.copy_from_slice(bytes);
        Ok(())
    }
}

/// The terrain of a map without one: a height everywhere, so the emit phase still densifies.
struct Level;

impl ElevationSource for Level {
    fn sample(&mut self, _lat_udeg: i32, _lon_udeg: i32) -> Option<i16> {
        Some(100)
    }
}

/// A steering value as a coordinate inside `min..=max`, or as it is when `raw` or the box is
/// inverted.
fn place(value: i32, min: i32, max: i32, raw: bool) -> i32 {
    let span = i64::from(max) - i64::from(min);
    if raw || span < 0 {
        return value;
    }
    (i64::from(min) + i64::from(value as u32) % (span + 1)) as i32
}

/// One plan with fresh buffers, stepped as `nav_step` of the board steps it. The route, when the
/// plan finishes.
fn plan(
    mut planner: Box<NavPlanner>,
    source: &Source,
    tables: &MapTables,
    cache: &MapCache,
    elev: &mut dyn ElevationSource,
) -> Option<Vec<u8>> {
    let mut scratch = NavScratch::<NODES>::new_boxed();
    let mut tiles = Box::new(NavTileCache::new());
    let mut sink = Sink(Vec::new());
    for _ in 0..PASSES {
        let reader = Reader::new(source, tables, cache);
        match planner.step(&reader, &mut scratch, &mut tiles, elev, &mut sink) {
            Step::Running => {}
            Step::Done(_) => return Some(sink.0),
            Step::Failed(_) => return None,
        }
    }
    None
}

pub fn run(data: &[u8]) {
    let mut input = Input(data);
    let fail_at = input.u16();
    let options = input.u8();
    let ends = [(); 2].map(|()| (input.i32(), input.i32()));
    let progress_m = u32::from(input.u16());
    let target_m = progress_m + u32::from(input.u16());
    let source = Source::new(input.rest(), fail_at, FACTOR);

    let Ok(tables) = MapTables::parse(&source) else { return };
    let cache = MapCache::new_boxed();
    // `mount_terrain` of the board.
    let window = tables.terrain().and_then(|region| WindowSource::new(&source, region.offset, region.len));
    let mut terrain = window.as_ref().and_then(|window| TerrainElevation::<DEFAULT_TILE_SLOTS>::parse(window).ok());
    let mut level = Level;
    let elev: &mut dyn ElevationSource = match &mut terrain {
        Some(terrain) => terrain,
        None => &mut level,
    };

    let bbox = tables.bbox;
    let [from, to] = [(ends[0], RAW_FROM), (ends[1], RAW_TO)].map(|((lon, lat), raw)| {
        let raw = options & raw != 0;
        (place(lon, bbox.min_lon, bbox.max_lon, raw), place(lat, bbox.min_lat, bbox.max_lat, raw))
    });
    let bike = BikeType::ALL[usize::from(options & 3)];
    let mut planner = Box::new(NavPlanner::new(from, to, "Fuzz", bike));
    planner.set_objective(Objective::TRIALS[usize::from(options >> 4 & 7) % Objective::TRIALS.len()]);
    if options & ASSISTANT != 0 {
        planner.set_attribution_map(RouteSourceKey { store: [1; 16], object: 1, revision: 1 });
        planner.set_assistant_candidate();
    }
    let Some(route) = plan(planner, &source, &tables, &cache, elev) else { return };

    let route = SliceSource(&route);
    let index = RouteIndex::read(&route).expect("a finished plan left a route that does not read back");
    let original = RouteReader::new(&index, &route);
    // `begin_plan` of the board's detour.
    let Some(rejoin) = original.position_at(target_m) else { return };
    let corridor = Corridor::build(&original, progress_m, target_m);
    let detour = Box::new(NavPlanner::new_detour(from, (rejoin.lon, rejoin.lat), "Detour leg", bike, corridor));
    let _ = plan(detour, &source, &tables, &cache, elev);
}

pub fn seeds() -> Vec<Vec<u8>> {
    let cell_a: &[u8] = include_bytes!("../../../builder/wasm/tests/fixture/cells/network/1204/1052.obcm");
    let cell_b: &[u8] = include_bytes!("../../../builder/wasm/tests/fixture/cells/network/1204/1053.obcm");
    let assembled: &[u8] = include_bytes!("../../../builder/wasm/tests/fixture/expected/map.obcm");
    let testkit = obcm_testkit::terrain::map(100);
    // The map, two positions a route joins (inside one edge, then at graph nodes), the options,
    // and the detour's span in metres.
    let plans: [(&[u8], [(i32, i32); 2], u8, [u16; 2]); 4] = [
        (&testkit, [(2048, 2048), (6144, 6144)], 0, [0, 0]),
        (cell_a, [(7_552_176, 47_300_000), (7_602_176, 47_300_000)], 1, [0, 2000]),
        (cell_b, [(7_722_176, 47_340_000), (7_632_176, 47_360_000)], 2 | 3 << 4 | ASSISTANT, [1000, 4000]),
        (assembled, [(7_552_176, 47_300_000), (7_722_176, 47_340_000)], 3, [2000, 6000]),
    ];
    plans
        .iter()
        .map(|&(map, ends, options, detour)| {
            let bbox = MapTables::parse(&SliceSource(map)).expect("a valid map").bbox;
            let mut seed = vec![0, 0, options];
            for (lon, lat) in ends {
                seed.extend_from_slice(&(lon - bbox.min_lon).to_le_bytes());
                seed.extend_from_slice(&(lat - bbox.min_lat).to_le_bytes());
            }
            for metres in detour {
                seed.extend_from_slice(&metres.to_le_bytes());
            }
            seed.extend_from_slice(map);
            seed
        })
        .collect()
}
