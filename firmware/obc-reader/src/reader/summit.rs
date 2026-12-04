//! Named summit queries over the map's existing POI spatial index.

use super::Reader;
use crate::Error;
use obc_formats::io::{rd_i32, rd_u16, Error as IoError};
use obc_formats::obcm::{
    CHUNK_END, POI_NAME_LEN, POI_RECORD_LEN, SUMMIT_CATEGORY_ID, SUMMIT_ELEVATION_UNKNOWN, SUMMIT_SUBTYPE_ID,
};
use obc_map_scene::{cos_lat, ground_dist_m_cl, BBox, M_PER_DEG};

/// Maximum distance searched for panorama labels.
pub const MAX_SUMMIT_RADIUS_M: u32 = 100_000;

/// A named summit with the original map coordinates and optional signed height.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Summit {
    pub source: obc_formats::obcm::SourceId,
    pub lat: i32,
    pub lon: i32,
    pub name: heapless::String<POI_NAME_LEN>,
    pub elevation_m: Option<i16>,
    pub distance_m: u32,
}

/// One 512-byte block of the map source, on the source's own block grid, kept from one summit
/// chunk to the next. A chunk seldom starts on that grid: read as one piece it costs the card two
/// block reads, and the next chunk in the file needs the second of them again. A scan visits
/// nearly every chunk of the summit layer, so whole blocks, each read once, are fewer reads.
struct Block {
    /// The block's number, or `u32::MAX` while the bytes are no whole block.
    number: u32,
    bytes: [u8; Block::LEN],
}

impl Block {
    const LEN: usize = 512;

    /// The record at `at`. A record that crosses the grid is read on its own.
    #[inline(always)]
    fn record(&mut self, reader: &Reader<'_>, at: u64) -> Result<&[u8], IoError> {
        let within = (at % Self::LEN as u64) as usize;
        let number = (at / Self::LEN as u64) as u32;
        if within + POI_RECORD_LEN > Self::LEN {
            self.number = u32::MAX;
            reader.read_poi_bytes(at, &mut self.bytes[..POI_RECORD_LEN])?;
            return Ok(&self.bytes[..POI_RECORD_LEN]);
        }
        if self.number != number {
            self.number = u32::MAX;
            let start = at - within as u64;
            let len = reader.src.len().saturating_sub(start).min(Self::LEN as u64) as usize;
            reader.read_poi_bytes(start, &mut self.bytes[..len])?;
            self.number = number;
        }
        Ok(&self.bytes[within..within + POI_RECORD_LEN])
    }
}

impl Reader<'_> {
    /// Visit named summits within `radius_m` of `(lon, lat)` in microdegrees.
    ///
    /// The radius is capped at 100 km. Only intersecting summit leaves are read, through
    /// one 512-byte block. The callback owns each result and chooses its own label
    /// budget and ranking; query order is spatial, not distance order. Maps without summit
    /// data produce no results. Distances use the same local ground projection as POI queries.
    pub fn visit_summits_within(
        &self,
        pos: (i32, i32),
        radius_m: u32,
        mut visit: impl FnMut(Summit),
    ) -> Result<(), Error> {
        self.summits_within(pos, radius_m, &mut visit)
    }

    /// [`visit_summits_within`](Self::visit_summits_within), compiled once for every callback.
    fn summits_within(&self, pos: (i32, i32), radius_m: u32, visit: &mut dyn FnMut(Summit)) -> Result<(), Error> {
        let dir = &self.tables.pois;
        let Some(entry) = dir.entries.iter().find(|e| e.category_id == SUMMIT_CATEGORY_ID && !e.is_empty()) else {
            return Ok(());
        };
        if dir.chunk_size < POI_RECORD_LEN {
            return Ok(());
        }
        let radius = radius_m.min(MAX_SUMMIT_RADIUS_M) as f32;
        let cl = cos_lat(pos.1).max(1e-3);
        let half_lat = (radius * (1_000_000.0 / M_PER_DEG as f32)) as i32 + 1;
        let half_lon = (half_lat as f32 / cl) as i32 + 1;
        let search = BBox {
            min_lon: pos.0.saturating_sub(half_lon),
            max_lon: pos.0.saturating_add(half_lon),
            min_lat: pos.1.saturating_sub(half_lat),
            max_lat: pos.1.saturating_add(half_lat),
        };
        let mut block = Block { number: u32::MAX, bytes: [0; Block::LEN] };
        self.scan_poi_leaves(entry, dir.chunk_size, &search, |start, record_cap| {
            for index in 0..record_cap {
                let record = block.record(self, start + (index * POI_RECORD_LEN) as u64)?;
                let subtype = record[8];
                if subtype == CHUNK_END {
                    break;
                }
                if subtype != SUMMIT_SUBTYPE_ID {
                    continue;
                }
                let (lat, lon) = (rd_i32(record, 0), rd_i32(record, 4));
                let distance = ground_dist_m_cl(pos, (lon, lat), cl);
                if distance > radius {
                    continue;
                }
                let len = record[9] as usize;
                if len == 0 || len > POI_NAME_LEN {
                    continue;
                }
                let Ok(name) = core::str::from_utf8(&record[10..10 + len]) else { continue };
                if name.chars().any(char::is_control) {
                    continue;
                }
                let elevation = rd_u16(record, 34) as i16;
                let Some(metadata) = obc_formats::obcm::PoiMetadata::decode(&record[36..64]) else { continue };
                visit(Summit {
                    source: metadata.source,
                    lat,
                    lon,
                    name: heapless::String::try_from(name).expect("name fits its stored field"),
                    elevation_m: (elevation != SUMMIT_ELEVATION_UNKNOWN).then_some(elevation),
                    distance_m: (distance + 0.5) as u32,
                });
            }
            Ok(())
        })
    }
}
