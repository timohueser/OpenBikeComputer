//! Build an in-memory routable navigation graph from the ingested `highway=*` ways: junction nodes
//! joined by undirected edges whose polyline interiors carry no junctions. `serialize.rs` tiles and
//! serializes it into the OBCM nav-graph section; nothing here touches the `.obcm` bytes.
//!
//! The render path drops OSM node ids the moment it resolves coordinates. This pass keeps, for
//! routable ways only, each way's node-id sequence, so a node two ways share becomes a junction.
//! That shared-node join is the whole point.
//!
//! The way classifier ([`obc_places::routing::classify`]) is independent of render styling and
//! config-free, so packing the same extract always yields the same graph.
//! [`build_graph_with`] also classifies way kinds, drops bike-illegal ways, prunes tiny islands, and
//! splits edges so the serialized `i16` neighbor deltas and `u16` costs hold by construction.
//!
//! Coordinates are µdeg `(lon, lat)` — the grid POIs and the serializer live on — so edge lengths
//! reuse [`ground_dist_m`] and cannot drift from the route format's own distances.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use obc_elevation::{ElevationSource, ProfileIntegrator};
use obc_formats::geo::ground_dist_m;

/// Dedup key for an edge: the unordered endpoint pair (canonicalized to `min <= max`), its geometry
/// oriented to match, and its way-kind. A way and its reverse-order or parallel duplicate hash
/// equal, while a cycleway drawn over a road survives as a separate edge.
type EdgeKey = (u32, u32, Vec<(i32, i32)>, u8);

/// Maximum endpoint-to-endpoint lat or lon delta (µdeg) an edge may span before [`build_graph_with`]
/// splits it. Each neighbor's coordinate is stored as an `i16` µdeg delta from the record's own
/// node, so both endpoints of every edge must sit within `i16` range of each other; `32 000` keeps a
/// margin below `i16::MAX`.
pub(crate) const MAX_ENDPOINT_DELTA_UDEG: i64 = 32_000;

/// Maximum edge `length_m` before [`build_graph_with`] splits it. A neighbor's cost is a `u16`, and
/// `60 000` keeps a margin below `u16::MAX`.
const MAX_EDGE_LEN_M: u32 = 60_000;

use obc_map_core::nav::HIGHWAY_CLASS_NAMES;

use obc_places::routing::{reverse_no_ride, RoutableWay};
pub use obc_places::routing::{NO_RIDE_BACKWARD, NO_RIDE_FORWARD};

/// A junction node: a dense pack-local id (not the OSM id, and stable only within one pack run) and
/// its µdeg `(lon, lat)` coordinate. Synthetic degree-2 nodes from the edge-split pass get ids past
/// the real ones.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: u32,
    pub coord: (i32, i32),
}

/// An edge between two junction nodes. `polyline` runs from `a` to `b` inclusive of both
/// endpoints, and `length_m` is its summed great-circle length. `kind` is the parent way's
/// [`obc_places::routing::classify`] byte and `no_ride` the directions its one-way rule closes,
/// with [`NO_RIDE_FORWARD`] meaning `a` to `b`. Every split piece inherits both.
#[derive(Debug, Clone, PartialEq)]
pub struct Edge {
    pub a: u32,
    pub b: u32,
    pub polyline: Vec<(i32, i32)>,
    pub length_m: u32,
    pub kind: u8,
    pub no_ride: u8,
}

/// The assembled routable graph. Adjacency is derivable from `edges`, since each contributes both
/// directions.
#[derive(Debug, Default)]
pub struct NavGraph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
}

/// Build-time statistics returned alongside the graph, for the pack-log summary
/// ([`format_summary`]).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct NavStats {
    /// Connected components found before pruning.
    pub components_found: usize,
    /// Components kept: the largest, plus those at or over the threshold.
    pub components_kept: usize,
    /// Edges dropped with the pruned islands.
    pub edges_dropped: usize,
}

/// Great-circle length of a polyline (µdeg points) in metres, rounded and saturating into `u32`. The
/// sum accumulates in `f64`, so a long edge does not lose precision to `f32`.
pub(crate) fn polyline_len_m(pts: &[(i32, i32)]) -> u32 {
    let mut acc = 0.0f64;
    for w in pts.windows(2) {
        acc += ground_dist_m(w[0], w[1]) as f64;
    }
    acc.round().clamp(0.0, u32::MAX as f64) as u32
}

/// Build the routable graph from the routable ways, plus build-time [`NavStats`].
///
/// A node is a junction if two or more routable ways touch it, or it is a way's first or last node.
/// Touch-count is by occurrence across all routable ways, so a closed way such as a roundabout makes
/// its own node a junction. Each way is then split at every junction it passes through, so edge
/// interiors hold only non-junction nodes, and each junction gets a dense `u32` id in
/// first-appearance order. Edges with the same unordered `(a, b)`, identical geometry and the same
/// [`Edge::kind`] collapse to one, closed only in a direction every copy closes; keying on kind
/// keeps a cycleway drawn over a road distinct.
///
/// Island pruning keeps the largest component plus every component with at least
/// `min_component_edges` edges (the packer wires `routing.min_component_edges` here), so a rider
/// cannot snap onto an unroutable islet. Finally any edge over [`MAX_ENDPOINT_DELTA_UDEG`] or
/// [`MAX_EDGE_LEN_M`], and any one-way self-loop, is split at a polyline vertex into pieces joined
/// by synthetic degree-2 nodes, each piece's cost re-measured, so the serialized records are valid
/// by construction.
pub fn build_graph_with(ways: &[RoutableWay], min_component_edges: usize) -> (NavGraph, NavStats) {
    // Pass A: touch-count every node across the routable ways.
    let mut touch: HashMap<i64, u32> = HashMap::new();
    for w in ways {
        for &nid in &w.node_ids {
            *touch.entry(nid).or_insert(0) += 1;
        }
    }

    // A junction: touched twice or more, or (handled per way below) a way endpoint.
    let is_junction = |nid: i64, is_endpoint: bool| is_endpoint || touch.get(&nid).copied().unwrap_or(0) >= 2;

    // Dense id assignment for junction OSM nodes, in first-seen order.
    let mut dense_id: HashMap<i64, u32> = HashMap::new();
    let mut nodes: Vec<Node> = Vec::new();
    let mut intern = |nid: i64, coord: (i32, i32)| -> u32 {
        *dense_id.entry(nid).or_insert_with(|| {
            let id = nodes.len() as u32;
            nodes.push(Node { id, coord });
            id
        })
    };

    // Pass B: split each way at its junctions into edges.
    let mut seen: HashMap<EdgeKey, usize> = HashMap::new();
    let mut edges: Vec<Edge> = Vec::new();
    for w in ways {
        let n = w.node_ids.len();
        if n < 2 {
            continue; // a degenerate 0/1-node way carries no edge.
        }
        let mut start = 0usize;
        for i in 1..n {
            let is_endpoint = i == n - 1;
            if !is_junction(w.node_ids[i], is_endpoint) {
                continue;
            }
            emit_edge(&w.node_ids, &w.coords, (w.kind, w.no_ride), start, i, &mut intern, &mut seen, &mut edges);
            start = i;
        }
    }

    // Pass C: island pruning.
    let (mut nodes, edges, stats) = prune_islands(nodes, edges, min_component_edges, None);

    // Pass D: split edges so the serialized i16 deltas and u16 costs hold.
    let mut split: Vec<Edge> = Vec::with_capacity(edges.len());
    for e in edges {
        split_edge(e, &mut nodes, &mut split);
    }

    (NavGraph { nodes, edges: split }, stats)
}

/// A junction's identity inside one cell.
///
/// A whole-extract pack identifies junctions by OSM node id. A cell cannot: the junctions that carry
/// a seam are minted at the cell edge, have no OSM id, and must come out identical in both
/// neighbours, so they are identified by their coordinate, which both neighbours compute with the
/// same integer formula ([`obc_map_core::grid::segment_crossing`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum JunctionKey {
    /// A real OSM node.
    Osm(i64),
    /// A junction materialised on a cell-edge line, keyed by its `(lon, lat)` µdeg coordinate.
    Boundary(i32, i32),
}

/// One routable way as a single cell sees it: the run of its polyline that this cell owns, with a
/// junction key per vertex (parallel to `coords`) and the parent way's `kind` and `no_ride`. The cutting itself is
/// [`crate::cut`]'s job, because it is grid work, not graph work.
#[derive(Clone, Debug)]
pub struct CutRun {
    pub keys: Vec<JunctionKey>,
    /// µdeg `(lon, lat)`, parallel to `keys`.
    pub coords: Vec<(i32, i32)>,
    pub kind: u8,
    pub no_ride: u8,
}

/// Build a cell's routable graph from the runs the cutter carved out of the source ways.
///
/// Same machinery as [`build_graph_with`] — junction split, dedup, prune, then the bounded edge
/// splits — with two rules that make a cell's graph assemble correctly. `is_junction` is supplied by
/// the caller, because junction-ness must be classified from the source snapshot's whole way set,
/// never from the ways that happen to survive inside this cell; a run's first and last vertices are
/// always junctions. `on_boundary` protects components that touch the cell edge from pruning, so a
/// good road whose continuation is in the neighbour is never dropped as an island — the real pruning
/// runs at assembly time, where component sizes are finally true.
pub fn build_graph_cut(
    runs: &[CutRun],
    min_component_edges: usize,
    is_junction: &dyn Fn(JunctionKey, (i32, i32)) -> bool,
    on_boundary: &dyn Fn((i32, i32)) -> bool,
) -> NavGraph {
    let mut dense_id: HashMap<JunctionKey, u32> = HashMap::new();
    let mut nodes: Vec<Node> = Vec::new();
    let mut intern = |key: JunctionKey, coord: (i32, i32)| -> u32 {
        *dense_id.entry(key).or_insert_with(|| {
            let id = nodes.len() as u32;
            nodes.push(Node { id, coord });
            id
        })
    };

    let mut seen: HashMap<EdgeKey, usize> = HashMap::new();
    let mut edges: Vec<Edge> = Vec::new();
    for r in runs {
        debug_assert_eq!(r.keys.len(), r.coords.len(), "a run's keys are parallel to its coords");
        let n = r.keys.len();
        if n < 2 {
            continue;
        }
        let mut start = 0usize;
        for i in 1..n {
            let is_endpoint = i == n - 1;
            if !is_endpoint && !is_junction(r.keys[i], r.coords[i]) {
                continue;
            }
            emit_edge(&r.keys, &r.coords, (r.kind, r.no_ride), start, i, &mut intern, &mut seen, &mut edges);
            start = i;
        }
    }

    let (mut nodes, edges, _) = prune_islands(nodes, edges, min_component_edges, Some(on_boundary));
    let mut split: Vec<Edge> = Vec::with_capacity(edges.len());
    for e in edges {
        split_edge(e, &mut nodes, &mut split);
    }
    NavGraph { nodes, edges: split }
}

/// Split out one edge `keys/coords[start..=end]` and push it, deduped. `start` and `end` are both
/// junctions; the interior nodes between them are not. The edge inherits the parent way's `kind`
/// and `no_ride`.
///
/// Generic over the junction-identity type, so the whole-extract build (OSM node ids) and the cell
/// cutter ([`build_graph_cut`], whose boundary junctions are identified by coordinate) share one
/// dedup and interning path instead of two that can drift.
#[allow(clippy::too_many_arguments)]
fn emit_edge<K: Copy>(
    keys: &[K],
    coords: &[(i32, i32)],
    (kind, no_ride): (u8, u8),
    start: usize,
    end: usize,
    intern: &mut impl FnMut(K, (i32, i32)) -> u32,
    seen: &mut HashMap<EdgeKey, usize>,
    edges: &mut Vec<Edge>,
) {
    let a = intern(keys[start], coords[start]);
    let b = intern(keys[end], coords[end]);
    let polyline: Vec<(i32, i32)> = coords[start..=end].to_vec();

    // Canonicalize for dedup: orient the key by (min, max) endpoint id, reversing the geometry to
    // match, so a way and its reverse-order duplicate hash equal. Kind is part of the key, so a
    // same-geometry way of a different class is not collapsed. Copies of one edge merge into the
    // first, which stays closed only in a direction every copy closes.
    let key = if a <= b {
        (a, b, polyline.clone(), kind)
    } else {
        let mut rev = polyline.clone();
        rev.reverse();
        (b, a, rev, kind)
    };
    match seen.entry(key) {
        Entry::Occupied(kept) => {
            let kept = &mut edges[*kept.get()];
            kept.no_ride &= if kept.a == a { no_ride } else { reverse_no_ride(no_ride) };
        }
        Entry::Vacant(slot) => {
            slot.insert(edges.len());
            let length_m = polyline_len_m(&polyline);
            edges.push(Edge { a, b, polyline, length_m, kind, no_ride });
        }
    }
}

/// A minimal union-find (path halving + union by size) over the dense node ids.
struct UnionFind {
    parent: Vec<u32>,
    size: Vec<u32>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self { parent: (0..n as u32).collect(), size: vec![1; n] }
    }

    fn find(&mut self, mut x: u32) -> u32 {
        while self.parent[x as usize] != x {
            let gp = self.parent[self.parent[x as usize] as usize];
            self.parent[x as usize] = gp; // path halving
            x = gp;
        }
        x
    }

    fn union(&mut self, a: u32, b: u32) {
        let (ra, rb) = (self.find(a), self.find(b));
        if ra == rb {
            return;
        }
        let (big, small) = if self.size[ra as usize] >= self.size[rb as usize] { (ra, rb) } else { (rb, ra) };
        self.parent[small as usize] = big;
        self.size[big as usize] += self.size[small as usize];
    }
}

/// Drop tiny disconnected components. Union-find over edge endpoints groups nodes into components;
/// the largest by node count, plus every component with at least `min_component_edges` edges, are
/// kept. Surviving nodes are re-densified in original order (an all-kept graph is an identity remap)
/// and edges re-pointed at the new ids.
///
/// `protected`, when given, names coordinates whose component must survive whatever its size. A hard
/// cut at a cell edge leaves fragments that are only small because their continuation lives in the
/// neighbour, so a cell may prune only components strictly interior to it.
fn prune_islands(
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    min_component_edges: usize,
    protected: Option<&dyn Fn((i32, i32)) -> bool>,
) -> (Vec<Node>, Vec<Edge>, NavStats) {
    if nodes.is_empty() {
        return (nodes, edges, NavStats::default());
    }

    let mut uf = UnionFind::new(nodes.len());
    for e in &edges {
        uf.union(e.a, e.b);
    }
    // Resolve each node's and edge's component root once (find needs &mut).
    let node_root: Vec<u32> = (0..nodes.len() as u32).map(|i| uf.find(i)).collect();
    let edge_root: Vec<u32> = edges.iter().map(|e| uf.find(e.a)).collect();

    let mut node_count: HashMap<u32, usize> = HashMap::new();
    for &r in &node_root {
        *node_count.entry(r).or_insert(0) += 1;
    }
    let mut edge_count: HashMap<u32, usize> = HashMap::new();
    for &r in &edge_root {
        *edge_count.entry(r).or_insert(0) += 1;
    }
    let components_found = node_count.len();

    // Largest by node count, ties by edge count then smallest root id, so the choice never depends
    // on HashMap iteration order.
    let largest = node_count
        .keys()
        .copied()
        .max_by_key(|r| (node_count[r], edge_count.get(r).copied().unwrap_or(0), std::cmp::Reverse(*r)))
        .expect("nonempty graph has ≥1 component");

    // A component holding a protected coordinate survives regardless of size; resolved up front, so
    // the keep test stays a set lookup.
    let protected_roots: HashSet<u32> = match protected {
        None => HashSet::new(),
        Some(is_protected) => {
            nodes.iter().filter(|n| is_protected(n.coord)).map(|n| node_root[n.id as usize]).collect()
        }
    };

    let kept_roots: HashSet<u32> = node_count
        .keys()
        .copied()
        .filter(|r| {
            *r == largest
                || protected_roots.contains(r)
                || edge_count.get(r).copied().unwrap_or(0) >= min_component_edges
        })
        .collect();
    let components_kept = kept_roots.len();

    // Re-densify surviving nodes (original order) and re-point edges.
    let mut id_map: HashMap<u32, u32> = HashMap::new();
    let mut new_nodes: Vec<Node> = Vec::with_capacity(nodes.len());
    for n in &nodes {
        if kept_roots.contains(&node_root[n.id as usize]) {
            let new_id = new_nodes.len() as u32;
            id_map.insert(n.id, new_id);
            new_nodes.push(Node { id: new_id, coord: n.coord });
        }
    }
    let mut new_edges: Vec<Edge> = Vec::with_capacity(edges.len());
    let mut edges_dropped = 0usize;
    for (e, &root) in edges.into_iter().zip(&edge_root) {
        if kept_roots.contains(&root) {
            let a = id_map[&e.a];
            let b = id_map[&e.b];
            new_edges.push(Edge { a, b, ..e });
        } else {
            edges_dropped += 1;
        }
    }

    (new_nodes, new_edges, NavStats { components_found, components_kept, edges_dropped })
}

/// Whether an edge exceeds either bound: endpoint-to-endpoint lat/lon delta over
/// [`MAX_ENDPOINT_DELTA_UDEG`], or `length_m` over [`MAX_EDGE_LEN_M`].
fn edge_exceeds_bounds(polyline: &[(i32, i32)], length_m: u32) -> bool {
    let a = polyline[0];
    let b = *polyline.last().unwrap();
    (a.0 as i64 - b.0 as i64).abs() > MAX_ENDPOINT_DELTA_UDEG
        || (a.1 as i64 - b.1 as i64).abs() > MAX_ENDPOINT_DELTA_UDEG
        || length_m > MAX_EDGE_LEN_M
}

/// The interior vertex whose cumulative great-circle length is nearest half the polyline's total,
/// which balances the two pieces' costs. Always strictly interior, so both pieces have at least two
/// points and strictly fewer than the parent, which guarantees termination.
fn midpoint_index(polyline: &[(i32, i32)]) -> usize {
    let mut cum = vec![0.0f64; polyline.len()];
    for i in 1..polyline.len() {
        cum[i] = cum[i - 1] + ground_dist_m(polyline[i - 1], polyline[i]) as f64;
    }
    let half = cum[polyline.len() - 1] / 2.0;
    let mut best = 1usize;
    let mut best_d = f64::MAX;
    for (i, &c) in cum.iter().enumerate().take(polyline.len() - 1).skip(1) {
        let d = (c - half).abs();
        if d < best_d {
            best_d = d;
            best = i;
        }
    }
    best
}

/// Split one edge until every piece holds the bounds and no piece is a one-way self-loop, pushing the
/// pieces onto `out`. Each split cuts
/// at [`midpoint_index`] and inserts a synthetic degree-2 junction there, and each piece's cost is
/// re-measured, so the pieces sum to the original within rounding.
///
/// A 2-point edge that still violates a bound — a single OSM segment longer than the bound with no
/// shape node — gets one interpolated midpoint on the straight line between its endpoints first.
fn split_edge(e: Edge, nodes: &mut Vec<Node>, out: &mut Vec<Edge>) {
    // A self-loop is written once (§8.3), so its one entry cannot carry a closed direction.
    let one_way_loop = e.a == e.b && e.no_ride != 0;
    if !one_way_loop && !edge_exceeds_bounds(&e.polyline, e.length_m) {
        out.push(e);
        return;
    }

    let poly = if e.polyline.len() >= 3 {
        e.polyline
    } else {
        let a = e.polyline[0];
        let b = e.polyline[1];
        let mid = (((a.0 as i64 + b.0 as i64) / 2) as i32, ((a.1 as i64 + b.1 as i64) / 2) as i32);
        vec![a, mid, b]
    };

    let cut = midpoint_index(&poly);
    let left_poly = poly[..=cut].to_vec();
    let right_poly = poly[cut..].to_vec();
    let synth = nodes.len() as u32;
    nodes.push(Node { id: synth, coord: poly[cut] });

    let left = Edge { b: synth, length_m: polyline_len_m(&left_poly), polyline: left_poly, ..e };
    let right = Edge { a: synth, length_m: polyline_len_m(&right_poly), polyline: right_poly, ..e };
    split_edge(left, nodes, out);
    split_edge(right, nodes, out);
}

/// Longest ground gap (m) the ascent sampler leaves between two elevation samples on an edge.
///
/// The number is a property of the raster: OBCT data is posted at `2^9` µdeg, about 57 m in latitude
/// and less in longitude at European latitudes. Stepping at 50 m guarantees at least one sample per
/// posting cell, so a hill between two far-apart OSM shape nodes cannot be stepped over. Sampling
/// finer only re-reads the same bilinear surface.
pub const ASCENT_SAMPLE_STEP_M: f32 = 50.0;

/// Integrate a nav edge's climb in both directions, in metres, saturating into the `u16` a neighbor
/// entry carries. Returns `(a->b, b->a)` for a polyline running `a … b`.
///
/// Two directions rather than one plus a sign, because ascent is an integral: a pass between two
/// equal-height junctions has hundreds of metres of climb each way and no net change at all.
///
/// Every polyline vertex is sampled, plus interpolated points so that no two consecutive samples are
/// more than [`ASCENT_SAMPLE_STEP_M`] of ground apart. Interpolation is integer µdeg and symmetric
/// under reversal, so the forward and backward passes see the same sample coordinates in opposite
/// order — the property that makes `ascent(b->a)` exactly `descent(a->b)` on covered terrain.
///
/// The dead-band is the shared [`ELE_DEADBAND_M`](obc_elevation::ELE_DEADBAND_M), not a
/// packer-private one: the ascent a route is costed by and the ascent a rider is shown have to be
/// the same number. A sample with no height drops the dead-band's reference rather than bridging it,
/// so climb across a hole in coverage is never booked. With no terrain at all the answer is
/// `(0, 0)`, which is the degrade path.
pub fn integrate_edge_ascent(polyline: &[(i32, i32)], source: &mut dyn ElevationSource) -> (u16, u16) {
    let (forward, backward, _) = integrate_edge_facts(polyline, source);
    (forward, backward)
}

/// Directional ascent and whether every integration sample resolved.
pub fn integrate_edge_facts(polyline: &[(i32, i32)], source: &mut dyn ElevationSource) -> (u16, u16, bool) {
    let (forward, a) = ascent_along(polyline.iter().copied(), source);
    let (backward, b) = ascent_along(polyline.iter().rev().copied(), source);
    (forward, backward, a && b)
}

/// One direction of [`integrate_edge_ascent`]: densify to [`ASCENT_SAMPLE_STEP_M`], sample, fold.
fn ascent_along(pts: impl Iterator<Item = (i32, i32)>, source: &mut dyn ElevationSource) -> (u16, bool) {
    let mut it = ProfileIntegrator::<f32>::new();
    let mut complete = true;
    let mut dist = 0.0f32;
    let mut prev: Option<(i32, i32)> = None;
    fn push(
        it: &mut ProfileIntegrator<f32>,
        dist: f32,
        p: (i32, i32),
        source: &mut dyn ElevationSource,
        complete: &mut bool,
    ) {
        match source.sample(p.1, p.0) {
            Some(h) => it.push(dist, f32::from(h)),
            // No height here: keep the length, drop the reference. Booking the climb across an
            // unsampled stretch would invent metres the rider never rides.
            None => {
                *complete = false;
                it.band().pause();
            }
        }
    }
    for p in pts {
        let Some(from) = prev else {
            push(&mut it, dist, p, source, &mut complete);
            prev = Some(p);
            continue;
        };
        let seg = seg_len_m(from, p);
        let steps = (seg / ASCENT_SAMPLE_STEP_M).ceil().max(1.0) as u32;
        for t in 1..=steps {
            let at = lerp_udeg(from, p, t, steps);
            push(&mut it, dist + seg * (t as f32 / steps as f32), at, source, &mut complete);
        }
        dist += seg;
        prev = Some(p);
    }
    (it.ascent_u16(), complete)
}

/// A direction-independent segment length (m), used only to choose how many samples a segment gets.
///
/// [`ground_dist_m`] takes its `cos(lat)` from its first argument, so it is very slightly
/// asymmetric — far below a metre, but enough to make the forward and backward passes disagree on
/// `steps` for a segment sitting on a rounding boundary, and therefore sample two different point
/// sets. Edge `length_m` keeps using [`polyline_len_m`]; this governs sampling density only.
fn seg_len_m(a: (i32, i32), b: (i32, i32)) -> f32 {
    let (p, q) = if a <= b { (a, b) } else { (b, a) };
    ground_dist_m(p, q)
}

/// The point `t/k` of the way from `a` to `b` in integer µdeg, rounded half away from zero.
///
/// Deliberately expressed so that `lerp_udeg(a, b, t, k) == lerp_udeg(b, a, k - t, k)`: the forward
/// and reverse passes must land on the same coordinates, or the two directions would sample two
/// slightly different lines.
fn lerp_udeg(a: (i32, i32), b: (i32, i32), t: u32, k: u32) -> (i32, i32) {
    let one = |a: i32, b: i32| -> i32 {
        let num = a as i64 * (k - t) as i64 + b as i64 * t as i64;
        let den = k as i64;
        let half = den / 2;
        (if num >= 0 { (num + half) / den } else { -((-num + half) / den) }) as i32
    };
    (one(a.0, b.0), one(a.1, b.1))
}

/// The pack-log nav summary: graph totals, component counts, and a histogram of edges per highway
/// class (the 5 low bits of [`Edge::kind`]), most-common first, so a glance shows the graph's
/// character.
pub fn format_summary(g: &NavGraph, stats: &NavStats) -> String {
    let mut hist: HashMap<u8, usize> = HashMap::new();
    for e in &g.edges {
        *hist.entry(e.kind & 0x1F).or_insert(0) += 1;
    }
    let mut rows: Vec<(u8, usize)> = hist.into_iter().collect();
    // Most-common first; ties by class id for determinism.
    rows.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let kinds = if rows.is_empty() {
        "(none)".to_string()
    } else {
        rows.iter()
            .map(|&(cls, n)| {
                let name = HIGHWAY_CLASS_NAMES.get(cls as usize).copied().unwrap_or("reserved");
                format!("{name} {n}")
            })
            .collect::<Vec<_>>()
            .join(", ")
    };

    format!(
        "nav graph: {} nodes, {} edges, {:.1} km\n\
         nav components: {} found, {} kept, {} edges dropped\n\
         nav kinds: {}",
        g.nodes.len(),
        g.edges.len(),
        g.edges.iter().map(|e| e.length_m as f64).sum::<f64>() / 1000.0,
        stats.components_found,
        stats.components_kept,
        stats.edges_dropped,
        kinds,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use obc_map_core::nav::DEFAULT_MIN_COMPONENT_EDGES;

    fn build_graph(ways: &[RoutableWay]) -> (NavGraph, NavStats) {
        build_graph_with(ways, DEFAULT_MIN_COMPONENT_EDGES)
    }

    /// Build a `RoutableWay` of kind 0 from `(node_id, lon_udeg, lat_udeg)` triples.
    fn way(pts: &[(i64, i32, i32)]) -> RoutableWay {
        way_kind(pts, 0)
    }

    fn way_kind(pts: &[(i64, i32, i32)], kind: u8) -> RoutableWay {
        RoutableWay {
            node_ids: pts.iter().map(|&(id, ..)| id).collect(),
            coords: pts.iter().map(|&(_, x, y)| (x, y)).collect(),
            kind,
            no_ride: 0,
        }
    }

    #[test]
    fn interior_shape_points_are_not_junctions() {
        let ways = [way(&[
            (1, 7_800_000, 47_990_000),
            (2, 7_800_000, 47_991_000),
            (3, 7_800_000, 47_992_000),
            (4, 7_800_000, 47_993_000),
        ])];
        let (g, _) = build_graph(&ways);
        assert_eq!(g.nodes.len(), 2, "only the two endpoints are junctions");
        assert_eq!(g.edges.len(), 1);
        assert_eq!(g.edges[0].polyline.len(), 4, "the edge keeps all 4 points");
    }

    /// Copies of one edge merge, compared in one orientation: the merged edge stays closed only in a
    /// direction every copy closes.
    #[test]
    fn duplicate_one_ways_merge_by_physical_direction() {
        let one_way = |pts: &[(i64, i32, i32)], no_ride| RoutableWay { no_ride, ..way(pts) };
        let (p1, p2) = ((1, 7_800_000, 47_990_000), (2, 7_810_000, 47_990_000));
        let east = one_way(&[p1, p2], NO_RIDE_BACKWARD);
        for (copy, closed) in [
            (one_way(&[p2, p1], NO_RIDE_FORWARD), NO_RIDE_BACKWARD),
            (one_way(&[p2, p1], NO_RIDE_BACKWARD), 0),
            (way(&[p1, p2]), 0),
        ] {
            let (g, _) = build_graph(&[east.clone(), copy]);
            assert_eq!(g.edges.len(), 1, "copies of one edge merge");
            assert_eq!(g.edges[0].no_ride, closed);
        }
    }

    /// A cycleway drawn over a road: identical polylines of different kinds stay two edges.
    #[test]
    fn dedup_keys_on_kind() {
        let pts = [(1i64, 7_800_000i32, 47_990_000i32), (2, 7_810_000, 47_990_000)];
        // Same nodes + geometry, different kinds.
        let road = way_kind(&pts, 7); // residential
        let cycle = way_kind(&pts, 0); // cycleway
        let (g, _) = build_graph(&[road, cycle]);
        assert_eq!(g.edges.len(), 2, "same geometry, different kinds ⇒ two edges");
        let kinds: HashSet<u8> = g.edges.iter().map(|e| e.kind).collect();
        assert_eq!(kinds, HashSet::from([0, 7]), "both kinds survive on their own edge");
        // A same-kind duplicate still collapses.
        let (g2, _) = build_graph(&[way_kind(&pts, 7), way_kind(&pts, 7)]);
        assert_eq!(g2.edges.len(), 1, "identical geometry AND kind ⇒ one edge");
        // Another road between the same two junctions is not a copy.
        let detour = way_kind(&[pts[0], (3, 7_805_000, 47_995_000), pts[1]], 7);
        assert_eq!(build_graph(&[way_kind(&pts, 7), detour]).0.edges.len(), 2);
    }

    /// A one-way loop cannot be one entry, so it splits into two edges that keep its direction.
    #[test]
    fn one_way_loop_splits() {
        let loop_way = |no_ride| RoutableWay {
            no_ride,
            ..way(&[
                (1, 7_800_000, 47_990_000),
                (2, 7_802_000, 47_990_000),
                (3, 7_802_000, 47_992_000),
                (1, 7_800_000, 47_990_000),
            ])
        };
        let (g, _) = build_graph(&[loop_way(NO_RIDE_BACKWARD)]);
        assert_eq!(g.nodes.len(), 2, "a synthetic node cuts the loop");
        assert_eq!(g.edges.len(), 2);
        let (first, second) = (&g.edges[0], &g.edges[1]);
        assert_eq!((first.b, second.a), (1, 1), "the pieces run 0 → 1 → 0, the way's direction");
        assert!(g.edges.iter().all(|e| e.a != e.b && e.no_ride == NO_RIDE_BACKWARD));
    }

    /// The threshold is inclusive: a component with exactly `min_component_edges` edges is kept, one
    /// edge fewer is dropped unless it is the largest.
    #[test]
    fn island_pruning_threshold_is_inclusive() {
        // Three disconnected chains with DENSE ids (the precondition build_graph's interning always
        // satisfies): a giant (9 edges), a 3-edge one, a 2-edge one.
        let mut nodes = Vec::new();
        let mut edges = Vec::new();
        let mut mk = |count: u32, x0: i32| {
            let base = nodes.len() as u32;
            for i in 0..=count {
                nodes.push(Node { id: base + i, coord: (x0 + i as i32 * 1_000, 0) });
            }
            for i in 0..count {
                edges.push(Edge {
                    a: base + i,
                    b: base + i + 1,
                    polyline: vec![(x0 + i as i32 * 1_000, 0), (x0 + (i as i32 + 1) * 1_000, 0)],
                    length_m: 100,
                    kind: 7,
                    no_ride: 0,
                });
            }
        };
        mk(9, 0); // giant: 10 nodes, 9 edges
        mk(3, 500_000); // 3-edge component (exactly the threshold)
        mk(2, 900_000); // 2-edge component (below)
        let (nodes, edges, stats) = prune_islands(nodes, edges, 3, None);
        assert_eq!(stats.components_found, 3);
        // Kept: giant (largest) + the 3-edge component (≥ threshold). The 2-edge one drops.
        assert_eq!(stats.components_kept, 2);
        assert_eq!(stats.edges_dropped, 2);
        assert_eq!(edges.len(), 12, "9 + 3 edges kept");
        // Surviving ids are re-densified 0..nodes.len().
        assert!(nodes.iter().enumerate().all(|(i, n)| n.id as usize == i), "node ids stay dense");
    }

    fn violates(e: &Edge) -> bool {
        edge_exceeds_bounds(&e.polyline, e.length_m)
    }

    /// A ~70 km hairpin whose endpoints stay within the delta bound is split until every piece is at
    /// most 60 000 m; the delta bound is untouched.
    #[test]
    fn split_long_length() {
        // Vertical zigzag: lon drifts slowly (endpoint lon delta small), lat swings
        // 0↔30 000 (≤ bound). Each 30 000-µdeg leg is ~3.3 km of ground; ~24 legs ⇒
        // ~80 km with the endpoint still inside the ±32 000 box.
        let mut poly: Vec<(i32, i32)> = Vec::new();
        for i in 0..=24i32 {
            let lat = if i % 2 == 0 { 500_000 } else { 530_000 };
            poly.push((100_000 + i * 100, lat));
        }
        let orig_len = polyline_len_m(&poly);
        assert!(orig_len > 60_000, "fixture must exceed the length bound, got {orig_len} m");
        // Endpoint delta must be inside the bound so ONLY the length bound triggers.
        let (a, b) = (*poly.first().unwrap(), *poly.last().unwrap());
        assert!((a.0 as i64 - b.0 as i64).abs() <= MAX_ENDPOINT_DELTA_UDEG);
        assert!((a.1 as i64 - b.1 as i64).abs() <= MAX_ENDPOINT_DELTA_UDEG);

        let ways =
            [RoutableWay { node_ids: (0..poly.len() as i64).collect(), coords: poly.clone(), kind: 2, no_ride: 0 }];
        let (g, _) = build_graph(&ways);
        assert!(g.edges.len() > 1, "the long edge was split");
        for e in &g.edges {
            assert!(e.length_m <= MAX_EDGE_LEN_M, "every piece ≤ 60 000 m");
            assert!(!violates(e));
        }
        let piece_sum: u32 = g.edges.iter().map(|e| e.length_m).sum();
        assert!((piece_sum as i64 - orig_len as i64).abs() <= g.edges.len() as i64, "costs sum to the original");
    }

    /// A 2-point edge past the bound with no interior vertex gets an interpolated midpoint, so the
    /// guarantee still holds by construction.
    #[test]
    fn split_two_point_edge_inserts_midpoint() {
        // Single 90 000-µdeg lon segment, no shape node.
        let a = (100_000, 500_000);
        let b = (190_000, 500_000);
        let ways = [RoutableWay { node_ids: vec![0, 1], coords: vec![a, b], kind: 9, no_ride: 0 }];
        let (g, _) = build_graph(&ways);
        assert!(g.edges.len() > 1, "the bare segment was split via interpolated midpoints");
        for e in &g.edges {
            assert!(!violates(e), "every piece within bounds");
            assert_eq!(e.kind, 9);
        }
        // The synthetic midpoints sit on the straight line between a and b.
        for n in &g.nodes[2..] {
            assert_eq!(n.coord.1, 500_000, "interpolated on the a–b line");
        }
        assert_eq!((g.nodes[0].coord, g.nodes[1].coord), (a, b), "the way's own ends stay");
    }
}
