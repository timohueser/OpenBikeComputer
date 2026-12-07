//! Borrowed, byte-wise views of navigation records. Coordinates are `(lon, lat)` microdegrees.

use super::{OffsetScale, CHUNK_END};
use crate::io::{rd_i16, rd_i32, rd_u16, rd_u32};

/// Width of the navigation directory: the graph and profile prefix, then the snap-index triple.
pub const NAV_DIR_LEN: usize = 40;
pub const NAV_CHUNK_SIZE: usize = 512;
pub const NAV_NODE_FIXED_LEN: usize = 13;
/// Width of one adjacency entry: `id u32, dlat i16, dlon i16, edge_id u32, cost_m u16,
/// way_kind u8, ascent_m u16`.
pub const NAV_NEIGHBOR_LEN: usize = 17;
/// Offset of the `Ascent M` field inside a neighbor entry: the climb of riding the edge from this
/// record's node toward the neighbor, so the two sides of an edge carry different values.
pub const NAV_NEIGHBOR_ASCENT_OFF: usize = 15;
/// Set in the `Ascent M` field when a bike may not ride from this record's node toward the
/// neighbor: a one-way rule closes that direction.
pub const NAV_NEIGHBOR_NO_RIDE: u16 = 0x8000;
pub const NAV_NEIGHBOR_ASCENT_MASK: u16 = 0x7fff;
pub const NAV_EDGE_FIXED_LEN: usize = 15;
/// All terrain integration samples were present for this edge.
pub const NAV_EDGE_ELEVATION_COMPLETE: u16 = 0x8000;
pub const NAV_EDGE_POINT_COUNT_MASK: u16 = 0x7fff;
/// Width of one routing-profile record.
pub const NAV_PROFILE_LEN: usize = 56;
pub const NAV_PROFILE_NAME_LEN: usize = 12;
/// Offset of the `Climb Weight` byte inside a profile record: flat-metres-equivalent per metre of
/// ascent, `0` = climb-blind.
pub const NAV_PROFILE_CLIMB_WEIGHT_OFF: usize = 52;
/// Length of the reserved tail after `Climb Weight`; written `0`, ignored on read.
pub const NAV_PROFILE_RESERVED_LEN: usize = 3;
pub const NAV_MAX_PROFILES: usize = 8;
pub const NAV_MAX_DEGREE: usize = 24;
/// One snap-anchor record: absolute `lat i32`, absolute `lon i32`, and `edge_id u32`.
pub const NAV_SNAP_RECORD_LEN: usize = 12;
/// Edges no longer than this need no interior anchor: every on-edge position is already within
/// half this distance of a graph endpoint.
pub const NAV_SNAP_EDGE_MIN_M: u32 = 300;
/// Maximum along-polyline gap between graph endpoints / interior snap anchors.
pub const NAV_SNAP_ANCHOR_GAP_M: u32 = 300;

/// Padding inserted before a populated node or snap index, so that the fixed 512-byte chunks after
/// it begin on a sector boundary and the index itself starts on a unit boundary. `unpadded` is the
/// offset the index would take unpadded, and the return is always `0..512`.
///
/// The reader computes the first chunk as `align_up(index_offset × U + node_count × 4, U)`, so the
/// index may end anywhere in the `U` bytes below the sector target. That slack is what makes both
/// alignments satisfiable for every node count.
#[inline]
pub const fn nav_index_padding(scale: OffsetScale, unpadded: u64, index_len: u64) -> Option<usize> {
    let sector = NAV_CHUNK_SIZE as u64;
    let need = match scale.align_up(index_len) {
        Some(need) => need,
        None => return None,
    };
    let sum = match unpadded.checked_add(need) {
        Some(sum) => sum,
        None => return None,
    };
    let target = match sum.checked_add(sector - 1) {
        Some(raised) => raised & !(sector - 1),
        None => return None,
    };
    Some((target - need - unpadded) as usize)
}

/// Bits of an `Edge Id` naming the record's ordinal within its chunk. The remaining 27 name the
/// 512-byte chunk, giving the pool a `2^27 × 512 = 2^36` byte reach.
pub const NAV_EDGE_ORDINAL_BITS: u32 = 5;
/// Mask of the ordinal half of an `Edge Id`.
pub const NAV_EDGE_ORDINAL_MASK: u32 = (1 << NAV_EDGE_ORDINAL_BITS) - 1;
/// Largest `Edge Chunk Count` a directory may declare: past it, no `Edge Id` could name the
/// chunks, so the tail would be bytes the directory claims and no id reaches.
pub const NAV_EDGE_MAX_CHUNKS: u64 = 1 << (32 - NAV_EDGE_ORDINAL_BITS);
/// A chunk holds at most 31 records. 31 and not 32 is what makes [`NAV_EDGE_ID_NONE`] impossible
/// unconditionally: `0xFFFFFFFF` is ordinal `31` of the last chunk, which a 32-record cap would
/// permit the moment a record shrank.
pub const NAV_EDGE_MAX_RECORDS_PER_CHUNK: usize = 31;
/// The snap sentinel, and an impossible `Edge Id` under the cap above.
pub const NAV_EDGE_ID_NONE: u32 = 0xFFFF_FFFF;
/// `Pt Count == 0xFFFF` is the end-of-chunk sentinel: a real record has at least `2`, and a
/// `0xFF`-filled gap already spells it.
pub const NAV_EDGE_PT_COUNT_SENTINEL: u16 = 0xFFFF;
/// The smallest record this format can express, which is what makes the record cap a property of
/// the format rather than an observation about real maps.
pub const NAV_EDGE_MIN_LEN: usize = NAV_EDGE_FIXED_LEN + 4;

/// Pack a `(chunk_index, ordinal)` pair into the wire `Edge Id`. `None` when either half is out of
/// its field.
#[inline]
pub const fn nav_edge_id(chunk_index: u32, ordinal: u32) -> Option<u32> {
    if chunk_index >= (NAV_EDGE_MAX_CHUNKS as u32) || ordinal > NAV_EDGE_ORDINAL_MASK {
        return None;
    }
    Some((chunk_index << NAV_EDGE_ORDINAL_BITS) | ordinal)
}

/// The 27-bit chunk half of an `Edge Id`.
#[inline]
pub const fn nav_edge_id_chunk(id: u32) -> u32 {
    id >> NAV_EDGE_ORDINAL_BITS
}

/// The 5-bit ordinal half of an `Edge Id`: the record's position within its chunk, counting from
/// `0`, not a byte offset into it.
#[inline]
pub const fn nav_edge_id_ordinal(id: u32) -> u32 {
    id & NAV_EDGE_ORDINAL_MASK
}

/// One step of the edge-resolve walk: the length of the record at byte position `p` of a 512-byte
/// chunk, or `None` to refuse.
#[inline]
pub fn nav_edge_step(chunk: &[u8], p: usize) -> Option<usize> {
    if chunk.len() < NAV_CHUNK_SIZE {
        return None;
    }
    Some(NavEdgeRecord::parse(chunk.get(p..NAV_CHUNK_SIZE)?)?.bytes().len())
}

/// Resolve `ordinal` to the record's byte range within its chunk, walking from the chunk's first
/// byte and taking each record's length from its own `Pt Count`. Every record the walk touches
/// gets the same checks, and a refused id is a malformed map, not an absent edge.
#[inline]
pub fn nav_edge_record_range(chunk: &[u8], ordinal: u32) -> Option<(usize, usize)> {
    let mut p = 0usize;
    for _ in 0..ordinal {
        p += nav_edge_step(chunk, p)?;
    }
    let len = nav_edge_step(chunk, p)?;
    Some((p, p + len))
}

const _: () = assert!(NAV_NODE_FIXED_LEN + NAV_MAX_DEGREE * NAV_NEIGHBOR_LEN <= NAV_CHUNK_SIZE);
// The real per-chunk maximum sits below the cap, so the cap gives up nothing and keeps the
// encoding sound if a record ever shrinks.
const _: () = assert!(NAV_CHUNK_SIZE / NAV_EDGE_MIN_LEN <= NAV_EDGE_MAX_RECORDS_PER_CHUNK);
// …and the cap is what makes `0xFFFFFFFF` an impossible id whatever the chunk index.
const _: () = assert!((NAV_EDGE_MAX_RECORDS_PER_CHUNK as u32 - 1) < NAV_EDGE_ORDINAL_MASK);

/// One validated edge record. Fields can sit at odd byte offsets.
#[derive(Debug, Clone, Copy)]
pub struct NavEdgeRecord<'a> {
    bytes: &'a [u8],
}

impl<'a> NavEdgeRecord<'a> {
    /// Parse the first record, bounded by the supplied bytes and one navigation chunk.
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        if bytes.len() < NAV_EDGE_FIXED_LEN {
            return None;
        }
        let count = rd_u16(bytes, 4);
        if count == NAV_EDGE_PT_COUNT_SENTINEL {
            return None;
        }
        let count = (count & NAV_EDGE_POINT_COUNT_MASK) as usize;
        if count < 2 {
            return None;
        }
        let len = NAV_EDGE_FIXED_LEN + (count - 1) * 4;
        if len > NAV_CHUNK_SIZE {
            return None;
        }
        Some(Self { bytes: bytes.get(..len)? })
    }

    pub fn bytes(self) -> &'a [u8] {
        self.bytes
    }
    pub fn length_m(self) -> u32 {
        rd_u32(self.bytes, 0)
    }
    pub fn point_count(self) -> usize {
        (self.bytes.len() - NAV_EDGE_FIXED_LEN) / 4 + 1
    }
    pub fn way_kind(self) -> u8 {
        self.bytes[6]
    }
    pub fn elevation_complete(self) -> bool {
        rd_u16(self.bytes, 4) & NAV_EDGE_ELEVATION_COMPLETE != 0
    }
    pub fn anchor(self) -> (i32, i32) {
        (rd_i32(self.bytes, 11), rd_i32(self.bytes, 7))
    }

    /// Forward or reverse vertices without a point buffer. Reverse iteration sums the deltas once.
    pub fn vertices(self) -> NavVertices<'a> {
        NavVertices {
            front: self.anchor(),
            back: None,
            deltas: &self.bytes[NAV_EDGE_FIXED_LEN..],
            remaining: self.point_count(),
        }
    }
}

/// A bounded edge vertex iterator. Mixed forward and reverse calls visit each vertex once.
#[derive(Clone)]
pub struct NavVertices<'a> {
    front: (i32, i32),
    back: Option<(i32, i32)>,
    deltas: &'a [u8],
    remaining: usize,
}

fn step(p: (i32, i32), delta: &[u8], reverse: bool) -> (i32, i32) {
    let (lon, lat) = (rd_i16(delta, 2) as i32, rd_i16(delta, 0) as i32);
    if reverse {
        (p.0.wrapping_sub(lon), p.1.wrapping_sub(lat))
    } else {
        (p.0.wrapping_add(lon), p.1.wrapping_add(lat))
    }
}

impl Iterator for NavVertices<'_> {
    type Item = (i32, i32);
    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        let p = self.front;
        self.remaining -= 1;
        if self.remaining > 0 {
            self.front = step(p, &self.deltas[..4], false);
            self.deltas = &self.deltas[4..];
        }
        Some(p)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining, Some(self.remaining))
    }
}

impl DoubleEndedIterator for NavVertices<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }
        let p = *self
            .back
            .get_or_insert_with(|| self.deltas.as_chunks::<4>().0.iter().fold(self.front, |p, d| step(p, d, false)));
        self.remaining -= 1;
        if self.remaining > 0 {
            let at = self.deltas.len() - 4;
            self.back = Some(step(p, &self.deltas[at..], true));
            self.deltas = &self.deltas[..at];
        }
        Some(p)
    }
}
impl ExactSizeIterator for NavVertices<'_> {}
impl core::iter::FusedIterator for NavVertices<'_> {}

/// One adjacency entry with absolute coordinates and unweighted ground length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NavNeighbor {
    pub id: u32,
    pub lat: i32,
    pub lon: i32,
    pub edge_id: u32,
    pub cost_m: u32,
    pub way_kind: u8,
    /// Directional climb from this node toward the neighbor.
    pub ascent_m: u16,
    /// A bike may ride from this node toward the neighbor.
    pub rideable: bool,
}

impl NavNeighbor {
    /// The wire `Ascent M` field: the climb plus the [`NAV_NEIGHBOR_NO_RIDE`] flag.
    pub fn ascent_word(&self) -> u16 {
        self.ascent_m | if self.rideable { 0 } else { NAV_NEIGHBOR_NO_RIDE }
    }
}

/// One validated junction record. Neighbor entries decode lazily in record order.
#[derive(Debug, Clone, Copy)]
pub struct NavNodeRecord<'a> {
    pub lat: i32,
    pub lon: i32,
    pub id: u32,
    bytes: &'a [u8],
}

impl<'a> NavNodeRecord<'a> {
    /// Parse the first record. Padding and a truncated record both end a chunk walk.
    pub fn parse(bytes: &'a [u8]) -> Option<Self> {
        if bytes.len() < NAV_NODE_FIXED_LEN || bytes[12] == CHUNK_END {
            return None;
        }
        let len = NAV_NODE_FIXED_LEN + bytes[12] as usize * NAV_NEIGHBOR_LEN;
        if len > NAV_CHUNK_SIZE {
            return None;
        }
        Some(Self { lat: rd_i32(bytes, 0), lon: rd_i32(bytes, 4), id: rd_u32(bytes, 8), bytes: bytes.get(..len)? })
    }
    pub fn bytes(self) -> &'a [u8] {
        self.bytes
    }
    pub fn degree(&self) -> usize {
        (self.bytes.len() - NAV_NODE_FIXED_LEN) / NAV_NEIGHBOR_LEN
    }
    pub fn neighbors(&self) -> impl Iterator<Item = NavNeighbor> + 'a {
        let (lat, lon) = (self.lat, self.lon);
        self.bytes[NAV_NODE_FIXED_LEN..].as_chunks::<NAV_NEIGHBOR_LEN>().0.iter().map(move |e| {
            let ascent = rd_u16(e, NAV_NEIGHBOR_ASCENT_OFF);
            NavNeighbor {
                id: rd_u32(e, 0),
                lat: lat.wrapping_add(rd_i16(e, 4) as i32),
                lon: lon.wrapping_add(rd_i16(e, 6) as i32),
                edge_id: rd_u32(e, 8),
                cost_m: rd_u16(e, 12) as u32,
                way_kind: e[14],
                ascent_m: ascent & NAV_NEIGHBOR_ASCENT_MASK,
                rideable: ascent & NAV_NEIGHBOR_NO_RIDE == 0,
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    fn edge() -> Vec<u8> {
        let mut bytes = Vec::from(1234u32.to_le_bytes());
        bytes.extend((8u16 | NAV_EDGE_ELEVATION_COMPLETE).to_le_bytes());
        bytes.push(0x2a);
        bytes.extend(i32::MIN.to_le_bytes());
        bytes.extend(i32::MAX.to_le_bytes());
        for (lat, lon) in [(1i16, 2i16), (-9, 3), (8, -11), (0, 0), (7, 12), (-2, -5), (-5, -1)] {
            bytes.extend(lat.to_le_bytes());
            bytes.extend(lon.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn odd_offset_vertices_wrap_and_mix_both_directions() {
        let mut bytes = std::vec![0];
        bytes.extend(edge());
        let edge = NavEdgeRecord::parse(&bytes[1..]).unwrap();
        assert_eq!((edge.length_m(), edge.way_kind(), edge.elevation_complete()), (1234, 0x2a, true));
        let points = [
            (i32::MAX, i32::MIN),
            (i32::MIN + 1, i32::MIN + 1),
            (i32::MIN + 4, i32::MAX - 7),
            (i32::MAX - 6, i32::MIN),
            (i32::MAX - 6, i32::MIN),
            (i32::MIN + 5, i32::MIN + 7),
            (i32::MIN, i32::MIN + 5),
            (i32::MAX, i32::MIN),
        ];
        assert_eq!(edge.vertices().collect::<Vec<_>>(), points);
        assert_eq!(edge.vertices().rev().collect::<Vec<_>>(), points.into_iter().rev().collect::<Vec<_>>());
        for pattern in 0..256u32 {
            let mut vertices = edge.vertices();
            let (mut front, mut back) = (0, points.len());
            for bit in 0..points.len() {
                assert_eq!(vertices.len(), back - front);
                if pattern & (1 << bit) == 0 {
                    assert_eq!(vertices.next(), Some(points[front]));
                    front += 1;
                } else {
                    back -= 1;
                    assert_eq!(vertices.next_back(), Some(points[back]));
                }
            }
            assert_eq!(vertices.len(), 0);
            assert_eq!(vertices.next(), None);
            assert_eq!(vertices.next_back(), None);
        }
    }

    #[test]
    fn edge_view_refuses_truncation_padding_and_oversize() {
        let bytes = edge();
        for end in 0..bytes.len() {
            assert!(NavEdgeRecord::parse(&bytes[..end]).is_none());
        }
        let mut bytes = bytes;
        for count in [0u16, 1, 0x8000, 0x8001, NAV_EDGE_PT_COUNT_SENTINEL, NAV_EDGE_POINT_COUNT_MASK] {
            bytes[4..6].copy_from_slice(&count.to_le_bytes());
            assert!(NavEdgeRecord::parse(&bytes).is_none());
        }
        bytes.resize(NAV_CHUNK_SIZE + 3, 0);
        bytes[4..6].copy_from_slice(&126u16.to_le_bytes());
        assert!(NavEdgeRecord::parse(&bytes).is_none());
    }

    #[test]
    fn odd_offset_node_neighbors_keep_order_directional_climb_and_riding() {
        let mut bytes = std::vec![0];
        bytes.extend(i32::MAX.to_le_bytes());
        bytes.extend(i32::MIN.to_le_bytes());
        bytes.extend(123u32.to_le_bytes());
        bytes.push(2);
        for (id, dlat, dlon, ascent) in [(124u32, 1i16, -1i16, 5u16), (122, -2, 3, 17 | NAV_NEIGHBOR_NO_RIDE)] {
            bytes.extend(id.to_le_bytes());
            bytes.extend(dlat.to_le_bytes());
            bytes.extend(dlon.to_le_bytes());
            bytes.extend(31u32.to_le_bytes());
            bytes.extend(400u16.to_le_bytes());
            bytes.push(0x2a);
            bytes.extend(ascent.to_le_bytes());
        }
        let node = NavNodeRecord::parse(&bytes[1..]).unwrap();
        assert_eq!((node.id, node.lat, node.lon, node.degree()), (123, i32::MAX, i32::MIN, 2));
        assert_eq!(
            node.neighbors().collect::<Vec<_>>(),
            [
                NavNeighbor {
                    id: 124,
                    lat: i32::MIN,
                    lon: i32::MAX,
                    edge_id: 31,
                    cost_m: 400,
                    way_kind: 0x2a,
                    ascent_m: 5,
                    rideable: true,
                },
                NavNeighbor {
                    id: 122,
                    lat: i32::MAX - 2,
                    lon: i32::MIN + 3,
                    edge_id: 31,
                    cost_m: 400,
                    way_kind: 0x2a,
                    ascent_m: 17,
                    rideable: false,
                },
            ]
        );
        for end in 0..bytes.len() - 1 {
            assert!(NavNodeRecord::parse(&bytes[1..1 + end]).is_none());
        }
        bytes[13] = CHUNK_END;
        assert!(NavNodeRecord::parse(&bytes[1..]).is_none());
        bytes[13] = 30;
        bytes.resize(1 + NAV_NODE_FIXED_LEN + 30 * NAV_NEIGHBOR_LEN, 0);
        assert!(NavNodeRecord::parse(&bytes[1..]).is_none());
    }
}
