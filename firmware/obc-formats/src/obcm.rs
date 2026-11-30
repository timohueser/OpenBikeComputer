//! OBCM map-format constants from `obcm-map.md`.

use crate::io::{validate_prefix, DecodeError};

pub mod landmarks;
mod nav;
mod offset;
pub mod peaks;
mod poi;
mod writer;
pub use nav::*;
pub use offset::*;
pub use poi::*;
pub use writer::*;

pub const MAGIC: [u8; 4] = *b"OBCM";
pub const VERSION: u8 = 19;
/// Fixed header, including optional terrain and landmark region pointers.
pub const HEADER_LEN: usize = 71;
/// Header offset of the `Offset Scale` byte.
pub const HEADER_OFFSET_SCALE_OFF: usize = 40;
/// Header offset of the `Terrain Offset` field.
pub const HEADER_TERRAIN_OFFSET_OFF: usize = 41;
/// Header offset of the `Terrain Length` field, counted in units like the offset beside it.
pub const HEADER_TERRAIN_LENGTH_OFF: usize = 45;
pub const HEADER_LANDMARK_OFFSET_OFF: usize = 49;
pub const HEADER_LANDMARK_LENGTH_OFF: usize = 53;
pub const HEADER_PEAK_OFFSET_OFF: usize = 57;
pub const HEADER_PEAK_LENGTH_OFF: usize = 61;
/// Header offset of the scaled dark style-table offset.
pub const HEADER_DARK_STYLE_OFFSET_OFF: usize = 65;
/// Header offset of the dark user-position marker colour.
pub const HEADER_DARK_MARKER_COLOR_OFF: usize = 69;
pub const LOD_ENTRY_LEN: usize = 18;
/// Length of one light or dark style record.
pub const STYLE_RECORD_LEN: usize = 8;

/// Width of the compact feature header. The common case: at most 255 vertices and an anchor that
/// fits `0..=65535`.
pub const FEATURE_HEADER_COMPACT_LEN: usize = 7;
/// Width of the wide feature header. Both layouts put `flags` at byte 1, so a reader knows the
/// width before it needs it.
pub const FEATURE_HEADER_WIDE_LEN: usize = 12;

pub const FEATURE_FLAG_16BIT: u8 = 0x01;
pub const FEATURE_FLAG_POLYGON: u8 = 0x02;
pub const FEATURE_FLAG_HOLES: u8 = 0x04;
pub const FEATURE_FLAG_WIDE: u8 = 0x08;
pub const STYLE_PRIORITY_MASK: u8 = 0x03;
pub const STYLE_DASHED_BIT: u8 = 0x04;
pub const STYLE_HAS_COLOR2_BIT: u8 = 0x08;
/// Style flag bit 4: `weight` is the stroke width in device pixels, bypassing the zoom ramp.
pub const STYLE_FIXED_WIDTH_BIT: u8 = 0x10;
/// Style flag bit 5: the style belongs to the suppressible terrain layer.
pub const STYLE_TERRAIN_LAYER_BIT: u8 = 0x20;
/// Style flag bit 6: a ticked line. Written with [`STYLE_DASHED_BIT`] clear; a record that sets
/// both is malformed and a reader draws it ticked.
pub const STYLE_TICKED_BIT: u8 = 0x40;
/// Style flag bit 7: reserved, written `0`. Unlike a feature's flags, a reader must ignore style
/// bits it does not define rather than reject the record.
pub const STYLE_RESERVED_MASK: u8 = 0x80;

pub const BRANCH_BIT: u32 = 0x8000_0000;
pub const EMPTY_LEAF: u32 = 0x7FFF_FFFF;
pub const CHUNK_END: u8 = 0xFF;
/// The one fill byte. Every gap a scaled offset rounds past is written `0xFF`, this format's
/// "nothing here" byte in every chunked section, so filler that leaks into a decode path meets a
/// stop rather than a plausible record. A reserved field is still `0`: a gap is not content.
pub const FILLER: u8 = 0xFF;

pub fn validate_header_prefix(bytes: &[u8]) -> Result<(), DecodeError> {
    validate_prefix(bytes, &MAGIC, VERSION, VERSION).map(|_| ())
}

const _: () = assert!(EMPTY_LEAF == !BRANCH_BIT);

#[cfg(test)]
mod tests;
