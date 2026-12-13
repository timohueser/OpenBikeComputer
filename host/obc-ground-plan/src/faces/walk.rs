//! The sidewalks: per way line and side that the bake's `walk` bits mark, a slab from inside the carriageway out
//! to the class's sidewalk width past the kerb. The kerb is the carriageway's edge and stays straight; only the
//! back edge moves. At a graph point a slab goes on into the next road's slab through an open sector, follows the
//! kerb round a two-foot round where both arms walk (a ring), runs at full width into another road, whose
//! carriageway cuts it, or tapers against nothing: its width falls along a ramp with round kinks to 0 at its tip
//! (`Ramp`). A width rule is a point and a direction, so the slab's width and its kerb's rise are one continuous
//! function of position, and two cells build the same slabs.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use i_overlay::core::overlay_rule::OverlayRule;

use super::geom::P;
use super::points::{Arm, Rounded, TwoFoot, INSET};
use super::stroke::{boolean, left, pie_between, pieces_along, push_positive, side_along, union, unit, Rings, STEPS};
use super::{Cand, Ctx, Label, Owner, Point, Rank, WayLine, TERRAIN, VERGE};
use crate::faces::{HeightRule, Surface};
use crate::graph::{Family, Level, PointRef, WayGraph};
use crate::CellInput;

/// A width rule of a line side: from a point of the line (frame units) along the line's unit direction `dir`, the
/// slab on the `left` of `dir` (else on its right) rises from `target` metres (0 at a taper's tip) to its full width
/// (`Ramp`). A point takes the rule at its metres along `dir` past `at`, on its side of the line through `at` and at
/// most `across` metres from it (the slab's back edge there) and its metres along: a slab turns away from the line by
/// no more than its length, and the rule leaves the slabs of other places of its line side alone. The values are those that the records hold (`records::WALK_RULE`), so a block gives the same
/// widths.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct End {
    pub at: [i32; 2],
    pub dir: [f64; 2],
    pub left: bool,
    pub target: f64,
    pub across: f64,
}

impl End {
    fn new(at: [f64; 2], dir: [f64; 2], left: bool, target: f64, across: f64) -> End {
        let q = |v: f64| libm::round(v.clamp(-1.0, 1.0) * 32767.0) / 32767.0;
        let cm = |m: f64| libm::round(m * 100.0) / 100.0;
        End { at: round(at), dir: [q(dir[0]), q(dir[1])], left, target: cm(target), across: cm(across) }
    }

    /// The units along the rule from its point to q, frame units from the origin, and q's metres across on the
    /// slab's side (`mpu` metres per unit).
    fn frame(&self, q: [f64; 2], mpu: f64) -> (f64, f64) {
        let v = [q[0] - f64::from(self.at[0]), q[1] - f64::from(self.at[1])];
        let across = (self.dir[0] * v[1] - self.dir[1] * v[0]) * if self.left { mpu } else { -mpu };
        (v[0] * self.dir[0] + v[1] * self.dir[1], across)
    }

    /// The metres along the rule past its point of q, frame units from the origin, with `mpu` metres per unit; None
    /// where q lies before it, on the other side of the line through its point, or farther across than its slab. The
    /// point is its place rounded to a unit, so the rule holds from one unit before it on, at its target there.
    #[inline(never)]
    fn past(&self, q: [f64; 2], mpu: f64) -> Option<f64> {
        let (x, across) = self.frame(q, mpu);
        let along = x.max(0.0) * mpu;
        (x >= -1.0 && across > 0.0 && across <= self.across + along).then_some(along)
    }
}

/// Per line side, at `side_of`, its width rules.
pub(crate) type Ends = Vec<Vec<End>>;

/// The place of a line side in the per-side lists: two per line, the stroke's right normal first.
pub(crate) fn side_of(line: usize, side: f64) -> usize {
    2 * line + usize::from(side > 0.0)
}

#[derive(Default)]
pub(super) struct Walk {
    pub cands: Vec<Cand>,
    pub ends: Ends,
}

/// One arc step: a join this close to half a turn has no gap worth a round, and the strokes mitre it.
const STEP: f64 = 2.0 * PI / STEPS as f64;
/// A stroke that a slab must not enter is searched for over the slab's sections this far apart, then finer.
const STROKE_STEP_M: f64 = 0.5;
/// The side of the grid squares of `NoEntry`, metres: about a road's half-width and a slab's width.
const NO_ENTRY_CELL_M: f64 = 8.0;

/// The ramp from `target` to `full` at slope `k`, its two kinks rounded with radius `r` (less where the two rounds
/// would meet), so that it leaves the target at its station and meets the full width tangentially.
struct Ramp {
    target: f64,
    full: f64,
    k: f64,
    r: f64,
    /// The tangent length of a round, and where the upper kink lies.
    t: f64,
    top: f64,
    phi: f64,
}

impl Ramp {
    #[inline(never)]
    fn new(target: f64, full: f64, k: f64, r: f64) -> Ramp {
        let phi = libm::atan(k);
        let (s, c) = (libm::sin(phi), libm::cos(phi));
        let r = r.min((full - target).max(0.0) * (1.0 + c) / (2.0 * s * s));
        let t = r * s / (1.0 + c);
        Ramp { target, full, k, r, t, top: t + (full - target) / k, phi }
    }

    /// The width x metres past the station.
    #[inline(never)]
    fn at(&self, x: f64) -> f64 {
        let (r, s, c) = (self.r, libm::sin(self.phi), libm::cos(self.phi));
        let x = x.max(0.0);
        if self.full <= self.target {
            self.full
        } else if x <= r * s {
            self.target + r - (r * r - x * x).max(0.0).sqrt()
        } else if x <= self.top - self.t * c {
            self.target + self.k * (x - self.t)
        } else if x < self.top + self.t {
            let y = x - self.top - self.t;
            self.full - r + (r * r - y * y).max(0.0).sqrt()
        } else {
            self.full
        }
    }

    /// The places of its rounds in steps of at most one arc step of turn, metres past the station: a stroke through
    /// them follows the rounds.
    fn points(&self) -> Vec<f64> {
        let n = libm::ceil(self.phi / STEP).max(1.0) as usize;
        let a = |j: usize| self.r * libm::sin(self.phi * j as f64 / n as f64);
        (0..=n).flat_map(|j| [a(j), self.top + self.t - a(j)]).collect()
    }
}

/// The width at q (frame units, `mpu` metres per unit) of a side of full width `full` with the rules `ends`: the least
/// ramp of the rules that hold q. With `tips`, of the taper tips alone: the kerb's rise, which a narrower way beyond
/// leaves.
#[inline(never)]
pub(crate) fn width(q: [f64; 2], ends: &[End], full: f64, k: f64, r: f64, mpu: f64, tips: bool) -> f64 {
    (ends.iter().filter(|e| !tips || e.target == 0.0))
        .filter_map(|e| e.past(q, mpu).map(|x| Ramp::new(e.target, full, k, r).at(x)))
        .fold(full, f64::min)
}

/// The sidewalk width of a line's class; 0 for a class with none, water and rails.
fn full_m(line: &WayLine) -> f64 {
    if line.sec.water || line.rail {
        0.0
    } else {
        line.sec.sidewalk_m
    }
}

/// Whether segment i of a line has a sidewalk on stroke side `side` (the `walk` bit 2 on the stroke's left normal,
/// the bake's right, 1 on its right).
fn walks_seg(line: &WayLine, i: usize, side: f64) -> bool {
    let bit = if side > 0.0 { 2 } else { 1 };
    full_m(line) > 0.0 && i + 1 < line.p.len() && line.walk[i] & bit != 0
}

/// Whether an arm has a sidewalk on its right, seen from the point, else on its left: its first segment has the side's
/// bit, and at a junction's corner its run of such segments shows the slab's full width along at least its width past
/// a walking corner's round (the road's half-width and the class's walk radius) and before the taper that ends it, or
/// reaches the line's end or another point of the graph (where the slab may go on). A shorter run is no slab
/// (`build`).
pub(super) fn walks(ctx: &Ctx, line: &WayLine, arm: Arm, right: bool, corner: bool) -> bool {
    let side = if (arm.dir > 0) == right { 1.0 } else { -1.0 };
    if !corner {
        let seg = if arm.dir > 0 { Some(arm.at) } else { arm.at.checked_sub(1) };
        return seg.is_some_and(|s| walks_seg(line, s, side));
    }
    let (full, rules) = (full_m(line), &ctx.rules.plan.walk);
    let ramp = Ramp::new(0.0, full, rules.end_slope, rules.end_round_m);
    let round = line.h[arm.at] / ctx.units(1.0, line.p[arm.at]) + line.sec.corner_radius_walk_m;
    let need = round + full + ramp.top + ramp.t;
    let (mut at, mut run) = (arm.at, 0.0);
    loop {
        let seg = if arm.dir > 0 { Some(at) } else { at.checked_sub(1) };
        let Some(s) = seg.filter(|&s| s + 1 < line.p.len()) else { return run > 0.0 };
        if !walks_seg(line, s, side) {
            return run >= need;
        }
        let (a, b) = (line.p[s], line.p[s + 1]);
        run += libm::hypot(f64::from(b[0] - a[0]), f64::from(b[1] - a[1])) / ctx.units(1.0, a);
        if run >= need {
            return true;
        }
        at = if arm.dir > 0 { at + 1 } else { at - 1 };
        let g = ctx.graph;
        if g.junctions.iter().map(|j| j.pos).chain(g.joints.iter().map(|j| j.pos)).any(|pos| pos == line.p[at]) {
            return true;
        }
    }
}

/// A line's point and half-width at fractional vertex index x, and its segment's unit direction.
#[inline(never)]
fn at_x(line: &WayLine, x: f64) -> ([f64; 2], f64, [f64; 2]) {
    let n = line.p.len();
    let i = (libm::floor(x).max(0.0) as usize).min(n.saturating_sub(2));
    let t = x - i as f64;
    let (a, b) = (line.p[i], line.p[(i + 1).min(n - 1)]);
    let p = [f64::from(a[0]) + t * f64::from(b[0] - a[0]), f64::from(a[1]) + t * f64::from(b[1] - a[1])];
    let h = line.h[i] + t * (line.h[(i + 1).min(n - 1)] - line.h[i]);
    (p, h, unit(a, b).unwrap_or([1.0, 0.0]))
}

/// The metres along a line between fractional vertex indices x[0] and x[1].
fn length_m(ctx: &Ctx, line: &WayLine, x: [f64; 2]) -> f64 {
    let mut pts = vec![at_x(line, x[0]).0];
    pts.extend((libm::floor(x[0]) as usize + 1..=libm::ceil(x[1]) as usize - 1).map(|i| at_x(line, i as f64).0));
    pts.push(at_x(line, x[1]).0);
    let units: f64 = pts.windows(2).map(|w| libm::hypot(w[1][0] - w[0][0], w[1][1] - w[0][1])).sum();
    units / ctx.units(1.0, round(pts[0]))
}

/// The point at fractional vertex index x of a line, moved `d` units across onto stroke side `side`.
#[inline(never)]
fn beside(line: &WayLine, x: f64, side: f64, d: f64) -> [f64; 2] {
    let (q, _, u) = at_x(line, x);
    let n = left(u);
    [q[0] + side * d * n[0], q[1] + side * d * n[1]]
}

/// The fractional vertex index `d` units from x toward `dir` along a line, at most to `stop`.
#[inline(never)]
fn moved(line: &WayLine, x: f64, dir: f64, d: f64, stop: f64) -> f64 {
    let (mut x, mut d) = (x, d);
    while d > 0.0 && (stop - x) * dir > 0.0 {
        let i = if dir > 0.0 { libm::floor(x) as usize } else { (libm::ceil(x) as usize).saturating_sub(1) };
        let i = i.min(line.p.len() - 2);
        let (a, b) = (line.p[i], line.p[i + 1]);
        let len = libm::hypot(f64::from(b[0] - a[0]), f64::from(b[1] - a[1])).max(1e-9);
        let end = if dir > 0.0 { (i + 1) as f64 } else { i as f64 };
        let room = (end - x).abs() * len;
        if room >= d {
            x += dir * d / len;
            d = 0.0;
        } else {
            x = end;
            d -= room;
        }
    }
    if (x - stop) * dir > 0.0 {
        stop
    } else {
        x
    }
}

fn round(q: [f64; 2]) -> P {
    [libm::round(q[0]) as i32, libm::round(q[1]) as i32]
}

/// How a piece of a slab ends: at the read box, at a taper's tip, square (at a ring's foot, where it runs into
/// another road), or on a join to another line's slab.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tip {
    Open,
    Taper,
    Square,
    Join,
}

/// A run of one line side's slab between fractional vertex indices: its tips, and at each square tip the metres along
/// it that the road it runs into there hides (`hidden`), where its full width does not show.
#[derive(Clone, Copy, Debug)]
struct Piece {
    x: [f64; 2],
    tip: [Tip; 2],
    into: [f64; 2],
}

/// A join between two lines' slabs at a graph point: the point, and per side its line, stroke side and arm.
type Join = (P, [(usize, f64, Arm); 2]);

/// A ring between two lines' slabs: its round (absolute centre, radius, first foot's angle and sweep); per arm its side's
/// place in the per-side lists and the cut that ends its piece at the ring's foot, and the foot's kerb point; and the
/// cuts, run-ins and stops (`Stop`) that the arms take where the ring does not stand.
struct Ring {
    round: ([f64; 2], f64, f64, f64),
    ends: [(usize, Cut); 2],
    feet: [[f64; 2]; 2],
    instead: Vec<(usize, Cut)>,
    onto: Vec<(usize, Arm, Arm, f64, f64)>,
    stops: Vec<Stop>,
}

/// A line side whose slab ends at a junction: its place in the per-side lists, the point and the other arm, inside whose
/// kerb the slab stops.
type Stop = (usize, usize, usize);

/// What ends a piece at a place of a line side (a fractional vertex index) toward a direction: its tip there, where it
/// moves the end from the place, and the metres of the piece that the road it runs into there hides.
#[derive(Clone, Copy)]
struct Cut {
    v: f64,
    dir: i8,
    tip: Tip,
    to: Option<f64>,
    into: f64,
}

impl Cut {
    fn at(arm: Arm, tip: Tip, to: Option<f64>) -> Cut {
        Cut { v: arm.at as f64, dir: arm.dir, tip, to, into: 0.0 }
    }
}

/// Each line side's pieces after the cuts: each piece splits at the places of the cuts inside it, then each cut ends the
/// part that goes on from its place its way with its tip, moved to `to`. Where every cut at a place is square and keeps
/// its end there, the parts would meet: the piece goes on.
fn apply(pieces: &mut Vec<Piece>, cuts: &[Cut]) {
    for c in cuts {
        let v = c.v;
        if cuts.iter().filter(|o| o.v == v).all(|o| o.tip == Tip::Square && o.to.is_none_or(|to| to == v)) {
            continue;
        }
        if let Some(k) = pieces.iter().position(|p| p.x[0] < v && v < p.x[1]) {
            let p = pieces[k];
            (pieces[k].x[1], pieces[k].tip[1], pieces[k].into[1]) = (v, Tip::Square, 0.0);
            pieces.push(Piece { x: [v, p.x[1]], tip: [Tip::Square, p.tip[1]], into: [0.0, p.into[1]] });
        }
    }
    for c in cuts {
        let end = usize::from(c.dir < 0);
        if let Some(piece) = pieces.iter_mut().find(|p| p.x[end] == c.v) {
            (piece.x[end], piece.tip[end], piece.into[end]) = (c.to.unwrap_or(c.v), c.tip, c.into);
        }
    }
    pieces.retain(|p| p.x[1] - p.x[0] > 1e-9);
}

/// The slab's half of a ring about centre c (absolute, units) of radius rho: the annulus sector from angle `a0`
/// through `sweep`, out to rho + `INSET` (into the round's fan), in to rho less the slab's width, which runs from
/// `w[0]` at the first foot to `w[1]` at the second by angle and stops at the centre. Its two halves, split at
/// the bisector, whose points both compute alike.
fn ring_halves(c: [f64; 2], rho: f64, a0: f64, sweep: f64, w: [f64; 2]) -> [Vec<P>; 2] {
    let at = |a: f64, r: f64| round([c[0] + r * libm::cos(a), c[1] + r * libm::sin(a)]);
    let inner = |a: f64| (rho - w[0] - (w[1] - w[0]) * (a - a0) / sweep).max(0.0);
    let half = |from: f64, to: f64| {
        let mut angles = vec![from];
        angles.extend(super::points::arc_angles(from, to - from));
        angles.push(to);
        let mut ring: Vec<P> = angles.iter().map(|&a| at(a, rho + INSET)).collect();
        ring.extend(angles.iter().rev().map(|&a| at(a, inner(a))));
        ring
    };
    let mid = a0 + sweep / 2.0;
    [half(a0, mid), half(mid, a0 + sweep)]
}

/// A stroke that a slab must not enter: its centre line and the half-width at each point (units), and the boxes of the
/// whole and of each segment, grown by the half-widths. Its ends are flat on their end lines.
pub(crate) struct Stroke {
    pts: Vec<[f64; 2]>,
    half: Vec<f64>,
    bx: [f64; 4],
    segs: Vec<[f64; 4]>,
    /// Segments at each end whose stroke can reach the end line.
    flat: [usize; 2],
}

/// The box of points a and b grown by g.
fn grow(a: [f64; 2], b: [f64; 2], g: f64) -> [f64; 4] {
    [a[0].min(b[0]) - g, a[1].min(b[1]) - g, a[0].max(b[0]) + g, a[1].max(b[1]) + g]
}

fn in_box(b: &[f64; 4], q: [f64; 2]) -> bool {
    (b[0]..=b[2]).contains(&q[0]) && (b[1]..=b[3]).contains(&q[1])
}

impl Stroke {
    pub(crate) fn of(line: &WayLine) -> Stroke {
        Stroke::wide(line, line.h.clone())
    }

    /// An interior sample close to an abutment must not round the deck back over the approach.
    pub(crate) fn deck(line: &WayLine) -> Stroke {
        let mut stroke = Self::of(line);
        for end in 0..2 {
            let mut along = 0.0;
            for step in 0..stroke.segs.len() {
                let i = if end == 0 { step } else { stroke.segs.len() - 1 - step };
                let [a, b] = [stroke.pts[i], stroke.pts[i + 1]];
                if along > stroke.half[i].max(stroke.half[i + 1]) {
                    break;
                }
                stroke.flat[end] = step + 1;
                along += libm::hypot(b[0] - a[0], b[1] - a[1]);
            }
        }
        stroke
    }

    /// A line's stroke with `half` its half-width at each point.
    fn wide(line: &WayLine, half: Vec<f64>) -> Stroke {
        let pts: Vec<[f64; 2]> = line.p.iter().map(|p| [f64::from(p[0]), f64::from(p[1])]).collect();
        let segs: Vec<[f64; 4]> =
            (0..pts.len().saturating_sub(1)).map(|i| grow(pts[i], pts[i + 1], half[i].max(half[i + 1]))).collect();
        let bx = segs.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, s| {
            [b[0].min(s[0]), b[1].min(s[1]), b[2].max(s[2]), b[3].max(s[3])]
        });
        Stroke { pts, half, bx, segs, flat: [1, 1] }
    }

    /// Whether q lies inside by more than `margin` units: within the half-width of a segment's foot that falls
    /// inside the segment, or of a vertex between two segments. A point on an end line lies outside.
    pub(crate) fn holds(&self, q: [f64; 2], margin: f64) -> bool {
        in_box(&self.bx, q) && (0..self.pts.len().saturating_sub(1)).any(|i| self.seg_holds(i, q, margin))
    }

    /// Whether segment i's part of the stroke holds q by more than `margin` units (`holds`).
    fn seg_holds(&self, i: usize, q: [f64; 2], margin: f64) -> bool {
        let (pts, half, n) = (&self.pts, &self.half, self.pts.len());
        if !in_box(&self.segs[i], q) {
            return false;
        }
        let (a, b) = (pts[i], pts[i + 1]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [q[0] - a[0], q[1] - a[1]]);
        let l2 = u[0] * u[0] + u[1] * u[1];
        let t = if l2 > 0.0 { (u[0] * v[0] + u[1] * v[1]) / l2 } else { 0.0 };
        let behind = |a: usize, b: usize| {
            let (p, r) = (pts[a], pts[b]);
            (q[0] - p[0]) * (r[0] - p[0]) + (q[1] - p[1]) * (r[1] - p[1]) <= 0.0
        };
        let flat = (i < self.flat[0] && behind(0, 1)) || (n - 2 - i < self.flat[1] && behind(n - 1, n - 2));
        let t = t.clamp(0.0, 1.0);
        let d = libm::hypot(v[0] - t * u[0], v[1] - t * u[1]);
        !flat && d < half[i] + t * (half[i + 1] - half[i]) - margin
    }
}

/// The strokes that slabs must not enter, each with the way of a road (None for a deck or a rail) and whether it counts
/// past the slab's kerb too (a road's, a rail's, a deck's; not a path's or a track's), and their segments
/// by the squares of a grid that they reach: a point reads only its square's segments, so a slab's cost grows with
/// its length and the strokes' segments, not with their product.
struct NoEntry {
    strokes: Vec<(Option<u32>, bool, Stroke)>,
    cell: f64,
    at: BTreeMap<(i64, i64), Vec<(usize, usize)>>,
}

impl NoEntry {
    fn new(strokes: Vec<(Option<u32>, bool, Stroke)>, cell: f64) -> NoEntry {
        let mut at: BTreeMap<(i64, i64), Vec<(usize, usize)>> = BTreeMap::new();
        let sq = |v: f64| libm::floor(v / cell) as i64;
        for (k, (_, _, s)) in strokes.iter().enumerate() {
            for (i, b) in s.segs.iter().enumerate() {
                for x in sq(b[0])..=sq(b[2]) {
                    for y in sq(b[1])..=sq(b[3]) {
                        at.entry((x, y)).or_default().push((k, i));
                    }
                }
            }
        }
        NoEntry { strokes, cell, at }
    }

    /// Whether one of the strokes that `keep` takes holds q; with `kerb` false, a stroke that counts only at the kerb
    /// does not.
    fn holds(&self, q: [f64; 2], keep: &[bool], kerb: bool) -> bool {
        let key = (libm::floor(q[0] / self.cell) as i64, libm::floor(q[1] / self.cell) as i64);
        let f =
            |&(k, i): &(usize, usize)| keep[k] && (kerb || self.strokes[k].1) && self.strokes[k].2.seg_holds(i, q, 0.0);
        self.at.get(&key).is_some_and(|v| v.iter().any(f))
    }
}

/// Whether the section of a line side at x, from the kerb out to the full width, enters one of the strokes that `keep`
/// takes.
fn enters(ctx: &Ctx, line: &WayLine, x: f64, side: f64, no: &NoEntry, keep: &[bool]) -> bool {
    let (c, h, _) = at_x(line, x);
    let w = ctx.units(full_m(line), round(c));
    (0..=8).any(|k| no.holds(beside(line, x, side, h + w * f64::from(k) / 8.0), keep, k == 0))
}

/// The runs of a line side's sections between fractional vertex indices `x` that enter one of `strokes`, found
/// `STROKE_STEP_M` apart: per run, the last place before it and the first past it whose sections do not enter
/// (bisected), or the end of `x`. A slab cut out there ends with tapers that lie wholly in sections that do not enter.
fn entering(ctx: &Ctx, line: &WayLine, side: f64, no: &NoEntry, keep: &[bool], x: [f64; 2]) -> Vec<[f64; 2]> {
    let meets = |x: f64| enters(ctx, line, x, side, no, keep);
    // The place between an outside one and an inside one where the sections start to enter, on the outside.
    let edge = |mut out: f64, mut inside: f64| {
        for _ in 0..7 {
            let mid = 0.5 * (out + inside);
            if meets(mid) {
                inside = mid;
            } else {
                out = mid;
            }
        }
        out
    };
    let step = ctx.units(STROKE_STEP_M, line.p[0]);
    let (mut at, mut runs) = (x[0], Vec::new());
    let (mut last, mut start): (f64, Option<f64>) = (at, None);
    loop {
        match (meets(at), start) {
            (true, None) => start = Some(if at == x[0] { at } else { edge(last, at) }),
            (false, Some(a)) => {
                runs.push([a, edge(at, last)]);
                start = None;
            }
            _ => {}
        }
        if at == x[1] {
            break;
        }
        last = at;
        at = moved(line, at, 1.0, step, x[1]);
    }
    runs.extend(start.map(|a| [a, x[1]]));
    runs
}

/// The metres from place x of a line side toward `dir` over which road stroke `by` holds part of the slab's section from
/// the kerb out to its full width: what the road that a slab runs into at x hides of it. Found `STROKE_STEP_M` apart,
/// the last step bisected.
fn hidden(ctx: &Ctx, line: &WayLine, side: f64, x: f64, dir: f64, by: &Stroke) -> f64 {
    let meets = |x: f64| {
        let (c, h, _) = at_x(line, x);
        let w = ctx.units(full_m(line), round(c));
        (0..=8).any(|k| by.holds(beside(line, x, side, h + w * f64::from(k) / 8.0), 0.0))
    };
    let stop = if dir > 0.0 { (line.p.len() - 1) as f64 } else { 0.0 };
    let step = ctx.units(STROKE_STEP_M, line.p[0]);
    let (mut last, mut at) = (x, x);
    while at != stop && meets(at) {
        last = at;
        at = moved(line, at, dir, step, stop);
    }
    if !meets(at) && at != x {
        for _ in 0..7 {
            let mid = 0.5 * (last + at);
            if meets(mid) {
                last = mid;
            } else {
                at = mid;
            }
        }
    }
    length_m(ctx, line, [x.min(at), x.max(at)])
}

/// The unit directions of a line's segments between its places `xs`.
fn segment_dirs(line: &WayLine, xs: &[f64]) -> Vec<[f64; 2]> {
    xs.windows(2).map(|w| at_x(line, (w[0] + w[1]) / 2.0).2).collect()
}

/// A slab's stroke along a line's places `xs` on stroke side `side`: from half the half-width, inside the carriageway,
/// out to `outer` (units from the line) at each place.
fn slab_stroke(line: &WayLine, xs: &[f64], side: f64, outer: Vec<f64>, out: &mut Rings) {
    let p: Vec<P> = xs.iter().map(|&x| round(at_x(line, x).0)).collect();
    let inner: Vec<f64> = xs.iter().map(|&x| at_x(line, x).1 / 2.0).collect();
    let dirs: Vec<Option<[f64; 2]>> = segment_dirs(line, xs).into_iter().map(Some).collect();
    side_along(&p, &inner, &outer, &dirs, side, out);
}

/// The places along a piece where a stroke of its side turns: its ends, the line's vertices and its rules' round
/// points, found where the kerb's metres along a rule reach each round point.
fn piece_points(
    line: &WayLine,
    side: f64,
    ends: &[End],
    full: f64,
    ramp: (f64, f64),
    mpu: f64,
    x: [f64; 2],
) -> Vec<f64> {
    let mut out: Vec<f64> = vec![x[0], x[1]];
    out.extend((libm::floor(x[0]) as usize + 1..=libm::ceil(x[1]) as usize).map(|i| i as f64));
    for e in ends {
        let along = |x: f64| {
            let q = beside(line, x, side, at_x(line, x).1);
            let v = [q[0] - f64::from(e.at[0]), q[1] - f64::from(e.at[1])];
            (v[0] * e.dir[0] + v[1] * e.dir[1]) * mpu
        };
        for d in Ramp::new(e.target, full, ramp.0, ramp.1).points() {
            for i in libm::floor(x[0]) as usize..libm::ceil(x[1]) as usize {
                let (fa, fb) = (along(i as f64) - d, along((i + 1) as f64) - d);
                if fa * fb <= 0.0 && fa != fb {
                    out.push(i as f64 + fa / (fa - fb));
                }
            }
        }
    }
    out.retain(|&v| v >= x[0] && v <= x[1]);
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    out
}

/// The first crossing of polyline `path` with segment cd: its place along the path (segment index and fraction)
/// and its fraction along cd.
fn crossing(path: &[[f64; 2]], c: [f64; 2], d: [f64; 2]) -> Option<(f64, f64)> {
    (path.windows(2).enumerate())
        .find_map(|(k, w)| super::points::crossing(w[0], w[1], c, d).map(|(t, u)| (k as f64 + t, u)))
}

/// A line's centre line from vertex `at` toward `dir`, up to `reach` units (and its next vertex).
#[inline(never)]
fn path_from(line: &WayLine, at: usize, dir: i8, reach: f64) -> Vec<[f64; 2]> {
    let mut path: Vec<[f64; 2]> = Vec::new();
    let (mut i, mut length) = (at, 0.0);
    loop {
        let q = [f64::from(line.p[i][0]), f64::from(line.p[i][1])];
        if let Some(last) = path.last() {
            length += libm::hypot(q[0] - last[0], q[1] - last[1]);
        }
        path.push(q);
        let Some(j) = i.checked_add_signed(isize::from(dir)).filter(|&j| j < line.p.len()) else { break };
        if length >= reach {
            break;
        }
        i = j;
    }
    path
}

/// Where a slab on an arm's side runs into the other arm `other`: where the other arm's centre line first crosses the
/// slab's middle line (half its width past the kerb) within `extent_m`, on the arm's own line (the fractional vertex
/// index there), or past the point on its through partner's line (the other host arm on another line: that arm, the
/// slab's side there and the index). None where it does not.
fn run_in(ctx: &Ctx, lines: &[WayLine], pt: &Point, a: usize, side: f64, other: Arm) -> Option<Run> {
    let arm = pt.arms[a];
    let reach = ctx.units(ctx.rules.plan.extent_m, pt.pos);
    let path = path_from(&lines[other.line], other.at, other.dir, reach);
    let w = full_m(&lines[arm.line]);
    // The first crossing along the other arm with a line's slab middle line on its side: its place along the
    // path and on the line. The chord over the gap at a vertex between two segments' offsets counts too.
    let first = |line: &WayLine, side: f64| {
        let mid = |j: usize| line.h[j] + ctx.units(w / 2.0, line.p[j]);
        let near = |j: usize| {
            let (p, q) = (line.p[j], pt.pos);
            libm::hypot(f64::from(p[0] - q[0]), f64::from(p[1] - q[1])) <= reach
        };
        let off = |v: usize, n: [f64; 2]| {
            let p = line.p[v];
            [f64::from(p[0]) + side * mid(v) * n[0], f64::from(p[1]) + side * mid(v) * n[1]]
        };
        let mut best: Option<(f64, f64)> = None;
        let mut last: Option<(usize, [f64; 2])> = None;
        for j in (0..line.p.len().saturating_sub(1)).filter(|&j| near(j) || near(j + 1)) {
            let Some(n) = unit(line.p[j], line.p[j + 1]).map(left) else { continue };
            let mut found = crossing(&path, off(j, n), off(j + 1, n)).map(|(at, f)| (at, j as f64 + f));
            if let Some((_, m)) = last.filter(|&(i, _)| i + 1 == j) {
                found = found.or(crossing(&path, off(j, m), off(j, n)).map(|(at, _)| (at, j as f64)));
            }
            last = Some((j, n));
            if let Some(f) = found.filter(|f| best.is_none_or(|b| f.0 < b.0)) {
                best = Some(f);
            }
        }
        best
    };
    let own = first(&lines[arm.line], side).map(|(at, x)| (at, Run::Own(x)));
    // The partner goes on from the point the other way, so the same side of the road is its side times the turn of
    // the arms' directions.
    let partner = (0..pt.arms.len())
        .filter(|&k| k != a && pt.hosts[k] && pt.hosts[a] && pt.arms[k].line != arm.line)
        .map(|k| (pt.arms[k], -side * f64::from(arm.dir) * f64::from(pt.arms[k].dir)))
        .find_map(|(p, s)| {
            let past = |x: f64| (x - p.at as f64) * f64::from(p.dir) > 0.0;
            first(&lines[p.line], s).filter(|f| past(f.1)).map(|(at, x)| (at, Run::Partner(p, s, x)))
        });
    [own, partner].into_iter().flatten().min_by(|x, y| x.0.total_cmp(&y.0)).map(|f| f.1)
}

/// Where a slab runs into another road: on its own line, or past the point along the through partner's.
#[derive(Clone, Copy)]
enum Run {
    Own(f64),
    Partner(Arm, f64, f64),
}

/// A short piece split from a bridge inherits the paths on the through road. Never
/// infer them from a side arm, or across a longer interruption in the mapped walks.
const STUB_M: f64 = 5.0;

pub(super) fn carries_walks(g: &WayGraph, w: u32) -> bool {
    walk_stubs(g, w).is_some()
}

pub(super) fn walk_stubs(g: &WayGraph, w: u32) -> Option<[u32; 2]> {
    let way = &g.ways[w as usize];
    if way.level != Level::Deck || way.family != Family::Road || g.parts[way.part as usize].level != Level::Deck {
        return None;
    }
    let walks = |a: &crate::graph::Arm, pos: P| {
        let road = &g.ways[a.way as usize];
        if road.level != Level::Ground || road.class != way.class || road.family != Family::Road {
            return false;
        }
        let i = g.sample_near(a.way, pos);
        let seg = if a.dir > 0 { Some(i) } else { i.checked_sub(1) };
        seg.is_some_and(|k| {
            road.samples.contains(&k) && k + 1 < road.samples.end && g.samples[k as usize].walk & 3 == 3
        })
    };
    let mut ends = [None; 2];
    for joint in &g.joints {
        let Some(k) = joint.arms.iter().position(|a| a.way == w) else { continue };
        let stub = &joint.arms[1 - k];
        let road = &g.ways[stub.way as usize];
        if stub.level != Level::Ground || road.part != way.part || stub.room_m > STUB_M {
            return None;
        }
        let through = match stub.next {
            Some(PointRef::Joint(i)) => {
                let j = &g.joints[i as usize];
                j.arms.iter().any(|a| a.way != stub.way && walks(a, j.pos))
            }
            Some(PointRef::Junction(i)) => {
                let j = &g.junctions[i as usize];
                j.arms.iter().any(|a| a.way == stub.way && a.host)
                    && j.arms.iter().any(|a| a.way != stub.way && a.host && walks(a, j.pos))
            }
            _ => false,
        };
        // The bake gives walk bits only to ground roads. On a deck they mark two
        // traced sidewalks carried by the slab itself, including its landings.
        if !through && !g.parts[way.part as usize].vertices.iter().all(|v| v.walk == 3) {
            return None;
        }
        ends[usize::from(joint.arms[k].dir < 0)] = Some(stub.way);
    }
    Some([ends[0]?, ends[1]?])
}

pub(super) fn bridge_stub(g: &WayGraph, w: u32) -> bool {
    g.joints.iter().any(|j| {
        j.arms.iter().any(|a| a.way == w && a.level == Level::Ground)
            && j.arms.iter().any(|a| a.level == Level::Deck && carries_walks(g, a.way))
    })
}

/// Establish both sidewalk bits before junction corners choose their radii.
pub(super) fn bridge_approaches(g: &WayGraph, lines: &mut [WayLine]) {
    for line in lines.iter_mut().filter(|l| l.deck.contains(&true) && bridge_stub(g, l.way)) {
        line.walk.fill(3);
        // Height records use the two side widths to locate the outer ends of the abutment.
        line.sec.shoulder_m = line.sec.sidewalk_m;
        line.sec.verge_m = 0.0;
    }
}

struct DeckPoint {
    pos: P,
    through: Option<u32>,
    strokes: Vec<Stroke>,
}

/// The points of the cell's ground level where a deck starts, each with the strokes of its deck arms
/// (`deck_lines`: their paved layers and `edge_band_m`, as the ceilings').
fn deck_points(ctx: &Ctx, input: &CellInput, lines: &[WayLine], bx: [i32; 4]) -> Vec<DeckPoint> {
    let g = ctx.graph;
    let arms = (g.junctions.iter().map(|j| (j.pos, &j.arms[..]))).chain(g.joints.iter().map(|j| (j.pos, &j.arms[..])));
    let found: Vec<(P, Vec<u32>)> = arms
        .filter(|(pos, arms)| {
            pos[0] >= bx[0]
                && pos[0] <= bx[2]
                && pos[1] >= bx[1]
                && pos[1] <= bx[3]
                && arms.iter().any(|a| a.level == Level::Deck)
                && arms.iter().any(|a| lines.iter().any(|l| l.way == a.way))
        })
        .map(|(pos, arms)| (pos, arms.iter().filter(|a| a.level == Level::Deck).map(|a| a.way).collect()))
        .collect();
    if found.is_empty() {
        return Vec::new();
    }
    let wanted: Vec<u32> = found.iter().flat_map(|f| f.1.iter().copied()).collect();
    let decks = super::deck_lines(ctx, input, &|w| wanted.contains(&w) && super::on_deck(g, w), bx);
    (found.into_iter())
        .map(|(pos, ways)| DeckPoint {
            pos,
            through: ways.iter().copied().find(|&w| carries_walks(g, w)),
            strokes: decks.iter().filter(|d| ways.contains(&d.way)).map(Stroke::deck).collect(),
        })
        .collect()
}

/// The direction at a piece's end x into the piece (`s`: +1 at its start, −1 at its end), of its segment there.
#[inline(never)]
fn dir_in(line: &WayLine, x: f64, s: f64) -> [f64; 2] {
    let i = if s > 0.0 { libm::floor(x) } else { libm::ceil(x) - 1.0 };
    let u = at_x(line, i.max(0.0) + 0.5).2;
    [s * u[0], s * u[1]]
}

/// A side's own width rules: a 0-target at each taper tip of its pieces, toward the piece. Its reach across is the
/// least that holds its own slab where that is narrower than the full width (within the ramp's metres along the
/// rule), at most the slab's full back edge: the most metres across less metres along of the corners of its sections
/// and turns' arcs that meet that zone. So a rule leaves another slab of its side alone that passes near its tip.
fn rule_ends(ctx: &Ctx, line: &WayLine, pieces: &[Piece], side: f64) -> Vec<End> {
    let rules = &ctx.rules.plan.walk;
    let (full, n_pts) = (full_m(line), line.p.len());
    let ramp = Ramp::new(0.0, full, rules.end_slope, rules.end_round_m);
    let zone = ramp.top + ramp.t;
    let mut out = Vec::new();
    for p in pieces {
        for (n, s) in [(0, 1.0), (1, -1.0)] {
            if p.tip[n] != Tip::Taper {
                continue;
            }
            let (at, h0, _) = at_x(line, p.x[n]);
            let mpu = 1.0 / ctx.units(1.0, round(at));
            let tip = End::new(at, dir_in(line, p.x[n], s), side * s > 0.0, 0.0, 0.0);
            let most = h0 * mpu + full;
            // The corners of the section at x, metres along and across the rule: at a vertex inside the line both
            // segments' normals, the arc between them and the mitre point of a smaller turn.
            let corners = |x: f64| {
                let (c, h, _) = at_x(line, x);
                let i = x as usize;
                let segs =
                    if x == libm::floor(x) && i > 0 && i + 1 < n_pts { vec![i - 1, i] } else { vec![i.min(n_pts - 2)] };
                let normals: Vec<[f64; 2]> =
                    segs.iter().filter_map(|&j| unit(line.p[j], line.p[j + 1]).map(left)).collect();
                let w = ramp.at(tip.frame(beside(line, x, side, h), mpu).0 * mpu) / mpu;
                let mut dirs: Vec<([f64; 2], f64)> = normals.iter().map(|&nn| (nn, 1.0)).collect();
                if let [a, b] = normals[..] {
                    let turn = libm::atan2(a[0] * b[1] - a[1] * b[0], a[0] * b[0] + a[1] * b[1]);
                    let a0 = libm::atan2(a[1], a[0]);
                    dirs.extend(
                        (1..8).map(|k| a0 + turn * f64::from(k) / 8.0).map(|t| ([libm::cos(t), libm::sin(t)], 1.0)),
                    );
                    if turn.abs() < PI / 2.0 {
                        let m = [a[0] + b[0], a[1] + b[1]];
                        let l = libm::hypot(m[0], m[1]);
                        dirs.push(([m[0] / l, m[1] / l], 1.0 / libm::cos(turn / 2.0)));
                    }
                }
                let mut out = Vec::new();
                for (nn, scale) in dirs {
                    for d in [h / 2.0, h + w].map(|d| d * scale) {
                        let (xq, across) = tip.frame([c[0] + side * d * nn[0], c[1] + side * d * nn[1]], mpu);
                        out.push((xq.max(0.0) * mpu, across));
                    }
                }
                out
            };
            // The piece's places from the tip on, as far as a corner of theirs can meet the zone.
            let far = p.x[1 - n];
            let mut xs = vec![p.x[n]];
            let mut v = if s > 0.0 { libm::floor(p.x[n]) + 1.0 } else { libm::ceil(p.x[n]) - 1.0 };
            while (far - v) * s > 0.0 {
                xs.push(v);
                v += s;
            }
            xs.push(far);
            let reach_u = ctx.units(2.0 * zone + 3.0 * most, round(at));
            let near = |x: f64| {
                let c = at_x(line, x).0;
                libm::hypot(c[0] - at[0], c[1] - at[1]) <= reach_u
            };
            let sections: Vec<Vec<(f64, f64)>> =
                xs.iter().map(|&x| if near(x) { corners(x) } else { Vec::new() }).collect();
            let meets = |k: usize| sections[k].iter().any(|c| c.0 < zone);
            let mut reach = h0 * mpu;
            for k in 0..sections.len() {
                if meets(k) || (k > 0 && meets(k - 1)) || (k + 1 < sections.len() && meets(k + 1)) {
                    for c in &sections[k] {
                        reach = reach.max(c.1 - c.0.min(zone));
                    }
                }
            }
            // A zone that goes on past a join or the read box reaches slabs that this line does not draw.
            if matches!(p.tip[1 - n], Tip::Join | Tip::Open) && meets(sections.len() - 1) {
                reach = most;
            }
            out.push(End { across: libm::ceil(reach.min(most) * 100.0) / 100.0, ..tip });
        }
    }
    out
}

/// The place on its line of q's foot where a piece of line side n holds q: the foot on one of its segments, between
/// half the half-width and the back edge at the width that the side's rules `ends` leave at the kerb there.
fn foot_on(ctx: &Ctx, lines: &[WayLine], n: usize, piece: &Piece, q: [f64; 2], ends: &[End]) -> Option<f64> {
    let (line, side) = (&lines[n / 2], if n % 2 == 1 { 1.0 } else { -1.0 });
    let rules = &ctx.rules.plan.walk;
    (libm::floor(piece.x[0]) as usize..libm::ceil(piece.x[1]) as usize).find_map(|i| {
        let x = [(i as f64).max(piece.x[0]), ((i + 1) as f64).min(piece.x[1])];
        let ((a, ha, _), (b, hb, _)) = (at_x(line, x[0]), at_x(line, x[1]));
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [q[0] - a[0], q[1] - a[1]]);
        let l2 = u[0] * u[0] + u[1] * u[1];
        let t = if l2 > 0.0 { (u[0] * v[0] + u[1] * v[1]) / l2 } else { -1.0 };
        let (h, d) = (ha + t * (hb - ha), side * (u[0] * v[1] - u[1] * v[0]) / l2.sqrt());
        if !(0.0..=1.0).contains(&t) || d < h / 2.0 {
            return None;
        }
        let at = x[0] + t * (x[1] - x[0]);
        let kerb = beside(line, at, side, h);
        let mpu = 1.0 / ctx.units(1.0, round(kerb));
        let w = width(kerb, ends, full_m(line), rules.end_slope, rules.end_round_m, mpu, false) / mpu;
        (d <= h + w).then_some(at)
    })
}

/// The place of a piece's line nearest to q, within the piece.
fn nearest(line: &WayLine, piece: &Piece, q: [f64; 2]) -> f64 {
    let mut best = (f64::MAX, piece.x[0]);
    for i in libm::floor(piece.x[0]) as usize..libm::ceil(piece.x[1]) as usize {
        let x = [(i as f64).max(piece.x[0]), ((i + 1) as f64).min(piece.x[1])];
        let (a, b) = (at_x(line, x[0]).0, at_x(line, x[1]).0);
        let (u, v) = ([b[0] - a[0], b[1] - a[1]], [q[0] - a[0], q[1] - a[1]]);
        let l2 = u[0] * u[0] + u[1] * u[1];
        let t = if l2 > 0.0 { ((u[0] * v[0] + u[1] * v[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let d = libm::hypot(v[0] - t * u[0], v[1] - t * u[1]);
        if d < best.0 {
            best = (d, x[0] + t * (x[1] - x[0]));
        }
    }
    best.1
}

/// The way's height (m) at place x of a line, between its graph samples by length.
fn z_at(ctx: &Ctx, line: &WayLine, x: f64) -> f64 {
    let k = line.index.partition_point(|&i| i as f64 <= x);
    if line.z.is_empty() {
        return 0.0;
    }
    if k == 0 || k >= line.z.len() {
        return line.z[k.min(line.z.len() - 1)];
    }
    let (i0, i1) = (line.index[k - 1] as f64, line.index[k] as f64);
    if x <= i0 {
        return line.z[k - 1];
    }
    let t = length_m(ctx, line, [i0, x]) / length_m(ctx, line, [i0, i1]).max(1e-9);
    line.z[k - 1] + t * (line.z[k] - line.z[k - 1])
}

/// A taper whose end lies on another slab is no taper: the slab goes on there at its full width, so the two slabs meet
/// with one kerb's rise (on the inner side of a turn, at a corner without a ring), and the other slab hides its end. Its
/// end lies on the other slab where the whole section there, from the kerb out to the full width, lies on that slab at
/// the width that its rules leave (the end's own rule left out), and the other way, where it passes nearest the end,
/// lies within the kerb's rise of the end's way. Else the taper stays, and the ground between two ways of different
/// heights stays ground.
fn covered_tips(ctx: &Ctx, lines: &[WayLine], pieces: &mut [Vec<Piece>]) {
    let sign = |n: usize| if n % 2 == 1 { 1.0 } else { -1.0 };
    let mut found = Vec::new();
    for (n, list) in pieces.iter().enumerate() {
        let (line, side) = (&lines[n / 2], sign(n));
        for (j, p) in list.iter().enumerate() {
            for e in (0..2).filter(|&e| p.tip[e] == Tip::Taper) {
                let (c, h, _) = at_x(line, p.x[e]);
                let w = ctx.units(full_m(line), round(c));
                let section: Vec<[f64; 2]> =
                    (0..=8).map(|k| beside(line, p.x[e], side, h + w * f64::from(k) / 8.0)).collect();
                let z = z_at(ctx, line, p.x[e]);
                let near = |m: usize, o: &Piece| z_at(ctx, &lines[m / 2], nearest(&lines[m / 2], o, c));
                let on = |m: usize, i: usize, o: &Piece| {
                    if (m, i) == (n, j) || foot_on(ctx, lines, m, o, section[0], &[]).is_none() {
                        return false;
                    }
                    let mut others = pieces[m].clone();
                    if m == n {
                        others[j].tip[e] = Tip::Square;
                    }
                    let ends = rule_ends(ctx, &lines[m / 2], &others, sign(m));
                    let feet: Option<Vec<f64>> = section.iter().map(|&q| foot_on(ctx, lines, m, o, q, &ends)).collect();
                    feet.is_some() && (near(m, o) - z).abs() <= line.sec.kerb_m
                };
                if pieces.iter().enumerate().any(|(m, l)| l.iter().enumerate().any(|(i, o)| on(m, i, o))) {
                    found.push((n, j, e));
                }
            }
        }
    }
    for (n, j, e) in found {
        pieces[n][j].tip[e] = Tip::Square;
    }
}

/// The sidewalks of a cell's ground level: the candidates and each line side's width rules.
#[allow(clippy::too_many_arguments)]
pub(super) fn build(
    ctx: &Ctx,
    input: &CellInput,
    lines: &[WayLine],
    runs: &[Option<(usize, usize)>],
    points: &[Point],
    rounded: &[Rounded],
    bx: [i32; 4],
) -> Walk {
    let rules = &ctx.rules.plan.walk;
    let ramp = (rules.end_slope, rules.end_round_m);
    let (k, r) = ramp;
    let units = |m: f64, p: [f64; 2]| ctx.units(m, round(p));
    let mpu = |p: [f64; 2]| 1.0 / units(1.0, p);
    let decks = deck_points(ctx, input, lines, bx);
    // The pieces from the bits, inside the read box: a run of segments with the bit; a taper at each end, but at
    // the box's edge and where the slab continues over a deck.
    let mut pieces: Vec<Vec<Piece>> = vec![Vec::new(); 2 * lines.len()];
    for (l, line) in lines.iter().enumerate() {
        let Some((first, last)) = runs[l].filter(|_| full_m(line) > 0.0) else { continue };
        let through =
            |i: usize, e: usize| line.deck[e] && decks.iter().any(|d| d.pos == line.p[i] && d.through.is_some());
        for side in [1.0, -1.0] {
            let mut i = first;
            while i + 1 < last {
                if !walks_seg(line, i, side) {
                    i += 1;
                    continue;
                }
                let mut j = i;
                while j + 1 < last && walks_seg(line, j, side) {
                    j += 1;
                }
                let lo = if i == first && (first > 0 || through(i, 0)) { Tip::Open } else { Tip::Taper };
                let hi = if j + 1 == last && (last < line.p.len() || through(j, 1)) { Tip::Open } else { Tip::Taper };
                pieces[side_of(l, side)].push(Piece { x: [i as f64, j as f64], tip: [lo, hi], into: [0.0; 2] });
                i = j;
            }
        }
    }
    if pieces.iter().all(Vec::is_empty) {
        return Walk::default();
    }
    let mut cuts: Vec<Vec<Cut>> = (0..pieces.len()).map(|_| Vec::new()).collect();
    let mut rings: Vec<Rings> = vec![Vec::new(); pieces.len()];
    let mut joins: Vec<Join> = Vec::new();
    let mut ringed: Vec<Ring> = Vec::new();
    // Run-ins past the point along the partner line: the slab's side and arm, the partner arm, its side and the end.
    let mut onto: Vec<(usize, Arm, Arm, f64, f64)> = Vec::new();
    let mut stops: Vec<Stop> = Vec::new();
    let heading = |a: Arm| {
        let line = &lines[a.line];
        let next = a.at.checked_add_signed(isize::from(a.dir)).filter(|&j| j < line.p.len());
        next.and_then(|j| unit(line.p[a.at], line.p[j])).map_or(0.0, |u| libm::atan2(u[1], u[0]))
    };
    // The cut of a walking arm that meets another road, and its run-in: its slab runs into that road at full width, on
    // its own line or past the point along the through partner's (`run_in`), else tapers.
    let run_cut = |pt: &Point, n: usize, arm: Arm, side: f64, other: Arm, same: bool| {
        let key = side_of(arm.line, side);
        match if same { None } else { run_in(ctx, lines, pt, n, side, other) } {
            None => (Cut::at(arm, Tip::Taper, None), None),
            Some(Run::Own(x)) => {
                let into = hidden(ctx, &lines[arm.line], side, x, f64::from(arm.dir), &Stroke::of(&lines[other.line]));
                (Cut { into, ..Cut::at(arm, Tip::Square, Some(x)) }, None)
            }
            Some(Run::Partner(p, s, x)) => (Cut::at(arm, Tip::Square, Some(arm.at as f64)), Some((key, arm, p, s, x))),
        }
    };
    for (pi, pt) in points.iter().enumerate() {
        let junction = matches!(pt.label.owner, Owner::Junction(_));
        // A turn's rounds are its only sectors: the inner side of its turn.
        let pairs: Vec<(Option<&TwoFoot>, usize, usize)> = if pt.seams {
            (pt.pairs.iter().enumerate())
                .map(|(n, &(a, b, _, _))| (rounded[pi].two_foot.iter().find(|t| t.pair == n), a, b))
                .collect()
        } else {
            rounded[pi].two_foot.iter().map(|t| (Some(t), t.arms[0], t.arms[1])).collect()
        };
        // No ring or join where a deck leaves the ground: the cut-out below ends the slabs there.
        let deck = decks.iter().any(|d| d.pos == pt.pos);
        for (round_of, a, b) in pairs {
            let (arm_a, arm_b) = (pt.arms[a], pt.arms[b]);
            let (sa, sb) = (f64::from(arm_a.dir), -f64::from(arm_b.dir));
            let wa = walks(ctx, &lines[arm_a.line], arm_a, true, junction);
            let wb = walks(ctx, &lines[arm_b.line], arm_b, false, junction);
            if !walks(ctx, &lines[arm_a.line], arm_a, true, false)
                && !walks(ctx, &lines[arm_b.line], arm_b, false, false)
            {
                continue;
            }
            let key = |arm: Arm, side: f64| side_of(arm.line, side);
            let sector = (heading(arm_b) - heading(arm_a)).rem_euclid(2.0 * PI);
            let same = !junction || (pt.hosts[a] && pt.hosts[b]);
            let through = arm_a.line == arm_b.line && arm_a.at == arm_b.at;
            let open = if same { sector >= PI - STEP } else { sector >= PI };
            if wa && wb && !deck && (open || round_of.is_some()) {
                if open {
                    if !through {
                        for (arm, side) in [(arm_a, sa), (arm_b, sb)] {
                            cuts[key(arm, side)].push(Cut::at(arm, Tip::Join, None));
                        }
                        joins.push((pt.pos, [(arm_a.line, sa, arm_a), (arm_b.line, sb, arm_b)]));
                    }
                    continue;
                }
                let t = round_of.unwrap();
                // A ring: each arm's slab ends `INSET` units past its foot, inside its half of the ring.
                let mut ends = [(0, Cut::at(arm_a, Tip::Square, None)); 2];
                let mut feet = [[0.0; 2]; 2];
                let (mut instead, mut runs, mut ring_stops) = (Vec::new(), Vec::new(), Vec::new());
                for (n, (arm, side, other, i, j)) in
                    [(arm_a, sa, arm_b, a, b), (arm_b, sb, arm_a, b, a)].into_iter().enumerate()
                {
                    let line = &lines[arm.line];
                    let foot = moved(line, t.x[n], -f64::from(arm.dir), INSET, arm.at as f64);
                    feet[n] = beside(line, t.x[n], side, at_x(line, t.x[n]).1);
                    ends[n] = (key(arm, side), Cut::at(arm, Tip::Square, Some(foot)));
                    let (cut, run) = run_cut(pt, i, arm, side, other, same);
                    instead.push((key(arm, side), cut));
                    runs.extend(run);
                    if junction && other.line != arm.line {
                        ring_stops.push((key(arm, side), pi, j));
                    }
                }
                let c = [f64::from(pt.pos[0]) + t.c[0], f64::from(pt.pos[1]) + t.c[1]];
                ringed.push(Ring {
                    round: (c, t.rho, t.a0, t.sweep),
                    ends,
                    feet,
                    instead,
                    onto: runs,
                    stops: ring_stops,
                });
                continue;
            }
            // An arm whose bits are too short to walk at the corner ends its piece with a taper at the point.
            for (n, arm, side, other, j, walking, right) in
                [(a, arm_a, sa, arm_b, b, wa, true), (b, arm_b, sb, arm_a, a, wb, false)]
            {
                let bits = walking || walks(ctx, &lines[arm.line], arm, right, false);
                if walking {
                    let (cut, run) = run_cut(pt, n, arm, side, other, same);
                    cuts[key(arm, side)].push(cut);
                    onto.extend(run);
                } else if bits {
                    cuts[key(arm, side)].push(Cut::at(arm, Tip::Taper, None));
                }
                if bits && junction && other.line != arm.line {
                    stops.push((key(arm, side), pi, j));
                }
            }
        }
    }
    // A slab ends with tapers before the strokes that it must not enter: a deck's where it leaves the ground, a rail's
    // core out to its verge, which no slope lies between, and the carriageway of a road that meets its way at no point
    // (a slab runs into a road only at their point). A path's, steps' or track's stroke counts only where it holds the
    // slab's kerb: there it takes the sidewalk's place; past the kerb it meets the slab as its faces do. Each run of a
    // line side's sections that enters one is cut out toward both ends.
    let graph = ctx.graph;
    let met: BTreeSet<(u32, u32)> = (graph.junctions.iter().map(|j| &j.arms[..]))
        .chain(graph.joints.iter().map(|j| &j.arms[..]))
        .flat_map(|arms| arms.iter().flat_map(move |a| arms.iter().map(move |b| (a.way, b.way))))
        .collect();
    let mut all: Vec<(Option<u32>, bool, Stroke)> = (lines.iter())
        .filter(|l| !l.sec.water)
        .map(|l| match l.rail {
            true => (None, true, Stroke::wide(l, l.bands.iter().map(|b| b[VERGE]).collect())),
            false => (Some(l.way), l.sec.group == "road", Stroke::of(l)),
        })
        .collect();
    for deck in decks {
        for s in deck.strokes {
            if !all.iter().any(|f| f.2.pts == s.pts) {
                all.push((deck.through, true, s));
            }
        }
    }
    let no = NoEntry::new(all, ctx.units(NO_ENTRY_CELL_M, [bx[0], bx[1]]));
    for (l, line) in
        lines.iter().enumerate().filter(|&(l, _)| !pieces[2 * l].is_empty() || !pieces[2 * l + 1].is_empty())
    {
        // The strokes whose box meets the line's, grown by its slabs' reach.
        let g = line.h.iter().copied().fold(0.0, f64::max) + ctx.units(full_m(line), line.p[0]);
        let bx = line.p.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
            let p = [f64::from(p[0]), f64::from(p[1])];
            [b[0].min(p[0] - g), b[1].min(p[1] - g), b[2].max(p[0] + g), b[3].max(p[1] + g)]
        });
        let keep: Vec<bool> = (no.strokes.iter())
            .map(|(w, _, s)| {
                w.is_none_or(|w| w != line.way && !met.contains(&(line.way, w)))
                    && s.bx[0] <= bx[2]
                    && s.bx[2] >= bx[0]
                    && s.bx[1] <= bx[3]
                    && s.bx[3] >= bx[1]
            })
            .collect();
        for side in [1.0, -1.0].into_iter().filter(|_| keep.contains(&true)) {
            let n = side_of(l, side);
            for [a, b] in pieces[n].iter().flat_map(|p| entering(ctx, line, side, &no, &keep, p.x)).collect::<Vec<_>>()
            {
                let v = 0.5 * (a + b);
                cuts[n].push(Cut { v, dir: -1, tip: Tip::Taper, to: Some(a), into: 0.0 });
                cuts[n].push(Cut { v, dir: 1, tip: Tip::Taper, to: Some(b), into: 0.0 });
            }
        }
    }
    // The pieces after the cuts. A piece stands where its full width shows along at least its own width: its length
    // less its tapers' ramps and what the roads that it runs into hide of it. A join or an open end goes on, so such
    // a piece stands.
    let settle = |cuts: &[Vec<Cut>]| {
        let mut out = pieces.clone();
        for (n, (p, list)) in out.iter_mut().zip(cuts).enumerate() {
            apply(p, list);
            let line = &lines[n / 2];
            let ramp = Ramp::new(0.0, full_m(line), k, r);
            p.retain(|piece| {
                let hidden: Option<f64> = (0..2)
                    .map(|e| match piece.tip[e] {
                        Tip::Taper => Some(ramp.top + ramp.t),
                        Tip::Square => Some(piece.into[e]),
                        Tip::Join | Tip::Open => None,
                    })
                    .sum();
                hidden.is_none_or(|h| length_m(ctx, line, piece.x) - h >= full_m(line))
            });
        }
        out
    };
    // A ring stands where both arms' slabs reach its feet at their full width with the rings' ends in place, so its two
    // halves take one kerb's rise. Where it does not, each arm meets the other road as at a point without a round.
    let mut tried = cuts.clone();
    for ring in &ringed {
        for &(n, cut) in &ring.ends {
            tried[n].push(cut);
        }
    }
    let tried = settle(&tried);
    let reaches = |n: usize, cut: &Cut| tried[n].iter().any(|p| p.x.contains(&cut.to.unwrap_or(cut.v)));
    // A slab's width at a ring's foot with the tried pieces' taper tips (units).
    let tried_ends: BTreeMap<usize, Vec<End>> = (ringed.iter().flat_map(|ring| ring.ends.map(|e| e.0)))
        .map(|n| (n, rule_ends(ctx, &lines[n / 2], &tried[n], if n % 2 == 1 { 1.0 } else { -1.0 })))
        .collect();
    let foot_width = |n: usize, q: [f64; 2]| {
        let line = &lines[n / 2];
        units(width(q, &tried_ends[&n], full_m(line), k, r, mpu(q), false), q)
    };
    let full_at = |ring: &Ring| {
        (0..2).all(|i| {
            let (n, q) = (ring.ends[i].0, ring.feet[i]);
            foot_width(n, q) >= units(full_m(&lines[n / 2]), q) - 1.0
        })
    };
    let (ringed, dropped): (Vec<Ring>, Vec<Ring>) =
        ringed.into_iter().partition(|ring| full_at(ring) && ring.ends.iter().all(|(n, cut)| reaches(*n, cut)));
    for ring in &ringed {
        for &(n, cut) in &ring.ends {
            cuts[n].push(cut);
        }
    }
    for ring in &dropped {
        for &(n, cut) in &ring.instead {
            cuts[n].push(cut);
        }
        onto.extend(ring.onto.iter().copied());
        stops.extend(ring.stops.iter().copied());
    }
    let mut pieces = settle(&cuts);
    covered_tips(ctx, lines, &mut pieces);
    for ring in &ringed {
        let w = [0, 1].map(|i| foot_width(ring.ends[i].0, ring.feet[i]));
        let (c, rho, a0, sweep) = ring.round;
        for (half, &(n, _)) in ring_halves(c, rho, a0, sweep, w).into_iter().zip(&ring.ends) {
            push_positive(half, &mut rings[n]);
        }
    }
    // The width rules: each side's taper tips; at a join to a narrower way, that way's width; and the rules of the
    // slab beyond a join within a ramp's reach.
    let own: Ends = (pieces.iter().enumerate())
        .map(|(n, p)| rule_ends(ctx, &lines[n / 2], p, if n % 2 == 1 { 1.0 } else { -1.0 }))
        .collect();
    let mut ends = own.clone();
    for (pos, sides) in &joins {
        let v = [f64::from(pos[0]), f64::from(pos[1])];
        for n in 0..2 {
            let (l, side, arm) = sides[n];
            let (m, other_side, _) = sides[1 - n];
            let (full, other_full) = (full_m(&lines[l]), full_m(&lines[m]));
            let mut add = Vec::new();
            if other_full < full {
                let into = dir_in(&lines[l], arm.at as f64, f64::from(arm.dir));
                let across = lines[l].h[arm.at] / units(1.0, v) + full;
                add.push(End::new(v, into, side * f64::from(arm.dir) > 0.0, other_full, across));
            }
            let reach = units(rules.reach_m(full.max(other_full)), v);
            for e in &own[side_of(m, other_side)] {
                let d = [v[0] - f64::from(e.at[0]), v[1] - f64::from(e.at[1])];
                if libm::hypot(d[0], d[1]) <= reach && d[0] * e.dir[0] + d[1] * e.dir[1] >= 0.0 {
                    add.push(*e);
                }
            }
            ends[side_of(l, side)].extend(add);
        }
    }
    // The strokes of the pieces, the joins' pies, the run-ins past their point and the rings. A back edge's width is
    // the width at its kerb point across the stroke's segment there (`u`), so a tip at a vertex where the line turns
    // takes its own rule.
    let back = |l: usize, side: f64, x: f64, u: [f64; 2]| {
        let line = &lines[l];
        let (c, h, _) = at_x(line, x);
        let n = left(u);
        let q = [c[0] + side * h * n[0], c[1] + side * h * n[1]];
        h + units(width(q, &ends[side_of(l, side)], full_m(line), k, r, mpu(q), false), q)
    };
    for (n, list) in pieces.iter().enumerate() {
        let (l, side) = (n / 2, if n % 2 == 1 { 1.0 } else { -1.0 });
        let line = &lines[l];
        for piece in list {
            let q0 = at_x(line, piece.x[0]).0;
            let xs = piece_points(line, side, &ends[n], full_m(line), ramp, mpu(q0), piece.x);
            if xs.len() < 2 {
                continue;
            }
            let dirs = segment_dirs(line, &xs);
            let outer = xs.iter().enumerate().map(|(j, &x)| back(l, side, x, dirs[j.min(dirs.len() - 1)])).collect();
            slab_stroke(line, &xs, side, outer, &mut rings[n]);
        }
    }
    // Each side's end normal and back edge at a point; a pie fills the gap on the outer side of two lines' ends.
    let edge = |(l, side, arm): (usize, f64, Arm)| {
        let line = &lines[l];
        let seg = if arm.dir > 0 { arm.at } else { arm.at.saturating_sub(1) };
        let u = unit(line.p[seg], line.p[(seg + 1).min(line.p.len() - 1)]).unwrap_or([1.0, 0.0]);
        let n = left(u);
        ([side * n[0], side * n[1]], back(l, side, arm.at as f64, u))
    };
    let pie = |pos: P, (na, da): ([f64; 2], f64), (nb, db): ([f64; 2], f64)| {
        let turn = libm::atan2(na[0] * nb[1] - na[1] * nb[0], na[0] * nb[0] + na[1] * nb[1]);
        let mut out = Vec::new();
        if turn > 0.0 {
            pie_between(pos, da, db, na, nb, turn, [&[], &[]], &mut out);
        } else if turn < 0.0 {
            pie_between(pos, db, da, nb, na, -turn, [&[], &[]], &mut out);
        }
        out
    };
    // A pie joins two pieces that both still end at the point.
    let joined = |(l, side, arm): (usize, f64, Arm)| {
        let x = arm.at as f64;
        pieces[side_of(l, side)].iter().any(|p| (0..2).any(|k| p.tip[k] == Tip::Join && p.x[k] == x))
    };
    for (pos, sides) in joins.iter().filter(|(_, sides)| sides.iter().all(|&s| joined(s))) {
        let fill = pie(*pos, edge(sides[0]), edge(sides[1]));
        for (l, side, _) in sides {
            rings[side_of(*l, *side)].extend(fill.iter().cloned());
        }
        // Each slab goes on `INSET` units past the joint, over the other's end: two slabs of one road side leave no
        // ground between their ends.
        for &(l, side, arm) in sides {
            let (n, back_d) = edge((l, side, arm));
            let line = &lines[l];
            let c = [f64::from(pos[0]), f64::from(pos[1])];
            let u = unit(line.p[arm.at], line.p[arm.at.wrapping_add_signed(isize::from(arm.dir))]).unwrap_or([0.0; 2]);
            let at = |d: f64, past: f64| round([c[0] + d * n[0] - past * u[0], c[1] + d * n[1] - past * u[1]]);
            let h = line.h[arm.at] / 2.0;
            push_positive(
                vec![at(h, 0.0), at(back_d, 0.0), at(back_d, INSET), at(h, INSET)],
                &mut rings[side_of(l, side)],
            );
        }
    }
    // A run-in goes on only from a slab that still reaches its point.
    for &(n, arm, p, s, x) in
        onto.iter().filter(|o| pieces[o.0].iter().any(|p| p.x[0] <= o.1.at as f64 && o.1.at as f64 <= p.x[1]))
    {
        // The slab goes on past the point along the partner at its full width, to where the other road cuts it.
        let (l, side) = (n / 2, if n % 2 == 1 { 1.0 } else { -1.0 });
        let partner = &lines[p.line];
        let full = full_m(&lines[l]);
        let (lo, hi) = ((p.at as f64).min(x), (p.at as f64).max(x));
        let mut xs = vec![lo];
        xs.extend((libm::floor(lo) as usize + 1..libm::ceil(hi) as usize).map(|i| i as f64));
        xs.push(hi);
        let outer = xs.iter().map(|&v| at_x(partner, v).1 + units(full, at_x(partner, v).0)).collect();
        slab_stroke(partner, &xs, s, outer, &mut rings[n]);
        let pos = partner.p[p.at];
        let start = partner.h[p.at] + units(full, at_x(partner, p.at as f64).0);
        let at_partner = (edge((p.line, s, p)).0, start);
        rings[n].extend(pie(pos, edge((l, side, arm)), at_partner));
    }
    // A slab that ends at a junction stops `INSET` units inside the kerb of each other road that its end meets there: that
    // road's carriageway hides the slab, and past the kerb the slab would show through any gap between the carriageway
    // and the fans of the point.
    let mut inside: Vec<Rings> = vec![Vec::new(); rings.len()];
    for &(n, pi, k) in &stops {
        let arm = points[pi].arms[k];
        let line = &lines[arm.line];
        if line.rail || line.sec.water {
            continue;
        }
        // The arm's samples within `extent_m` of the point.
        let reach = units(ctx.rules.plan.extent_m, at_x(line, arm.at as f64).0);
        let (mut at, mut length) = (vec![arm.at], 0.0);
        while let Some(j) = (at.last().unwrap().checked_add_signed(isize::from(arm.dir))).filter(|&j| j < line.p.len())
        {
            let (a, b) = (line.p[*at.last().unwrap()], line.p[j]);
            length += libm::hypot(f64::from(b[0] - a[0]), f64::from(b[1] - a[1]));
            at.push(j);
            if length >= reach {
                break;
            }
        }
        let p: Vec<P> = at.iter().map(|&i| line.p[i]).collect();
        let d: Vec<f64> = at.iter().map(|&i| (line.h[i] - INSET).max(0.0)).collect();
        let dirs: Vec<Option<[f64; 2]>> = p.windows(2).map(|w| unit(w[0], w[1])).collect();
        pieces_along(&p, &d, &dirs, [&[], &[]], [false, false], false, &mut inside[n]);
    }
    let rank = ctx.rules.plan.rank(Rank::Sidewalk);
    let cands = (rings.into_iter().enumerate())
        .filter(|(_, r)| !r.is_empty())
        .map(|(n, rings)| {
            let (l, s) = (n / 2, (n % 2) as u8);
            let line = &lines[l];
            let label = Label {
                owner: Owner::Terrain,
                surface: Surface::Sidewalk,
                rule: HeightRule::KerbOffset,
                material: Some(line.way),
                rank,
                reach_m: line.sec.reach_m as f32,
                ..TERRAIN
            };
            let rings = union(&rings, [0, 0]);
            Cand {
                rings: if inside[n].is_empty() {
                    rings
                } else {
                    boolean(&rings, &inside[n], OverlayRule::Difference, [0, 0])
                },
                label,
                key: (rank, line.sec.rank as u8, s),
                glob: None,
                line: l,
                relabel: None,
                beyond: Vec::new(),
                fill: None,
                discs: Vec::new(),
            }
        })
        .collect();
    Walk { cands, ends }
}

#[cfg(test)]
mod tests {
    use crate::faces::check::sidewalk_on_decks;
    use crate::faces::heights::check::terrain_at;
    use crate::faces::heights::{height_at, height_at_sides, kerb, Step};
    use crate::faces::records::{self, find, label};
    use crate::faces::tests::{at, cell, input_of, line, plane, road, Line};
    use crate::faces::{Rules, Surface};
    use crate::graph::build;
    use crate::CellInput;

    struct Built {
        words: Vec<u32>,
        input: CellInput,
    }

    fn built(lines: &[Line]) -> Built {
        let rules = Rules::embedded();
        let mut input = input_of(cell(), lines);
        input.terrain = plane(cell(), &|_, _| 500.0);
        let graph = build(cell(), &input, &rules.sections);
        let words = records::build(&graph, &input, rules, cell(), 0, true).near.words;
        Built { words, input }
    }

    impl Built {
        fn q(&self, m: [f64; 2]) -> [f64; 2] {
            let (g, o) = (at(m), cell().origin());
            [(g.x - o.x) as f64, (g.y - o.y) as f64]
        }

        fn surface(&self, m: [f64; 2]) -> Option<u32> {
            find(&self.words, self.q(m)).map(|id| label(&self.words, id)[0] & 0xff)
        }

        fn walks(&self, m: [f64; 2]) -> bool {
            self.surface(m) == Some(Surface::Sidewalk as u32)
        }

        fn h(&self, m: [f64; 2]) -> f64 {
            let q = self.q(m);
            let t = terrain_at(&self.input.terrain, cell(), q).unwrap();
            height_at(&self.words, q, find(&self.words, q), t).h
        }

        /// The kerb's rise at m read with the sidewalk label found at `on`.
        fn rise(&self, m: [f64; 2], on: [f64; 2]) -> f64 {
            kerb::rise_at(&self.words, self.q(m), find(&self.words, self.q(on)))
        }
    }

    /// A residential road east from x0 with a sidewalk on its south (the bake's right: bit 2) up to x = 0.
    fn walking(points: &[[f64; 2]], bits: &[u8]) -> Line {
        let mut l = road(points);
        l.walk = bits.to_vec();
        l
    }

    const KERB_M: f64 = 0.12;
    const H: f64 = 2.5;
    const W: f64 = 1.5;

    #[test]
    fn a_sidewalk_whose_bit_ends_tapers_to_its_kerb_which_stays_straight() {
        let c = built(&[walking(&[[-300.0, 0.0], [0.0, 0.0], [300.0, 0.0]], &[2, 0, 0])]);
        let walk = Rules::embedded().plan.walk;
        let full = -(walk.reach_m(W));
        // Full width, and the full kerb, a ramp's reach before the tip.
        assert!(c.walks([full, H + W - 0.05]) && c.walks([full, H + 0.05]));
        assert!((c.h([full, H + 0.5]) - c.h([full, H - 0.05]) - KERB_M).abs() < 1e-3);
        // The kerb stays straight through the taper and past its tip.
        for x in [-20.0, full, -1.0, -0.2, 0.5, 20.0] {
            assert_eq!(c.surface([x, H - 0.05]), Some(Surface::Carriageway as u32), "{x}");
            assert!(!c.walks([x, -H - 0.2]), "{x}: no sidewalk on the north");
        }
        assert!(!c.walks([0.5, H + 0.1]) && !c.walks([-0.3, H + 0.6]));
        // No width and no rise at the tip; the rise grows with the width.
        let on = [full, H + 0.5];
        assert!(c.rise([0.0, H + 0.01], on).abs() < 1e-3);
        assert!(c.rise([-0.5, H + 0.01], on) < c.rise([-1.5, H + 0.01], on));
        assert!((c.rise([full, H + 0.01], on) - KERB_M).abs() < 1e-6);
    }

    #[test]
    fn a_joint_bent_five_degrees_keeps_one_slab_on_both_sides_with_its_full_kerb() {
        let a = 5f64.to_radians();
        let end = [100.0 * libm::cos(a), 100.0 * libm::sin(a)];
        let c = built(&[walking(&[[-100.0, 0.0], [0.0, 0.0]], &[3, 0]), walking(&[[0.0, 0.0], end], &[3, 0])]);
        // Across the joint on both sides, along the bisector's normal at the back edge less 1 cm.
        let n = [-libm::sin(a / 2.0), libm::cos(a / 2.0)];
        for side in [1.0, -1.0] {
            for d in [H + 0.3, H + W - 0.01] {
                let m = [side * d * n[0], side * d * n[1]];
                assert!(c.walks(m), "side {side}, {d} m out: {:?}", c.surface(m));
            }
            let m = [side * (H + W / 2.0) * n[0], side * (H + W / 2.0) * n[1]];
            assert!((c.rise(m, m) - KERB_M).abs() < 1e-6, "side {side}: no taper at the joint");
        }
    }

    #[test]
    fn a_t_where_both_sides_walk_carries_the_slab_round_its_corner() {
        // A road east to west walks on its south; one south from it walks on its east (the bake's left: bit 1).
        let main = walking(&[[-100.0, 0.0], [0.0, 0.0], [100.0, 0.0]], &[2, 2, 0]);
        let side = walking(&[[0.0, 0.0], [0.0, 100.0]], &[1, 0]);
        let c = built(&[main, side]);
        let sections = &Rules::embedded().sections;
        let rho = sections.way("road", &[("highway".into(), "residential".into())].into(), false).corner_radius_walk_m;
        // The round's centre lies a radius off both kerbs; the ring between it and the kerb, either side of the
        // bisector, and its rise is the kerb's.
        let c0 = H + rho;
        for deg in [10.0, 30.0, 44.0, 45.0, 46.0, 60.0, 80.0] {
            let a = f64::to_radians(180.0 + deg);
            let m = [c0 + (rho - W / 2.0) * libm::cos(a), c0 + (rho - W / 2.0) * libm::sin(a)];
            assert!(c.walks(m), "{deg}°: {:?}", c.surface(m));
            assert!((c.rise(m, m) - KERB_M).abs() < 1e-6, "{deg}°");
        }
    }

    #[test]
    fn a_t_where_one_side_walks_runs_the_slab_at_full_width_to_the_other_road() {
        let main = walking(&[[-100.0, 0.0], [0.0, 0.0], [100.0, 0.0]], &[2, 2, 0]);
        let c = built(&[main, road(&[[0.0, 0.0], [0.0, 100.0]])]);
        for x in [-H - 0.1, H + 0.1] {
            assert!(c.walks([x, H + W - 0.05]), "{x}: the back edge at full width");
        }
        assert_eq!(c.surface([0.0, H + W / 2.0]), Some(Surface::Carriageway as u32));
        // No slab in the sector past the back edge.
        for m in [[H + 1.0, H + W + 0.3], [H + 0.2, H + 5.0], [H + 3.0, H + 3.0]] {
            assert!(!c.walks(m), "{m:?}");
        }
    }

    #[test]
    fn a_slab_runs_into_a_side_road_past_the_point_on_the_through_partner_line() {
        // The through road is split at the junction; the side road leans east, so it crosses the west slab's middle
        // line past the point, on the east line.
        let west = walking(&[[-100.0, 0.0], [0.0, 0.0]], &[2, 0]);
        let east = walking(&[[0.0, 0.0], [100.0, 0.0]], &[2, 0]);
        let c = built(&[west, east, road(&[[0.0, 0.0], [40.0, 100.0]])]);
        for m in [[-1.6, H + W - 0.05], [-2.2, H + 0.3], [-3.0, H + W - 0.05]] {
            assert!(c.walks(m), "{m:?}: the back edge at full width");
            assert!((c.rise(m, m) - KERB_M).abs() < 1e-6, "{m:?}: the full kerb");
        }
    }

    #[test]
    fn a_ring_stands_only_where_both_slabs_reach_it_and_else_the_slab_runs_into_the_other_road() {
        // As the T above, but the side road walks only on its first 6 m: past the ring's foot its piece shows its full
        // width along less than its width, so it is no slab, and the ring that it would reach is none either. The main
        // road's slab then runs at full width into the side road, as where only one side walks.
        let main = walking(&[[-100.0, 0.0], [0.0, 0.0], [100.0, 0.0]], &[2, 2, 0]);
        let side = walking(&[[0.0, 0.0], [0.0, 6.0], [0.0, 100.0]], &[1, 0, 0]);
        let c = built(&[main, side]);
        let sections = &Rules::embedded().sections;
        let rho = sections.way("road", &[("highway".into(), "residential".into())].into(), false).corner_radius_walk_m;
        let c0 = H + rho;
        assert!(!c.walks([H + W / 2.0, c0 + 0.3]), "no slab on the side road");
        assert!(!c.walks([H + 1.0, H + W + 0.3]) && !c.walks([H + 3.0, H + 3.0]), "no ring round the corner");
        for x in [-H - 0.1, H + 0.1] {
            assert!(c.walks([x, H + W - 0.05]), "{x}: the back edge at full width at the side road");
        }
    }

    #[test]
    fn a_slab_end_that_a_lower_face_meets_turns_back() {
        // The slab runs at full width to the side road, whose carriageway meets its back edge a kerb lower; on flat
        // ground only a slab stands over a face that meets it.
        let main = walking(&[[-100.0, 0.0], [0.0, 0.0], [100.0, 0.0]], &[2, 2, 0]);
        let c = built(&[main, road(&[[0.0, 0.0], [0.0, 100.0]])]);
        let edges = records::outline_words(&c.words).as_chunks::<{ records::EDGE }>().0;
        let height = |e: &[u32; records::EDGE], end: usize| f64::from(f32::from_bits(e[4 + end]));
        let mut at: std::collections::BTreeMap<[i32; 2], Vec<f64>> = std::collections::BTreeMap::new();
        for e in edges {
            let (a, b) = records::edge_ends(e);
            at.entry(a).or_default().push(height(e, 0));
            at.entry(b).or_default().push(height(e, 1));
        }
        let back = -(records::TURN_STEPS as i16);
        let mut kerb_ends = 0;
        for e in edges {
            let (a, b) = records::edge_ends(e);
            for (end, x, turn) in [(0, a, e[9] as u16 as i16), (1, b, (e[8] >> 16) as u16 as i16)] {
                let low = at[&x].iter().copied().fold(f64::INFINITY, f64::min);
                let kerb = height(e, end) - low > crate::faces::heights::check::STEP_M;
                assert_eq!(turn == back, kerb, "end {x:?}: {} over {low}", height(e, end));
                kerb_ends += usize::from(kerb);
            }
        }
        assert!(kerb_ends > 0, "no slab end meets the side road");
    }

    #[test]
    fn a_slab_tapers_before_a_rail_arm() {
        let main = walking(&[[-100.0, 0.0], [0.0, 0.0], [100.0, 0.0]], &[2, 2, 0]);
        let rail = line("railway", &[("railway", "rail")], &[[0.0, 0.0], [0.0, 100.0]]);
        let c = built(&[main, rail]);
        let sections = &Rules::embedded().sections;
        let sec = sections.way("railway", &[("railway".into(), "rail".into())].into(), false);
        let half = sec.half_m + sec.shoulder_m + sec.verge_m;
        // Its tip lies at the rail's core, and the ramp starts there.
        assert!(!c.walks([-(half + 0.5), H + 0.5]) && c.walks([-(half + 0.5), H + 0.05]));
        assert!(c.walks([-(half + Rules::embedded().plan.walk.reach_m(W)), H + W - 0.05]));
    }

    #[test]
    fn a_slab_tapers_before_a_road_that_meets_its_way_at_no_point() {
        // A road from 20 m west of the point on, whose carriageway covers the outer half metre of the main road's slab
        // and meets the main road nowhere: the slab beside it is cut out, and it stands farther west.
        let main = walking(&[[-100.0, 0.0], [0.0, 0.0], [100.0, 0.0]], &[2, 2, 0]);
        let sections = &Rules::embedded().sections;
        let half = sections.way("road", &[("highway".into(), "residential".into())].into(), false).half_m;
        let c = built(&[main, road(&[[-20.0, H + W + half - 0.5], [40.0, H + W + half - 0.5]])]);
        assert!(!c.walks([0.0, H + 0.3]) && !c.walks([0.0, H + W - 0.7]));
        assert!(c.walks([-60.0, H + 0.3]) && c.walks([-60.0, H + W - 0.05]));
    }

    #[test]
    fn a_deck_sample_near_the_end_does_not_cut_the_approach_walk() {
        let deck = line(
            "road",
            &[("highway", "residential"), ("bridge", "yes"), ("deck", "1")],
            &[[0.0, 0.0], [0.2, 0.0], [9.8, 0.0], [10.0, 0.0]],
        );
        let rules = Rules::embedded();
        let input = input_of(cell(), &[deck]);
        let graph = build(cell(), &input, &rules.sections);
        let decks = crate::faces::ceiling_lines(&graph, &input, rules, cell());
        let stroke = super::Stroke::deck(&decks[0]);
        for (x, inside) in [(-0.2, false), (0.2, true), (9.8, true), (10.2, false)] {
            let p = cell().local(at([x, H])).unwrap();
            assert_eq!(stroke.holds([p.x.into(), p.y.into()], 0.0), inside);
        }
    }

    #[test]
    fn a_slab_at_a_junction_where_a_deck_starts_stays_off_the_deck() {
        let deck =
            line("road", &[("highway", "residential"), ("bridge", "yes"), ("deck", "1")], &[[0.0; 2], [60.0, 0.0]]);
        let main = walking(&[[-100.0, 0.0], [0.0, 0.0]], &[3, 0]);
        let side = walking(&[[0.0, 0.0], [0.0, 100.0]], &[3, 0]);
        let lines = [main, side, deck];
        let rules = Rules::embedded();
        let input = input_of(cell(), &lines);
        let graph = build(cell(), &input, &rules.sections);
        let plan = crate::faces::build(&graph, &input, rules, cell(), 0, true);
        assert!(plan.faces.iter().any(|f| f.surface == Surface::Sidewalk));
        assert_eq!(sidewalk_on_decks(&plan, &graph, &input, rules), Vec::<[i32; 2]>::new());
    }

    #[test]
    fn a_straight_kerb_is_the_kerb_step() {
        let c = built(&[walking(&[[-300.0, 0.0], [300.0, 0.0]], &[2, 0])]);
        let (q, a, b) = (c.q([0.0, H]), c.q([0.0, H + 0.1]), c.q([0.0, H - 0.1]));
        let labels = [find(&c.words, a), find(&c.words, b)];
        let t = terrain_at(&c.input.terrain, cell(), q).unwrap();
        let sides = height_at_sides(&c.words, q, labels, t);
        assert_eq!(sides[0].step, Step::Kerb);
        assert!((sides[0].h - sides[1].h - KERB_M).abs() < 1e-3);
    }
}
