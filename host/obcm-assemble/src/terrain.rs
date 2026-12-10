//! The terrain region of an assembly: downloaded published cells in, one container out, written
//! into the tail of the map file rather than beside it.
//!
//! A published terrain cell (OBCT §11) holds the heights of one OBCA square, and the indexed block
//! the device reads is a function of those heights alone. So assembling terrain is writing a
//! directory over the assembly rectangle and, slot by slot, rebuilding each block into the place its
//! id names. There is no geometry to relocate and no seam to unify: the lattice is global and
//! half-open, so two neighbouring cells already agree about every sample.
//!
//! The three stages are separate because the map writer needs them at three different moments.
//! [`TerrainRegion::prepare`] checks every input against the catalog and settles the byte length and
//! the cross-cell index, because the region pointer lives in the header and the index leads the
//! region. [`TerrainRegion::emit`] rebuilds one block at a time into the map's tail, so no more than
//! one rebuilt cell is ever held. [`TerrainRegion::verify`] runs after the file is sealed, on the
//! window the header now names, through [`obc_elevation::TerrainReader`], the parser the firmware
//! runs.
//!
//! The container's header and directory come from
//! [`obc_dem::container::container_prefix_with_surface`], the module whose
//! [`obc_dem::container::ShardWriter`] writes every other OBCT container.

use obc_dem::container::{container_prefix_with_surface, fill_cell_index, CellRect};
use obc_dem::published::{cell_len, PublishedCell};
use obc_elevation::TerrainReader;
use obc_formats::io::ByteSource;
use obc_formats::obct::{SurfaceLayout, DIR_ENTRY_LEN};
use sha2::{Digest, Sha256};

use crate::grid::{AlignedBox, CellId, GRID_ORIGIN};
use crate::{Error, Result};

/// The lattice a terrain store is published at, minus the parts an assembler has no opinion about.
/// Every input cell's own header must state exactly this, and so must the shard's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerrainParams {
    /// `log2(P)` of the sample posting in µdeg.
    pub posting_log2: u8,
    /// `log2(S)` of the terrain cell side in µdeg. Independent of any band's cell size.
    pub cell_log2: u8,
}

/// One downloaded terrain cell, as the catalog names it: the square it covers, its bytes, and the
/// digest the index published for it.
pub struct TerrainCellInput<'a> {
    /// The cell id on the **terrain** grid, `<cell_log2>/<i>/<j>`.
    pub id: CellId,
    /// The published cell as downloaded (OBCT §11).
    pub src: &'a dyn ByteSource,
    /// The `sha256` the pinned terrain index carries for this object. `None` only for a caller with
    /// no catalog, which then gets every structural check and no provenance one.
    pub sha256: Option<[u8; 32]>,
}

/// The rectangle a terrain shard covers, and the cells that fill it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerrainPlan {
    pub params: TerrainParams,
    pub rect: CellRect,
}

impl TerrainPlan {
    /// The terrain rectangle over an assembly bbox.
    ///
    /// The assembly bbox is a grid-aligned power-of-two square whose corner is congruent to
    /// `GRID_ORIGIN` modulo `S_MAX`. A terrain cell no larger than that square therefore tiles it
    /// exactly, so the rectangle is the assembly bbox to the microdegree.
    ///
    /// A terrain cell larger than the assembly square is refused rather than accommodated: the
    /// rectangle would overhang the assembly bbox, and growing the assembly box to fit a raster is
    /// forbidden. At the current pairing this cannot happen; a schema that made it possible is a
    /// configuration to fix.
    pub fn over(params: TerrainParams, assembly: AlignedBox) -> Result<TerrainPlan> {
        SurfaceLayout::new(params.posting_log2, params.cell_log2).ok_or_else(|| {
            Error::Input(format!(
                "terrain posting 2^{} µdeg with cell 2^{} µdeg is not a pairing OBCT permits (OBCT §4.5, §8.1)",
                params.posting_log2, params.cell_log2
            ))
        })?;
        let cell_log2 = params.cell_log2 as u32;
        if cell_log2 > assembly.span_log2 {
            return Err(Error::Input(format!(
                "the terrain cell is 2^{cell_log2} µdeg but the assembly bbox is only 2^{} µdeg across: one terrain \
                 square would overhang the map, and OBCA §4.2 forbids growing the assembly box to fit it",
                assembly.span_log2
            )));
        }
        // Fitting inside the box is not the same as tiling it. The assembly corner is snapped to
        // `S_MAX`, the largest band's cell, and the span may be several times that — so a terrain
        // cell larger than `S_MAX` passes the span check above and still lands off the corner,
        // which would put the whole raster half a cell from the ground it describes.
        if !crate::grid::on_grid_line(assembly.min_lat, cell_log2)
            || !crate::grid::on_grid_line(assembly.min_lon, cell_log2)
        {
            return Err(Error::Input(format!(
                "the assembly corner ({}, {}) is not on the 2^{cell_log2} µdeg terrain grid: the box is snapped to the \
                 schema's largest band cell (OBCA §4.2), so a terrain cell larger than that does not tile it",
                assembly.min_lat, assembly.min_lon
            )));
        }
        let side = 1i64 << cell_log2;
        let min_i = (assembly.min_lat - GRID_ORIGIN) / side;
        let min_j = (assembly.min_lon - GRID_ORIGIN) / side;
        let span = 1u64 << (assembly.span_log2 - cell_log2);
        let axis = u16::try_from(span).map_err(|_| {
            Error::Capacity(format!(
                "an assembly of 2^{} µdeg needs {span} terrain cells per axis, past the uint16 the OBCT cell \
                 rectangle is made of",
                assembly.span_log2
            ))
        })?;
        Ok(TerrainPlan { params, rect: CellRect { min_i: min_i as u32, min_j: min_j as u32, rows: axis, cols: axis } })
    }

    /// The shard's bbox in µdeg, `(min_lon, min_lat, max_lon, max_lat)` — equal to the assembly
    /// bbox by [`TerrainPlan::over`]'s construction, and asserted as such by the caller.
    pub fn ubox(&self) -> (i64, i64, i64, i64) {
        let side = 1i64 << self.params.cell_log2;
        let min_lat = GRID_ORIGIN + self.rect.min_i as i64 * side;
        let min_lon = GRID_ORIGIN + self.rect.min_j as i64 * side;
        (min_lon, min_lat, min_lon + self.rect.cols as i64 * side, min_lat + self.rect.rows as i64 * side)
    }
}

/// Read one input whole, refusing a length no published cell at these params has before
/// allocating for it.
fn read_cell(cell: &TerrainCellInput<'_>, params: TerrainParams) -> Result<Vec<u8>> {
    let expected = cell_len(params.posting_log2, params.cell_log2).map_err(Error::Input)?;
    if cell.src.len() != expected {
        return Err(Error::Format(format!(
            "terrain cell {}: is {} bytes; a published cell at this lattice is {expected} (OBCT §11.1)",
            cell.id,
            cell.src.len()
        )));
    }
    let mut bytes = vec![0; expected as usize];
    cell.src.read_at(0, &mut bytes).map_err(Error::Io)?;
    Ok(bytes)
}

/// Check one published cell against the catalog and the lattice, and return its root maximum for
/// the cross-cell index. Everything here is a property of the downloaded bytes, so it runs before
/// a block is rebuilt: a bad cell must never reach the shard, not even to be caught on the way out.
fn check_cell(cell: &TerrainCellInput<'_>, params: TerrainParams) -> Result<i16> {
    let bad = |what: String| Error::Format(format!("terrain cell {}: {what}", cell.id));
    let bytes = read_cell(cell, params)?;

    // The digest the catalog published, over the object as downloaded. This is the one check that
    // says the content is what was promised rather than merely well-formed.
    if let Some(expected) = cell.sha256 {
        let actual: [u8; 32] = Sha256::digest(&bytes).into();
        if actual != expected {
            return Err(bad(format!(
                "digest mismatch — the catalog pins {} and the {} downloaded bytes hash to {}",
                hex(&expected),
                bytes.len(),
                hex(&actual)
            )));
        }
    }

    let published = PublishedCell::decode(&bytes).map_err(bad)?;
    let header = published.header;
    if (header.posting_log2, header.cell_log2) != (params.posting_log2, params.cell_log2) {
        return Err(bad(format!(
            "is posting 2^{} / cell 2^{} µdeg, but the catalog's terrain block says posting 2^{} / cell 2^{} — one \
             assembly is one lattice (OBCC §13.2)",
            header.posting_log2, header.cell_log2, params.posting_log2, params.cell_log2
        )));
    }
    // A cell at some other square is a cell filed under the wrong name: it would place a raster
    // over ground it is not.
    if i64::from(header.ci) != cell.id.i || i64::from(header.cj) != cell.id.j {
        return Err(bad(format!(
            "covers square {}/{} but the catalog files it under {}/{}",
            header.ci, header.cj, cell.id.i, cell.id.j
        )));
    }
    Ok(published.maximum())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// The raster, checked and ordered, ready to be spliced into a map's tail.
///
/// Constructing one parses every input, matches it against the catalog and places it in its slot,
/// so [`TerrainRegion::emit`] cannot fail on the data and [`TerrainRegion::bytes`] is a length the
/// header can be written from.
pub struct TerrainRegion<'a> {
    plan: TerrainPlan,
    cells: &'a [TerrainCellInput<'a>],
    /// One entry per rectangle slot in the directory's own row-major order: which input fills it,
    /// or `None` for a square the catalog publishes nothing for.
    slots: Vec<Option<usize>>,
    /// The header, the offset directory and the cross-cell index, from the one OBCT layout
    /// (`obc_dem::container`).
    prefix: Vec<u8>,
    block_len: usize,
    /// The SHA-256 of each input's rebuilt block, recorded by [`TerrainRegion::emit`] for the
    /// read-back.
    rebuilt: Vec<Option<[u8; 32]>>,
    bytes: u64,
}

impl<'a> TerrainRegion<'a> {
    /// Check every input and settle the region's layout, before the map's header is written.
    ///
    /// `cells` may arrive in any order and may name squares outside the rectangle. The first is
    /// sorted here, into the directory's own row-major order; the second is an error, because a
    /// selected cell the assembly box does not cover is a selection that does not mean what it
    /// says.
    pub fn prepare(plan: TerrainPlan, cells: &'a [TerrainCellInput<'a>]) -> Result<Self> {
        let block_len = SurfaceLayout::new(plan.params.posting_log2, plan.params.cell_log2)
            .ok_or_else(|| Error::Input("the terrain pairing has no indexed block".into()))?
            .cell_bytes();

        // Index the inputs by square, refusing a duplicate and a square outside the rectangle. Both
        // would otherwise be resolved silently — the first by whichever copy the iteration reached
        // last, the second by dropping ground the rider selected.
        let mut by_square: std::collections::HashMap<(u32, u32), usize> = std::collections::HashMap::new();
        for (k, cell) in cells.iter().enumerate() {
            if cell.id.log2 != plan.params.cell_log2 as u32 {
                return Err(Error::Input(format!(
                    "terrain cell {} is not on the store's 2^{} grid",
                    cell.id, plan.params.cell_log2
                )));
            }
            let key = (cell.id.i as u32, cell.id.j as u32);
            let inside = (key.0 as u64) >= plan.rect.min_i as u64
                && (key.0 as u64) < plan.rect.min_i as u64 + plan.rect.rows as u64
                && (key.1 as u64) >= plan.rect.min_j as u64
                && (key.1 as u64) < plan.rect.min_j as u64 + plan.rect.cols as u64;
            if !inside {
                return Err(Error::Input(format!(
                    "terrain cell {} lies outside the assembly rectangle — the selection and the assembly bbox \
                     disagree",
                    cell.id
                )));
            }
            if by_square.insert(key, k).is_some() {
                return Err(Error::Input(format!("terrain cell {} was handed over more than once", cell.id)));
            }
        }

        // Check every input before any of it is placed, so a bad cell aborts before the map's header
        // has committed to a region length.
        let maxima = cells.iter().map(|cell| check_cell(cell, plan.params)).collect::<Result<Vec<_>>>()?;

        let slots: Vec<Option<usize>> = plan.rect.cells().map(|key| by_square.get(&key).copied()).collect();
        let present: Vec<bool> = slots.iter().map(Option::is_some).collect();
        let mut prefix =
            container_prefix_with_surface(plan.params.posting_log2, plan.params.cell_log2, plan.rect, &present, true)
                .map_err(Error::Format)?;
        let slot_maxima: Vec<i16> = slots.iter().map(|slot| slot.map_or(i16::MAX, |k| maxima[k])).collect();
        fill_cell_index(&mut prefix, plan.rect, &slot_maxima).map_err(Error::Format)?;
        let bytes = prefix.len() as u64 + by_square.len() as u64 * u64::from(block_len);
        Ok(TerrainRegion {
            plan,
            cells,
            slots,
            prefix,
            block_len: block_len as usize,
            rebuilt: vec![None; cells.len()],
            bytes,
        })
    }

    /// The container's exact byte length — what `Terrain Length` rounds up from, and what the map's
    /// layout reserves.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Squares with a block. The rest of the rectangle is directory `0`.
    pub fn cells(&self) -> usize {
        self.slots.iter().filter(|s| s.is_some()).count()
    }

    /// Rectangle slots, present or not — the directory's own length in entries.
    pub fn slots(&self) -> u64 {
        self.plan.rect.slots()
    }

    /// Stream the container: the prefix, then every present block in slot order, each rebuilt from
    /// its published cell as it is written.
    ///
    /// No seek, which is why [`obc_dem::container::container_prefix_with_surface`] exists: this runs
    /// in the middle of a map being written forward into a file or a browser download, and the
    /// directory has to be right the first time.
    pub fn emit(&mut self, w: &mut crate::emit::MapWriter<'_>) -> Result<()> {
        let start = w.at();
        w.put(&self.prefix)?;
        for &slot in &self.slots {
            let Some(k) = slot else { continue };
            let bytes = read_cell(&self.cells[k], self.plan.params)?;
            let block = PublishedCell::decode(&bytes).map_err(Error::Format)?.surface_block();
            w.put(&block)?;
            self.rebuilt[k] = Some(Sha256::digest(&block).into());
        }
        let written = w.at() - start;
        if written != self.bytes {
            return Err(Error::Verify(format!(
                "the terrain region projected to {} bytes but emitted {written}",
                self.bytes
            )));
        }
        Ok(())
    }

    /// Verify the raster against the window the finished map's header names — a byte source whose
    /// offset `0` is the region's first byte.
    ///
    /// This proves the header's region pointer resolves to a container that parses and whose every
    /// block is the one rebuilt from the object the catalog served.
    pub fn verify(&self, window: &dyn ByteSource) -> Result<()> {
        let reader = TerrainReader::parse(window)
            .map_err(|e| Error::Verify(format!("the spliced terrain region does not parse ({e:?})")))?;
        let header = *reader.header();
        if header.posting_log2 != self.plan.params.posting_log2 || header.cell_log2 != self.plan.params.cell_log2 {
            return Err(Error::Verify("the terrain region's lattice is not the catalog's".into()));
        }
        if header.cell_min_i != self.plan.rect.min_i
            || header.cell_min_j != self.plan.rect.min_j
            || header.cell_rows != self.plan.rect.rows
            || header.cell_cols != self.plan.rect.cols
        {
            return Err(Error::Verify("the terrain region's rectangle is not the assembly rectangle".into()));
        }

        // Every slot: present exactly where an input was, absent everywhere else, and every present
        // block byte-for-byte the block rebuilt from its source.
        let mut mine = vec![0u8; self.block_len];
        for (slot, (&filled_by, (ci, cj))) in self.slots.iter().zip(self.plan.rect.cells()).enumerate() {
            let entry_at = header.directory_offset + (slot * DIR_ENTRY_LEN) as u32;
            let mut raw = [0u8; DIR_ENTRY_LEN];
            window.read_at(entry_at.into(), &mut raw).map_err(Error::Io)?;
            let offset = u32::from_le_bytes(raw);
            match filled_by {
                None => {
                    if offset != 0 {
                        return Err(Error::Verify(format!(
                            "terrain slot ({ci}, {cj}) has no cell but the directory points at {offset}"
                        )));
                    }
                }
                Some(k) => {
                    if offset == 0 {
                        return Err(Error::Verify(format!(
                            "terrain cell {} was written but its directory slot is absent",
                            self.cells[k].id
                        )));
                    }
                    window.read_at(offset.into(), &mut mine).map_err(Error::Io)?;
                    let actual: [u8; 32] = Sha256::digest(&mine).into();
                    if self.rebuilt[k] != Some(actual) {
                        return Err(Error::Verify(format!(
                            "terrain cell {}'s block in the map is not the block rebuilt from what the catalog served",
                            self.cells[k].id
                        )));
                    }
                }
            }
        }
        let mut actual_prefix = vec![0; self.prefix.len()];
        window.read_at(0, &mut actual_prefix).map_err(Error::Io)?;
        if actual_prefix != self.prefix {
            return Err(Error::Verify(
                "the terrain directory or cell maximum index differs from the prepared map".into(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use obc_formats::io::SliceSource;
    use obc_formats::obct::CellIndexLayout;

    use super::*;

    const POSTING: u8 = 14;
    const CELL: u8 = 19;
    /// `2^(19-14) = 32` samples an edge: two indexed levels, each padded to 512 bytes.
    const BLOCK: usize = 2560 + 1024;
    /// The header, directory and cross-cell index of a 2 × 2 rectangle, padded to 512 bytes twice.
    const PREFIX: usize = 1024;

    fn params() -> TerrainParams {
        TerrainParams { posting_log2: POSTING, cell_log2: CELL }
    }

    /// A published cell over a plane that rises by `slope` metres a sample in latitude.
    fn published(i: u32, j: u32, slope: i32) -> Vec<u8> {
        PublishedCell::sample(i, j, POSTING, CELL, |lat, _| (100 + slope * (lat >> POSTING) % 1000) as i16)
            .unwrap()
            .expect("a plane has heights")
            .encode()
    }

    fn rebuilt(bytes: &[u8]) -> Vec<u8> {
        PublishedCell::decode(bytes).unwrap().surface_block()
    }

    fn digest(bytes: &[u8]) -> [u8; 32] {
        Sha256::digest(bytes).into()
    }

    fn input<'a>(i: u32, j: u32, src: &'a SliceSource<'a>, sha256: Option<[u8; 32]>) -> TerrainCellInput<'a> {
        TerrainCellInput { id: CellId::new(CELL as u32, i64::from(i), i64::from(j)).unwrap(), src, sha256 }
    }

    /// The fixture assembly box: `2^20` µdeg, which is 2 × 2 terrain cells at `2^19`.
    fn assembly() -> AlignedBox {
        AlignedBox { min_lat: 47_185_920, min_lon: 7_340_032, span_log2: 20 }
    }

    fn plan() -> TerrainPlan {
        TerrainPlan::over(params(), assembly()).expect("2^19 terrain tiles a 2^20 assembly")
    }

    /// Emit a region into a `Vec`, the way the map writer splices it.
    fn emitted(region: &mut TerrainRegion<'_>) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut sink = |buf: &[u8]| -> Result<()> {
                out.extend_from_slice(buf);
                Ok(())
            };
            region.emit(&mut crate::emit::MapWriter::new(crate::emit::SCALE, 0, &mut sink)).expect("the region emits");
        }
        out
    }

    #[test]
    fn the_rectangle_is_the_assembly_bbox_to_the_microdegree() {
        let plan = plan();
        assert_eq!(plan.rect.rows, 2);
        assert_eq!(plan.rect.cols, 2);
        assert_eq!(plan.ubox(), assembly().ubox(), "one bbox for the map and the raster");
        // …and a terrain cell wider than the assembly square is refused rather than overhung.
        let tiny = AlignedBox { span_log2: 18, ..assembly() };
        assert!(TerrainPlan::over(params(), tiny).is_err());
        // An impossible pairing is refused at the plan, not at the write.
        assert!(TerrainPlan::over(TerrainParams { posting_log2: 14, cell_log2: 17 }, assembly()).is_err());
    }

    /// The region's bytes and the read-back over them: absent squares cost four bytes, the
    /// projection is the emission, every present block is the one rebuilt from its cell and lands
    /// in the slot its id names, and the cross-cell index holds each cell's root maximum.
    #[test]
    fn each_block_is_rebuilt_into_its_slot_and_the_projection_is_the_emission() {
        let (a, b) = (published(602, 527, 3), published(602, 526, 5));
        let (sa, sb) = (SliceSource(&a), SliceSource(&b));
        let cells = vec![input(602, 527, &sa, Some(digest(&a))), input(602, 526, &sb, Some(digest(&b)))];
        let mut region = TerrainRegion::prepare(plan(), &cells).expect("two of four squares present");

        assert_eq!(region.cells(), 2);
        assert_eq!(region.slots(), 4);
        assert_eq!(region.bytes() as usize, PREFIX + 2 * BLOCK);

        let bytes = emitted(&mut region);
        assert_eq!(bytes.len() as u64, region.bytes(), "the projection is the emission");
        assert_eq!(&bytes[..4], b"OBCT");
        let dir: Vec<u32> = bytes[32..48].as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
        // Row-major with latitude as the row: (602, 526) is slot 0, (602, 527) slot 1, row 603 empty.
        assert_eq!(dir, vec![PREFIX as u32, (PREFIX + BLOCK) as u32, 0, 0]);
        assert_eq!(bytes[PREFIX..PREFIX + BLOCK], rebuilt(&b), "each block landed in its own slot");
        let index = CellIndexLayout::new(2, 2, 32).unwrap().offset as usize;
        let maximum = |cell: &[u8]| PublishedCell::decode(cell).unwrap().maximum().to_le_bytes();
        assert_eq!(bytes[index..index + 2], maximum(&b));
        assert_eq!(bytes[index + 4..index + 6], i16::MAX.to_le_bytes(), "an absent square is unbounded");

        // …and it verifies through a window over exactly those bytes, including the filler tail a
        // real splice leaves behind.
        region.verify(&SliceSource(&bytes)).expect("the region reads back");
        let mut padded = bytes.clone();
        padded.extend_from_slice(&[obc_formats::obcm::FILLER; 15]);
        region.verify(&SliceSource(&padded)).expect("a window longer than the container is still the container");
    }

    /// A selection with no downloadable terrain at all — every square known-empty — is a legal
    /// region of pure directory. It says "no elevation here" rather than being absent, which is the
    /// difference between a rider whose map has no terrain and one whose terrain failed to download.
    #[test]
    fn an_all_known_empty_selection_is_a_directory_and_nothing_else() {
        let mut region = TerrainRegion::prepare(plan(), &[]).expect("an empty rectangle is legal");
        assert_eq!(region.cells(), 0);
        assert_eq!(region.bytes() as usize, PREFIX);
        let bytes = emitted(&mut region);
        assert!(bytes[32..48].iter().all(|&b| b == 0), "every slot absent");
        region.verify(&SliceSource(&bytes)).expect("a directory-only region is verifiable");
    }

    /// The read-back is a comparison against the rebuilt block, not a self-check: a region whose
    /// bytes were corrupted after emission fails even though it still parses as a container with
    /// the right lattice and rectangle.
    #[test]
    fn a_corrupted_region_fails_the_read_back() {
        let a = published(602, 526, 5);
        let sa = SliceSource(&a);
        let cells = vec![input(602, 526, &sa, Some(digest(&a)))];
        let mut region = TerrainRegion::prepare(plan(), &cells).expect("one square present");
        let bytes = emitted(&mut region);
        region.verify(&SliceSource(&bytes)).expect("the honest bytes verify");

        let mut flipped = bytes.clone();
        flipped[PREFIX + BLOCK - 600] ^= 0xFF;
        let err = region.verify(&SliceSource(&flipped)).expect_err("a flipped coarse height must not pass");
        assert!(format!("{err}").contains("not the block rebuilt"), "got: {err}");

        // …and so does a directory entry pointed somewhere else, which is the failure a hand-written
        // prefix would produce.
        let mut moved = bytes.clone();
        moved[32..36].copy_from_slice(&0u32.to_le_bytes());
        let err = region.verify(&SliceSource(&moved)).expect_err("an absent slot where a block was written");
        assert!(format!("{err}").contains("directory slot is absent"), "got: {err}");

        let mut index = bytes;
        index[CellIndexLayout::new(2, 2, 32).unwrap().offset as usize] ^= 1;
        let err = region.verify(&SliceSource(&index)).expect_err("the cross-cell index is checked");
        assert!(format!("{err}").contains("cell maximum index"), "got: {err}");
    }

    #[test]
    fn a_cell_that_is_not_what_the_catalog_promised_is_refused_before_anything_is_written() {
        let full = published(602, 526, 5);
        let refused = |bytes: &[u8], id: (u32, u32), sha256| {
            let src = SliceSource(bytes);
            let cells = vec![input(id.0, id.1, &src, sha256)];
            format!("{}", TerrainRegion::prepare(plan(), &cells).map(|_| ()).expect_err("refused"))
        };
        let err = refused(&full[..full.len() - 1], (602, 526), None);
        assert!(err.contains("a published cell at this lattice is"), "a truncated download: {err}");
        let err = refused(&full, (602, 526), Some([0xEE; 32]));
        assert!(err.contains("digest mismatch"), "the catalog pins the bytes: {err}");
        let err = refused(&published(602, 527, 5), (602, 526), None);
        assert!(err.contains("files it under"), "the id names the square: {err}");
        // A cell of the same length at another lattice: legal OBCT, wrong store.
        let other = PublishedCell::sample(1204, 1052, 13, 18, |_, _| 1).unwrap().unwrap().encode();
        let err = refused(&other, (602, 526), None);
        assert!(err.contains("one assembly is one lattice"), "got: {err}");
        // A cell that owns no height has no block to rebuild: refused here, not while emitting.
        let mut void = PublishedCell::decode(&full).unwrap();
        void.heights.fill(obc_formats::obct::NODATA);
        let err = refused(&void.encode(), (602, 526), None);
        assert!(err.contains("owns no height"), "got: {err}");
        // An indexed container is not a published cell.
        let mut old = vec![0u8; full.len()];
        old[..5].copy_from_slice(b"OBCT\x03");
        let err = refused(&old, (602, 526), None);
        assert!(err.contains("not a published terrain cell"), "got: {err}");
    }

    #[test]
    fn a_cell_outside_the_rectangle_or_listed_twice_is_refused() {
        let bytes = published(610, 526, 1);
        let src = SliceSource(&bytes);
        let cells = vec![input(610, 526, &src, None)];
        let err = TerrainRegion::prepare(plan(), &cells).map(|_| ()).expect_err("outside the assembly");
        assert!(format!("{err}").contains("outside the assembly rectangle"), "got: {err}");

        let bytes = published(602, 526, 1);
        let src = SliceSource(&bytes);
        let twice = vec![input(602, 526, &src, None), input(602, 526, &src, None)];
        let err = TerrainRegion::prepare(plan(), &twice).map(|_| ()).expect_err("one cell, one square");
        assert!(format!("{err}").contains("more than once"), "got: {err}");
    }
}
