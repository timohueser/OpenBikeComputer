//! The published terrain cell (OBCT §11): the heights of one cell, each stored as its difference
//! from the planar prediction of its neighbours, the low bytes of every difference before the high
//! ones. A general compressor packs it to under half of the indexed cell (§8) it stands for. The map
//! builder rebuilds that cell from it.

use obc_formats::obct::{
    cell_samples_log2, sample_offset_in_tile, tile_offset_in_cell, CELL_HEADER_LEN, CELL_VERSION, GRID_ORIGIN,
    HDR_CELL_LOG2, HDR_CELL_MIN_I, HDR_CELL_MIN_J, HDR_FLAGS, HDR_MAGIC, HDR_POSTING_LOG2, HDR_VERSION, MAGIC, NODATA,
    TILE_LOG2,
};

/// What a published cell's header states: its square and its lattice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CellHeader {
    pub ci: u32,
    pub cj: u32,
    pub posting_log2: u8,
    pub cell_log2: u8,
}

impl CellHeader {
    /// Parse the header at the start of `bytes` of a published cell `len` bytes long, refusing any
    /// header or length that §11.1 does not allow.
    pub fn parse(bytes: &[u8], len: u64) -> Result<Self, String> {
        let header = bytes.get(..CELL_HEADER_LEN).ok_or("a published terrain cell is shorter than its header")?;
        if header[HDR_MAGIC..HDR_MAGIC + 4] != MAGIC || header[HDR_VERSION] != CELL_VERSION || header[HDR_FLAGS] != 0 {
            return Err(format!("not a published terrain cell (OBCT version {CELL_VERSION}, flags 0)"));
        }
        let word = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap());
        let parsed = CellHeader {
            ci: word(HDR_CELL_MIN_I),
            cj: word(HDR_CELL_MIN_J),
            posting_log2: header[HDR_POSTING_LOG2],
            cell_log2: header[HDR_CELL_LOG2],
        };
        let expected = cell_len(parsed.posting_log2, parsed.cell_log2)?;
        if len != expected {
            return Err(format!("a published terrain cell at this lattice is {expected} bytes, not {len}"));
        }
        Ok(parsed)
    }
}

/// The length of a published cell at this lattice.
pub fn cell_len(posting_log2: u8, cell_log2: u8) -> Result<u64, String> {
    let stride = side(posting_log2, cell_log2)? as u64 + 1;
    Ok(CELL_HEADER_LEN as u64 + 2 * stride * stride)
}

/// One published cell: its header and its `(n + 1)²` heights.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublishedCell {
    pub header: CellHeader,
    /// Row-major, rows advancing latitude. Row and column `n` are the first samples of the north
    /// and east neighbours, which the indexed cell's maxima include.
    pub heights: Vec<i16>,
}

impl PublishedCell {
    /// Sample the heights of cell `(ci, cj)`, or `None` when the cell's own samples are all
    /// `NODATA`: such a cell is published as known-empty, like an indexed cell with no height.
    pub fn sample(
        ci: u32,
        cj: u32,
        posting_log2: u8,
        cell_log2: u8,
        mut height: impl FnMut(i32, i32) -> i16,
    ) -> Result<Option<Self>, String> {
        let side = side(posting_log2, cell_log2)?;
        let origin = |c: u32| i64::from(GRID_ORIGIN) + (i64::from(c) << cell_log2);
        let (lat0, lon0) = (origin(ci), origin(cj));
        let mut heights = Vec::with_capacity((side + 1) * (side + 1));
        for y in 0..=side {
            let lat = (lat0 + ((y as i64) << posting_log2)) as i32;
            for x in 0..=side {
                heights.push(height(lat, (lon0 + ((x as i64) << posting_log2)) as i32));
            }
        }
        let cell = PublishedCell { header: CellHeader { ci, cj, posting_log2, cell_log2 }, heights };
        Ok(cell.owns_a_height().then_some(cell))
    }

    /// The object's bytes.
    pub fn encode(&self) -> Vec<u8> {
        let (h, stride) = (self.header, self.stride());
        let mut out = vec![0u8; CELL_HEADER_LEN];
        out[HDR_MAGIC..HDR_MAGIC + 4].copy_from_slice(&MAGIC);
        out[HDR_VERSION] = CELL_VERSION;
        out[HDR_POSTING_LOG2] = h.posting_log2;
        out[HDR_CELL_LOG2] = h.cell_log2;
        out[HDR_CELL_MIN_I..HDR_CELL_MIN_I + 4].copy_from_slice(&h.ci.to_le_bytes());
        out[HDR_CELL_MIN_J..HDR_CELL_MIN_J + 4].copy_from_slice(&h.cj.to_le_bytes());
        let n = self.heights.len();
        out.resize(CELL_HEADER_LEN + 2 * n, 0);
        let (low, high) = out[CELL_HEADER_LEN..].split_at_mut(n);
        for (k, &h) in self.heights.iter().enumerate() {
            let d = h.wrapping_sub(predict(&self.heights, stride, k));
            let [l, u] = (((d << 1) ^ (d >> 15)) as u16).to_le_bytes();
            (low[k], high[k]) = (l, u);
        }
        out
    }

    /// Parse an object, refusing any header, length or cell that §11 does not allow.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        let header = CellHeader::parse(bytes, bytes.len() as u64)?;
        let (low, high) = bytes[CELL_HEADER_LEN..].split_at((bytes.len() - CELL_HEADER_LEN) / 2);
        let mut cell = PublishedCell { header, heights: Vec::with_capacity(low.len()) };
        let stride = cell.stride();
        for (k, (&l, &u)) in low.iter().zip(high).enumerate() {
            let z = u16::from_le_bytes([l, u]);
            let d = (z >> 1) as i16 ^ -((z & 1) as i16);
            cell.heights.push(predict(&cell.heights, stride, k).wrapping_add(d));
        }
        if !cell.owns_a_height() {
            return Err("a published terrain cell owns no height (OBCT §11.2)".into());
        }
        Ok(cell)
    }

    /// The indexed block (§8) of these heights: what the map builder places in a map.
    pub fn surface_block(&self) -> Vec<u8> {
        let (h, stride) = (self.header, self.stride());
        let origin = |c: u32| i64::from(GRID_ORIGIN) + (i64::from(c) << h.cell_log2);
        let (lat0, lon0) = (origin(h.ci), origin(h.cj));
        let height = |lat: i32, lon: i32| {
            let y = ((i64::from(lat) - lat0) >> h.posting_log2) as usize;
            let x = ((i64::from(lon) - lon0) >> h.posting_log2) as usize;
            self.heights[y * stride + x]
        };
        crate::surface::bake_cell(h.ci, h.cj, h.posting_log2, h.cell_log2, height)
            .expect("the pairing was checked")
            .expect("a published cell owns a height")
    }

    /// The native block (§3.2): the cell's own samples in tile order, without the neighbours'.
    pub fn native_block(&self) -> Vec<u8> {
        let stride = self.stride();
        let side = stride - 1;
        let tiles_log2 = (side.trailing_zeros() - TILE_LOG2) as u8;
        let mut block = vec![0u8; side * side * 2];
        for y in 0..side {
            for x in 0..side {
                let at = tile_offset_in_cell((y >> TILE_LOG2) as u32, (x >> TILE_LOG2) as u32, tiles_log2) as usize
                    + sample_offset_in_tile((y & 15) as u32, (x & 15) as u32);
                block[at..at + 2].copy_from_slice(&self.heights[y * stride + x].to_le_bytes());
            }
        }
        block
    }

    /// The native `1 × 1` container of the cell's own heights, which the device's reader samples
    /// as it samples any other container.
    pub fn native_container(&self) -> Vec<u8> {
        let h = self.header;
        let rect = crate::container::CellRect { min_i: h.ci, min_j: h.cj, rows: 1, cols: 1 };
        let mut writer =
            crate::container::ShardWriter::new(std::io::Cursor::new(Vec::new()), h.posting_log2, h.cell_log2, rect)
                .expect("the pairing was checked");
        writer.push(Some(&self.native_block())).expect("a native block fits its container");
        writer.finish().expect("a container in memory").into_inner()
    }

    /// The cell's root maximum (§8.2), which the cross-cell index of an assembly holds (§8.3): the
    /// highest of all its heights, the neighbours' included, and unbounded when one is unknown.
    pub fn maximum(&self) -> i16 {
        self.heights.iter().map(|&h| if h == NODATA { i16::MAX } else { h }).max().expect("a cell has heights")
    }

    /// Whether a node the cell owns has a height. Row and column `n` do not count (§11.2).
    fn owns_a_height(&self) -> bool {
        let stride = self.stride();
        self.heights.chunks(stride).take(stride - 1).any(|row| row[..stride - 1].iter().any(|&h| h != NODATA))
    }

    fn stride(&self) -> usize {
        (1usize << (self.header.cell_log2 - self.header.posting_log2)) + 1
    }
}

/// Samples along one cell edge.
pub(crate) fn side(posting_log2: u8, cell_log2: u8) -> Result<usize, String> {
    cell_samples_log2(posting_log2, cell_log2)
        .map(|log2| 1usize << log2)
        .ok_or(format!("posting 2^{posting_log2} µdeg with cell 2^{cell_log2} µdeg is not a pairing OBCT permits"))
}

/// The prediction of height `k` from the heights before it: west, north and north-west.
fn predict(heights: &[i16], stride: usize, k: usize) -> i16 {
    let (y, x) = (k / stride, k % stride);
    match (y, x) {
        (0, 0) => 0,
        (0, _) => heights[k - 1],
        (_, 0) => heights[k - stride],
        _ => heights[k - 1].wrapping_add(heights[k - stride]).wrapping_sub(heights[k - stride - 1]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Relief, a hole of `NODATA`, and the extremes the wrapping arithmetic has to carry.
    fn ground(lat: i32, lon: i32) -> i16 {
        let (y, x) = (lat >> 9, lon >> 9);
        match (y.rem_euclid(97), x.rem_euclid(89)) {
            (3..=9, 5..=20) => NODATA,
            (40, 40) => i16::MAX,
            (41, 41) => -32767,
            _ => (1200 + (y % 50) * (x % 31) - 3 * (x % 17)) as i16,
        }
    }

    #[test]
    fn a_published_cell_rebuilds_the_indexed_block_of_its_heights() {
        let (ci, cj) = (600, 528);
        let cell = PublishedCell::sample(ci, cj, 9, 14, ground).unwrap().unwrap();
        let bytes = cell.encode();
        assert_eq!(bytes.len(), CELL_HEADER_LEN + 33 * 33 * 2);
        let decoded = PublishedCell::decode(&bytes).unwrap();
        assert_eq!(decoded, cell);
        let baked = crate::surface::bake_cell(ci, cj, 9, 14, ground).unwrap().unwrap();
        assert_eq!(decoded.surface_block(), baked, "the map builder's cell is the bake's");
        let level = obc_formats::obct::SurfaceLayout::new(9, 14).unwrap().level(0).unwrap();
        let root = level.bound_offset(0, 0, level.samples_log2).unwrap() as usize;
        assert_eq!(decoded.maximum(), i16::from_le_bytes([baked[root], baked[root + 1]]));
        assert_eq!(decoded.native_block(), baked[..32 * 32 * 2], "the native level leads the indexed block");
    }

    #[test]
    fn a_cell_without_its_own_heights_is_not_published_and_a_bad_object_is_refused() {
        let void = |lat: i32, lon: i32| if (lat >> 14) == (lon >> 14) { NODATA } else { 7 };
        assert_eq!(PublishedCell::sample(600, 600, 9, 14, void).unwrap(), None, "neighbours' heights alone");
        let cell = PublishedCell::sample(600, 528, 9, 14, ground).unwrap().unwrap();
        let bytes = cell.encode();
        assert!(PublishedCell::decode(&bytes[..bytes.len() - 1]).is_err());
        let mut heights = vec![NODATA; cell.heights.len()];
        heights[33 * 33 - 1] = 7;
        let void = PublishedCell { header: cell.header, heights }.encode();
        assert!(PublishedCell::decode(&void).is_err(), "a cell that owns no height has no block to rebuild");
        for (at, value) in [(HDR_VERSION, 3), (HDR_FLAGS, 1), (HDR_POSTING_LOG2, 11)] {
            let mut bad = bytes.clone();
            bad[at] = value;
            assert!(PublishedCell::decode(&bad).is_err(), "byte {at}");
        }
    }
}
