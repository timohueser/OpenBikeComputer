//! Navigation-graph directories, profiles, streaming decode, and reader operations.

mod cache;

pub use cache::{NavCacheStats, NavTileCache};

use super::{
    aligned_index_end, fixed_chunk_range, quadrants, resolve, spend_node, MapReadError, QuadIndex, Reader,
    MAX_QUADTREE_DEPTH,
};
use crate::Error;
use heapless::Vec;
use obc_formats::io::{rd_i32, rd_u16, rd_u32, ByteSource, Error as IoError};
use obc_formats::obcm::{
    nav_edge_id_chunk, nav_edge_id_ordinal, nav_edge_record_range, NavEdgeRecord, OffsetScale, BRANCH_BIT, CHUNK_END,
    EMPTY_LEAF, HEADER_LEN, NAV_CHUNK_SIZE, NAV_DIR_LEN, NAV_EDGE_MAX_CHUNKS, NAV_MAX_PROFILES,
    NAV_PROFILE_CLIMB_WEIGHT_OFF, NAV_PROFILE_LEN, NAV_PROFILE_NAME_LEN, NAV_SNAP_RECORD_LEN,
};
use obc_map_scene::{cos_lat, ground_dist_m_cl, BBox, M_PER_DEG};

/// Upper bound on the nav `chunk_size` the reader accepts, and the size of one [`NavTileCache`]
/// slot. The wire value is pinned to [`NAV_CHUNK_SIZE`].
pub const NAV_MAX_CHUNK_BYTES: usize = NAV_CHUNK_SIZE;

/// Every byte [`Reader::nav_edge`] may put on the stack: one edge chunk.
///
/// A budget rather than an alias, so a regression has to argue with a name. `nav_edge` is the one
/// edge-resolve site with no caller-owned [`NavTileCache`], and a `NavTileCache` is about 29 KB
/// against a device stack of roughly 36 KB. The board's measured `residual_stack` guards the body.
pub const NAV_EDGE_STACK_BUDGET: usize = NAV_CHUNK_SIZE;
const _: () = assert!(NAV_EDGE_STACK_BUDGET == NAV_CHUNK_SIZE, "nav_edge holds exactly one §8.4 chunk");
const _: () = assert!(
    NAV_EDGE_STACK_BUDGET * 8 < core::mem::size_of::<cache::NavTileCache>(),
    "nav_edge's stack budget must stay an order of magnitude under a NavTileCache, or it has become one"
);

/// The parsed nav directory: the graph's entire resident state, because the quadtree and every
/// record stream on demand. An empty graph starts no walk.
#[derive(Debug, Clone, Copy)]
pub struct NavDirectory {
    /// Byte offset to the node quadtree index.
    pub index_offset: u64,
    /// Number of `uint32` nodes in the index; `0` ⇒ the map has no routable graph.
    pub node_count: usize,
    /// Number of node data chunks; they begin at `index_offset + node_count * 4`.
    pub chunk_count: usize,
    /// Byte offset of the edge pool.
    pub edge_pool_offset: u64,
    /// Number of `chunk_size`-byte chunks in the edge pool.
    pub edge_chunk_count: usize,
    /// Fixed capacity in bytes of every nav chunk. `parse_nav_directory` rejects any other value.
    pub chunk_size: usize,
    /// Absolute byte offset of the profile table, written immediately after this directory.
    pub profile_table_offset: u64,
    /// Number of 56-byte profile records at `profile_table_offset` (1..=8).
    pub profile_count: usize,
    /// Byte offset to the snap-anchor quadtree index.
    pub snap_index_offset: u64,
    /// Number of `uint32` nodes in the snap-anchor quadtree; `0` means no interior anchors.
    pub snap_node_count: usize,
    /// Number of fixed-size snap-anchor data chunks following that index.
    pub snap_chunk_count: usize,
    /// This file's offset unit, for the `align_up` that places the chunks behind their indexes.
    pub scale: OffsetScale,
}

impl NavDirectory {
    /// The directory a reader with no graph of its own reports: every offset zero, so no walk starts.
    pub const EMPTY: NavDirectory = NavDirectory {
        index_offset: 0,
        node_count: 0,
        chunk_count: 0,
        edge_pool_offset: 0,
        edge_chunk_count: 0,
        chunk_size: 0,
        profile_table_offset: 0,
        profile_count: 0,
        snap_index_offset: 0,
        snap_node_count: 0,
        snap_chunk_count: 0,
        scale: OffsetScale::DEFAULT,
    };

    /// The map carries no routable graph (no quadtree, no chunks, no edges).
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.node_count == 0
    }

    /// Byte offset where the node data chunks begin, or `None` on overflow from a corrupt directory.
    #[inline]
    pub fn data_start(&self) -> Option<u64> {
        aligned_index_end(self.scale, self.index_offset, self.node_count)
    }

    /// Byte range `[start, end)` of node chunk `chunk_id`, or `None` if out of range or on overflow.
    #[inline]
    fn chunk_range(&self, chunk_id: u32) -> Option<(u64, u64)> {
        fixed_chunk_range(self.data_start(), self.chunk_count, self.chunk_size, chunk_id)
    }

    /// Byte offset where the snap-anchor chunks begin, right after their quadtree index.
    #[inline]
    pub fn snap_data_start(&self) -> Option<u64> {
        aligned_index_end(self.scale, self.snap_index_offset, self.snap_node_count)
    }

    /// Byte range of one snap-anchor chunk.
    #[inline]
    fn snap_chunk_range(&self, chunk_id: u32) -> Option<(u64, u64)> {
        fixed_chunk_range(self.snap_data_start(), self.snap_chunk_count, self.chunk_size, chunk_id)
    }
}

impl QuadIndex for NavDirectory {
    #[inline]
    fn index_offset(&self) -> u64 {
        self.index_offset
    }
    #[inline]
    fn node_count(&self) -> usize {
        self.node_count
    }
}

#[derive(Clone, Copy)]
struct NavSnapIndex {
    index_offset: u64,
    node_count: usize,
}

impl QuadIndex for NavSnapIndex {
    #[inline]
    fn index_offset(&self) -> u64 {
        self.index_offset
    }
    #[inline]
    fn node_count(&self) -> usize {
        self.node_count
    }
}

/// One routing profile resident in [`super::MapTables`]: a display name plus the two multiplier
/// tables (`u8` fixed-point 1/16, where `16` is 1.0× and `0` is forbidden). `parse_nav_profiles`
/// clamps any non-zero byte below 16 up to 16, the admissibility invariant the packer enforces.
#[derive(Debug, Clone, Copy)]
pub struct MapProfile {
    /// Raw name field (0xFF-padded); read via [`MapProfile::name`].
    name: [u8; NAV_PROFILE_NAME_LEN],
    /// Name length in bytes (up to the first 0xFF pad).
    name_len: usize,
    /// Multiplier per highway class (5-bit index). `16` = 1.0×, `0` = forbidden.
    pub highway: [u8; 32],
    /// Multiplier per surface class (3-bit index). Same encoding.
    pub surface: [u8; 8],
    /// Flat-metres-equivalent charged per metre of a neighbor entry's `Ascent M`; `0` is climb-blind.
    climb_weight: u8,
}

impl MapProfile {
    /// The profile's display name (UTF-8, trailing `0xFF` padding trimmed); `""` if not valid UTF-8.
    #[inline]
    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len]).unwrap_or("")
    }

    /// The profile's climb weight: flat metres charged per metre of ascent, `0` for climb-blind.
    /// The term is additive and non-negative, so descent can never make an edge cheaper than its
    /// profile-weighted ground length, which is what keeps the great-circle heuristic admissible.
    #[inline]
    pub fn climb_weight(&self) -> u8 {
        self.climb_weight
    }

    /// Effective edge-weight multiplier for a packed `way_kind` byte, in 1/16 fixed-point. `None`
    /// if either class is forbidden, which means the edge is not routable under this profile.
    #[inline]
    pub fn multiplier(&self, way_kind: u8) -> Option<u32> {
        let mh = self.highway[(way_kind & 0x1F) as usize] as u32;
        let ms = self.surface[(way_kind >> 5) as usize] as u32;
        if mh == 0 || ms == 0 {
            None
        } else {
            Some((mh * ms) >> 4)
        }
    }
}

pub use obc_formats::obcm::{NavNeighbor, NavNodeRecord as NavNodeRef};

/// One exact position along an edge polyline. `segment` names the forward `a → b` segment and
/// `fraction` is its 0..=65535 interpolation parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NavEdgePosition {
    pub segment: u16,
    pub fraction: u16,
    pub coord: (i32, i32),
}

/// A projected candidate before its graph endpoints are resolved, so only the winning edge pays
/// the two point-quadtree queries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NavEdgeCandidate {
    pub edge_id: u32,
    pub way_kind: u8,
    pub length_m: u32,
    pub from_a_m: u32,
    pub distance_m: f32,
    pub position: NavEdgePosition,
    pub a_coord: (i32, i32),
    pub b_coord: (i32, i32),
    pub a_position: NavEdgePosition,
    pub b_position: NavEdgePosition,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NavEdgeEndpoint {
    pub id: u32,
    pub coord: (i32, i32),
    pub position: NavEdgePosition,
}

/// A winning exact edge projection with its two real graph endpoints. Directional ascent is
/// carried, so the virtual partial edges use the same climb-aware cost model as ordinary arcs.
/// A direction a one-way rule closes has no ascent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NavEdgeSnap {
    pub edge_id: u32,
    pub way_kind: u8,
    pub length_m: u32,
    pub from_a_m: u32,
    pub distance_m: f32,
    pub position: NavEdgePosition,
    pub a: NavEdgeEndpoint,
    pub b: NavEdgeEndpoint,
    pub ascent_ab: Option<u16>,
    pub ascent_ba: Option<u16>,
}

/// The differences wrap, as in [`obc_formats::geo::delta_m`]: an edge record may state a vertex
/// anywhere in `i32`.
#[inline]
fn project_to_nav_segment(a: (i32, i32), b: (i32, i32), p: (i32, i32), cl: f32) -> (f32, f32) {
    let scale = M_PER_DEG as f32 / 1_000_000.0;
    let bx = b.0.wrapping_sub(a.0) as f32 * scale * cl;
    let by = b.1.wrapping_sub(a.1) as f32 * scale;
    let px = p.0.wrapping_sub(a.0) as f32 * scale * cl;
    let py = p.1.wrapping_sub(a.1) as f32 * scale;
    let len2 = bx * bx + by * by;
    if len2 <= 1e-9 {
        return (0.0, libm::sqrtf(px * px + py * py));
    }
    let t = ((px * bx + py * by) / len2).clamp(0.0, 1.0);
    let (dx, dy) = (px - bx * t, py - by * t);
    (t, libm::sqrtf(dx * dx + dy * dy))
}

/// Whether every point of the edge from `a` to `b` is farther than `limit_m` from `p`.
///
/// The edge is a path of `cost_m` metres between its endpoints, so its nearest point is at least
/// half of what the two endpoint distances exceed that length by. The length was measured with each
/// segment's own latitude and rounded to a metre, and the distances here use the latitude of `p`:
/// the quarter and the eight metres are that difference, for an edge of the format's 60 km at any
/// latitude where `cl` is at least 0.05. Past that latitude nothing is skipped.
#[inline]
fn nav_edge_beyond(p: (i32, i32), a: (i32, i32), b: (i32, i32), cost_m: u32, cl: f32, limit_m: f32) -> bool {
    cl >= 0.05 && ground_dist_m_cl(p, a, cl) + ground_dist_m_cl(p, b, cl) > 2.0 * limit_m + 1.25 * cost_m as f32 + 8.0
}

#[inline]
fn candidate_beats(new: &NavEdgeCandidate, old: &NavEdgeCandidate) -> bool {
    new.distance_m < old.distance_m || (new.distance_m == old.distance_m && new.edge_id < old.edge_id)
}

impl<'a> Reader<'a> {
    /// The parsed nav directory. Always present; `is_empty()` for a map with no routable ways.
    #[inline]
    pub fn nav_directory(&self) -> &NavDirectory {
        &self.tables.nav
    }

    /// The map's routing profiles (1..=8, always present, even for an empty graph). A caller
    /// selects one by index and weights edges by [`MapProfile::multiplier`].
    #[inline]
    pub fn nav_profiles(&self) -> &[MapProfile] {
        &self.tables.profiles
    }

    /// Visit every junction record whose quadtree leaf overlaps `view`, in quadtree order: the A*
    /// spatial-refetch primitive.
    ///
    /// `scratch` is the caller-owned chunk buffer and must hold the directory's `chunk_size`
    /// bytes, or this returns `Err(Error::TooShort)`. A truncated record ends that chunk cleanly;
    /// source or index-cache failures return a typed [`Error`] rather than looking like an empty
    /// leaf.
    ///
    /// # Reentrancy
    ///
    /// The walk streams through the internal index cache; legal re-entry returns
    /// [`Error::CacheBusy`].
    pub fn for_each_nav_node(
        &self,
        view: &BBox,
        scratch: &mut [u8],
        mut visit: impl FnMut(NavNodeRef),
    ) -> Result<(), Error> {
        let dir = *self.nav_directory();
        if dir.is_empty() {
            return Ok(());
        }
        if scratch.len() < dir.chunk_size {
            return Err(Error::TooShort);
        }
        let mut read_error = None;
        self.for_each_nav_chunk(view, |cid| {
            if read_error.is_some() {
                return;
            }
            // A leaf that names no chunk of the section is skipped, not fatal.
            if let Err(Error::Source(error)) = self.for_each_nav_node_in_chunk(cid, scratch, &mut visit) {
                read_error = Some(error);
            }
        })?;
        if let Some(error) = read_error {
            return Err(Error::Source(error));
        }
        Ok(())
    }

    /// Visit the node chunk id of every non-empty nav leaf overlapping `view`, in quadtree order. It
    /// reads only the index; bin packing lets several leaves name one chunk.
    ///
    /// # Reentrancy
    ///
    /// As [`Reader::for_each_nav_node`].
    pub fn for_each_nav_chunk(&self, view: &BBox, mut visit: impl FnMut(u32)) -> Result<(), Error> {
        let dir = *self.nav_directory();
        if dir.is_empty() {
            return Ok(());
        }
        let mut budget = dir.node_count();
        self.walk_leaves(&dir, 0, self.bbox, view, 0, &mut budget, &mut |cid, _node| visit(cid)).map_err(Error::from)
    }

    /// Visit every junction record of node chunk `chunk_id`, in record order. `scratch` is as for
    /// [`Reader::for_each_nav_node`]; an id past the section's chunks is [`Error::BadOffset`].
    pub fn for_each_nav_node_in_chunk(
        &self,
        chunk_id: u32,
        scratch: &mut [u8],
        mut visit: impl FnMut(NavNodeRef),
    ) -> Result<(), Error> {
        let dir = self.nav_directory();
        if scratch.len() < dir.chunk_size {
            return Err(Error::TooShort);
        }
        let (start, end) = dir.chunk_range(chunk_id).ok_or(Error::BadOffset)?;
        if end > self.src.len() {
            return Err(Error::BadOffset);
        }
        let chunk = &mut scratch[..dir.chunk_size];
        self.src.read_at(start, chunk).map_err(Error::Source)?;
        decode_nav_chunk(chunk, &mut visit);
        Ok(())
    }

    /// Resolve the packed `(chunk, ordinal)` edge id to a validated record. The ordinal walk
    /// reads preceding records from the same chunk, with no extra I/O.
    fn nav_edge_record<'t>(&self, tiles: &'t mut NavTileCache, edge_id: u32) -> Option<NavEdgeRecord<'t>> {
        let chunk_start = self.nav_edge_chunk_start(edge_id)?;
        let chunk = tiles.chunk(self.src, chunk_start, NAV_CHUNK_SIZE)?;
        let (start, end) = nav_edge_record_range(chunk, nav_edge_id_ordinal(edge_id))?;
        NavEdgeRecord::parse(&chunk[start..end])
    }

    /// The absolute file offset of the chunk holding `edge_id`'s record, split out so the two
    /// readers below differ in one line: a cache working set against 512 bytes of stack.
    fn nav_edge_chunk_start(&self, edge_id: u32) -> Option<u64> {
        let dir = self.nav_directory();
        let cs = dir.chunk_size;
        if dir.edge_chunk_count == 0 || cs != NAV_CHUNK_SIZE {
            return None;
        }
        let chunk_index = nav_edge_id_chunk(edge_id) as u64;
        if chunk_index >= dir.edge_chunk_count as u64 {
            return None;
        }
        let chunk_start = dir.edge_pool_offset.checked_add(chunk_index.checked_mul(cs as u64)?)?;
        if chunk_start.checked_add(cs as u64)? > self.src.len() {
            return None;
        }
        Some(chunk_start)
    }

    /// [`Reader::nav_edge_record`] with the chunk read into a caller-owned 512-byte buffer instead
    /// of through a [`NavTileCache`], which is about 29 KB and would put most of the device's
    /// stack into one frame for a single read.
    fn nav_edge_record_uncached<'b>(
        &self,
        buf: &'b mut [u8; NAV_CHUNK_SIZE],
        edge_id: u32,
    ) -> Option<NavEdgeRecord<'b>> {
        let chunk_start = self.nav_edge_chunk_start(edge_id)?;
        self.src.read_at(chunk_start, &mut buf[..]).ok()?;
        let (start, end) = nav_edge_record_range(&buf[..], nav_edge_id_ordinal(edge_id))?;
        NavEdgeRecord::parse(&buf[start..end])
    }

    /// Surface class and whether every terrain integration sample was present.
    pub fn nav_edge_facts(&self, edge_id: u32) -> Option<(u8, bool)> {
        let mut bytes = [0u8; NAV_EDGE_STACK_BUDGET];
        let record = self.nav_edge_record_uncached(&mut bytes, edge_id)?;
        Some((record.way_kind() >> 5, record.elevation_complete()))
    }

    /// Fetch one edge polyline by its `edge_id`, decoding the anchor and deltas into `points` as
    /// `(lon, lat)` µdeg pairs. Returns the edge's `length_m`.
    ///
    /// `None` for an empty graph, an id the walk refuses, a read failure, or a polyline longer
    /// than `P`. No cache is touched, so this is safe to call from anywhere; it holds one chunk on
    /// the stack, which is what the ordinal walk needs.
    pub fn nav_edge<const P: usize>(&self, edge_id: u32, points: &mut Vec<(i32, i32), P>) -> Option<u32> {
        points.clear();
        let mut chunk_buf = [0u8; NAV_EDGE_STACK_BUDGET];
        let record = self.nav_edge_record_uncached(&mut chunk_buf, edge_id)?;
        if record.point_count() > P {
            return None;
        }
        for point in record.vertices() {
            points.push(point).ok()?;
        }
        Some(record.length_m())
    }

    /// [`Reader::for_each_nav_node`] with the chunk read routed through a caller-owned
    /// [`NavTileCache`]: the router's settle primitive. A* pops the globally best node, so
    /// successive settles scatter across the frontier's live leaves and the working set keeps them
    /// resident. Same decode and reentrancy rule as the uncached walk.
    pub fn for_each_nav_node_cached(
        &self,
        view: &BBox,
        tiles: &mut NavTileCache,
        mut visit: impl FnMut(NavNodeRef),
    ) -> Result<(), Error> {
        let dir = *self.nav_directory();
        if dir.is_empty() {
            return Ok(());
        }
        let mut read_error = None;
        let mut visit_chunk = |tiles: &mut NavTileCache, cid: u32| {
            if read_error.is_some() {
                return;
            }
            let (start, end) = match dir.chunk_range(cid) {
                Some(r) => r,
                None => return,
            };
            if end > self.src.len() {
                return;
            }
            // A failed fill skips this leaf cleanly (the cache never keeps a bad slot).
            match tiles.chunk(self.src, start, dir.chunk_size) {
                Some(chunk) => decode_nav_chunk(chunk, &mut |node| visit(node)),
                None => read_error = Some(IoError::Io),
            }
        };
        // A settle asks for one point, and the cache remembers the leaves earlier settles found.
        let point =
            (view.min_lon == view.max_lon && view.min_lat == view.max_lat).then_some((view.min_lon, view.min_lat));
        match point.and_then(|p| tiles.leaf_at(p)) {
            Some(cid) => visit_chunk(tiles, cid),
            None => {
                let mut budget = dir.node_count();
                self.walk_nav_leaves(&dir, 0, self.bbox, view, 0, &mut budget, tiles, &mut |tiles, cid, leaf| {
                    if let Some(p) = point {
                        tiles.note_leaf(leaf, cid, p);
                    }
                    visit_chunk(tiles, cid);
                })
                .map_err(Error::from)?;
            }
        }
        if let Some(error) = read_error {
            return Err(Error::Source(error));
        }
        Ok(())
    }

    /// Return a projection only when exactly one nearby edge qualifies.
    pub fn unique_nav_edge_candidate_cached(
        &self,
        view: &BBox,
        tiles: &mut NavTileCache,
        p: (i32, i32),
        max_distance_m: f32,
    ) -> Result<Option<NavEdgeCandidate>, Error> {
        self.nav_edge_candidate_cached(view, tiles, p, max_distance_m, true)
    }

    /// Find the nearest exact edge projection among edges incident to graph nodes in `view` and
    /// edges named by interior anchors in `view`. Together the two indexes are the completeness
    /// argument: endpoints cover short edges, and a long edge has anchors at most 300 m apart.
    #[inline(never)] // keep the one 512-byte node-chunk copy in this bounded snap-only frame
    pub fn nearest_nav_edge_candidate_cached(
        &self,
        view: &BBox,
        tiles: &mut NavTileCache,
        p: (i32, i32),
        max_distance_m: f32,
    ) -> Result<Option<NavEdgeCandidate>, Error> {
        self.nav_edge_candidate_cached(view, tiles, p, max_distance_m, false)
    }

    #[inline(never)]
    fn nav_edge_candidate_cached(
        &self,
        view: &BBox,
        tiles: &mut NavTileCache,
        p: (i32, i32),
        max_distance_m: f32,
        require_unique: bool,
    ) -> Result<Option<NavEdgeCandidate>, Error> {
        let dir = *self.nav_directory();
        if dir.is_empty() {
            return Ok(None);
        }
        let mut best: Option<NavEdgeCandidate> = None;
        let mut ambiguous = false;
        let mut read_error = None;
        let cl = cos_lat(p.1).max(1e-3);

        // First the ordinary node tree, which supplies every short edge. Copy each chunk before
        // edge-pool reads can evict its cache slot.
        let mut budget = dir.node_count();
        self.walk_nav_leaves(&dir, 0, self.bbox, view, 0, &mut budget, tiles, &mut |tiles, cid, _node| {
            if read_error.is_some() {
                return;
            }
            let Some((start, end)) = dir.chunk_range(cid) else { return };
            if end > self.src.len() {
                return;
            }
            let mut local = [0u8; NAV_MAX_CHUNK_BYTES];
            {
                let Some(chunk) = tiles.chunk(self.src, start, dir.chunk_size) else {
                    read_error = Some(IoError::Io);
                    return;
                };
                local[..dir.chunk_size].copy_from_slice(chunk);
            }
            decode_nav_chunk(&local[..dir.chunk_size], &mut |n| {
                if n.lon < view.min_lon || n.lon > view.max_lon || n.lat < view.min_lat || n.lat > view.max_lat {
                    return;
                }
                for nb in n.neighbors() {
                    // An edge matters only within the cap and, for the nearest one, only if it
                    // can beat the best so far. One that cannot costs no edge-pool read.
                    let limit = match best {
                        Some(best) if !require_unique => best.distance_m,
                        _ => max_distance_m,
                    };
                    if nav_edge_beyond(p, (n.lon, n.lat), (nb.lon, nb.lat), nb.cost_m, cl, limit) {
                        continue;
                    }
                    let Some(candidate) = self.project_nav_edge_cached(tiles, nb.edge_id, p, cl) else {
                        if require_unique {
                            read_error = Some(IoError::Io);
                            return;
                        }
                        continue;
                    };
                    if candidate.distance_m <= max_distance_m
                        && best.is_some_and(|old| old.edge_id != candidate.edge_id)
                    {
                        ambiguous = true;
                    }
                    if candidate.distance_m <= max_distance_m
                        && best.is_none_or(|old| candidate_beats(&candidate, &old))
                    {
                        best = Some(candidate);
                    }
                }
            });
        })
        .map_err(Error::from)?;

        // Then the sparse long-edge anchors. Leaves may share chunks, so filter by the absolute
        // record coordinate.
        if dir.snap_node_count > 0 && read_error.is_none() {
            let index = NavSnapIndex { index_offset: dir.snap_index_offset, node_count: dir.snap_node_count };
            let mut budget = index.node_count();
            self.walk_nav_leaves(&index, 0, self.bbox, view, 0, &mut budget, tiles, &mut |tiles, cid, _node| {
                if read_error.is_some() {
                    return;
                }
                let Some((start, end)) = dir.snap_chunk_range(cid) else { return };
                if end > self.src.len() {
                    return;
                }
                let mut local = [CHUNK_END; NAV_CHUNK_SIZE];
                {
                    let Some(chunk) = tiles.chunk(self.src, start, dir.chunk_size) else {
                        read_error = Some(IoError::Io);
                        return;
                    };
                    local[..dir.chunk_size].copy_from_slice(chunk);
                }
                for rec in local[..dir.chunk_size].as_chunks::<NAV_SNAP_RECORD_LEN>().0 {
                    let edge_id = rd_u32(rec, 8);
                    if edge_id == u32::MAX {
                        break;
                    }
                    let (lat, lon) = (rd_i32(rec, 0), rd_i32(rec, 4));
                    if lon < view.min_lon || lon > view.max_lon || lat < view.min_lat || lat > view.max_lat {
                        continue;
                    }
                    let Some(candidate) = self.project_nav_edge_cached(tiles, edge_id, p, cl) else {
                        if require_unique {
                            read_error = Some(IoError::Io);
                            return;
                        }
                        continue;
                    };
                    if candidate.distance_m <= max_distance_m
                        && best.is_some_and(|old| old.edge_id != candidate.edge_id)
                    {
                        ambiguous = true;
                    }
                    if candidate.distance_m <= max_distance_m
                        && best.is_none_or(|old| candidate_beats(&candidate, &old))
                    {
                        best = Some(candidate);
                    }
                }
            })
            .map_err(Error::from)?;
        }
        if let Some(error) = read_error {
            return Err(Error::Source(error));
        }
        Ok(if require_unique && ambiguous { None } else { best })
    }

    /// Resolve the winning candidate's endpoint ids and directional ascents through two
    /// degenerate node-tree queries. Only the winner pays the lookups.
    pub fn resolve_nav_edge_candidate_cached(
        &self,
        candidate: NavEdgeCandidate,
        tiles: &mut NavTileCache,
    ) -> Result<Option<NavEdgeSnap>, Error> {
        let mut ids: Option<(u32, u32)> = None;
        let mut ascent_ab = None;
        let mut ascent_ba = None;
        for (coord, other, forward) in
            [(candidate.a_coord, candidate.b_coord, true), (candidate.b_coord, candidate.a_coord, false)]
        {
            let view = BBox { min_lon: coord.0, min_lat: coord.1, max_lon: coord.0, max_lat: coord.1 };
            self.for_each_nav_node_cached(&view, tiles, |n| {
                if (n.lon, n.lat) != coord {
                    return;
                }
                for nb in n.neighbors() {
                    if nb.edge_id != candidate.edge_id || (nb.lon, nb.lat) != other {
                        continue;
                    }
                    let pair = if forward { (n.id, nb.id) } else { (nb.id, n.id) };
                    if ids.is_none_or(|old| old == pair) {
                        ids = Some(pair);
                        let ascent = nb.rideable.then_some(nb.ascent_m);
                        if forward {
                            ascent_ab = Some(ascent);
                        } else {
                            ascent_ba = Some(ascent);
                        }
                    }
                }
            })?;
        }
        let Some((a_id, b_id)) = ids else { return Ok(None) };
        Ok(Some(NavEdgeSnap {
            edge_id: candidate.edge_id,
            way_kind: candidate.way_kind,
            length_m: candidate.length_m,
            from_a_m: candidate.from_a_m,
            distance_m: candidate.distance_m,
            position: candidate.position,
            a: NavEdgeEndpoint { id: a_id, coord: candidate.a_coord, position: candidate.a_position },
            b: NavEdgeEndpoint { id: b_id, coord: candidate.b_coord, position: candidate.b_position },
            // A degree-capped side has no entry; it stays rideable and climb-blind.
            ascent_ab: ascent_ab.unwrap_or(Some(0)),
            ascent_ba: ascent_ba.unwrap_or(Some(0)),
        }))
    }

    /// Stream an inclusive edge slice between two exact projected positions, in either direction.
    pub fn nav_edge_slice_oriented(
        &self,
        tiles: &mut NavTileCache,
        edge_id: u32,
        from: NavEdgePosition,
        to: NavEdgePosition,
        mut emit: impl FnMut((i32, i32)),
    ) -> Option<()> {
        let record = self.nav_edge_record(tiles, edge_id)?;
        if from.segment as usize + 1 >= record.point_count() || to.segment as usize + 1 >= record.point_count() {
            return None;
        }
        let forward = (from.segment, from.fraction) <= (to.segment, to.fraction);
        emit(from.coord);
        let vertices = record.vertices().enumerate();
        if forward {
            for (i, point) in vertices {
                if i > from.segment as usize && i <= to.segment as usize {
                    emit(point);
                }
            }
        } else {
            for (i, point) in vertices.rev() {
                if i <= from.segment as usize && i > to.segment as usize {
                    emit(point);
                }
            }
        }
        if to.coord != from.coord {
            emit(to.coord);
        }
        Some(())
    }

    fn project_nav_edge_cached(
        &self,
        tiles: &mut NavTileCache,
        edge_id: u32,
        p: (i32, i32),
        cl: f32,
    ) -> Option<NavEdgeCandidate> {
        let record = self.nav_edge_record(tiles, edge_id)?;
        let length_m = record.length_m();
        let pt_count = record.point_count();
        let way_kind = record.way_kind();
        let anchor = record.anchor();
        let mut a = anchor;
        let mut along = 0.0f32;
        let mut best_distance = f32::INFINITY;
        let mut best_along = 0.0f32;
        let mut best_position = NavEdgePosition { segment: 0, fraction: 0, coord: anchor };
        for (i, b) in record.vertices().skip(1).enumerate() {
            let (t, distance) = project_to_nav_segment(a, b, p, cl);
            let segment_m = ground_dist_m_cl(a, b, cl);
            if distance < best_distance {
                best_distance = distance;
                best_along = along + t * segment_m;
                let lon = a.0.saturating_add(libm::roundf(b.0.wrapping_sub(a.0) as f32 * t) as i32);
                let lat = a.1.saturating_add(libm::roundf(b.1.wrapping_sub(a.1) as f32 * t) as i32);
                best_position = NavEdgePosition {
                    segment: i as u16,
                    fraction: libm::roundf(t * u16::MAX as f32) as u16,
                    coord: (lon, lat),
                };
            }
            along += segment_m;
            a = b;
        }
        let from_a_m = if along <= f32::EPSILON {
            0
        } else {
            (libm::roundf(length_m as f32 * best_along / along) as u32).min(length_m)
        };
        Some(NavEdgeCandidate {
            edge_id,
            way_kind,
            length_m,
            from_a_m,
            distance_m: best_distance,
            position: best_position,
            a_coord: anchor,
            b_coord: a,
            a_position: NavEdgePosition { segment: 0, fraction: 0, coord: anchor },
            b_position: NavEdgePosition { segment: (pt_count - 2) as u16, fraction: u16::MAX, coord: a },
        })
    }

    /// Route-private node walk. Node words are served from [`NavTileCache`]'s own windows, so
    /// thousands of point descents do not churn the seven render-index windows. The callback gets
    /// the mutable cache only after the node-word borrow has ended.
    #[allow(clippy::too_many_arguments)]
    fn walk_nav_leaves(
        &self,
        index: &dyn QuadIndex,
        idx: usize,
        node: BBox,
        view: &BBox,
        depth: u32,
        budget: &mut usize,
        tiles: &mut NavTileCache,
        visit: &mut dyn FnMut(&mut NavTileCache, u32, BBox),
    ) -> Result<(), MapReadError> {
        if idx >= index.node_count() || depth > MAX_QUADTREE_DEPTH || !node.intersects(view) {
            return Ok(());
        }
        spend_node(budget)?;
        let val = tiles.index_node(self.src, index, idx).map_err(MapReadError::Source)?;
        if val & BRANCH_BIT == 0 {
            if val != EMPTY_LEAF {
                visit(tiles, val, node);
            }
            return Ok(());
        }
        let child = (val & !BRANCH_BIT) as usize;
        if child <= idx {
            return Err(MapReadError::Malformed);
        }
        for (i, child_bbox) in quadrants(node).iter().enumerate() {
            // A point walk leaves three of four children here, without the call.
            if child_bbox.intersects(view) {
                self.walk_nav_leaves(index, child + i, *child_bbox, view, depth + 1, budget, tiles, visit)?;
            }
        }
        Ok(())
    }

    /// Fetch one edge polyline oriented to begin at `start`, streaming each point through `emit`.
    ///
    /// Edge records run `a → b` and the router traverses them either way, so this picks the
    /// direction by matching `start` against the record's endpoints, which the packer makes
    /// bit-identical to the node coords, and reverses on the fly. A resident chunk makes the
    /// reversed decode free. `None` for an out-of-pool id, a record matching neither endpoint, or
    /// a read failure.
    pub fn nav_edge_oriented(
        &self,
        tiles: &mut NavTileCache,
        edge_id: u32,
        start: (i32, i32),
        mut emit: impl FnMut((i32, i32)),
    ) -> Option<()> {
        let record = self.nav_edge_record(tiles, edge_id)?;
        let mut vertices = record.vertices();
        if record.anchor() == start {
            for point in vertices {
                emit(point);
            }
        } else {
            if vertices.next_back()? != start {
                return None;
            }
            emit(start);
            for point in vertices.rev() {
                emit(point);
            }
        }
        Some(())
    }
}

/// Visit records in chunk order. Padding or a truncated record ends the walk.
/// The shared record view decodes fields byte-wise, including fields at odd offsets.
fn decode_nav_chunk(chunk: &[u8], visit: &mut impl FnMut(NavNodeRef)) {
    let mut rest = chunk;
    while let Some(node) = NavNodeRef::parse(rest) {
        rest = &rest[node.bytes().len()..];
        visit(node);
    }
}

/// Parse the nav directory at `offset`. Parse-only: it validates that the directory scalars, the
/// node index and chunk region, the edge pool and the profile table lie in file. An `offset` at or
/// past EOF, a `chunk_size` other than 512, a `profile_count` outside `1..=8`, or any out-of-file
/// region is [`Error::BadOffset`], with every product checked for the 32-bit target.
pub(super) fn parse_nav_directory(
    src: &dyn ByteSource,
    scale: OffsetScale,
    offset: u64,
    total: u64,
) -> Result<NavDirectory, Error> {
    // The lowest byte a scaled offset in this file can name past the header.
    let floor = scale.align_up(HEADER_LEN as u64).ok_or(Error::BadOffset)?;
    if offset < floor || offset.checked_add(NAV_DIR_LEN as u64).is_none_or(|end| end > total) {
        return Err(Error::BadOffset);
    }
    let mut d = [0u8; NAV_DIR_LEN];
    src.read_at(offset, &mut d).map_err(Error::Source)?;
    let dir = NavDirectory {
        index_offset: resolve(scale.offset(rd_u32(&d, 0))),
        node_count: rd_u32(&d, 4) as usize,
        chunk_count: rd_u32(&d, 8) as usize,
        edge_pool_offset: resolve(scale.offset(rd_u32(&d, 12))),
        edge_chunk_count: rd_u32(&d, 16) as usize,
        chunk_size: rd_u16(&d, 20) as usize,
        profile_table_offset: resolve(scale.offset(rd_u32(&d, 22))),
        profile_count: d[26] as usize,
        snap_index_offset: resolve(scale.offset(rd_u32(&d, 28))),
        snap_node_count: rd_u32(&d, 32) as usize,
        snap_chunk_count: rd_u32(&d, 36) as usize,
        scale,
    };
    // The nav chunk size is pinned to 512, and this is a distinct error from the version check, so
    // an old file and a mis-sized current one are told apart.
    if dir.chunk_size != NAV_CHUNK_SIZE {
        return Err(Error::BadOffset);
    }
    // The profile table is always present with 1..=8 records, so a bad count is malformed.
    if dir.profile_count == 0 || dir.profile_count > NAV_MAX_PROFILES {
        return Err(Error::BadOffset);
    }
    // The profile-table region (56 B × count) must lie in file.
    if dir.profile_table_offset < floor {
        return Err(Error::BadOffset);
    }
    let profile_end = (dir.profile_count as u64)
        .checked_mul(NAV_PROFILE_LEN as u64)
        .and_then(|len| dir.profile_table_offset.checked_add(len))
        .ok_or(Error::BadOffset)?;
    if profile_end > total {
        return Err(Error::BadOffset);
    }
    // Node index and chunk region: an empty graph needs only its zero-length offsets in file, a
    // populated one the whole region.
    if dir.node_count > 0 {
        let region_end = dir
            .data_start()
            .and_then(|start| {
                (dir.chunk_count as u64).checked_mul(dir.chunk_size as u64).and_then(|len| start.checked_add(len))
            })
            .ok_or(Error::BadOffset)?;
        if dir.index_offset < floor || region_end > total {
            return Err(Error::BadOffset);
        }
    } else if dir.index_offset > total {
        return Err(Error::BadOffset);
    }
    // Edge pool region, capped at `2^27` chunks: past that no `Edge Id` could name them, so the
    // tail would be bytes the directory claims and no id reaches.
    if dir.edge_pool_offset < floor || dir.edge_chunk_count as u64 > NAV_EDGE_MAX_CHUNKS {
        return Err(Error::BadOffset);
    }
    let pool_end = (dir.edge_chunk_count as u64)
        .checked_mul(dir.chunk_size as u64)
        .and_then(|len| dir.edge_pool_offset.checked_add(len))
        .ok_or(Error::BadOffset)?;
    if pool_end > total {
        return Err(Error::BadOffset);
    }
    // Snap-anchor index and chunks. An empty anchor index is legal; a populated one follows the
    // same bounds contract as the node index.
    if dir.snap_node_count > 0 {
        let region_end = dir
            .snap_data_start()
            .and_then(|start| {
                (dir.snap_chunk_count as u64).checked_mul(dir.chunk_size as u64).and_then(|len| start.checked_add(len))
            })
            .ok_or(Error::BadOffset)?;
        if dir.snap_index_offset < floor || region_end > total {
            return Err(Error::BadOffset);
        }
    } else if dir.snap_index_offset > total || dir.snap_chunk_count != 0 {
        return Err(Error::BadOffset);
    }
    Ok(dir)
}

/// Parse the profile table into `MapTables`. Each record's name field is `0xFF`-padded UTF-8, and
/// the multiplier tables are copied verbatim except that a non-zero byte below 16 is clamped up to
/// 16, so a hand-forged file cannot hand the router an inadmissible weight.
pub(super) fn parse_nav_profiles(
    src: &dyn ByteSource,
    dir: &NavDirectory,
) -> Result<heapless::Vec<MapProfile, NAV_MAX_PROFILES>, Error> {
    let mut out = heapless::Vec::new();
    let mut buf = [0u8; NAV_PROFILE_LEN];
    for i in 0..dir.profile_count {
        let off = dir
            .profile_table_offset
            .checked_add((i as u64).checked_mul(NAV_PROFILE_LEN as u64).ok_or(Error::BadOffset)?)
            .ok_or(Error::BadOffset)?;
        src.read_at(off, &mut buf).map_err(Error::Source)?;
        let mut name = [0u8; NAV_PROFILE_NAME_LEN];
        name.copy_from_slice(&buf[0..NAV_PROFILE_NAME_LEN]);
        // Name length = bytes up to the first 0xFF pad.
        let name_len = name.iter().position(|&b| b == CHUNK_END).unwrap_or(NAV_PROFILE_NAME_LEN);
        let mut highway = [0u8; 32];
        highway.copy_from_slice(&buf[12..44]);
        let mut surface = [0u8; 8];
        surface.copy_from_slice(&buf[44..52]);
        for m in highway.iter_mut().chain(surface.iter_mut()) {
            if *m != 0 && *m < 16 {
                *m = 16; // clamp an inadmissible weight up to 1.0× (defensive; the packer forbids it)
            }
        }
        // The climb weight needs no clamp: every `u8` is admissible, because the term it feeds is
        // additive and non-negative.
        let climb_weight = buf[NAV_PROFILE_CLIMB_WEIGHT_OFF];
        // `push` can't fail: the loop runs `profile_count ≤ NAV_MAX_PROFILES` times (checked above).
        let _ = out.push(MapProfile { name, name_len, highway, surface, climb_weight });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use obc_map_scene::ground_dist_m;

    /// The skip is exact only if an edge it calls out of reach really is. Edges of every length
    /// the format allows, with their length measured as the packer measures it, are checked
    /// against their true projected distance up to the highest latitude the skip accepts.
    #[test]
    fn an_edge_called_beyond_the_limit_is_beyond_it() {
        let mut seed = 0x2545_F491u32;
        let mut next = |range: i32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 8) % (2 * range as u32 + 1)) as i32 - range
        };
        let (mut skipped, mut kept) = (0, 0);
        for case in 0..20_000 {
            let lat = [0, 47_000_000, 70_000_000, 87_000_000][case % 4];
            let p = (8_000_000, lat);
            let cl = cos_lat(p.1).max(1e-3);
            // Street edges and edges up to the 60 km cap, each a wandering path that starts
            // somewhere around `p`. The unit is a microdegree of latitude, about 0.11 m.
            let stride = [300, 3_000, 30_000, 100_000][(case / 4) % 4];
            let mut vertices = [(p.0 + next(stride * 8), p.1 + next(stride * 4)); 5];
            for i in 1..5 {
                vertices[i] = (vertices[i - 1].0 + next(stride * 2), vertices[i - 1].1 + next(stride));
            }
            let cost_m = libm::round(vertices.windows(2).map(|w| f64::from(ground_dist_m(w[0], w[1]))).sum()) as u32;
            if cost_m > 60_000 {
                continue;
            }
            let distance =
                vertices.windows(2).map(|w| project_to_nav_segment(w[0], w[1], p, cl).1).fold(f32::INFINITY, f32::min);
            let limit = next(50) as f32 + 50.0;
            if nav_edge_beyond(p, vertices[0], vertices[4], cost_m, cl, limit) {
                assert!(distance > limit, "case {case}: {distance} m is within {limit} m");
                skipped += 1;
            } else {
                kept += 1;
            }
        }
        assert!(skipped > 1_000 && kept > 1_000, "{skipped} skipped, {kept} kept");
    }
}
