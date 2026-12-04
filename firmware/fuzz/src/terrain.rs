//! A hostile OBCT container, which the device reads as the terrain window of a map or as a shard:
//! the height sampler behind route elevation, and the surface levels behind Peak View with the
//! queries its traversal makes.

use std::io::Cursor;

use obc_dem::container::{CellRect, ShardWriter};
use obc_elevation::surface::{SurfaceCache, SurfaceReader};
use obc_elevation::{ElevationSource, TerrainElevation, DEFAULT_TILE_SLOTS};
use obc_formats::obct::{DIR_ENTRY_LEN, HDR_DIRECTORY_OFFSET, HEADER_LEN};

use crate::{Input, Source};

/// The seeds read 12 % of what they hold.
const FACTOR: u64 = 4;
/// Few enough that the queries of one input stay inside the read budget when every one of them
/// misses its cache.
const QUERIES: usize = 16;
/// Bit of [`Query::op`]: the indices go to the reader as they are, not folded into the container.
const RAW: u8 = 4;

struct Query {
    op: u8,
    level: u8,
    log2: u8,
    y: u32,
    x: u32,
}

/// `App::sample_terrain` and the route emitter: a height at a position.
fn sample(terrain: &mut TerrainElevation<'_, DEFAULT_TILE_SLOTS>, q: &Query) {
    let (min_lat, min_lon, max_lat, max_lon) = terrain.reader().header().bbox_udeg();
    let (lat, lon) = if q.op & RAW != 0 {
        (q.y as i32, q.x as i32)
    } else {
        (
            (min_lat + i64::from(q.y) % (max_lat - min_lat)) as i32,
            (min_lon + i64::from(q.x) % (max_lon - min_lon)) as i32,
        )
    };
    let _ = terrain.sample(lat, lon);
}

/// One step of the panorama traversal in `obc-app`, with the indices it forms from a level's
/// geometry: a leaf patch, the eye's corners, a node with its bound and merged patch, or a cell.
fn query(surface: &SurfaceReader<'_>, cache: &mut SurfaceCache, q: &Query) {
    let level = usize::from(q.level) % surface.level_count().max(1);
    let Some(g) = surface.geometry(level).filter(|_| q.op & RAW == 0) else {
        let (level, y, x, log2) = (usize::from(q.level), q.y, q.x, q.log2);
        match q.op % 4 {
            0 => drop(surface.patch(cache, level, y, x)),
            1 => drop(surface.corners(cache, level, y, x)),
            2 => {
                let _ = surface.max_height(cache, level, y, x, log2);
                let _ = surface.approximation(cache, level, y, x, log2);
                let _ = surface.coarse_patch(cache, level, y, x, log2);
            }
            _ => {
                let _ = surface.cell_present(cache, y, x);
                let _ = surface.max_cell_group(cache, y, x, log2);
            }
        }
        return;
    };
    // The level's sample rectangle, and a sample inside it.
    let shift = g.cell_log2 - g.posting_log2;
    let y = (g.cell_min_i << shift) + q.y % (u32::from(g.cell_rows) << shift);
    let x = (g.cell_min_j << shift) + q.x % (u32::from(g.cell_cols) << shift);
    match q.op % 4 {
        0 => drop(surface.patch(cache, level, y, x)),
        1 => drop(surface.corners(cache, 0, y << level, x << level)),
        2 => {
            let log2 = 2 + q.log2 % (shift - 1);
            let (y, x) = (y >> log2, x >> log2);
            let _ = surface.max_height(cache, level, y, x, log2);
            let _ = surface.approximation(cache, level, y, x, log2);
            let _ = surface.coarse_patch(cache, level, y << log2, x << log2, log2);
        }
        _ => {
            let (y, x) = (y >> shift, x >> shift);
            let _ = surface.cell_present(cache, y, x);
            let log2 = q.log2 % 17;
            let _ = surface.max_cell_group(cache, (y - g.cell_min_i) >> log2, (x - g.cell_min_j) >> log2, log2);
        }
    }
}

pub fn run(data: &[u8]) {
    let mut input = Input(data);
    let fail_at = input.u16();
    let queries: [Query; QUERIES] = core::array::from_fn(|_| Query {
        op: input.u8(),
        level: input.u8(),
        log2: input.u8(),
        y: input.u32(),
        x: input.u32(),
    });
    let source = Source::new(input.rest(), fail_at, FACTOR);

    if let Ok(mut terrain) = TerrainElevation::parse(&source) {
        for q in &queries {
            sample(&mut terrain, q);
        }
    }
    if let Ok(surface) = SurfaceReader::parse(&source) {
        let mut cache = Box::<SurfaceCache>::new_uninit();
        // SAFETY: the box is aligned, exclusive storage for one cache, and `init_at` writes all of it.
        let mut cache = unsafe {
            SurfaceCache::init_at(cache.as_mut_ptr());
            cache.assume_init()
        };
        for q in &queries {
            query(&surface, &mut cache, q);
        }
    }
}

pub fn seeds() -> Vec<Vec<u8>> {
    let shard: &[u8] = include_bytes!("../../../specs/vectors/terrain-shard.obcd");
    // A shard whose directory is longer than one sector, with one cell present.
    let rect = CellRect { min_i: 0, min_j: 0, rows: 1, cols: 130 };
    let mut wide = ShardWriter::new(Cursor::new(Vec::new()), 9, 13, rect).expect("a legal shard");
    for cell in 0..rect.cols {
        wide.push((cell == 0).then_some(&[1; 512])).expect("a cell block");
    }
    let wide = wide.finish().expect("a whole shard").into_inner();
    let native = [obcm_testkit::terrain::plane(100), shard.to_vec(), wide];
    // The same heights with the surface levels.
    let surface = native.clone().map(|native| {
        let mut out = Cursor::new(Vec::new());
        obc_dem::surface::convert(&native, &mut out).expect("a valid native container");
        out.into_inner()
    });
    // A reader follows `Directory Offset`: the wide shard with its directory two bytes further on.
    let mut moved = surface[2].clone();
    let directory = HEADER_LEN..HEADER_LEN + rect.slots() as usize * DIR_ENTRY_LEN;
    moved.copy_within(directory, HEADER_LEN + 2);
    moved[HDR_DIRECTORY_OFFSET] += 2;
    native
        .iter()
        .chain(&surface)
        .chain([&moved])
        .map(|container| {
            let mut seed = vec![0, 0];
            for i in 0..QUERIES as u32 {
                // Every op at both levels and several block sizes, at samples spread over the grid.
                seed.extend_from_slice(&[i as u8 % 4, (i / 4 + i % 4) as u8, (i / 4) as u8]);
                seed.extend_from_slice(&(3 + 7 * i).to_le_bytes());
                seed.extend_from_slice(&(5 + 11 * i).to_le_bytes());
            }
            seed.extend_from_slice(container);
            seed
        })
        .collect()
}
