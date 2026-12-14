//! The sample lattice: integer arithmetic from a µdeg coordinate to a lattice index, a cell index
//! and a tile-local sample.
//!
//! Integer-only and float-free on purpose: the contract rests on two implementations landing on
//! the same sample from the same coordinate, and a float would make that a property of the FPU.

use obc_formats::obct::{GRID_ORIGIN, WORLD_SIDE};

/// Where a query coordinate lands on the lattice: the index of the sample at or below it on each
/// axis, plus the sub-posting remainder that becomes the bilinear weight. `frac_*` is in µdeg and
/// not a normalized fraction, which is what lets the interpolation stay in integers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lattice {
    /// Latitude sample index: `floor((lat − GRID_ORIGIN) / P)`.
    pub i: u32,
    /// Longitude sample index: `floor((lon − GRID_ORIGIN) / P)`.
    pub j: u32,
    /// `lat − lattice_lat(i)`, µdeg, in `0..P`.
    pub frac_lat: u32,
    /// `lon − lattice_lon(j)`, µdeg, in `0..P`.
    pub frac_lon: u32,
}

/// Locate `(lat, lon)` on the lattice of posting `2^posting_log2`, or `None` when the coordinate is
/// outside the world box. That box is bigger than the geographic domain, so this rejects only
/// genuinely impossible coordinates.
#[inline]
pub fn locate(lat_udeg: i32, lon_udeg: i32, posting_log2: u8) -> Option<Lattice> {
    let (i, frac_lat) = axis(lat_udeg, posting_log2)?;
    let (j, frac_lon) = axis(lon_udeg, posting_log2)?;
    Some(Lattice { i, j, frac_lat, frac_lon })
}

/// One axis of [`locate`]. Widened to `i64` before the subtraction, which would otherwise overflow
/// `i32` near the top of the range.
#[inline]
fn axis(v_udeg: i32, posting_log2: u8) -> Option<(u32, u32)> {
    let offset = v_udeg as i64 - GRID_ORIGIN as i64;
    if offset < 0 || offset >= WORLD_SIDE as i64 {
        return None;
    }
    let mask = (1i64 << posting_log2) - 1;
    Some(((offset >> posting_log2) as u32, (offset & mask) as u32))
}

/// The µdeg coordinate of lattice index `i` on either axis: `GRID_ORIGIN + i·P`.
#[inline]
pub fn lattice_coord(i: u32, posting_log2: u8) -> i32 {
    (GRID_ORIGIN as i64 + ((i as i64) << posting_log2)) as i32
}

/// The cell index owning lattice index `i`. A pure shift, which is exactly why the cell side is a
/// power of two on the same origin: cell membership needs no table and no search.
#[inline]
pub fn cell_of(i: u32, posting_log2: u8, cell_log2: u8) -> u32 {
    i >> (cell_log2 - posting_log2)
}

/// The lattice index of a cell's min sample, the sample the cell owns under the half-open rule.
#[inline]
pub fn cell_base_sample(cell: u32, posting_log2: u8, cell_log2: u8) -> u32 {
    cell << (cell_log2 - posting_log2)
}

/// Number of cells along one axis of the world box at `2^cell_log2` µdeg.
#[inline]
pub fn axis_cells(cell_log2: u8) -> u32 {
    obc_formats::grid::axis_cells(cell_log2 as u32) as u32
}

/// Zero-padding width of a cell index in a canonical cell id: `max(4, digits(axis_cells − 1))`.
///
/// The shared format grid owns the cell naming rule.
pub fn id_width(cell_log2: u8) -> usize {
    obc_formats::grid::id_width(cell_log2 as u32)
}
