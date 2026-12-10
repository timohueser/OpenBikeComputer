//! `--terrain`: the packer's host-side view of baked OBCT tiles.
//!
//! This module owns only the plumbing: finding the `.obcd` files, opening them, and routing a query
//! to the one that covers it. Every byte of policy — what a malformed container is, how a sample
//! interpolates, what a hole answers — belongs to `obc-elevation`, the same `no_std` code the device
//! runs, so the packer cannot sample terrain differently from the firmware.
//!
//! `--terrain` may name a single container or a directory, which is scanned recursively for
//! `*.obcd`. Nothing here parses a path into cell indices: a container states its own rectangle in
//! its header, so any directory layout keeps working. A published cell (OBCT §11) is opened as the
//! native container of its own samples, written to an anonymous temporary file, so the bake reads
//! it with the device's reader and holds none of it in memory.
//!
//! [`TerrainSet`] is immutable and `Sync`; a [`TerrainSampler`] borrows it and is the `&mut` thing
//! an [`ElevationSource`] must be. The cell cutter builds one sampler per cell inside its rayon map,
//! which is where the bbox filter pays for itself.

use std::path::{Path, PathBuf};

use obc_elevation::{ElevationSource, TerrainReader, TileCache};
use obc_file_source::FileSource;
use obc_formats::io::ByteSource;

/// Resident tiles per open container while packing: 64 × 512 B = 32 KB.
///
/// The device runs four (a bilinear query straddles at most four tiles). A host has no such budget
/// and a very different access pattern — the packer sweeps thousands of edges, each a run of samples
/// walking a line — so a deeper cache turns a whole edge into a handful of reads instead of one per
/// sample. Still small enough that a hundred open containers cost 3 MB.
const HOST_TILE_SLOTS: usize = 64;

/// One discovered OBCT container: its path, an open handle, and the µdeg rectangle its header
/// claims.
struct TerrainFile {
    path: PathBuf,
    src: FileSource,
    /// `(min_lat, min_lon, max_lat, max_lon)` µdeg, half-open on the max edges. `i64` because the
    /// world box legally overhangs ±90/±180.
    bbox: (i64, i64, i64, i64),
    /// `log2` of this container's sample posting in µdeg.
    posting_log2: u8,
}

/// The `--terrain` input: every OBCT container the operator pointed at, opened and header-validated,
/// with the rectangle each one covers.
///
/// Building one is eager and cheap (a header read and a directory validation per file) and it is
/// where a bad input is reported — a run must not get halfway through a bake before discovering that
/// the terrain it was handed is not terrain.
pub struct TerrainSet {
    files: Vec<TerrainFile>,
}

impl TerrainSet {
    /// Open `path`: a single `.obcd` container, or a directory scanned recursively for them.
    ///
    /// Files are sorted by path so the set — and therefore which container answers a query that two
    /// overlapping containers could both answer — is identical on every machine. Determinism of the
    /// packed bytes is the whole contract here.
    pub fn open(path: &Path) -> Result<TerrainSet, String> {
        let mut paths = Vec::new();
        if path.is_dir() {
            collect_obcd(path, &mut paths)?;
            if paths.is_empty() {
                return Err(format!("--terrain {}: no .obcd containers under this directory", path.display()));
            }
        } else {
            paths.push(path.to_path_buf());
        }
        paths.sort();

        let mut files = Vec::with_capacity(paths.len());
        for path in paths {
            let src = open_terrain(&path)?;
            let (bbox, posting_log2) = {
                // Parse once for validation and for the rectangle. The reader is rebuilt per sampler
                // — it borrows the source, and a sampler is what owns the tile caches.
                let reader = TerrainReader::parse(&src)
                    .map_err(|e| format!("--terrain {}: not a usable OBCT container ({e:?})", path.display()))?;
                (reader.header().bbox_udeg(), reader.header().posting_log2)
            };
            files.push(TerrainFile { path, src, bbox, posting_log2 });
        }
        Ok(TerrainSet { files })
    }

    /// How many containers the set holds — for the pack log.
    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// The µdeg box the whole set covers as `(min_lon, min_lat, max_lon, max_lat)` — the packer's
    /// lon-first convention, converted from the OBCT header's lat-first one. `None` when empty.
    pub fn coverage(&self) -> Option<(i64, i64, i64, i64)> {
        self.files.iter().fold(None, |acc: Option<(i64, i64, i64, i64)>, f| {
            let (min_lat, min_lon, max_lat, max_lon) = f.bbox;
            Some(match acc {
                None => (min_lon, min_lat, max_lon, max_lat),
                Some(b) => (b.0.min(min_lon), b.1.min(min_lat), b.2.max(max_lon), b.3.max(max_lat)),
            })
        })
    }

    /// The coarsest sample posting in the set as a `log2`, or `None` when the set is empty.
    ///
    /// Read by the contour tracer, which walks one lattice across the whole set. Taking the coarsest
    /// is what makes that single lattice legal everywhere: postings are powers of two on the shared
    /// grid origin, so every coarse lattice point is also a lattice point of any finer container, and
    /// a query that lands exactly on a sample reads it back rather than interpolating. Taking the
    /// finest would ask a coarse container for points between its samples and trace the bilinear
    /// ramp instead of the DEM.
    pub fn posting_log2(&self) -> Option<u8> {
        self.files.iter().map(|f| f.posting_log2).max()
    }

    /// A sampler over every container whose rectangle intersects `bbox`, in the packer's lon-first
    /// convention, or over all of them when `bbox` is `None`.
    ///
    /// Filtering is not an optimisation detail: the cutter builds one of these per cell, and without
    /// it every cell would re-validate every container in the set.
    ///
    pub fn sampler_for(&self, bbox: Option<(i64, i64, i64, i64)>) -> Result<TerrainSampler<'_>, String> {
        let mut open = Vec::new();
        for f in &self.files {
            if let Some((min_lon, min_lat, max_lon, max_lat)) = bbox {
                let (fmin_lat, fmin_lon, fmax_lat, fmax_lon) = f.bbox;
                if fmax_lat < min_lat || fmin_lat > max_lat || fmax_lon < min_lon || fmin_lon > max_lon {
                    continue;
                }
            }
            let reader = TerrainReader::parse(&f.src)
                .map_err(|e| format!("--terrain {}: not a usable OBCT container ({e:?})", f.path.display()))?;
            open.push(OpenTerrain { reader, cache: TileCache::new() });
        }
        Ok(TerrainSampler { open, last: 0 })
    }
}

/// One parsed container plus the tiles it has resident.
struct OpenTerrain<'a> {
    reader: TerrainReader<'a>,
    cache: TileCache<HOST_TILE_SLOTS>,
}

/// An [`ElevationSource`] over a [`TerrainSet`], for one thread.
///
/// Dispatch is a linear scan with a **last-hit memo**, because that is what the access pattern
/// deserves: a sweep along one edge stays inside one container for hundreds of samples, and even a
/// region-wide bake sees only a handful of containers per cell after [`TerrainSet::sampler_for`]'s
/// filter. An index would be a lot of machinery for a scan that is almost always length one.
pub struct TerrainSampler<'a> {
    open: Vec<OpenTerrain<'a>>,
    last: usize,
}

impl TerrainSampler<'_> {
    /// Whether this sampler has any coverage at all. One with none answers `None` everywhere and is
    /// therefore indistinguishable from `NullElevation` — the honest answer for a cell outside the
    /// terrain the operator supplied.
    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }
}

impl ElevationSource for TerrainSampler<'_> {
    fn sample(&mut self, lat_udeg: i32, lon_udeg: i32) -> Option<i16> {
        // The memo first, then everything else. A container that does not cover the point answers
        // `None` from its own bounds check, so "try it and see" is also the coverage test.
        let n = self.open.len();
        for k in 0..n {
            let i = (self.last + k) % n;
            let slot = &mut self.open[i];
            if let Some(h) = slot.reader.sample(&mut slot.cache, lat_udeg, lon_udeg) {
                self.last = i;
                return Some(h);
            }
        }
        None
    }
}

/// Every `*.obcd` under `dir`, recursively.
fn collect_obcd(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| format!("--terrain {}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| format!("--terrain {}: {e}", dir.display()))?;
        let path = entry.path();
        if path.is_dir() {
            collect_obcd(&path, out)?;
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("obcd")) {
            out.push(path);
        }
    }
    Ok(())
}

/// An OBCT file open for the packer: the container itself, or the native container a published cell
/// stands for, in an anonymous temporary file.
fn open_terrain(path: &Path) -> Result<FileSource, String> {
    use std::io::Write;

    let src = open_obct(path)?;
    let mut prefix = [0u8; obc_formats::obct::HDR_VERSION + 1];
    if src.read_at(0, &mut prefix).is_err() || prefix[obc_formats::obct::HDR_VERSION] != obc_formats::obct::CELL_VERSION
    {
        return Ok(src);
    }
    let fail = |e: String| format!("--terrain {}: {e}", path.display());
    let native = native_container(&std::fs::read(path).map_err(|e| fail(e.to_string()))?).map_err(fail)?;
    let mut file = tempfile::tempfile().map_err(|e| fail(e.to_string()))?;
    file.write_all(&native).map_err(|e| fail(e.to_string()))?;
    FileSource::from_file(file).map_err(|e| fail(e.to_string()))
}

/// The native `1 × 1` container of a published cell's own heights (OBCT §11), which the device's
/// reader samples as it samples any other container.
pub fn native_container(published: &[u8]) -> Result<Vec<u8>, String> {
    use obc_dem::container::{CellRect, ShardWriter};

    let cell = obc_dem::published::PublishedCell::decode(published)?;
    let h = cell.header;
    let rect = CellRect { min_i: h.ci, min_j: h.cj, rows: 1, cols: 1 };
    let mut writer = ShardWriter::new(std::io::Cursor::new(Vec::new()), h.posting_log2, h.cell_log2, rect)?;
    writer.push(Some(&cell.native_block()))?;
    Ok(writer.finish()?.into_inner())
}

/// An OBCT container open for the packer.
///
/// The shared adapter is `Sync` and locks around each read, which is what a [`TerrainSet`] shared
/// across the cutter's rayon workers needs: every sampler borrows the same handle, so the seek and
/// read pair has to be atomic. The lock is held for one read of at most 512 bytes, and each
/// sampler's tile cache keeps those rare.
///
/// The size refusal is OBCT's own wall, not the read seam's: the container's directory entries and
/// cell offsets are `uint32`, so nothing past 4 GiB - 1 of an `.obcd` can be named from inside it.
pub fn open_obct(path: &Path) -> Result<FileSource, String> {
    let src = FileSource::open(path).map_err(|e| format!("--terrain {}: {e}", path.display()))?;
    let len = src.len();
    if len > u32::MAX as u64 {
        return Err(format!("--terrain {}: {len} bytes exceeds the 4 GiB OBCT offset space", path.display()));
    }
    Ok(src)
}
