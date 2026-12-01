//! Storey 0's guard rails and delineator posts: where they stand (`place`, in the cell build) and their solids in the
//! storey mesh (`solids`). Both stand on their way's own shoulder, so each corner takes the label of the face under it
//! and the drawn road's height, and a post or a delineator starts on paved ground and goes down into the fill.
//!
//! A chain is the ground road ways that joints and a junction's opposite arms link. Its rings are the graph samples and
//! a point at each `RING_M` of stroke metres. Per side, a ring of a railed way needs a rail where the plain terrain
//! falls high and steep close to the paved edge, by a lower bar on the outside of a bend, or where the point
//! `WATER_OUT_M` out lies in area water; a ring of any way needs one where a mapped guard rail lies near. `shares`
//! gives each ring its share by the stretch rules. A rail sinks into the ground before a stop: a chain's end at a
//! junction or past the graph, a change between a railed way and another but where a mapped guard rail stands (so no
//! rail runs onto a track or a service way), a junction's corner on its arm's side (at both rings of a chord that meets
//! it), a sidewalk, a town, a fold, or the paved band of another way but a path under its beam: a rail stands beside a
//! cycle path, and the corner of a junction where a path meets the road stops it. At a level change (a deck's end, a
//! tunnel's opening) it runs on and ends square. The rules read only the graph, the plain terrain and the features, no
//! farther past the cell than `reach` states, and alike in either direction of a chain, so two cells give a ring the
//! same share.

use super::shell::{clip, fan, prism, Build, DELINEATOR, P, RAIL};
use crate::areas::WaterAreas;
use crate::faces::records::find;
use crate::faces::Rules;
use crate::frame::{metres_per_unit_at, GlobalPoint, CELL_UNITS};
use crate::graph::{point as curve_point, u_at, Arm, Family, Level, Network, Sample, WayGraph};
use crate::sections::{Reach, Sections, HALF_MAX_M};
use crate::tile::{tile_square, Geometry};
use crate::CellInput;
use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};

/// The classes with guard rails and delineators outside towns, and their links.
const RAILED: [&str; 5] = ["trunk", "primary", "secondary", "tertiary", "unclassified"];
/// A rail stands where the plain terrain at a point `d` of `FALL_AT_M` out of the paved edge lies under the edge by
/// `FALL_M` and by `STEEP`·`d`: a cliff or steep ground. On the outside of a bend the bar is `BEND_BAR` of that.
const FALL_M: f64 = 3.0;
const STEEP: f64 = 0.5;
const FALL_AT_M: [f64; 3] = [4.0, 8.0, 12.0];
const BEND_BAR: f64 = 0.6;
/// A rail stands where the point this far out of the paved edge lies in area water.
const WATER_OUT_M: f64 = 4.0;
/// A rail runs on this far past the last ring that needs it, then ramps into the ground over `RAMP_M`, as a terminal
/// does; it ramps down over `RAMP_M` before a stop too.
const LEAD_M: f64 = 4.0;
const RAMP_M: f64 = 6.0;
/// Two stretches stay this far apart past their ramps, else they join: a narrower break reads as a notch.
const BREAK_M: f64 = 8.0;
const JOIN_M: f64 = 2.0 * (LEAD_M + RAMP_M) + BREAK_M;
/// A town: this many buildings within this far. A shorter town than `BREAK_M` stops nothing.
const TOWN_BUILDINGS: usize = 3;
const TOWN_M: f64 = 40.0;
/// A mapped guard rail counts within this of the shoulder's outer edge.
const MAPPED_M: f64 = 2.5;
/// A ring every `RING_M` of stroke metres, so a straight beam runs this far between rings, and a post every `POST_M`.
const RING_M: f64 = 4.0;
const POST_M: f64 = 2.0;
/// A delineator every `STEP_M` of stroke metres, and every `BEND_STEP_M` in a bend, where the line turns `BEND_RAD`
/// within `BEND_M` each way; none within `CLEAR_M` of a stop.
const STEP_M: f64 = 40.0;
const BEND_STEP_M: f64 = 20.0;
const BEND_RAD: f64 = 0.35;
const BEND_M: f64 = 15.0;
const CLEAR_M: f64 = 5.0;
/// The W-beam's section, closed, from the middle of its back: per point metres in from the shoulder's outer edge and
/// over the road. Two ridges face the road about a fold, 0.31 m high and 0.09 m deep, its front `BEAM_FRONT_M` in.
const BEAM: [[f64; 2]; 6] = [[0.13, 0.595], [0.16, 0.44], [0.22, 0.49], [0.18, 0.595], [0.22, 0.7], [0.16, 0.75]];
const BEAM_FRONT_M: f64 = 0.22;
/// A beam that does not stand has sunk this far: its top 5 cm under the shoulder.
const SINK_M: f64 = 0.8;
/// A post right behind the beam: its middle in from the edge, its plan about it (in, along), a triangle with its
/// face toward the beam, and its foot and top. Its back keeps 5 cm off the edge, more than the most that the face
/// plan's chord of the edge leaves the curve.
const POST_IN_M: f64 = 0.10;
const POST_PLAN_M: [[f64; 2]; 3] = [[0.05, -0.04], [0.05, 0.04], [-0.05, 0.0]];
const POST_UP_M: [f64; 2] = [-1.0, 0.71];
/// A delineator: its middle in from the edge, its plan about it (in, along), and its foot, black band and top. The
/// piece shader draws a triangle between the band's two offsets black (`plan/piece.wgsl`).
const DELI_IN_M: f64 = 0.10;
const DELI_PLAN_M: [[f64; 2]; 4] = [[-0.05, -0.06], [0.05, -0.06], [0.05, 0.06], [-0.05, 0.06]];
const DELI_UP_M: [f64; 4] = [-0.5, 0.74, 0.9, 1.0];
/// The side of a grid bucket, in frame units (about 13 m).
const BUCKET: f64 = 8192.0;

/// A ring of an edge feature: its point on the shoulder's outer edge (frame units from the cell's origin), the unit
/// normal out of the road and the unit tangent along it, the metres per unit there, the share that it stands by
/// (0 sunk, 1 full).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ring {
    pub edge: [f64; 2],
    pub out: [f64; 2],
    pub along: [f64; 2],
    pub mpu: f64,
    pub share: f64,
}

/// A cell's guard rails, each the rings of one run, their posts, and its delineators.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edges {
    pub rails: Vec<Vec<Ring>>,
    pub posts: Vec<Ring>,
    pub delineators: Vec<Ring>,
}

impl Edges {
    /// The metres of beam that stands in the cell square: each segment of a run with a share at either ring, where its
    /// middle lies in the square, so a census of cells counts each once.
    pub fn rail_m(&self) -> f64 {
        let c = CELL_UNITS as f64;
        (self.rails.iter().flat_map(|run| run.windows(2)))
            .filter(|w| w[0].share.max(w[1].share) > 0.0)
            .filter(|w| add(w[0].edge, w[1].edge, 1.0).iter().all(|&v| (0.0..2.0 * c).contains(&v)))
            .map(|w| dist(w[0].edge, w[1].edge) * (w[0].mpu + w[1].mpu) / 2.0)
            .sum()
    }
}

/// How a chain ends: at a level change (the rail runs on), where nothing may stand, or past the graph.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    Flush,
    Stop,
    Open,
}

/// The row of the reach table: how far past the cell a ring's share reads along its chain (the next ring, a stub, the
/// lead and ramp, a gap that joins, a level change's need past that gap and that need's bend to the first ring `BEND_M`
/// away), then about a ring of that need (its paved edge's offset, then the town test or the fall's farthest point,
/// which reach farther than a junction's corner or another way's band).
pub fn reach(sections: &Sections) -> Reach {
    let edge = (0..).map_while(|rank| sections.class_faces(rank)).map(|c| c.widen_m + c.shoulder_m).fold(0.0, f64::max);
    let terms = [
        ("RING_M", RING_M),
        ("2·RAMP_M", 2.0 * RAMP_M),
        ("LEAD_M + RAMP_M", LEAD_M + RAMP_M),
        ("JOIN_M", JOIN_M),
        ("a level change's JOIN_M", JOIN_M),
        ("BEND_M + RING_M", BEND_M + RING_M),
        ("HALF_MAX_M + widen_m + shoulder_m", HALF_MAX_M + edge),
        ("TOWN_M, FALL_AT_M", FALL_AT_M.iter().copied().fold(TOWN_M, f64::max)),
    ];
    let terms = terms.iter().map(|&(what, m)| (what.to_string(), m)).collect();
    Reach { name: "edges shares".into(), owner: "edges", chain: true, terms }
}

/// Items in square buckets of frame units, by their boxes.
pub(super) struct Grid(BTreeMap<(i64, i64), Vec<u32>>, f64);

impl Grid {
    pub(super) fn of(size: f64, boxes: &[[f64; 4]]) -> Grid {
        let mut g = Grid(BTreeMap::new(), size);
        for (id, &[x0, y0, x1, y1]) in boxes.iter().enumerate() {
            for y in g.key(y0)..=g.key(y1) {
                for x in g.key(x0)..=g.key(x1) {
                    g.0.entry((x, y)).or_default().push(id as u32);
                }
            }
        }
        g
    }

    fn key(&self, v: f64) -> i64 {
        libm::floor(v / self.1) as i64
    }

    /// Whether `f` holds of an item whose bucket meets the square of half side r about q. An item in several buckets
    /// comes once for each.
    pub(super) fn any(&self, q: [f64; 2], r: f64, mut f: impl FnMut(u32) -> bool) -> bool {
        for y in self.key(q[1] - r)..=self.key(q[1] + r) {
            for x in self.key(q[0] - r)..=self.key(q[0] + r) {
                if self.0.get(&(x, y)).is_some_and(|ids| ids.iter().any(|&k| f(k))) {
                    return true;
                }
            }
        }
        false
    }
}

pub(super) fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

pub(super) fn add(a: [f64; 2], b: [f64; 2], k: f64) -> [f64; 2] {
    [a[0] + k * b[0], a[1] + k * b[1]]
}

pub(super) fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub(super) fn dist(a: [f64; 2], b: [f64; 2]) -> f64 {
    libm::hypot(a[0] - b[0], a[1] - b[1])
}

/// The distance from q to the segment a → b.
pub(super) fn to_segment(q: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = sub(b, a);
    let l2 = dot(d, d);
    let t = if l2 > 0.0 { (dot(sub(q, a), d) / l2).clamp(0.0, 1.0) } else { 0.0 };
    dist(q, add(a, d, t))
}

/// Of a way: whether it is railed, the half-width of its carriageway and shoulder, its carriageway's half-width and
/// corner radius, and whether it is of a path class.
type Info = (bool, f64, f64, f64, bool);

/// A chord between two samples of a ground way, its paved half-width there and its way.
type Chord = ([[f64; 2]; 2], f64, u32);

pub(super) fn bbox(pts: &[[f64; 2]]) -> [f64; 4] {
    let (lo, hi) = (f64::NEG_INFINITY, f64::INFINITY);
    pts.iter().fold([hi, hi, lo, lo], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}

/// What the rules read of the features and the graph: the buildings' boxes with their tile's square, the mapped guard
/// rails, the water areas,
/// and, at the first ring that asks, the chords of the ground ways but water and paths with the widest paved half-width
/// of them.
struct Context<'a> {
    buildings: (Grid, Vec<[[f64; 4]; 2]>),
    rails: (Grid, Vec<[[f64; 2]; 2]>),
    water: WaterAreas,
    ways: OnceCell<(Grid, Vec<Chord>, f64)>,
    g: &'a WayGraph,
    half: &'a [Option<Info>],
    input: &'a CellInput,
}

impl<'a> Context<'a> {
    fn new(input: &'a CellInput, g: &'a WayGraph, half: &'a [Option<Info>]) -> Context<'a> {
        let o = input.key.origin();
        let local = |p: &GlobalPoint| [(p.x - o.x) as f64, (p.y - o.y) as f64];
        let square = |t| {
            let [x0, y0, x1, y1] = tile_square(t);
            [x0 - o.x, y0 - o.y, x1 - o.x, y1 - o.y].map(|v| v as f64)
        };
        let (mut boxes, mut segments) = (Vec::new(), Vec::new());
        for f in &input.features {
            for part in &f.parts {
                let pts: Vec<[f64; 2]> = part.points.iter().map(local).collect();
                if f.kind == "building" && f.geometry == Geometry::Area && part.outer {
                    boxes.push([bbox(&pts), square(part.tile)]);
                }
                if f.kind == "guard-rail" && f.geometry == Geometry::Line {
                    segments.extend(pts.windows(2).map(|w| [w[0], w[1]]));
                }
            }
        }
        let buildings = (Grid::of(4.0 * BUCKET, &boxes.iter().map(|b| b[0]).collect::<Vec<_>>()), boxes);
        let rails = (Grid::of(BUCKET, &segments.iter().map(|s| bbox(s)).collect::<Vec<_>>()), segments);
        Context { buildings, rails, water: WaterAreas::new(input), ways: OnceCell::new(), g, half, input }
    }

    /// Whether q lies in the paved band of a ground way but a path that the chain `own` does not hold.
    fn in_other(&self, q: [f64; 2], own: &[(u32, i8)], mpu: f64) -> bool {
        let (grid, chords, widest) = self.ways.get_or_init(|| {
            let mut chords: Vec<Chord> = Vec::new();
            for (w, way) in self.g.ways.iter().enumerate().filter(|(_, way)| way.level == Level::Ground) {
                let Some((_, e, .., false)) = self.half[w] else { continue };
                let samples = &self.g.samples[way.samples.start as usize..way.samples.end as usize];
                let band = |s: &[Sample]| e + s[0].widen_m.max(s[1].widen_m);
                chords.extend(
                    samples.windows(2).map(|s| ([s[0].pos, s[1].pos].map(|p| p.map(f64::from)), band(s), w as u32)),
                );
            }
            let widest = chords.iter().map(|c| c.1).fold(0.0, f64::max);
            (Grid::of(BUCKET, &chords.iter().map(|c| bbox(&c.0)).collect::<Vec<_>>()), chords, widest)
        });
        grid.any(q, widest / mpu, |k| {
            let ([a, b], band, w) = chords[k as usize];
            to_segment(q, a, b) * mpu < band && !own.iter().any(|&(x, _)| x == w)
        })
    }

    /// Whether q lies in a town, by the copies of the buildings in the tile that owns q: a tile holds each building
    /// once, and its buffer (`buffer_m` of the features spec) holds every building within `TOWN_M`.
    fn town(&self, q: [f64; 2], mpu: f64) -> bool {
        let (r, (grid, boxes)) = (TOWN_M / mpu, &self.buildings);
        let (mut found, mut n) = ([u32::MAX; TOWN_BUILDINGS], 0);
        grid.any(q, r, |k| {
            let [[x0, y0, x1, y1], [s0, t0, s1, t1]] = boxes[k as usize];
            let d = libm::hypot((x0 - q[0]).max(q[0] - x1).max(0.0), (y0 - q[1]).max(q[1] - y1).max(0.0));
            let owned = (s0..s1).contains(&q[0]) && (t0..t1).contains(&q[1]);
            if d <= r && owned && !found.contains(&k) {
                (found[n], n) = (k, n + 1);
            }
            n == TOWN_BUILDINGS
        })
    }

    fn mapped(&self, q: [f64; 2], mpu: f64) -> bool {
        let (r, (grid, segments)) = (MAPPED_M / mpu, &self.rails);
        grid.any(q, r, |k| to_segment(q, segments[k as usize][0], segments[k as usize][1]) <= r)
    }

    fn terrain(&self, q: [f64; 2]) -> Option<f64> {
        let o = self.input.key.origin();
        self.input.terrain.height(GlobalPoint { x: o.x + libm::round(q[0]) as i64, y: o.y + libm::round(q[1]) as i64 })
    }
}

/// A point of a chain: its place (frame units), its unit tangent in the chain's direction, its height, bank and
/// widening, the sides of its way with a sidewalk (1 its left, 2 its right), its stroke metres, whether it is a post
/// point, its way, the way's direction in the chain and its span.
#[derive(Clone, Copy)]
pub(super) struct Point {
    pub(super) pos: [f64; 2],
    pub(super) t: [f64; 2],
    pub(super) z: f64,
    bank: f64,
    widen: f64,
    walk: u8,
    pub(super) along: f64,
    post: bool,
    way: u32,
    dir: f64,
    pub(super) span: u32,
}

/// The points of way w in direction d: its graph samples and a post point at each `step` metres of stroke metres
/// between them; a sample within a metre of a post point gives way to it. The graph leaves out the spans that do not
/// meet its area, and posts stand only between the samples of one span or of two spans that meet.
pub(super) fn way_points(g: &WayGraph, w: u32, d: i8, step: f64, out: &mut Vec<Point>) {
    let way = &g.ways[w as usize];
    let part = &g.parts[way.part as usize];
    let samples = &g.samples[way.samples.start as usize..way.samples.end as usize];
    let o = g.cell.origin();
    let of = |s: &Sample| Point {
        pos: s.pos.map(f64::from),
        t: s.tangent,
        z: s.z_m,
        bank: s.bank,
        widen: s.widen_m,
        walk: s.walk,
        along: s.along_m,
        post: false,
        way: w,
        dir: f64::from(d),
        span: s.span,
    };
    let mut pts: Vec<Point> = Vec::new();
    for (s, n) in samples.iter().zip(samples.iter().skip(1).map(Some).chain([None])) {
        pts.push(of(s));
        let Some(n) = n.filter(|n| n.span <= s.span + 1) else { continue };
        let span = &part.spans[s.span as usize];
        let v = part.vertices[s.span as usize].pos;
        let sign = if part.backward { -1.0 } else { 1.0 };
        let (lo, hi) = (s.along_m.min(n.along_m), s.along_m.max(n.along_m));
        let mut posts: Vec<Point> = (libm::floor(lo / step) as i64 + 1..)
            .map(|k| k as f64 * step)
            .take_while(|&along| along < hi)
            .map(|along| {
                let p = curve_point(part, s.span as usize, u_at(span, (along - span.along0_m) * sign));
                let pos = [(v[0] - o.x) as f64 + p.d[0], (v[1] - o.y) as f64 + p.d[1]];
                Point { pos, t: p.tangent, z: p.z_m, bank: p.bank, widen: p.widen_m, along, post: true, ..of(s) }
            })
            .collect();
        if s.along_m > n.along_m {
            posts.reverse();
        }
        pts.extend(posts);
    }
    pts.dedup_by(|b, a| a.along == b.along);
    let n = pts.len();
    let near_post = |i: usize| {
        let post_at = |j: usize| pts[j].post && (pts[j].along - pts[i].along).abs() < 1.0;
        !pts[i].post && i > 0 && i + 1 < n && (post_at(i - 1) || post_at(i + 1))
    };
    let mut kept: Vec<Point> = (0..n).filter(|&i| !near_post(i)).map(|i| pts[i]).collect();
    if d < 0 {
        kept.reverse();
    }
    out.extend(kept.into_iter().map(|p| Point { t: p.t.map(|v| v * f64::from(d)), ..p }));
}

/// A way's place in an order that every cell gives it: its first and last vertex and station. Two ways that start at
/// one junction differ in their ends.
pub(super) fn way_key(g: &WayGraph, w: u32) -> ([i64; 2], u64, [i64; 2], u64) {
    let way = &g.ways[w as usize];
    let at = |s: &crate::graph::Station| g.parts[way.part as usize].vertices[s.span as usize].pos;
    (at(&way.from), way.from.u.to_bits(), at(&way.to), way.to.u.to_bits())
}

/// Whether the way is a ground road with samples.
fn ground(g: &WayGraph, w: u32) -> bool {
    let way = &g.ways[w as usize];
    way.family == Family::Road && way.level == Level::Ground && way.samples.len() >= 2
}

/// Whether the arm ends its way: at its way's start it points along it (+1), at its end back (−1).
pub(super) fn at_end(g: &WayGraph, a: &Arm) -> bool {
    a.at == if a.dir > 0 { g.ways[a.way as usize].from } else { g.ways[a.way as usize].to }
}

/// At a way's end (way, +1 its start, −1 its end): the way and the direction on, or how the chain ends.
type Next = Result<(u32, i8), End>;
/// Ground road ways through joints, each with its direction, and how the chain ends at its first and last way.
type Chain = (Vec<(u32, i8)>, [End; 2]);

/// The ground road ways in chains through the joints and the junctions' arms in `through`, each with its
/// direction, and how each chain ends at its first and its last way. A closed chain starts at its first way in
/// `way_key` order, so its two ends lie alike in every cell that holds all of it; one that leaves a cell's graph
/// is longer than 2·(`MARGIN_M` − 2·`RING_M`), as the cell places only rings within 2·`RING_M` of its square.
fn chains(g: &WayGraph, through: &[((u32, i8), Next)]) -> Vec<Chain> {
    let mut next: BTreeMap<(u32, i8), Next> = BTreeMap::new();
    for j in &g.joints {
        for (a, b) in [(&j.arms[0], &j.arms[1]), (&j.arms[1], &j.arms[0])].into_iter().filter(|(a, _)| at_end(g, a)) {
            let other = &g.ways[b.way as usize];
            let on = match (ground(g, b.way), other.family == Family::Road) {
                (true, _) => Ok((b.way, b.dir)),
                (false, true) if other.level != Level::Ground => Err(End::Flush),
                _ => Err(End::Stop),
            };
            next.insert((a.way, a.dir), on);
        }
    }
    let ends = g.junctions.iter().flat_map(|j| &j.arms).chain(g.ends.iter().map(|e| &e.arm));
    next.extend(ends.filter(|a| at_end(g, a)).map(|a| ((a.way, a.dir), Err(End::Stop))));
    next.extend(through.iter().copied());
    let mut seen = vec![false; g.ways.len()];
    let mut out = Vec::new();
    let mut order: Vec<u32> = (0..g.ways.len() as u32).filter(|&w| ground(g, w)).collect();
    order.sort_by_key(|&w| way_key(g, w));
    for w in order {
        if std::mem::replace(&mut seen[w as usize], true) {
            continue;
        }
        let mut chain = std::collections::VecDeque::from([(w, 1i8)]);
        let mut ends = [End::Open; 2];
        // Forward from the last way's exit, then back from the first way's entry.
        for back in [false, true] {
            loop {
                let (x, d) = if back { chain[0] } else { chain[chain.len() - 1] };
                match next.get(&(x, if back { d } else { -d })) {
                    Some(&Ok((y, yd))) if !seen[y as usize] => {
                        seen[y as usize] = true;
                        if back {
                            chain.push_front((y, -yd));
                        } else {
                            chain.push_back((y, yd));
                        }
                    }
                    Some(&Err(e)) => break ends[usize::from(!back)] = e,
                    _ => break,
                }
            }
        }
        out.push((chain.into_iter().collect(), ends));
    }
    out
}

/// The stretches where a rail must stand, from the rings that pass its test: a gap of `JOIN_M` or less closes, and
/// no stretch runs over a stop.
fn stretches(m: &[f64], stops: &[bool], passes: &[bool]) -> Vec<bool> {
    let mut out = vec![false; m.len()];
    let mut run: Option<(usize, usize)> = None;
    for i in 0..m.len() {
        let close = stops[i] || (passes[i] && run.is_some_and(|(_, last)| m[i] - m[last] > JOIN_M));
        if close {
            if let Some((f, last)) = run.take() {
                out[f..=last].fill(true);
            }
        }
        if passes[i] && !stops[i] {
            run = Some((run.map_or(i, |r| r.0), i));
        }
    }
    if let Some((f, last)) = run {
        out[f..=last].fill(true);
    }
    out
}

/// Per ring the metres to the nearest marked ring that no stop cuts it off from.
fn metres_to(m: &[f64], stops: &[bool], marks: &[bool]) -> Vec<f64> {
    let n = m.len();
    let mut out = vec![f64::INFINITY; n];
    for order in [false, true] {
        let mut from = None;
        for k in 0..n {
            let i = if order { n - 1 - k } else { k };
            if stops[i] {
                from = None;
            } else if marks[i] {
                from = Some(m[i]);
            }
            out[i] = out[i].min(from.map_or(f64::INFINITY, |f: f64| (m[i] - f).abs()));
        }
    }
    out
}

/// Takes away a stretch of `shares` shorter than `least` metres from its first to its last ring, but one at an open
/// end of the chain, which may go on past the graph.
fn without_stubs(shares: &mut [f64], m: &[f64], least: f64, ends: [End; 2]) {
    let n = shares.len();
    let mut from = None;
    for j in 0..=n {
        match (j < n && shares[j] > 0.0, from) {
            (true, None) => from = Some(j),
            (false, Some(f)) => {
                let open = (f == 0 && ends[0] == End::Open) || (j == n && ends[1] == End::Open);
                if !open && m[j - 1] - m[f] < least {
                    shares[f..j].fill(0.0);
                }
                from = None;
            }
            _ => {}
        }
    }
}

/// Per ring its share by the stretch rules, from its stroke metres, need and stops. A level change at an end of the
/// chain passes as a need does where a need lies within `JOIN_M` of it, as the deck's parapet or the portal carries the
/// rail on: a rail that reaches it runs on full and ends square there. Also the metres to the nearest stop.
fn shares(m: &[f64], need: &[bool], stops: &[bool], ends: [End; 2]) -> (Vec<f64>, Vec<f64>) {
    let n = m.len();
    let to_need = metres_to(m, stops, need);
    let mut passes = need.to_vec();
    passes[0] |= ends[0] == End::Flush && to_need[0] <= JOIN_M;
    passes[n - 1] |= ends[1] == End::Flush && to_need[n - 1] <= JOIN_M;
    let to_rail = metres_to(m, stops, &stretches(m, stops, &passes));
    let to_stop = metres_to(m, &vec![false; n], stops);
    let smooth = |t: f64| t.clamp(0.0, 1.0) * t.clamp(0.0, 1.0) * (3.0 - 2.0 * t.clamp(0.0, 1.0));
    let mut out: Vec<f64> = (0..n).map(|i| smooth(((LEAD_M + RAMP_M - to_rail[i]).min(to_stop[i])) / RAMP_M)).collect();
    without_stubs(&mut out, m, 2.0 * RAMP_M, ends);
    (out, to_stop)
}

/// `f` of each ring.
fn flat(n: usize, f: impl Fn(usize) -> bool) -> Vec<bool> {
    (0..n).map(f).collect()
}

/// A zone where nothing stands: the junction, how far along its arm, the arm's way and unit heading, and the side
/// of the arm it stops: a ring's side stops where its normal out has a positive dot with it.
type Zone = ([f64; 2], f64, u32, [f64; 2], [f64; 2]);

/// The guard rails and delineators about a cell: see the module.
pub fn place(g: &WayGraph, input: &CellInput, rules: &Rules) -> Edges {
    let origin_y = input.key.origin().y as f64;
    let mpu_at = |q: [f64; 2]| metres_per_unit_at(origin_y + q[1]);
    let change = |w: u32| g.ways[w as usize].family == Family::Road && g.ways[w as usize].level != Level::Ground;
    let info: Vec<Option<Info>> = (g.ways.iter())
        .map(|way| {
            let f = &input.features[g.parts[way.part as usize].feature.0 as usize];
            let s = (way.family != Family::Water).then(|| rules.sections.way(&f.kind, &f.tags, false))?;
            let railed = way.family == Family::Road && RAILED.contains(&s.class.trim_end_matches("_link"));
            Some((railed, s.half_m + s.shoulder_m, s.half_m + s.widen_m, s.corner_radius_m, s.path))
        })
        .collect();
    // The zones: on each side of a junction's arm, up to where the round of the corner toward the neighbour arm on
    // that side leaves the arm's carriageway edge, as the face plan rounds it (`faces::points`) along at most
    // `extent_m`: past the point where the two edges cross, by the round's tangent length. An arm and its most nearly
    // opposite arm, where each is the other's, run on through the junction as through a joint.
    let extent = rules.plan.extent_m;
    let mut zones: Vec<Zone> = Vec::new();
    let mut through = Vec::new();
    for j in g.junctions.iter().filter(|j| j.network == Network::Way && j.arms.len() > 2) {
        let p = j.pos.map(f64::from);
        let carriage = |a: &Arm| info[a.way as usize].map_or((0.0, 0.0), |i| (i.2, i.3));
        let opposite = |k: usize| {
            let cos = |c: usize| libm::cos(j.arms[c].angle - j.arms[k].angle);
            (0..j.arms.len()).filter(|&c| c != k).min_by(|&a, &b| cos(a).total_cmp(&cos(b))).expect("three arms")
        };
        for (k, a) in j.arms.iter().enumerate() {
            if opposite(opposite(k)) == k && at_end(g, a) && ground(g, a.way) {
                let b = &j.arms[opposite(k)];
                let end = if change(b.way) { End::Flush } else { End::Stop };
                through.push(((a.way, a.dir), (ground(g, b.way) && at_end(g, b)).then_some((b.way, b.dir)).ok_or(end)));
            }
            let (ha, ra) = carriage(a);
            for turn in [1.0, -1.0] {
                // The neighbour arm on this side, turned θ from this one toward that side.
                let ((hc, rc), th) = (0..j.arms.len())
                    .filter(|&c| c != k)
                    .map(|c| (carriage(&j.arms[c]), (turn * (j.arms[c].angle - a.angle)).rem_euclid(TAU)))
                    .min_by(|x, y| x.1.total_cmp(&y.1))
                    .expect("three arms");
                let (sin, cos) = (libm::sin(th), libm::cos(th));
                let crossed = th < PI && ha + hc * cos >= 0.0;
                let foot = if crossed { (hc + ha * cos) / sin + ra.min(rc) / libm::tan(th / 2.0) } else { 0.0 };
                let side = [-turn * a.heading[1], turn * a.heading[0]];
                zones.push((p, foot.clamp(0.0, extent) / mpu_at(p), a.way, a.heading, side));
            }
        }
    }
    let in_zones =
        Grid::of(BUCKET, &zones.iter().map(|&(q, r, ..)| [q[0] - r, q[1] - r, q[0] + r, q[1] + r]).collect::<Vec<_>>());
    // A zone stops both rings of a chord whose span along the zone's arm meets the zone's, so a zone narrower than
    // the rings' spacing stops the rings about it.
    let in_zone = |p: &Point, n: &Point, out: [f64; 2]| {
        in_zones.any(add(p.pos, sub(n.pos, p.pos), 0.5), dist(p.pos, n.pos) / 2.0, |k| {
            let (q, r, way, h, side) = zones[k as usize];
            let (a, b) = (dot(sub(p.pos, q), h), dot(sub(n.pos, q), h));
            (way == p.way || way == n.way) && a.max(b) >= 0.0 && a.min(b) < r && dot(out, side) > 0.0
        })
    };
    let c = CELL_UNITS as f64;
    // A ring this near the cell square may own a piece in it; `past` widens the test for a chain's point by the metres
    // from it to its rings.
    let near_cell = |q: [f64; 2], mpu: f64, past: f64| {
        let r = (2.0 * RING_M + past) / mpu;
        q[0] > -r && q[1] > -r && q[0] < c + r && q[1] < c + r
    };
    let mapped_any = input.features.iter().any(|f| f.kind == "guard-rail");
    let railed = |w: u32| info[w as usize].is_some_and(|i| i.0);
    let mut ctx: Option<Context> = None;
    let mut out = Edges::default();
    for (chain, ends) in chains(g, &through) {
        if !mapped_any && !chain.iter().any(|&(w, _)| railed(w)) {
            continue;
        }
        let mut pts = Vec::new();
        for &(w, d) in &chain {
            way_points(g, w, d, RING_M, &mut pts);
        }
        // Of two points at one place (a joint), the one first in `way_key` order stays, in either direction.
        let key = |p: &Point| (way_key(g, p.way), p.post, p.along.to_bits());
        pts.dedup_by(|b, a| (dist(a.pos, b.pos) < 1.0).then(|| *a = std::cmp::min_by_key(*a, *b, key)).is_some());
        // The chain ends past the graph where the graph leaves out a span.
        let cuts: Vec<usize> = (1..pts.len())
            .filter(|&i| pts[i].way == pts[i - 1].way && pts[i].span.abs_diff(pts[i - 1].span) > 1)
            .collect();
        let bounds = [0].into_iter().chain(cuts.iter().copied()).zip(cuts.iter().copied().chain([pts.len()]));
        for (from, to) in bounds {
            let ends = [if from == 0 { ends[0] } else { End::Open }, if to == pts.len() { ends[1] } else { End::Open }];
            let pts = &pts[from..to];
            let n = pts.len();
            let mpu: Vec<f64> = pts.iter().map(|p| mpu_at(p.pos)).collect();
            let edge_m = |i: usize| info[pts[i].way as usize].map_or(0.0, |x| x.1) + pts[i].widen;
            let railed_at = |i: usize| railed(pts[i].way);
            if n < 2 || !(0..n).any(|i| near_cell(pts[i].pos, mpu[i], edge_m(i))) {
                continue;
            }
            // Stroke metres in whole 1/1024 m, each step at the mean scale of its two rings: their sums and
            // differences are exact and alike in either direction, so two cells decide each threshold alike.
            let mut m = vec![0.0; n];
            for i in 1..n {
                let step = dist(pts[i].pos, pts[i - 1].pos) * (mpu[i] + mpu[i - 1]) / 2.0;
                m[i] = m[i - 1] + libm::round(step * 1024.0) / 1024.0;
            }
            // Per ring in a bend, the signed turn of the line from the first ring `BEND_M` before it to the first
            // `BEND_M` past it, or to the end of its run of one kind, railed or not, so that a road's bend is its own:
            // positive where it turns right, so that the chain's left is the bend's outside. Each ring's step is whole
            // 1/65536 rad, so the sum is exact and alike in either direction of the chain.
            let bends: Vec<Option<f64>> = (0..n)
                .map(|i| {
                    let same = |k: usize| railed_at(k) == railed_at(i);
                    let lo = (0..=i).rev().find(|&k| m[i] - m[k] >= BEND_M || k == 0 || !same(k - 1)).unwrap_or(0);
                    let hi = (i..n).find(|&k| m[k] - m[i] >= BEND_M || k + 1 == n || !same(k + 1)).unwrap_or(n - 1);
                    let step = |k: usize| {
                        let (a, b) = (pts[k].t, pts[k + 1].t);
                        libm::round(libm::atan2(a[0] * b[1] - a[1] * b[0], dot(a, b)) * 65536.0)
                    };
                    let turn = (lo..hi).map(step).sum::<f64>() / 65536.0;
                    (libm::fabs(turn) > BEND_RAD).then_some(turn)
                })
                .collect();
            let ctx = &*ctx.get_or_insert_with(|| Context::new(input, g, &info));
            for side in [1.0, -1.0] {
                // Per ring its point on the shoulder's outer edge, the normal out (the chain's left, as the frame's y
                // points south, then this side's) and its paved half-width.
                let rings: Vec<([f64; 2], [f64; 2], f64)> = (0..n)
                    .map(|i| {
                        let nrm = [side * pts[i].t[1], -side * pts[i].t[0]];
                        (add(pts[i].pos, nrm, edge_m(i) / mpu[i]), nrm, edge_m(i))
                    })
                    .collect();
                let mapped = flat(n, |i| ctx.mapped(rings[i].0, mpu[i]));
                let falls = |i: usize| {
                    // The bank lifts the way's left: this side is its left where it is the chain's left along the way.
                    let z = pts[i].z + pts[i].bank * side * pts[i].dir * rings[i].2;
                    let bar = if bends[i].is_some_and(|turn| side * turn > 0.0) { BEND_BAR } else { 1.0 };
                    FALL_AT_M.iter().any(|&d| {
                        let t = ctx.terrain(add(rings[i].0, rings[i].1, d / mpu[i]));
                        t.is_some_and(|t| z - t >= bar * FALL_M.max(STEEP * d))
                    })
                };
                let water = |i: usize| ctx.water.holds(add(rings[i].0, rings[i].1, WATER_OUT_M / mpu[i]));
                let danger = flat(n, |i| railed_at(i) && (water(i) || falls(i)));
                let may = metres_to(&m, &vec![false; n], &flat(n, |i| mapped[i] || danger[i]));
                let fold = |j: usize| dot(sub(rings[j + 1].0, rings[j].0), add(pts[j].t, pts[j + 1].t, 1.0)) <= 0.0;
                // The rings where a delineator may stand: on its step, near the cell and outside towns.
                let deli = flat(n, |i| {
                    let on = |step: f64| libm::fmod(pts[i].along, step) == 0.0;
                    railed_at(i)
                        && (on(STEP_M) || (on(BEND_STEP_M) && bends[i].is_some()))
                        && near_cell(rings[i].0, mpu[i], 0.0)
                        && !ctx.town(rings[i].0, mpu[i])
                });
                // A stop changes a share only within `JOIN_M` of a ring where a rail may stand, and a delineator only
                // within `CLEAR_M` of it, so the band and the town tests run only there; the town test `BREAK_M` and a
                // ring's step farther, so that a town that reaches `CLEAR_M` has its length.
                let to_deli = metres_to(&m, &vec![false; n], &deli);
                let clears = |i: usize, past: f64| may[i] <= JOIN_M || to_deli[i] < CLEAR_M + past;
                let town = flat(n, |i| railed_at(i) && clears(i, BREAK_M + RING_M) && ctx.town(rings[i].0, mpu[i]));
                let mut towns: Vec<f64> = town.iter().map(|&t| f64::from(u8::from(t))).collect();
                without_stubs(&mut towns, &m, BREAK_M, ends);
                let need = flat(n, |i| mapped[i] || (danger[i] && towns[i] == 0.0));
                let stops = flat(n, |i| {
                    let bit = if side * pts[i].dir > 0.0 { 1 } else { 2 };
                    let front = add(rings[i].0, rings[i].1, -BEAM_FRONT_M / mpu[i]);
                    // Both rings of a chord between a railed way and another, but where a mapped guard rail stands.
                    let class = [i.wrapping_sub(1), i + 1].iter().any(|&j| j < n && railed_at(j) != railed_at(i));
                    (i == 0 && ends[0] == End::Stop)
                        || (i + 1 == n && ends[1] == End::Stop)
                        || (class && !mapped[i])
                        || (i > 0 && in_zone(&pts[i], &pts[i - 1], rings[i].1))
                        || (i + 1 < n && in_zone(&pts[i], &pts[i + 1], rings[i].1))
                        || pts[i].walk & bit != 0
                        || (towns[i] > 0.0 && !mapped[i])
                        || (i > 0 && fold(i - 1))
                        || (i + 1 < n && fold(i))
                        || (clears(i, 0.0) && ctx.in_other(front, &chain, mpu[i]))
                });
                let (share, to_stop) = shares(&m, &need, &stops, ends);
                let ring = |i: usize| Ring {
                    edge: rings[i].0,
                    out: rings[i].1,
                    along: pts[i].t,
                    mpu: mpu[i],
                    share: share[i],
                };
                // Runs: the rings with a share and the sunk ring on each side; one sunk ring between two runs joins
                // them.
                let mut i = 0;
                while let Some(f) = (i..n).find(|&k| share[k] > 0.0) {
                    let sunk = |k: usize| share.get(k).is_none_or(|&v| v <= 0.0);
                    let j = (f..n).find(|&k| sunk(k + 1) && sunk(k + 2)).expect("the last ring ends a run");
                    let (lo, hi) = (f.saturating_sub(1), (j + 1).min(n - 1));
                    let run: Vec<Ring> = (lo..=hi).map(ring).collect();
                    if run.iter().any(|r| near_cell(r.edge, r.mpu, 0.0)) {
                        out.rails.push(run);
                        // A post at each `POST_M` of its way's stroke metres between two rings of one way, where
                        // the beam stands: its point and normal out of the road are theirs, mixed from the ring of
                        // fewer stroke metres, and a chord holds the marks from its first to before its last, so
                        // either direction of the chain gives the same posts.
                        let posts_on = |k: usize| {
                            (lo..hi).contains(&k) && pts[k].way == pts[k + 1].way && pts[k].along != pts[k + 1].along
                        };
                        let mix = |p: [f64; 2], q: [f64; 2], u: f64| {
                            [p[0] * (1.0 - u) + q[0] * u, p[1] * (1.0 - u) + q[1] * u]
                        };
                        for k in (lo..hi).filter(|&k| posts_on(k)) {
                            let (a, b) = if pts[k].along < pts[k + 1].along { (k, k + 1) } else { (k + 1, k) };
                            let (x, y) = (pts[a].along, pts[b].along);
                            // The chord past b, which holds b's mark where it runs on along the way.
                            let past = if b > a { b } else { b.wrapping_sub(1) };
                            let marks = (libm::ceil(x / POST_M) as i64..).map(|v| v as f64 * POST_M);
                            for mark in marks.take_while(|&v| v < y || (v == y && !posts_on(past))) {
                                let u = (mark - x) / (y - x);
                                let share = share[a] * (1.0 - u) + share[b] * u;
                                if share > 0.0 {
                                    let (edge, nrm) = (mix(rings[a].0, rings[b].0, u), mix(rings[a].1, rings[b].1, u));
                                    let nrm = nrm.map(|v| v / libm::hypot(nrm[0], nrm[1]));
                                    let along = [-nrm[1], nrm[0]];
                                    out.posts.push(Ring { edge, out: nrm, along, mpu: mpu_at(edge), share });
                                }
                            }
                        }
                    }
                    i = j + 1;
                }
                // Delineators where no rail stands and clear of every stop.
                for i in (0..n).filter(|&i| deli[i] && to_stop[i] >= CLEAR_M) {
                    if share[i.saturating_sub(1)..(i + 2).min(n)].iter().all(|&v| v <= 0.0) {
                        out.delineators.push(ring(i));
                    }
                }
            }
        }
    }
    out
}

/// A point of a beam face: its place, its share of the way from the segment's first ring and its height in the
/// beam's section.
type Vertex = ([f64; 2], [f64; 2]);

/// A convex plan cut by the cell square. A cut point is set exactly on its cell line, and reckoned from the edge's
/// two ends in a fixed order, so two segments that share an edge, and two cells, cut it alike.
fn clip_square(mut poly: Vec<Vertex>) -> Vec<Vertex> {
    let c = CELL_UNITS as f64;
    for (axis, bound, low) in [(0, 0.0, false), (0, c, true), (1, 0.0, false), (1, c, true)] {
        let inside = |v: &Vertex| if low { v.0[axis] <= bound } else { v.0[axis] >= bound };
        let mut out = Vec::new();
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            if inside(&a) {
                out.push(a);
            }
            if inside(&a) != inside(&b) {
                let (p, r) = if a.0 < b.0 { (a, b) } else { (b, a) };
                let f = (bound - p.0[axis]) / (r.0[axis] - p.0[axis]);
                let mut q = add(p.0, sub(r.0, p.0), f);
                q[axis] = bound;
                out.push((q, add(p.1, sub(r.1, p.1), f)));
            }
        }
        poly = out;
    }
    poly
}

fn rounded(q: [f64; 2]) -> P {
    q.map(|v| libm::round(v) as i32)
}

/// Whether a face of points (plan, metres up) turns counter-clockwise seen from `out` (east, north, up): by its
/// normal (Newell's), in metres.
fn faces(pts: &[Vertex], mpu: f64, out: [f64; 3]) -> bool {
    let r = |v: &Vertex| [v.0[0] * mpu, -v.0[1] * mpu, v.1[1]];
    let mut n = [0.0; 3];
    for (a, b) in pts.iter().map(r).zip(pts.iter().cycle().skip(1).map(r)) {
        n = [
            n[0] + (a[1] - b[1]) * (a[2] + b[2]),
            n[1] + (a[2] - b[2]) * (a[0] + b[0]),
            n[2] + (a[0] - b[0]) * (a[1] + b[1]),
        ];
    }
    n[0] * out[0] + n[1] * out[1] + n[2] * out[2] > 0.0
}

/// The solids of a cell's guard rails and delineators in its storey mesh, each corner on the label that the block
/// finds at its point; a piece whose point finds none is left out. A beam is swept from its section between each two
/// rings and closed at its run's ends; it is cut on the cell lines and stays open there, and so is a post or a
/// delineator, whose corners take the label at its middle where the cell holds it.
pub(super) fn solids(b: &mut Build, edges: &Edges, words: &[u32]) {
    let c = CELL_UNITS as f64;
    let sunk = |share: f64| -SINK_M * (1.0 - share);
    // The section turns counter-clockwise in (in, up) where this is positive.
    let turn: f64 = (0..BEAM.len())
        .map(|k| BEAM[k][0] * BEAM[(k + 1) % BEAM.len()][1] - BEAM[(k + 1) % BEAM.len()][0] * BEAM[k][1])
        .sum();
    let east_north = |v: [f64; 2]| [v[0], -v[1], 0.0];
    let at = |r: &Ring, d: f64, a: f64| add(add(r.edge, r.out, -d / r.mpu), r.along, a / r.mpu);
    // A prism at ring r, its middle `d` in from the edge and its plan about that (in, along), cut by the cell square:
    // through the offsets of `up`, on the label at its middle, or where a neighbour holds that, at its first point.
    let boxed = |b: &mut Build, part: usize, r: &Ring, d: f64, plan: &[[f64; 2]], up: &[f64]| {
        let mid = at(r, d, 0.0);
        let o = rounded(mid);
        let ring = clip(o, &plan.iter().map(|&[x, y]| sub(at(r, d + x, y), o.map(f64::from))).collect::<Vec<_>>());
        let inside = mid.iter().all(|v| (0.0..=c).contains(v));
        if let Some(label) = ring.first().and_then(|&p| find(words, (if inside { o } else { p }).map(f64::from))) {
            prism(b, part, &ring, &up.iter().map(|&u| (label, u)).collect::<Vec<_>>());
        }
    };
    for run in &edges.rails {
        for (k, w) in run.windows(2).enumerate() {
            let (ra, rb) = (&w[0], &w[1]);
            let mut faces_of: Vec<(Vec<Vertex>, [f64; 3])> = Vec::new();
            for e in 0..BEAM.len() {
                let (p, q) = (BEAM[e], BEAM[(e + 1) % BEAM.len()]);
                // Out of the beam: (Δup, −Δin) in a counter-clockwise section, and in points against `out`.
                let (n_in, n_up) = (turn.signum() * (q[1] - p[1]), -turn.signum() * (q[0] - p[0]));
                let o = east_north(ra.out);
                let strip = vec![(at(ra, p[0], 0.0), [0.0, p[1]]), (at(rb, p[0], 0.0), [1.0, p[1]])];
                let strip = [strip, vec![(at(rb, q[0], 0.0), [1.0, q[1]]), (at(ra, q[0], 0.0), [0.0, q[1]])]].concat();
                faces_of.push((strip, [-n_in * o[0], -n_in * o[1], n_up]));
            }
            // The section closes the run: at its first ring facing back along it, at its last facing on.
            for (r, t, _) in [(ra, 0.0, k == 0), (rb, 1.0, k + 2 == run.len())].into_iter().filter(|e| e.2) {
                let out = east_north(r.along).map(|v| v * (2.0 * t - 1.0));
                faces_of.push((BEAM.iter().map(|p| (at(r, p[0], 0.0), [t, p[1]])).collect(), out));
            }
            let mut polys = Vec::new();
            for (mut f, out) in faces_of {
                if !faces(&f, ra.mpu, out) {
                    f.reverse();
                }
                let f = clip_square(f);
                let ring: Vec<P> = f.iter().map(|v| rounded(v.0)).collect();
                let s = |v: &Vertex| v.1[1] + sunk(ra.share * (1.0 - v.1[0]) + rb.share * v.1[0]);
                polys.push(
                    ring.iter().zip(&f).map(|(&p, v)| (p, find(words, p.map(f64::from)), s(v))).collect::<Vec<_>>(),
                );
            }
            if polys.iter().flatten().all(|c| c.1.is_some()) {
                for poly in polys.iter().filter(|p| p.len() >= 3) {
                    fan(b, RAIL, &poly.iter().map(|&(p, l, off)| (p, l.expect("labelled"), off)).collect::<Vec<_>>());
                }
            }
        }
    }
    for r in &edges.posts {
        boxed(b, RAIL, r, POST_IN_M, &POST_PLAN_M, &POST_UP_M.map(|up| up + sunk(r.share)));
    }
    for r in &edges.delineators {
        boxed(b, DELINEATOR, r, DELI_IN_M, &DELI_PLAN_M, &DELI_UP_M);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rings every 2 m over `len` metres, with need where `need(m)` holds and stops where `stop(m)` holds.
    fn chain(len: f64, need: impl Fn(f64) -> bool, stop: impl Fn(f64) -> bool, ends: [End; 2]) -> (Vec<f64>, Vec<f64>) {
        let m: Vec<f64> = (0..=(len / 2.0) as usize).map(|i| 2.0 * i as f64).collect();
        let (need, stops): (Vec<bool>, Vec<bool>) = m.iter().map(|&x| (need(x), stop(x))).unzip();
        let s = shares(&m, &need, &stops, ends).0;
        (m, s)
    }

    fn at(m: &[f64], s: &[f64], x: f64) -> f64 {
        s[m.iter().position(|&v| v == x).unwrap()]
    }

    const OPEN: [End; 2] = [End::Open; 2];

    #[test]
    fn a_need_stands_full_with_its_lead_then_ramps_down() {
        let (m, s) = chain(200.0, |x| (80.0..=120.0).contains(&x), |_| false, OPEN);
        assert_eq!(at(&m, &s, 100.0), 1.0);
        assert_eq!(at(&m, &s, 124.0), 1.0, "the lead");
        assert!(at(&m, &s, 128.0) > 0.0 && at(&m, &s, 128.0) < 1.0, "the ramp");
        assert_eq!(at(&m, &s, 130.0), 0.0);
        assert_eq!(at(&m, &s, 70.0), 0.0);
    }

    #[test]
    fn a_short_gap_joins_and_a_long_one_breaks() {
        let (m, s) = chain(300.0, |x| (50.0..=80.0).contains(&x) || (100.0..=130.0).contains(&x), |_| false, OPEN);
        assert_eq!(at(&m, &s, 90.0), 1.0, "a gap of 20 m closes");
        let (m, s) = chain(300.0, |x| (50.0..=80.0).contains(&x) || (120.0..=150.0).contains(&x), |_| false, OPEN);
        assert_eq!(at(&m, &s, 100.0), 0.0, "a gap of 40 m keeps its break");
    }

    #[test]
    fn a_junction_stop_sinks_the_rail_before_it() {
        let (m, s) = chain(200.0, |x| (40.0..=160.0).contains(&x), |x| (96.0..=104.0).contains(&x), OPEN);
        assert_eq!(at(&m, &s, 100.0), 0.0);
        assert_eq!(at(&m, &s, 96.0), 0.0);
        assert!(at(&m, &s, 94.0) < 1.0 && at(&m, &s, 94.0) > 0.0, "it ramps over RAMP_M");
        assert_eq!(at(&m, &s, 90.0), 1.0);
    }

    #[test]
    fn a_rail_runs_on_to_a_deck_end_and_none_starts_at_one() {
        let (_, s) = chain(2.0, |_| false, |_| false, [End::Flush; 2]);
        assert_eq!(s, [0.0, 0.0], "a stub between two level changes");
        let (_, s) = chain(100.0, |x| x <= 80.0, |_| false, [End::Open, End::Flush]);
        assert!(s[s.len() - 4..].iter().all(|&v| v == 1.0), "full to the end line, 20 m past the last need");
        let (_, s) = chain(100.0, |x| x <= 40.0, |_| false, [End::Open, End::Flush]);
        assert_eq!(s[s.len() - 1], 0.0, "60 m past the last need, the deck end starts no rail");
        let (_, s) = chain(100.0, |x| x >= 98.0, |x| x == 96.0, OPEN);
        assert!(s[s.len() - 1] > 0.0, "a short stretch at an open end stays: the chain may go on past the graph");
    }

    #[test]
    fn a_stop_just_before_a_deck_end_leaves_no_stub() {
        let (_, s) = chain(100.0, |x| x >= 98.0, |x| x == 96.0, [End::Open, End::Flush]);
        assert_eq!(s[s.len() - 1], 0.0);
    }

    #[test]
    fn a_chain_gives_the_same_shares_in_either_direction() {
        let m = [0.0, 1.5, 5.5, 9.5, 11.0, 13.0, 17.0, 19.0, 23.0, 27.0];
        let (need, stops): (Vec<bool>, Vec<bool>) = m.iter().map(|&x| (x <= 1.5, x == 17.0)).unzip();
        let back = |v: &[bool]| v.iter().rev().copied().collect::<Vec<bool>>();
        let mut forward = shares(&m, &need, &stops, [End::Flush, End::Open]).0;
        let m_back: Vec<f64> = m.iter().rev().map(|x| 27.0 - x).collect();
        forward.reverse();
        assert_eq!(forward, shares(&m_back, &back(&need), &back(&stops), [End::Open, End::Flush]).0);
    }

    #[test]
    fn water_beside_a_level_road_needs_a_rail_on_its_side() {
        use crate::faces::tests::{area, cell, input_of, main_road, plane};
        let mut input = input_of(cell(), &[main_road(&[[-150.0, 0.0], [150.0, 0.0]])]);
        input.terrain = plane(cell(), &|_, _| 500.0);
        let rails = |input: &CellInput| {
            let g = crate::graph::build(cell(), input, &Rules::embedded().sections);
            let e = place(&g, input, Rules::embedded());
            e.rails.iter().flatten().filter(|r| r.share == 1.0).map(|r| r.out[1].signum()).collect::<Vec<f64>>()
        };
        assert!(rails(&input).is_empty(), "no drop, no water");
        // A lake from 5 m south of the road's middle: the tertiary's edge lies 3.4 m out, its point 4 m past that.
        input.features.push(area("lake", &[[-60.0, 5.0], [60.0, 5.0], [60.0, 80.0], [-60.0, 80.0]]));
        let sides = rails(&input);
        assert!(!sides.is_empty() && sides.iter().all(|&s| s > 0.0), "a rail on the lake's side only: {sides:?}");
    }

    /// The rails of a cell about `lines` on the terrain `z` (metres east and south of the centre), each ring with
    /// its edge in metres east and south of the centre.
    fn rails_on(lines: &[crate::faces::tests::Line], z: &dyn Fn(f64, f64) -> f64) -> Vec<([f64; 2], Ring)> {
        use crate::faces::tests::{cell, input_of, mpu, plane};
        let mut input = input_of(cell(), lines);
        input.terrain = plane(cell(), z);
        let g = crate::graph::build(cell(), &input, &Rules::embedded().sections);
        let half = (CELL_UNITS / 2) as f64;
        let e = place(&g, &input, Rules::embedded());
        e.rails.into_iter().flatten().map(|r| (r.edge.map(|v| (v - half) * mpu()), r)).collect()
    }

    #[test]
    fn a_rail_stands_where_the_ground_falls_high_and_steep() {
        use crate::faces::tests::main_road;
        // The road at 500 m runs east. North of it lies a gentle fill: the ground 2 m under it. South of it the ground
        // falls from 3 m out, at 30 % west of x = 0 and at 80 % east of it.
        let road = main_road(&[[-150.0, 0.0], [150.0, 0.0]]);
        let rails = rails_on(&[road], &|x, y| match (y < 0.0, x < 0.0) {
            (true, _) => 498.0,
            (false, gentle) => 500.0 - if gentle { 0.3 } else { 0.8 } * (y - 3.0).max(0.0),
        });
        let standing: Vec<[f64; 2]> = rails.iter().filter(|r| r.1.share > 0.0).map(|r| r.0).collect();
        assert!(standing.iter().all(|p| p[1] > 0.0 && p[0] > -20.0), "{standing:?}");
        assert!(rails.iter().any(|r| r.1.share == 1.0 && (20.0..100.0).contains(&r.0[0])));
    }

    #[test]
    fn the_outside_of_a_bend_takes_a_rail_at_a_lower_bar() {
        use crate::faces::tests::main_road;
        // East, then a quarter circle of 40 m about (-40, 40) to the south: on a fill of 2 m all along.
        let arc = (0..=9)
            .map(|k| f64::from(k) * PI / 18.0)
            .map(|a| [-40.0 + 40.0 * libm::sin(a), 40.0 - 40.0 * libm::cos(a)]);
        let points: Vec<[f64; 2]> = [[-150.0, 0.0]].into_iter().chain(arc).chain([[0.0, 150.0]]).collect();
        let rails = rails_on(&[main_road(&points)], &|_, _| 498.0);
        let standing: Vec<&([f64; 2], Ring)> = rails.iter().filter(|r| r.1.share > 0.0).collect();
        // Each standing ring faces away from the bend's centre, near the bend.
        let away =
            |(p, r): &&([f64; 2], Ring)| dot(r.out, [p[0] + 40.0, p[1] - 40.0]) > 0.0 && p[0] > -80.0 && p[1] < 80.0;
        assert!(!standing.is_empty() && standing.iter().all(away), "{standing:?}");
    }

    #[test]
    fn no_rail_runs_from_a_road_onto_a_track() {
        use crate::faces::tests::{main_road, track};
        // The road meets a track at x = 0, and the ground falls steeply south of both.
        let ways = [main_road(&[[-150.0, 0.0], [0.0, 0.0]]), track(&[[0.0, 0.0], [150.0, 0.0]])];
        let rails = rails_on(&ways, &|_, y| 500.0 - 0.8 * (y - 3.0).max(0.0));
        assert!(rails.iter().all(|r| r.1.share == 0.0 || r.0[0] < 0.0));
        assert!(rails.iter().any(|r| r.1.share == 1.0 && r.0[0] < -20.0));
    }

    #[test]
    fn a_mapped_rail_runs_on_across_a_change_of_class() {
        use crate::faces::tests::{line, main_road, road};
        // The road goes on as a residential road at x = 0 on level ground, and a mapped guard rail runs along its south
        // edge across the change.
        let rail = line("guard-rail", &[], &[[-60.0, 3.5], [60.0, 3.5]]);
        let ways = [main_road(&[[-150.0, 0.0], [0.0, 0.0]]), road(&[[0.0, 0.0], [150.0, 0.0]]), rail];
        let rails = rails_on(&ways, &|_, _| 500.0);
        let near: Vec<f64> =
            rails.iter().filter(|r| r.1.out[1] > 0.0 && r.0[0].abs() < 20.0).map(|r| r.1.share).collect();
        assert!(!near.is_empty() && near.iter().all(|&s| s == 1.0), "{near:?}");
    }

    #[test]
    fn a_path_across_the_road_between_two_rings_stops_the_rail_about_it() {
        use crate::faces::tests::{at, cell, input_of, line, main_road, mpu, plane};
        // Rings stand at x = −2 and 2 m; the junction's own sample lies 0.7 m from the second and gives way to it. The
        // path crosses at 80°: its corner on the obtuse side ends before that ring, on the acute side after the other.
        let road = main_road(&[[-150.0, 0.0], [1.3, 0.0], [150.0, 0.0]]);
        let path = line("path", &[("highway", "footway")], &[[8.25, -39.39], [1.3, 0.0], [-5.65, 39.39]]);
        let mut input = input_of(cell(), &[road, path]);
        input.terrain = plane(cell(), &|_, _| 496.0);
        let g = crate::graph::build(cell(), &input, &Rules::embedded().sections);
        let e = place(&g, &input, Rules::embedded());
        let o = cell().origin();
        let x = |r: &Ring| (o.x as f64 + r.edge[0] - at([1.3, 0.0]).x as f64) * mpu();
        assert!(e.rails.iter().flatten().any(|r| r.share == 1.0), "the drop needs a rail");
        let near: Vec<f64> = e.rails.iter().flatten().filter(|r| x(r).abs() < 3.0).map(|r| r.share).collect();
        assert!(near.iter().all(|&s| s == 0.0), "{near:?}");
    }

    #[test]
    fn a_cell_line_cuts_a_beam_exactly_on_it_and_alike_from_both_sides() {
        let c = CELL_UNITS as f64;
        let v = |q: [f64; 2], t: f64| (q, [t, 0.0]);
        let quad =
            |x0: f64, x1: f64| vec![v([x0, 100.0], 0.0), v([x1, 117.0], 1.0), v([x1, 130.0], 1.0), v([x0, 113.0], 0.0)];
        let cut = clip_square(quad(c - 300.0, c + 500.0));
        let on_line: Vec<Vertex> = cut.iter().copied().filter(|p| p.0[0] == c).collect();
        assert_eq!(on_line.len(), 2);
        assert!(on_line.iter().all(|p| (p.1[0] - 300.0 / 800.0).abs() < 1e-12));
        assert!(cut.iter().all(|p| p.1[0] < 1.0), "the far end lies past the cell");
        // The neighbour holds the same beam 1 cell west: its cut points lie on its own x = 0.
        let shifted = clip_square(quad(-300.0, 500.0));
        let theirs: Vec<f64> = shifted.iter().filter(|p| p.0[0] == 0.0).map(|p| p.0[1]).collect();
        let ours: Vec<f64> = on_line.iter().map(|p| p.0[1]).collect();
        assert_eq!(theirs, ours);
    }
}
