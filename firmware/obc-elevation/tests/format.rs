//! OBCT through the public entry: the reader's answers against a naive model on random terrain,
//! over a healthy and a failing medium, and the parse contract.
//!
//! The fixtures use a small cell (`2^14` µdeg, 32 samples per edge, 2 × 2 tiles) rather than the
//! v1 `2^19`: a v1 cell is 2 MiB of raster, and the posting and cell pair being header data is
//! exactly what makes a small one legal. The tile stays 16 × 16, which is format shape.

use std::cell::Cell;

use obc_elevation::grid::{cell_base_sample, lattice_coord, locate};
use obc_elevation::{ElevationSource, NullElevation, TerrainElevation, TerrainReader, TerrainTables, TileCache};
use obc_formats::io::{ByteSource, Error, SliceSource};
use obc_formats::obct::{
    cell_tiles_log2, DIR_ENTRY_LEN, GRID_ORIGIN, HDR_CELL_COLS, HDR_CELL_LOG2, HDR_CELL_MIN_I, HDR_CELL_MIN_J,
    HDR_CELL_ROWS, HDR_DIRECTORY_OFFSET, HDR_FLAGS, HDR_POSTING_LOG2, HEADER_LEN, NODATA, TILE_BYTES, TILE_SAMPLES,
    WORLD_SIDE,
};

const POSTING_LOG2: u8 = 9;
const CELL_LOG2: u8 = 14;
/// Samples along one cell edge at this pairing: 32.
const CELL_SAMPLES: u32 = 1 << (CELL_LOG2 - POSTING_LOG2);
/// The cell rectangle of every fixture: 47°N, 8°E, the rectangle of `terrain-shard.obcd`.
const MIN_I: u32 = 19_251;
const MIN_J: u32 = 16_871;
const ROWS: u16 = 2;
const COLS: u16 = 2;

/// A plane in lattice space, `100 + 3·di + 5·dj` metres: the surface of `terrain-shard.obcd`.
fn plane(i: u32, j: u32) -> i16 {
    let (bi, bj) = base_sample();
    (100 + 3 * (i as i64 - bi as i64) + 5 * (j as i64 - bj as i64)) as i16
}

/// Lattice index of the rectangle's minimum corner sample.
fn base_sample() -> (u32, u32) {
    (cell_base_sample(MIN_I, POSTING_LOG2, CELL_LOG2), cell_base_sample(MIN_J, POSTING_LOG2, CELL_LOG2))
}

/// Build an OBCT container straight from the spec: 32-byte header, row-major `uint32` directory
/// over the cell rectangle with `0` for absent, then the present cells' blocks in directory order.
/// `height(i, j)` is evaluated on absolute lattice indices.
fn build(rows: u16, cols: u16, height: impl Fn(u32, u32) -> i16, present: impl Fn(u32, u32) -> bool) -> Vec<u8> {
    let tiles_log2 = cell_tiles_log2(POSTING_LOG2, CELL_LOG2).expect("a legal pairing");
    let tiles = 1u32 << tiles_log2;
    let dir_len = rows as usize * cols as usize * DIR_ENTRY_LEN;

    let mut header = [0u8; HEADER_LEN];
    header[..4].copy_from_slice(b"OBCT");
    header[4] = 1;
    header[HDR_POSTING_LOG2] = POSTING_LOG2;
    header[HDR_CELL_LOG2] = CELL_LOG2;
    header[HDR_FLAGS] = 0;
    header[HDR_CELL_MIN_I..HDR_CELL_MIN_I + 4].copy_from_slice(&MIN_I.to_le_bytes());
    header[HDR_CELL_MIN_J..HDR_CELL_MIN_J + 4].copy_from_slice(&MIN_J.to_le_bytes());
    header[HDR_CELL_ROWS..HDR_CELL_ROWS + 2].copy_from_slice(&rows.to_le_bytes());
    header[HDR_CELL_COLS..HDR_CELL_COLS + 2].copy_from_slice(&cols.to_le_bytes());
    header[HDR_DIRECTORY_OFFSET..HDR_DIRECTORY_OFFSET + 4].copy_from_slice(&(HEADER_LEN as u32).to_le_bytes());

    let mut directory = vec![0u8; dir_len];
    let mut blocks: Vec<u8> = Vec::new();
    for di in 0..rows as u32 {
        for dj in 0..cols as u32 {
            let (ci, cj) = (MIN_I + di, MIN_J + dj);
            if !present(ci, cj) {
                continue;
            }
            let offset = (HEADER_LEN + dir_len + blocks.len()) as u32;
            let slot = (di as usize * cols as usize + dj as usize) * DIR_ENTRY_LEN;
            directory[slot..slot + 4].copy_from_slice(&offset.to_le_bytes());
            let (bi, bj) =
                (cell_base_sample(ci, POSTING_LOG2, CELL_LOG2), cell_base_sample(cj, POSTING_LOG2, CELL_LOG2));
            for ti in 0..tiles {
                for tj in 0..tiles {
                    for r in 0..TILE_SAMPLES as u32 {
                        for c in 0..TILE_SAMPLES as u32 {
                            let i = bi + ti * TILE_SAMPLES as u32 + r;
                            let j = bj + tj * TILE_SAMPLES as u32 + c;
                            blocks.extend_from_slice(&height(i, j).to_le_bytes());
                        }
                    }
                }
            }
        }
    }

    let mut file = Vec::with_capacity(HEADER_LEN + dir_len + blocks.len());
    file.extend_from_slice(&header);
    file.extend_from_slice(&directory);
    file.extend_from_slice(&blocks);
    file
}

/// The plane with the far cell absent.
fn shard() -> Vec<u8> {
    build(ROWS, COLS, plane, |ci, cj| (ci, cj) != (MIN_I + 1, MIN_J + 1))
}

/// The µdeg coordinate of lattice sample `i` on either axis.
fn coord(i: u32) -> i32 {
    lattice_coord(i, POSTING_LOG2)
}

fn splitmix(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = splitmix(self.0);
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize]
    }

    /// One axis of a query: lattice offsets around every tile and cell edge of the rectangle and
    /// just outside it, with the sub-posting remainders that land on rounding ties, and now and
    /// then an end of the world box or of `i32`.
    fn axis(&mut self, base: u32) -> i32 {
        if self.below(40) == 0 {
            let last = GRID_ORIGIN + (WORLD_SIDE - 1) as i32;
            return self.pick(&[i32::MIN, GRID_ORIGIN - 1, GRID_ORIGIN, last, i32::MAX]);
        }
        let d = match self.below(3) {
            0 => self.below(2 * CELL_SAMPLES as u64) as i64,
            _ => self.pick(&[-1i64, 0, 1, 14, 15, 16, 17, 30, 31, 32, 33, 47, 48, 62, 63, 64]),
        };
        let frac = match self.below(3) {
            0 => self.below(512) as i64,
            _ => self.pick(&[0i64, 1, 128, 255, 256, 257, 384, 511]),
        };
        (coord(base) as i64 + d * 512 + frac) as i32
    }

    fn query(&mut self) -> (i32, i32) {
        let (bi, bj) = base_sample();
        (self.axis(bi), self.axis(bj))
    }
}

/// Random terrain over a rectangle of one or two cells a side: small heights of both signs, so
/// that half-metre ties are common, with the two extreme heights, `NODATA` samples and absent
/// cells mixed in.
struct Terrain {
    seed: u64,
    rows: u16,
    cols: u16,
    cells: u64,
}

impl Terrain {
    fn new(seed: u64, rows: u16, cols: u16) -> Self {
        Terrain { seed, rows, cols, cells: splitmix(seed ^ 0xCE11) }
    }

    fn height(&self, i: u32, j: u32) -> i16 {
        let h = splitmix(self.seed ^ ((i as u64) << 32 | j as u64));
        match h % 64 {
            0 => NODATA,
            1 => i16::MAX,
            2 => -i16::MAX,
            _ => ((h >> 8) % 41) as i16 - 20,
        }
    }

    /// Three cells in four are in the file; no cell outside the rectangle is.
    fn present(&self, ci: u32, cj: u32) -> bool {
        let (Some(di), Some(dj)) = (ci.checked_sub(MIN_I), cj.checked_sub(MIN_J)) else { return false };
        di < self.rows as u32 && dj < self.cols as u32 && (self.cells >> (8 * (di * 2 + dj))) & 3 != 0
    }

    fn bytes(&self) -> Vec<u8> {
        build(self.rows, self.cols, |i, j| self.height(i, j), |ci, cj| self.present(ci, cj))
    }

    /// The sampling rules of `obct-terrain.md` in floats. Every product below is a multiple of
    /// `2^-18` under `2^17`, so `f64` holds it exactly, and `f64::round` rounds half away from
    /// zero.
    fn model(&self, lat: i32, lon: i32) -> Option<i16> {
        let p = 1i64 << POSTING_LOG2;
        let (y, x) = (lat as i64 - GRID_ORIGIN as i64, lon as i64 - GRID_ORIGIN as i64);
        let world = 0..WORLD_SIDE as i64;
        if !world.contains(&y) || !world.contains(&x) {
            return None;
        }
        let (i, j) = ((y / p) as u32, (x / p) as u32);
        let (a, b) = ((y % p) as f64 / p as f64, (x % p) as f64 / p as f64);
        let home = (i / CELL_SAMPLES, j / CELL_SAMPLES);
        if !self.present(home.0, home.1) {
            return None;
        }
        // A corner in a cell that the file lacks is the nearest sample of the home cell.
        let corner = |i: u32, j: u32| {
            let (i, j) = if self.present(i / CELL_SAMPLES, j / CELL_SAMPLES) {
                (i, j)
            } else {
                (i.min((home.0 + 1) * CELL_SAMPLES - 1), j.min((home.1 + 1) * CELL_SAMPLES - 1))
            };
            let h = self.height(i, j);
            (h != NODATA).then_some(h as f64)
        };
        let (v00, v10, v01, v11) = (corner(i, j)?, corner(i + 1, j)?, corner(i, j + 1)?, corner(i + 1, j + 1)?);
        let h = v00 * (1.0 - a) * (1.0 - b) + v10 * a * (1.0 - b) + v01 * (1.0 - a) * b + v11 * a * b;
        Some(h.round() as i16)
    }
}

/// A [`ByteSource`] that counts reads and fails one on request, leaving junk in the buffer as a
/// short read does.
struct Medium<'a> {
    bytes: &'a [u8],
    reads: Cell<u32>,
    /// Fail the read after this many more.
    fail_after: Cell<Option<u64>>,
    failed: Cell<bool>,
}

impl<'a> Medium<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Medium { bytes, reads: Cell::new(0), fail_after: Cell::new(None), failed: Cell::new(false) }
    }

    /// The reads since the last call.
    fn take_reads(&self) -> u32 {
        self.reads.replace(0)
    }
}

impl ByteSource for Medium<'_> {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), Error> {
        self.reads.set(self.reads.get() + 1);
        match self.fail_after.get() {
            Some(0) => {
                self.fail_after.set(None);
                self.failed.set(true);
                buf.fill(0xA5);
                return Err(Error::Io);
            }
            Some(n) => self.fail_after.set(Some(n - 1)),
            None => {}
        }
        SliceSource(self.bytes).read_at(offset, buf)
    }
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }
}

/// The synthetic files of this suite have the layout of the published vector: the builder with
/// the vector's surface writes the vector's bytes.
#[test]
fn the_builder_writes_the_published_vector() {
    let (bi, bj) = base_sample();
    let surface = |i: u32, j: u32| if (i - bi, j - bj) == (40, 5) { NODATA } else { plane(i, j) };
    let built = build(ROWS, COLS, surface, |ci, cj| (ci, cj) != (MIN_I + 1, MIN_J + 1));
    assert!(built == include_bytes!("../../../specs/vectors/terrain-shard.obcd"));
}

/// Every answer of the seam that consumers hold is the model's: lattice points, interpolation
/// and its rounding, cell seams, the clamp at a coverage edge, holes, `NODATA` and the world box.
/// A single cell file is the rectangle of one cell. One slot and four slots answer the same, so
/// eviction never changes a height.
#[test]
fn sampling_matches_the_naive_model_on_random_terrain() {
    fn run<const N: usize>(terrain: &Terrain, bytes: &[u8], rng: &mut Rng) -> u32 {
        let src = SliceSource(bytes);
        let mut elevation = TerrainElevation::<N>::parse(&src).unwrap();
        let mut answered = 0;
        for _ in 0..300 {
            let (lat, lon) = rng.query();
            let got = elevation.sample(lat, lon);
            assert_eq!(got, terrain.model(lat, lon), "seed {} at ({lat}, {lon})", terrain.seed);
            assert_eq!(NullElevation.sample(lat, lon), None);
            answered += got.is_some() as u32;
        }
        answered
    }
    let mut answered = 0;
    for seed in 0..48 {
        let terrain = Terrain::new(seed, 1 + (seed % 2) as u16, 1 + (seed / 2 % 2) as u16);
        let bytes = terrain.bytes();
        let mut rng = Rng(seed);
        answered += run::<1>(&terrain, &bytes, &mut rng) + run::<4>(&terrain, &bytes, &mut rng);
    }
    assert!(answered > 48 * 600 / 4, "{answered} queries had a height");
}

/// The bakers read the world box from `locate`, and no file reaches its edges: half open, and the
/// ends of `i32` are outside and do not wrap.
#[test]
fn the_world_box_is_half_open_and_int32_safe() {
    let last = GRID_ORIGIN + (WORLD_SIDE - 1) as i32;
    assert!(locate(GRID_ORIGIN, GRID_ORIGIN, 9).is_some());
    assert!(locate(last, last, 9).is_some());
    for outside in [i32::MIN, GRID_ORIGIN - 1, last + 1, i32::MAX] {
        assert!(locate(outside, 0, 9).is_none(), "latitude {outside}");
        assert!(locate(0, outside, 9).is_none(), "longitude {outside}");
    }
}

/// Two files with the same offsets and other heights share one cache, and the medium fails now
/// and then. A query that saw a failed read has no height, and every other answer is the model's
/// of its own file: a failed fill is never served, a failed directory read is never taken for an
/// absent cell, and one file's tiles never answer for the other.
#[test]
fn a_failing_medium_and_a_shared_cache_never_change_a_height() {
    let terrains = [Terrain::new(1001, ROWS, COLS), Terrain::new(1002, ROWS, COLS)];
    let bytes = [terrains[0].bytes(), terrains[1].bytes()];
    let media = [Medium::new(&bytes[0]), Medium::new(&bytes[1])];
    let tables = [TerrainTables::parse(&media[0]).unwrap(), TerrainTables::parse(&media[1]).unwrap()];
    let mut cache = TileCache::<2>::new();
    let mut rng = Rng(7);
    let (mut file, mut voided) = (0, 0);
    for _ in 0..6000 {
        if rng.below(8) == 0 {
            file = 1 - file;
        }
        let (lat, lon) = rng.query();
        let medium = &media[file];
        medium.failed.set(false);
        medium.fail_after.set((rng.below(3) == 0).then(|| rng.below(4)));
        let got = tables[file].reader(medium).sample(&mut cache, lat, lon);
        medium.fail_after.set(None);
        if medium.failed.get() {
            voided += 1;
            assert_eq!(got, None, "a read failed under ({lat}, {lon})");
        } else {
            assert_eq!(got, terrains[file].model(lat, lon), "file {file} at ({lat}, {lon})");
        }
    }
    assert!(voided > 100, "{voided} queries saw a failed read");
}

#[test]
fn v1_tiles_four_gib_apart_are_sampled_and_cached_separately() {
    // Place the second cell so its second tile is exactly 4 GiB above the first cell's first tile.
    const FIRST: usize = HEADER_LEN + 2 * DIR_ENTRY_LEN;
    const SECOND: u64 = (1u64 << 32) + FIRST as u64 - TILE_BYTES as u64;
    struct SparseShard {
        prefix: Vec<u8>,
        second_cell: Vec<u8>,
    }
    impl ByteSource for SparseShard {
        fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), Error> {
            if offset >= SECOND {
                SliceSource(&self.second_cell).read_at(offset - SECOND, buf)
            } else {
                SliceSource(&self.prefix).read_at(offset, buf)
            }
        }
        fn len(&self) -> u64 {
            SECOND + self.second_cell.len() as u64
        }
    }

    let mut prefix = build(1, 2, plane, |_, _| true);
    let second_cell = prefix.split_off(FIRST + 4 * TILE_BYTES);
    prefix[HEADER_LEN + DIR_ENTRY_LEN..FIRST].copy_from_slice(&(SECOND as u32).to_le_bytes());
    let source = SparseShard { prefix, second_cell };
    let reader = TerrainReader::parse(&source).unwrap();
    let mut cache = TileCache::<2>::new();
    let (i, j) = base_sample();
    let high_j = j + CELL_SAMPLES + TILE_SAMPLES as u32;
    for sample_j in [j, high_j, j, high_j] {
        assert_eq!(reader.sample(&mut cache, coord(i), coord(sample_j)), Some(plane(i, sample_j)));
    }
    assert_eq!(cache.stats().1, 2);
}

/// Every structural fault is refused at parse, before a query can read past the file.
#[test]
fn malformed_containers_are_rejected_at_parse() {
    let good = shard();
    let reject = |bytes: &[u8], why: &str| {
        let src = SliceSource(bytes);
        assert!(TerrainReader::parse(&src).is_err(), "{why}");
    };

    reject(&good[..HEADER_LEN - 1], "a file shorter than the header");
    reject(&good[..HEADER_LEN + 4], "a truncated directory");
    reject(&good[..good.len() - 1], "a truncated final cell block");

    let mutate = |at: usize, bytes: &[u8]| {
        let mut v = good.clone();
        v[at..at + bytes.len()].copy_from_slice(bytes);
        v
    };
    reject(&mutate(0, b"OBCM"), "the wrong magic");
    reject(&mutate(4, &[2]), "an unsupported version");
    reject(&mutate(HDR_FLAGS, &[1]), "an unknown flag bit — an encoding this build does not have");
    reject(&mutate(HDR_POSTING_LOG2, &[CELL_LOG2]), "a posting as coarse as the cell (no whole tile fits)");
    reject(&mutate(HDR_POSTING_LOG2, &[1]), "a posting outside the permitted range");
    reject(&mutate(HDR_CELL_LOG2, &[29]), "a cell size off the OBCA grid");
    reject(&mutate(HDR_CELL_ROWS, &0u16.to_le_bytes()), "an empty rectangle");
    reject(&mutate(HDR_CELL_MIN_I, &u32::MAX.to_le_bytes()), "a rectangle off the world grid");
    reject(&mutate(HDR_DIRECTORY_OFFSET, &4u32.to_le_bytes()), "a directory overlapping the header");
    reject(&mutate(24, &[1]), "a non-zero reserved byte");
    reject(&mutate(HEADER_LEN, &(good.len() as u32).to_le_bytes()), "a cell block past the file end");
    reject(&mutate(HEADER_LEN, &1u32.to_le_bytes()), "a cell block inside the directory");
    reject(&mutate(HEADER_LEN, &((HEADER_LEN + 16 + 1) as u32).to_le_bytes()), "an odd cell-block offset");

    // The good file still parses, so the mutations above are the only thing being rejected.
    assert!(TerrainReader::parse(&SliceSource(&good)).is_ok());
}

/// The header a consumer reads back, including the coverage box.
#[test]
fn the_parsed_header_describes_the_coverage_rectangle() {
    let bytes = shard();
    let src = SliceSource(&bytes);
    let reader = TerrainReader::parse(&src).unwrap();
    let h = reader.header();
    assert_eq!((h.posting_log2, h.cell_log2, h.flags), (POSTING_LOG2, CELL_LOG2, 0));
    assert_eq!((h.cell_min_i, h.cell_min_j, h.cell_rows, h.cell_cols), (MIN_I, MIN_J, ROWS, COLS));
    let side = 1i64 << CELL_LOG2;
    let (min_lat, min_lon, max_lat, max_lon) = h.bbox_udeg();
    assert_eq!(min_lat, GRID_ORIGIN as i64 + MIN_I as i64 * side);
    assert_eq!(min_lon, GRID_ORIGIN as i64 + MIN_J as i64 * side);
    assert_eq!((max_lat - min_lat, max_lon - min_lon), (ROWS as i64 * side, COLS as i64 * side));
    // The rectangle really is around 47°N and 8°E, so the fixture is not in another hemisphere
    // because an index was transcribed wrong.
    assert!((46_900_000..47_100_000).contains(&min_lat));
    assert!((7_900_000..8_100_000).contains(&min_lon));
}

/// The read budget of a walk: one directory entry and one tile for the four corners of a query,
/// nothing for a repeat or a move inside the resident tile, and four slots hold the four tiles of
/// a query on a tile corner. A view of the same parse keeps the warm cache.
#[test]
fn the_tile_cache_absorbs_the_corner_and_repeat_reads() {
    let bytes = build(ROWS, COLS, plane, |_, _| true);
    let medium = Medium::new(&bytes);
    let mut elevation = TerrainElevation::<4>::parse(&medium).unwrap();
    let (bi, bj) = base_sample();
    let inside = |k: i32| (coord(bi + 3) + 60 * k, coord(bj + 3) + 60 * k);

    medium.take_reads();
    assert!(elevation.sample(inside(0).0, inside(0).1).is_some());
    assert_eq!(medium.take_reads(), 2, "one directory entry and one tile");
    for k in 0..8 {
        elevation.sample(inside(k).0, inside(k).1);
    }
    assert_eq!(medium.take_reads(), 0, "a walk inside the resident tile");

    let tile_corner = (coord(bi + 15) + 256, coord(bj + 15) + 256);
    elevation.sample(tile_corner.0, tile_corner.1);
    assert_eq!(medium.take_reads(), 3, "the three other tiles around the corner");
    elevation.sample(tile_corner.0, tile_corner.1);
    elevation.sample(inside(0).0, inside(0).1);
    assert_eq!(medium.take_reads(), 0, "four slots hold all four");
    assert_eq!(elevation.stats(), (4 * 12 - 4, 4), "each corner is a hit or a miss, and a miss is a tile read");
    assert_eq!(elevation.reader().header().cell_rows, ROWS);

    // Two slots and three tiles: the tile that was used last stays.
    let tables = TerrainTables::parse(&medium).unwrap();
    let mut cache = TileCache::<2>::new();
    medium.take_reads();
    let mut tile = |i: u32, j: u32| {
        tables.reader(&medium).sample(&mut cache, coord(bi + i), coord(bj + j));
        medium.take_reads()
    };
    assert_eq!((tile(3, 3), tile(3, 20), tile(3, 3)), (2, 1, 0));
    assert_eq!(tile(20, 3), 1, "this fill evicts the idle tile");
    assert_eq!(tile(3, 3), 0, "the tile in use is still resident, through a second view of the parse");
}
