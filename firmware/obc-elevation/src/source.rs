//! The elevation seam: one trait every consumer wires through, and the two implementations that
//! make "the device has no terrain file" and "the device has one" the same code path.

use obc_formats::io::ByteSource;

use crate::{TerrainReader, TileCache};

/// Where a height comes from. This trait is the seam: consumers take one and never learn whether a
/// raster exists.
///
/// `&mut self` because the real implementation caches tiles behind the call, and pretending a
/// sample is a read would push the cache behind a `RefCell` for no gain.
///
/// `None` means "no height here" and covers every reason at once: outside coverage, a `NODATA`
/// corner, no terrain file, a failed read. Consumers must already behave sanely without elevation.
pub trait ElevationSource {
    /// The height at `(lat, lon)` in whole metres, or `None`.
    fn sample(&mut self, lat_udeg: i32, lon_udeg: i32) -> Option<i16>;
}

/// The no-terrain source: `None` everywhere. Not a placeholder but the contract that wiring a
/// consumer through `ElevationSource` leaves its behaviour identical, which is what makes the
/// terrain file removable.
#[derive(Debug, Clone, Copy, Default)]
pub struct NullElevation;

impl ElevationSource for NullElevation {
    #[inline]
    fn sample(&mut self, _lat_udeg: i32, _lon_udeg: i32) -> Option<i16> {
        None
    }
}

/// A [`TerrainReader`] and its [`TileCache`] bound together as one [`ElevationSource`]. Never
/// build one on a stack: it embeds the cache. Place it where the `App` lives and hand out `&mut`.
pub struct TerrainElevation<'a, const N: usize> {
    reader: TerrainReader<'a>,
    cache: TileCache<N>,
}

impl<'a, const N: usize> TerrainElevation<'a, N> {
    /// Parse `src` as an OBCT container and bind a fresh cache to it.
    pub fn parse(src: &'a dyn ByteSource) -> Result<Self, obc_formats::io::Error> {
        Ok(TerrainElevation { reader: TerrainReader::parse(src)?, cache: TileCache::new() })
    }

    /// The reader underneath, for the header fields a caller wants without taking a sample.
    #[inline]
    pub fn reader(&self) -> &TerrainReader<'a> {
        &self.reader
    }

    /// Resident-tile hits and misses, forwarded from the cache.
    #[inline]
    pub fn stats(&self) -> (u32, u32) {
        self.cache.stats()
    }
}

impl<const N: usize> ElevationSource for TerrainElevation<'_, N> {
    #[inline]
    fn sample(&mut self, lat_udeg: i32, lon_udeg: i32) -> Option<i16> {
        self.reader.sample(&mut self.cache, lat_udeg, lon_udeg)
    }
}
