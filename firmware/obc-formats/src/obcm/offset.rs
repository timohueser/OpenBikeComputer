use crate::io::DecodeError;

/// Largest legal `Offset Scale`. `9` is the largest scale at which `512 % U == 0`, and 512 is the
/// fixed chunk stride, so every chunk start falls on a unit boundary.
pub const OFFSET_SCALE_MAX: u8 = 9;
/// The scale every producer writes: `U = 16`, a 64 GiB interior. Also a byte-determinism pin.
pub const OFFSET_SCALE_DEFAULT: u8 = 4;

/// One file's offset unit, carried as the base-2 logarithm the header stores, which makes "a power
/// of two" a property of the encoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OffsetScale {
    log2: u8,
}

impl OffsetScale {
    /// The default every producer writes ([`OFFSET_SCALE_DEFAULT`]).
    pub const DEFAULT: OffsetScale = OffsetScale { log2: OFFSET_SCALE_DEFAULT };

    /// Accept a header's scale byte. `0..=9` only; anything else is [`DecodeError::Layout`] and
    /// not [`DecodeError::Version`], because an unresolvable scale is an unreadable file, not an
    /// old one.
    #[inline]
    pub const fn new(log2: u8) -> Result<OffsetScale, DecodeError> {
        if log2 > OFFSET_SCALE_MAX {
            return Err(DecodeError::Layout);
        }
        Ok(OffsetScale { log2 })
    }

    #[inline]
    pub const fn log2(self) -> u8 {
        self.log2
    }

    /// `U`, the unit in bytes. `1..=512`, so it always divides the 512-byte chunk stride.
    #[inline]
    pub const fn unit(self) -> u64 {
        1u64 << self.log2
    }

    /// Round `bytes` up to the next unit boundary. `None` on `u64` overflow.
    #[inline]
    pub const fn align_up(self, bytes: u64) -> Option<u64> {
        let unit = self.unit();
        match bytes.checked_add(unit - 1) {
            Some(sum) => Some(sum & !(unit - 1)),
            None => None,
        }
    }

    /// Interpret a stored `uint32` field as an offset in this file's units.
    #[inline]
    pub const fn offset(self, units: u32) -> ScaledOffset {
        ScaledOffset { units, scale: self }
    }

    /// The offset naming byte `bytes`, or `None` when it is not on a unit boundary or does not fit
    /// `uint32` units. A writer's check: a layout that names an unaligned byte is a bug.
    #[inline]
    pub const fn scaled(self, bytes: u64) -> Option<ScaledOffset> {
        if bytes & (self.unit() - 1) != 0 {
            return None;
        }
        let units = bytes >> self.log2;
        if units > u32::MAX as u64 {
            return None;
        }
        Some(ScaledOffset { units: units as u32, scale: self })
    }

    /// Whether this scale covers a file of `total` bytes: `2^32 × U` must be at least its length.
    #[inline]
    pub const fn covers(self, total: u64) -> bool {
        total <= (1u64 << 32) * self.unit()
    }
}

/// A `uint32` offset field together with the unit of the file it came from. An assembler holds
/// many files open at once, and an offset resolved against another's `U` lands inside the wrong
/// file, where the read succeeds and returns the wrong section.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScaledOffset {
    units: u32,
    scale: OffsetScale,
}

impl ScaledOffset {
    /// The stored `uint32`, for a writer emitting the field back out.
    #[inline]
    pub const fn units(self) -> u32 {
        self.units
    }

    #[inline]
    pub const fn scale(self) -> OffsetScale {
        self.scale
    }

    /// The byte offset, always widened before the multiply, because `u32(field) * U` wraps
    /// silently and lands inside the file.
    #[inline]
    pub const fn bytes(self) -> u64 {
        self.units as u64 * self.scale.unit()
    }

    /// `Terrain Offset == 0` is the one offset that legitimately means absence.
    #[inline]
    pub const fn is_zero(self) -> bool {
        self.units == 0
    }
}

// `9` is the largest scale at which `U` still divides the chunk stride, which keeps the chunk runs
// free of internal filler.
const _: () = assert!(super::NAV_CHUNK_SIZE.is_multiple_of(1usize << OFFSET_SCALE_MAX));
const _: () = assert!(super::POI_CHUNK_SIZE.is_multiple_of(1usize << OFFSET_SCALE_MAX));
