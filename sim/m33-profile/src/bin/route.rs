//! Bare-metal route-plan harness for instruction counting under an emulator. The host side maps
//! the OBCM bytes at MAP_BASE and the request at MMIO. Every planner step, and every read of the
//! map source, is an MMIO write the host turns into a boundary. A request with a stored route at
//! ROUTE_BASE plans a detour around a span of it, as the device's detour chooser does.
#![no_std]
#![no_main]

use core::mem::MaybeUninit;
use core::panic::PanicInfo;

use obc_elevation::{ElevationSource, NullElevation, TerrainElevation, DEFAULT_TILE_SLOTS};
use obc_formats::bike::BikeType;
use obc_formats::io::{ByteSink, ByteSource, Error, SliceSource, WindowSource};
use obc_reader::{MapCache, MapTables, NavTileCache, Reader};
use obc_route::nav::{NavPhase, NavPlanner, NavScratch, Step};
use obc_route::{Corridor, RouteIndex, RouteReader};

const MMIO: *mut u32 = 0x5000_0000 as *mut u32;
const MAP_BASE: *const u8 = 0x6000_0000 as *const u8;
const ROUTE_BASE: *const u8 = 0x9000_0000 as *const u8;
/// The largest OBCR a plan can emit is under 400 KB.
const OUT_CAP: usize = 512 * 1024;

const MARK_STEP: u32 = 0x10; // + phase (0 snap, 1 search, 2 emit)
const MARK_STEP_END: u32 = 0x20;
const MARK_READ: u32 = 0x30;
const MARK_READ_END: u32 = 0x31;
const MARK_DONE: u32 = 0xD0E;

#[inline(never)]
fn mark(id: u32) {
    unsafe { MMIO.add(64).write_volatile(id) }
}

#[panic_handler]
fn panic(_: &PanicInfo) -> ! {
    mark(0xDEAD);
    loop {}
}

fn param(i: usize) -> u32 {
    unsafe { MMIO.add(i).read_volatile() }
}

/// The map bytes. A read is bracketed by marks, so the host counts reads and bytes and keeps the
/// copy out of the instruction total: on the device that time belongs to the card.
struct MarkSource(&'static [u8]);
impl ByteSource for MarkSource {
    #[inline(never)]
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), Error> {
        unsafe { MMIO.add(65).write_volatile(buf.len() as u32) };
        mark(MARK_READ);
        let start = offset as usize;
        let r = match start.checked_add(buf.len()).and_then(|end| self.0.get(start..end)) {
            Some(bytes) => {
                buf.copy_from_slice(bytes);
                Ok(())
            }
            None => Err(Error::BadOffset),
        };
        mark(MARK_READ_END);
        r
    }
    fn len(&self) -> u64 {
        self.0.len() as u64
    }
}

#[no_mangle]
#[used]
static mut OUT: [u8; OUT_CAP] = [0; OUT_CAP];
#[no_mangle]
#[used]
static mut STATS: [u32; 16] = [0; 16];

struct OutSink {
    len: usize,
}
impl ByteSink for OutSink {
    fn write(&mut self, buf: &[u8]) -> Result<(), Error> {
        let out = unsafe { &mut *core::ptr::addr_of_mut!(OUT) };
        let end = self.len + buf.len();
        out.get_mut(self.len..end).ok_or(Error::TooLarge)?.copy_from_slice(buf);
        self.len = end;
        Ok(())
    }
    fn patch_at(&mut self, offset: u32, buf: &[u8]) -> Result<(), Error> {
        let out = unsafe { &mut *core::ptr::addr_of_mut!(OUT) };
        let start = offset as usize;
        out.get_mut(start..start + buf.len()).ok_or(Error::BadOffset)?.copy_from_slice(buf);
        Ok(())
    }
}

static mut CACHE: MaybeUninit<MapCache> = MaybeUninit::uninit();
static mut TABLES: MaybeUninit<MapTables> = MaybeUninit::uninit();
static mut SCRATCH: MaybeUninit<NavScratch> = MaybeUninit::uninit();
static mut TILES: MaybeUninit<NavTileCache> = MaybeUninit::uninit();
static mut PLANNER: MaybeUninit<NavPlanner> = MaybeUninit::uninit();
static mut ROUTE_INDEX: MaybeUninit<RouteIndex> = MaybeUninit::uninit();

#[no_mangle]
pub unsafe extern "C" fn _start() -> ! {
    let map = core::slice::from_raw_parts(MAP_BASE, param(0) as usize);
    // Two sources over the same bytes, as on the device: the reader's and the terrain window's.
    let src = MarkSource(map);
    let terrain_src = MarkSource(map);
    let cache_slot = &mut *core::ptr::addr_of_mut!(CACHE);
    core::ptr::write_bytes(cache_slot.as_mut_ptr(), 0, 1);
    let cache = cache_slot.assume_init_ref();
    let tables = match MapTables::parse_in_place(&src, &mut *core::ptr::addr_of_mut!(TABLES)) {
        Ok(t) => t,
        Err(_) => {
            mark(0xBAD0);
            loop {}
        }
    };
    let reader = Reader::new(&src, tables, cache);
    let mut from = (param(1) as i32, param(2) as i32);
    let mut to = (param(3) as i32, param(4) as i32);
    let bike = BikeType::from_u8(param(5) as u8).unwrap_or_default();
    // A detour leaves the route at `progress_m` and rejoins it at `target_m`.
    let mut corridor = None;
    if param(7) != 0 {
        let route = SliceSource(core::slice::from_raw_parts(ROUTE_BASE, param(7) as usize));
        let index = (*core::ptr::addr_of_mut!(ROUTE_INDEX)).write(RouteIndex::empty());
        let (progress_m, target_m) = (param(8), param(9));
        let ends = index.read_into(&route).ok().and_then(|()| {
            let route = RouteReader::new(index, &route);
            let ends = (route.position_at(progress_m)?, route.position_at(target_m)?);
            corridor = Some(Corridor::build(&route, progress_m, target_m));
            Some(ends)
        });
        let Some((a, b)) = ends else {
            mark(0xBAD0);
            loop {}
        };
        (from, to) = ((a.lon, a.lat), (b.lon, b.lat));
    }

    let window = match (param(6) != 0, tables.terrain()) {
        (true, Some(region)) => WindowSource::new(&terrain_src, region.offset, region.len),
        _ => None,
    };
    let mut terrain = window.as_ref().and_then(|w| TerrainElevation::<DEFAULT_TILE_SLOTS>::parse(w).ok());
    let mut null = NullElevation;
    let elev: &mut dyn ElevationSource = match terrain.as_mut() {
        Some(t) => t,
        None => &mut null,
    };

    // An all-zero scratch is `NavScratch::new()`.
    let scratch_slot = &mut *core::ptr::addr_of_mut!(SCRATCH);
    core::ptr::write_bytes(scratch_slot.as_mut_ptr(), 0, 1);
    let scratch = scratch_slot.assume_init_mut();
    let tiles = (*core::ptr::addr_of_mut!(TILES)).write(NavTileCache::new());
    let planner_slot = &mut *core::ptr::addr_of_mut!(PLANNER);
    let name = if corridor.is_some() { "Detour leg" } else { "Route" };
    NavPlanner::init_in_place(planner_slot.as_mut_ptr(), from, to, name, bike, corridor);
    let planner = planner_slot.assume_init_mut();

    let mut sink = OutSink { len: 0 };
    let outcome = loop {
        let phase = match planner.phase() {
            NavPhase::Snap => 0,
            NavPhase::Search => 1,
            NavPhase::Emit | NavPhase::Done => 2,
        };
        mark(MARK_STEP + phase);
        let step = planner.step(&reader, scratch, tiles, elev, &mut sink);
        mark(MARK_STEP_END);
        match step {
            Step::Running => {}
            other => break other,
        }
    };
    let stats = tiles.stats();
    let (eps_num, eps_den) = planner.epsilon_used();
    let (code, distance, points, ascent) = match outcome {
        Step::Done(route) => (0, route.total_distance_m, route.point_count, route.total_ascent_m),
        Step::Failed(obc_route::NavError::Exhausted) => (2, 0, 0, 0),
        _ => (1, 0, 0, 0),
    };
    *core::ptr::addr_of_mut!(STATS) = [
        code,
        sink.len as u32,
        distance,
        points,
        ascent,
        planner.settles(),
        eps_num,
        eps_den,
        stats.hits,
        stats.misses,
        stats.index_hits,
        stats.index_misses,
        0,
        0,
        0,
        0,
    ];
    mark(MARK_DONE);
    loop {}
}
