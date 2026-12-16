//! The floor of a tube between its openings: the crown's shell lies a slab under each way on top, within the grade of
//! the class, and the section gets lower where the grade does not allow that.

use std::collections::BTreeMap;

use obc_ground_plan::faces::Rules as PlanRules;
use obc_trailview_parts::Station;
use serde_json::{json, Value};

use super::rooms::{hold, Bound, Outline, Place, Rooms, MERGE_M};
use super::{distance, nearest, segment_m, Input, Point, Tube};
use crate::geometry::{bounds, interp, Boxes};
use crate::{metres, roads};

/// A way that can lie over a room: its curve with heights, the depth of its underside under the curve, its outer
/// half-width and its at-grade band; or a room over others (`Upper`), whose heights are its floor.
struct Over {
    points: Vec<[f64; 2]>,
    z: Vec<f64>,
    depth: f64,
    outer: f64,
    band: f64,
    room: Option<Upper>,
}

/// A room over others: the room, the metres along it of each point of its curve, and the rooms under it, each with
/// whether only its height goes lower (the two lie side by side) or its floor too (they cross).
struct Upper {
    room: usize,
    s: Vec<f64>,
    under: Vec<(usize, bool)>,
}

/// A way over a point of a room: its number among the ways over the room, its height at its nearest point (of a room
/// over this one, the road solver's: its floor where that room has one, at its metres `upper`) and its depth, the
/// metres along the chain of that point's foot and the road solver's height of the chain there, and the at-grade band
/// of the way and the room.
#[derive(Clone)]
struct Above {
    way: usize,
    height: f64,
    upper: Option<(usize, f64)>,
    depth: f64,
    along: f64,
    base: f64,
    band: f64,
}

impl Above {
    /// Its height, with the floor of a room over this one where it has one.
    fn height(&self, out: &[Option<Floor>]) -> f64 {
        self.upper.and_then(|(r, m)| out[r].as_ref().map(|f| f.at(m).0)).unwrap_or(self.height)
    }
}

/// A read of a way over a chord: the metres along the room, the point there and the way.
type Read = (f64, [f64; 2], Above);

/// A room with a part where the floor pass reads it: its vertices (metres along its curve), the road solver's
/// heights and the points there, the reads of the ways over it (per chord and segment of a way, the chord and its
/// reads along it), and those ways among `overs` in their numbers.
struct Site {
    s: Vec<f64>,
    z: Vec<f64>,
    xy: Vec<[f64; 2]>,
    reads: Vec<(usize, Vec<Read>)>,
    ways: Vec<usize>,
}

/// Per vertex of a room the undersides of the ways on top, and the least underside of a room on top beside it; and each
/// read of a way on top or a room beside: its metres along the room and its underside.
type Capped = (Vec<Vec<f64>>, Vec<f64>, Vec<(f64, f64)>);

/// Per room with a part, each segment of a way within reach of its line (the way, the segment and the metres of the
/// line within its reach) and its vertices.
type Reaches = (Vec<(usize, usize, [f64; 2])>, Vec<f64>);

/// The floor of a room: per vertex its metres, the road solver's height, the floor and the inside height; of a room of
/// lanes, per lane its floor and its inside height at each vertex.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Floor {
    pub s: Vec<f64>,
    pub z: Vec<f64>,
    pub f: Vec<f64>,
    pub h: Vec<f64>,
    pub lanes: Vec<(Vec<f64>, Vec<f64>)>,
}

impl Floor {
    /// The floor and the inside height at metres s: exact at a vertex.
    pub fn at(&self, s: f64) -> (f64, f64) {
        (interp(s, &self.s, &self.f), interp(s, &self.s, &self.h))
    }
}

/// Per vertex the undersides of the ways on top, and the least underside of a room on top that only lowers the
/// section; and the reads of both: their metres and their undersides.
type Tops<'a> = (&'a [Vec<f64>], &'a [f64], &'a [(f64, f64)]);

/// The floor of a line of metres `s` and road solver's heights `z` from opening to opening: `under` holds per vertex
/// the undersides of the ways on top there, `ceiling` the least underside of a room on top that only lowers the
/// section, `reads` the metres and the underside of each read of both; `grade` is the grade of the class, `height` and
/// `least` the inside height and the least height of the group, `shell` the shell of the crown.
pub(crate) fn floor(
    (s, z): (&[f64], &[f64]),
    (under, ceiling, reads): Tops,
    grade: f64,
    (height, least): (f64, f64),
    shell: f64,
) -> Floor {
    let n = s.len();
    // The cap: the floor under which the crown's shell clears the underside of each way on top of the vertex.
    let cap: Vec<f64> =
        under.iter().map(|u| u.iter().copied().fold(f64::INFINITY, f64::min) - shell - height).collect();
    // A chord may rise by the grade of the class, or by as much as the road solver's chord there.
    let rise: Vec<f64> = (1..n).map(|i| (grade * (s[i] - s[i - 1])).max((z[i] - z[i - 1]).abs())).collect();
    let mut f: Vec<f64> = (0..n).map(|i| if i == 0 || i + 1 == n { z[i] } else { z[i].min(cap[i]) }).collect();
    for i in 1..n {
        f[i] = f[i].min(f[i - 1] + rise[i - 1]);
    }
    for i in (0..n - 1).rev() {
        f[i] = f[i].min(f[i + 1] + rise[i]);
    }
    // The cones of the two openings keep the rise of each chord too, so the floor holds the heights of both.
    let mut down = 0.0;
    for i in 0..n {
        down += if i > 0 { rise[i - 1] } else { 0.0 };
        f[i] = f[i].max(z[0] - down);
    }
    let mut up = 0.0;
    for i in (0..n).rev() {
        up += if i + 1 < n { rise[i] } else { 0.0 };
        f[i] = f[i].max(z[n - 1] - up);
    }
    let mut h: Vec<f64> = (0..n)
        .map(|i| {
            let h = if f[i] > cap[i] { (height - (f[i] - cap[i])).max(least).min(height) } else { height };
            h.min((ceiling[i] - shell - f[i]).max(least))
        })
        .collect();
    // The roof is a line between two vertices, and it stays under each read on the chord. Where the vertices' heights
    // do not hold it (one is at its least height), the other vertex is lower by what the line needs, to its least.
    for &(m, top) in reads {
        let i = s.partition_point(|&x| x <= m).clamp(1, n - 1) - 1;
        let u = ((m - s[i]) / (s[i + 1] - s[i]).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
        let room = top - shell - (f[i] + u * (f[i + 1] - f[i]));
        for (v, w, other) in [(i + 1, u, i), (i, 1.0 - u, i + 1)] {
            if w > 0.0 {
                h[v] = h[v].min(((room - (1.0 - w) * h[other]) / w).max(least));
            }
        }
    }
    Floor { s: s.to_vec(), z: z.to_vec(), f, h, lanes: Vec::new() }
}

/// The shares along p-q that lie within `reach` metres of the segment a-b: one run, because the metres to a segment
/// are convex along a line.
fn within(p: [f64; 2], q: [f64; 2], (a, b): ([f64; 2], [f64; 2]), reach: f64) -> Option<[f64; 2]> {
    let at = |t: f64| segment_m([p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])], a, b);
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if at(m1) <= at(m2) {
            hi = m2;
        } else {
            lo = m1;
        }
    }
    let best = (lo + hi) / 2.0;
    if at(best) > reach {
        return None;
    }
    let edge = |mut inside: f64, mut outside: f64| {
        if at(outside) <= reach {
            return outside;
        }
        for _ in 0..40 {
            let mid = (inside + outside) / 2.0;
            if at(mid) <= reach {
                inside = mid;
            } else {
                outside = mid;
            }
        }
        inside
    };
    Some([edge(best, 0.0), edge(best, 1.0)])
}

/// The box of the points grown by `m` metres.
fn grown(points: &[[f64; 2]], m: f64) -> [f64; 4] {
    let b = bounds(points);
    let u = m / metres((b[1] + b[3]) / 2.0);
    [b[0] - u, b[1] - u, b[2] + u, b[3] + u]
}

/// The ways that can lie over the lines (`reach`: the half-width of each line with its shell): every way with heights
/// but a gallery and a tunnel (a room over another is an `Upper`), with its curve (`roads::polyline`).
fn overs(lines: &[(Vec<[f64; 2]>, f64)], input: &Input) -> Vec<Over> {
    let sections = &PlanRules::embedded().sections;
    let index = Boxes::new(&lines.iter().map(|(ps, reach)| grown(ps, *reach)).collect::<Vec<_>>());
    let mut out = Vec::new();
    for &(kind, tags, parts) in &input.ways {
        if kind == "gallery" || kind == "tunnel" {
            continue;
        }
        let outer = input.widths.way(kind, tags, false).outer_m();
        for part in parts.iter().filter(|p| p.z.is_some() && p.points.len() >= 2) {
            let curve = roads::polyline(part);
            if index.overlapping(grown(&curve.points, outer)).is_empty() {
                continue;
            }
            out.push(Over {
                points: curve.points,
                z: curve.z.unwrap(),
                depth: tags.get("deck").and_then(|s| s.parse().ok()).unwrap_or(input.rules.bake.slab_m),
                outer,
                band: sections.way(kind, tags, false).snap_height_m,
                room: None,
            });
        }
    }
    out
}

/// An opening of a room as its floor pass needs it: its ring on the frame line, the most that its ceiling may rise to
/// under a deck, and the metres that its part runs in (`obc_trailview_parts::need`).
#[derive(Clone, Copy)]
pub(crate) struct Front {
    pub frame: Option<Station>,
    pub ceiling: f64,
    pub part_m: f64,
}

impl Front {
    pub const NONE: Front = Front { frame: None, ceiling: f64::INFINITY, part_m: 0.0 };
}

/// The floors of the rooms with a part (`spans`: the metres of their two openings; `half` and `height` their inside
/// half-width and height), and their counts. The ways on top are read over a room's width. The floor rule runs once
/// per arm from opening to opening, at the vertices of each room that it runs in, under the ways on top there; a room's
/// floor is the lowest of its lanes'. A room over another in a run of over and under (`Rooms::over`) is a way on top of
/// it, its underside its floor less `slab_m`: the arms are solved from the highest down.
pub(crate) fn floors(
    rooms: &Rooms,
    fronts: &[[Front; 2]],
    (spans, boxed): (&[Option<[f64; 2]>], &[bool]),
    (half, height): (&[f64], &[f64]),
    input: &Input,
) -> (Vec<Option<Floor>>, Value) {
    let tubes = &rooms.tubes;
    let b = &input.rules.bake;
    let sections = &PlanRules::embedded().sections;
    let with: Vec<usize> = (0..tubes.len()).filter(|&t| spans[t].is_some()).collect();
    let lines: Vec<Vec<Point>> = with.iter().map(|&t| line(&tubes[t], spans[t].unwrap())).collect();
    let boxes: Vec<(Vec<[f64; 2]>, f64)> =
        (with.iter().zip(&lines)).map(|(&t, l)| (l.iter().map(|q| q.p).collect(), half[t] + b.shell_m)).collect();
    let mut overs = overs(&boxes, input);
    // The rooms over others, each once, as ways on top.
    let mut uppers: BTreeMap<usize, Vec<(usize, bool)>> = BTreeMap::new();
    for &(u, t, height_only) in &rooms.over {
        if spans[u].is_some() && spans[t].is_some() {
            uppers.entry(u).or_default().push((t, height_only));
        }
    }
    for (&u, under) in &uppers {
        let points = line(&tubes[u], spans[u].unwrap());
        overs.push(Over {
            points: points.iter().map(|q| q.p).collect(),
            z: points.iter().map(|q| q.z).collect(),
            depth: b.slab_m,
            outer: half[u] + b.shell_m,
            band: 0.0,
            room: Some(Upper { room: u, s: points.iter().map(|q| q.s).collect(), under: under.clone() }),
        });
    }
    // Each segment of a way over a line, its box grown by the way's outer half-width.
    let segments: Vec<(usize, usize)> =
        (overs.iter().enumerate()).flat_map(|(o, w)| (0..w.points.len() - 1).map(move |k| (o, k))).collect();
    let index = Boxes::new(
        &segments.iter().map(|&(o, k)| grown(&overs[o].points[k..k + 2], overs[o].outer)).collect::<Vec<_>>(),
    );
    let arms_of = |t: usize| rooms.lanes[t].iter().map(|l| l.arm);
    let mut lanes_of: Vec<Vec<(usize, usize)>> = vec![Vec::new(); rooms.arms.len()];
    for &t in &with {
        for (k, arm) in arms_of(t).enumerate() {
            lanes_of[arm].push((t, k));
        }
    }
    // From the highest arm down: an arm after each arm of each room over a room that it runs in, so the floors of those
    // rooms are known; arms over each other in turn in their order. A room's floor comes with its last arm's.
    let mut above: Vec<Vec<usize>> = vec![Vec::new(); rooms.arms.len()];
    for (&u, under) in &uppers {
        for x in under.iter().flat_map(|&(t, _)| arms_of(t)) {
            above[x].extend(arms_of(u).filter(|&y| y != x));
        }
    }
    let arms: Vec<usize> = (0..rooms.arms.len()).filter(|&x| !lanes_of[x].is_empty()).collect();
    let (mut order, mut placed) = (Vec::new(), vec![false; rooms.arms.len()]);
    while order.len() < arms.len() {
        let next = (arms.iter().copied())
            .find(|&x| !placed[x] && above[x].iter().all(|&y| placed[y]))
            .or_else(|| arms.iter().copied().find(|&x| !placed[x]))
            .unwrap();
        placed[next] = true;
        order.push(next);
    }
    let index_of = |t: usize| with.iter().position(|&w| w == t).unwrap();
    // Per room with a part, the segments of the ways within reach of its line and its vertices; they read no way, so
    // a room over another is read where its floor bends: at its vertices.
    let vertices_of = |k: usize| -> Reaches {
        let t = with[k];
        let (points, (ps, shell_half)) = (&lines[k], &boxes[k]);
        let tube = &tubes[t];
        let reach_of = |o: &Over| o.outer + shell_half;
        // The segments of the ways near a box, and of the rooms over this one.
        let on = |o: usize| overs[o].room.as_ref().is_none_or(|u| u.under.iter().any(|x| x.0 == t));
        let near = |area: [f64; 4]| {
            let rooms = (overs.len() - uppers.len()..overs.len())
                .flat_map(|o| (0..overs[o].points.len() - 1).map(move |k| (o, k)));
            (index.overlapping(area).into_iter()).map(|i| segments[i]).chain(rooms).filter(move |&(o, _)| on(o))
        };
        // Per segment of a way near the line, the metres of the line within its reach.
        let mut reaches: Vec<(usize, usize, [f64; 2])> = Vec::new();
        for j in 0..ps.len() - 1 {
            let ds = points[j + 1].s - points[j].s;
            for (o, k) in near(grown(&ps[j..j + 2], *shell_half)) {
                let w = &overs[o];
                if let Some([a, e]) = within(ps[j], ps[j + 1], (w.points[k], w.points[k + 1]), reach_of(w)) {
                    reaches.push((o, k, [points[j].s + a * ds, points[j].s + e * ds]));
                }
            }
        }
        // The vertices: the curve's, and the ends of each stretch of the tube within the reach of a way that can lower
        // the floor, each with the sign of the metres out of the reach.
        let mut runs: BTreeMap<usize, Vec<[f64; 2]>> = BTreeMap::new();
        for &(o, _, r) in &reaches {
            runs.entry(o).or_default().push(r);
        }
        let mut extra: Vec<(f64, f64)> = Vec::new();
        for (_, mut list) in runs {
            list.sort_by(|x, y| x[0].total_cmp(&y[0]));
            let mut run = list[0];
            for r in list.into_iter().skip(1).chain([[f64::INFINITY; 2]]) {
                if r[0] <= run[1] + MERGE_M {
                    run[1] = run[1].max(r[1]);
                } else {
                    extra.extend([(run[0], -1.0), (run[1], 1.0)]);
                    run = r;
                }
            }
        }
        let (s0, s1) = (points[0].s, points[points.len() - 1].s);
        // The openings and the joins of the ways stay; a point of the curve nearer than `vertex_gap_m` to a vertex is
        // that vertex. An end of a reach nearer than that to a vertex inside the reach lies that far past the vertex,
        // out of the reach, so a chord that leaves the reach there is short; nearer than that to another vertex, it is
        // none.
        let joins = tube.curve.stretches.iter().map(|(_, ps)| ps[0].s).filter(|&x| x > s0 && x < s1);
        let fixed: Vec<f64> = [s0, s1].into_iter().chain(joins).collect();
        let curve: Vec<f64> = points.iter().map(|q| q.s).collect();
        extra.retain(|&(e, _)| e > s0 && e < s1);
        extra.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut s = spaced(&curve, fixed.clone(), b.vertex_gap_m);
        for &(x, out) in &extra {
            let at = s.partition_point(|&k| k < x);
            let mut near = [at.checked_sub(1), (at < s.len()).then_some(at)].into_iter().flatten();
            let inside = near.find(|&i| (s[i] - x).abs() < b.vertex_gap_m && (s[i] - x) * out < -MERGE_M);
            let x = inside.map_or(x, |i| s[i] + out * b.vertex_gap_m);
            if x > s0 && x < s1 {
                s = spaced(&[x], s, b.vertex_gap_m);
            }
        }
        // Behind a seam no vertex lies within `clear` of the hole, so each ring lies wholly behind the line.
        let holes = [s0, s1].map(|x| tube.curve.at(x).0.p);
        let clear = rooms.clear[t];
        let off = |x: f64, e: usize| clear[e].is_none_or(|c| distance(tube.curve.at(x).0.p, holes[e]) >= c);
        s.retain(|&x| x == s0 || x == s1 || (off(x, 0) && off(x, 1)));
        // A room of one lane at a seam has a vertex between its ends, in the middle of its metres outside the clear of
        // each end (`vertex_gap_m` at an end with none): behind the line the part of its other end stops there
        // (`boxes::stops`). A room behind a seam that holds no such metres does not draw.
        let stop = rooms.lanes[t].len() < 2 && (0..2).any(|e| rooms.seam_at(t, e));
        if s.len() == 2 && stop {
            let [c0, c1] = clear.map(|c| c.unwrap_or(b.vertex_gap_m));
            s.insert(1, (s0 + c0 + s1 - c1) / 2.0);
        }
        let width = super::ceil_cm(half[t]);
        let mut ends = fronts[t].map(|f| End { ring: f.frame, half: width, part_m: f.part_m });
        for (e, bound) in rooms.bounds[t].iter().enumerate() {
            if let Bound::Seam(j) = *bound {
                let seam = &rooms.seams[j];
                let hole = seam.children.iter().position(|&child| child == (t, e));
                let (across, h) = hole.map_or((0.0, half[t]), |i| seam.holes[i]);
                ends[e] = End { ring: Some(frame(seam.p, seam.dir, across)), half: h, part_m: 0.0 };
            }
        }
        unfold(&mut s, &fixed, |x| tube.curve.at(x).0.p, ends, (width, b.shell_m), stop);
        (reaches, s)
    };
    let vertices: Vec<Reaches> = (0..with.len()).map(vertices_of).collect();
    // Per room with a part, its site: its vertices and the ways over them.
    let site_of = |k: usize| -> Site {
        let t = with[k];
        let (points, (_, shell_half)) = (&lines[k], &boxes[k]);
        let tube = &tubes[t];
        let reach_of = |o: &Over| o.outer + shell_half;
        let (reaches, s) = (&vertices[k].0, vertices[k].1.clone());
        let (s0, s1) = (points[0].s, points[points.len() - 1].s);
        let (ls, lz): (Vec<f64>, Vec<f64>) = points.iter().map(|q| (q.s, q.z)).unzip();
        let z: Vec<f64> = s.iter().map(|&x| interp(x, &ls, &lz)).collect();
        let xy: Vec<[f64; 2]> = s.iter().map(|&x| tube.curve.at(x).0.p).collect();
        // The foot of a point on the whole chain, past the openings to its ends, and at an end with an opening past
        // it along its end chord: its metres and the road solver's height there (past an end, the end's). It lies
        // within twice `m` of metres `at` where the point lies `m` from the chain there. At a seam the foot stays on
        // the line: a way over the room before it lies over this room too.
        let chain = line(tube, [0.0, tube.curve.len]);
        let foot = |q: [f64; 2], (at, m): (f64, f64)| {
            let first = chain.partition_point(|v| v.s < at - 2.0 * m).saturating_sub(1);
            let last = chain.partition_point(|v| v.s <= at + 2.0 * m).min(chain.len() - 1);
            let (_, j, u) = (first..last.max(first + 1))
                .map(|j| {
                    let (m, u) = nearest(q, chain[j].p, chain[j + 1].p);
                    (m, j, u)
                })
                .fold((f64::INFINITY, 0, 0.0), |a, x| if x.0 < a.0 { x } else { a });
            let (c, d) = (chain[j], chain[j + 1]);
            let e = [d.p[0] - c.p[0], d.p[1] - c.p[1]];
            let past =
                ((q[0] - c.p[0]) * e[0] + (q[1] - c.p[1]) * e[1]) / (e[0] * e[0] + e[1] * e[1]).max(f64::MIN_POSITIVE);
            let open = |e: usize| matches!(rooms.bounds[t][e], Bound::Open);
            let along = if (j == 0 && past < 0.0 && open(0)) || (j + 2 == chain.len() && past > 1.0 && open(1)) {
                past
            } else {
                u
            };
            (c.s + along * (d.s - c.s), c.z + u * (d.z - c.z))
        };
        // Segment k of way o over metres x of the room: its nearest point to the room's point there, where the foot of
        // that point on the whole chain lies within the openings grown by the way's outer half-width; its height and
        // depth there, the foot and the at-grade band of the two.
        let own_band = sections.way("tunnel", &input.tunnels[&tube.widest].0, false).snap_height_m;
        let mut local: BTreeMap<usize, usize> = BTreeMap::new();
        // A read at the share `u` of the segment, or its nearest point to the room's point where `u` is none.
        let mut read = |(o, k): (usize, usize), x: f64, u: Option<f64>| -> Option<([f64; 2], Above)> {
            let (w, p) = (&overs[o], tube.curve.at(x).0.p);
            let (a, e) = (w.points[k], w.points[k + 1]);
            let at = |u: f64| [a[0] + u * (e[0] - a[0]), a[1] + u * (e[1] - a[1])];
            let (m, u) = u.map_or_else(|| nearest(p, a, e), |u| (distance(p, at(u)), u));
            let (along, base) = foot(at(u), (x, m.max(reach_of(w))));
            if along < s0 - w.outer - MERGE_M || along > s1 + w.outer + MERGE_M {
                return None;
            }
            let c = local.len();
            let way = *local.entry(o).or_insert(c);
            let upper = w.room.as_ref().map(|r| (r.room, r.s[k] + u * (r.s[k + 1] - r.s[k])));
            let height = w.z[k] + u * (w.z[k + 1] - w.z[k]);
            Some((p, Above { way, height, upper, depth: w.depth, along, base, band: w.band.min(own_band) }))
        };
        // A way is read on each chord that its reach overlaps where its underside over the chord can bend: at the
        // ends of the overlap, and where the nearest point of a segment of its curve is an end of that segment or, of
        // a room over this one, a vertex of its floor. Between these points the underside and the floor are both
        // linear along the chord (`tops` caps the vertices). The clash count reads the crown at these points.
        let mut reads = Vec::new();
        for &(o, k, [a, e]) in reaches {
            let (w0, w1) = (overs[o].points[k], overs[o].points[k + 1]);
            let d = [w1[0] - w0[0], w1[1] - w0[1]];
            let bends: Vec<[f64; 2]> = (overs[o].room.as_ref()).map(|r| (&r.s, &vertices[index_of(r.room)].1)).map_or(
                Vec::new(),
                |(rs, upper)| {
                    let (lo, hi) = (rs[k], rs[k + 1]);
                    let on = upper.iter().filter(|&&v| v > lo && v < hi);
                    on.map(|&v| [w0[0] + (v - lo) / (hi - lo) * d[0], w0[1] + (v - lo) / (hi - lo) * d[1]]).collect()
                },
            );
            let lo = s.partition_point(|&x| x <= a + MERGE_M).saturating_sub(1);
            let hi = s.partition_point(|&x| x < e - MERGE_M).min(s.len() - 1);
            for i in lo.saturating_sub(1)..=hi.min(s.len() - 2) {
                let (x, y) = (a.max(s[i]), e.min(s[i + 1]));
                if x > y + MERGE_M {
                    continue;
                }
                // The metres along the chord where the segment's nearest point is its end c.
                let (p, q) = (xy[i], xy[i + 1]);
                let along = (q[0] - p[0]) * d[0] + (q[1] - p[1]) * d[1];
                let kink = |c: [f64; 2]| {
                    let u = ((c[0] - p[0]) * d[0] + (c[1] - p[1]) * d[1]) / along;
                    Some(s[i] + u * (s[i + 1] - s[i])).filter(|&m| along != 0.0 && m > x + MERGE_M && m < y - MERGE_M)
                };
                let mut at: Vec<f64> = [x, y]
                    .into_iter()
                    .chain([w0, w1].into_iter().chain(bends.iter().copied()).filter_map(kink))
                    .collect();
                at.sort_by(f64::total_cmp);
                at.dedup_by(|m, n| *m - *n <= MERGE_M);
                let mut got: Vec<Read> =
                    at.into_iter().filter_map(|m| read((o, k), m, None).map(|(pt, r)| (m, pt, r))).collect();
                // A room over this one is also read from its own points, at their feet on the chord, as two rooms
                // meet: at the ends of its segment and the vertices of its floor, and where the chord's normal at an
                // end of the overlap meets the segment. Between these the foot and the underside are linear too.
                if overs[o].room.is_some() {
                    let (c, len) = ([q[0] - p[0], q[1] - p[1]], s[i + 1] - s[i]);
                    let dot = |a: [f64; 2], b: [f64; 2]| a[0] * b[0] + a[1] * b[1];
                    let shares = [0.0, 1.0].into_iter().chain(
                        bends.iter().map(|b| dot([b[0] - w0[0], b[1] - w0[1]], d) / dot(d, d).max(f64::MIN_POSITIVE)),
                    );
                    let feet = shares.filter_map(|u| {
                        let v = [w0[0] + u * d[0] - p[0], w0[1] + u * d[1] - p[1]];
                        let m = s[i] + dot(v, c) / dot(c, c).max(f64::MIN_POSITIVE) * len;
                        (m > x + MERGE_M && m < y - MERGE_M).then_some((m, u))
                    });
                    // The share of the segment on the chord's normal at metres m.
                    let normal = |m: f64| {
                        let f = (m - s[i]) / len;
                        let u = dot([p[0] + f * c[0] - w0[0], p[1] + f * c[1] - w0[1]], c) / dot(d, c);
                        (dot(d, c) != 0.0 && (0.0..=1.0).contains(&u)).then_some((m, u))
                    };
                    for (m, u) in feet.chain([x, y].into_iter().filter_map(normal)) {
                        got.extend(read((o, k), m, Some(u)).map(|(pt, a)| (m, pt, a)));
                    }
                    got.sort_by(|a, b| a.0.total_cmp(&b.0));
                }
                reads.push((i, got));
            }
        }
        let mut ways: Vec<(usize, usize)> = local.iter().map(|(&o, &c)| (c, o)).collect();
        ways.sort_unstable();
        Site { s, z, xy, reads, ways: ways.into_iter().map(|(_, o)| o).collect() }
    };
    let sites: Vec<Site> = (0..with.len()).map(site_of).collect();
    let site = |t: usize| &sites[index_of(t)];
    // A tube's grade of its class and its group's least height.
    let rule = |t: &Tube| {
        let rank = input.class_names.iter().position(|c| *c == t.class);
        let grade = rank.map(|r| input.classes.rows[r].grade).filter(|g| g.is_finite()).unwrap_or(b.grade_default);
        (grade, input.rules.groups[t.group].least_height_m)
    };
    // Per vertex of room t, the undersides of the ways on top, and the least underside of a room on top beside it,
    // which only lowers its section: a way lies on top where it lies over the road solver's height of the room by more
    // than the at-grade band. A read at a vertex caps that vertex; a read inside a chord caps both, unless both
    // vertices read the way and its underside there lies at or over the line between theirs. Each of these reads also
    // holds the roof between the vertices (`floor`).
    let tops = |t: usize, out: &[Option<Floor>]| -> Capped {
        let site = site(t);
        let beside = |a: &Above| overs[site.ways[a.way]].room.as_ref().is_some_and(|u| u.under.contains(&(t, true)));
        let n = site.s.len();
        let (mut caps, mut ceilings, mut reads) = (vec![Vec::new(); n], vec![f64::INFINITY; n], Vec::new());
        for (i, got) in &site.reads {
            let (i, s) = (*i, &site.s);
            let vertex = |m: f64| [i, i + 1].into_iter().find(|&v| (s[v] - m).abs() <= MERGE_M);
            let ends = match (got.first(), got.last()) {
                (Some(a), Some(b)) if vertex(a.0) == Some(i) && vertex(b.0) == Some(i + 1) => {
                    Some((a.2.height(out), b.2.height(out)))
                }
                _ => None,
            };
            for (m, _, a) in got {
                let h = a.height(out);
                if beside(a) || h - a.base > a.band {
                    reads.push((*m, h - a.depth));
                }
                let held = ends.is_some_and(|(p, q)| h >= p + (q - p) * (m - s[i]) / (s[i + 1] - s[i]) - MERGE_M);
                let to = match vertex(*m) {
                    Some(v) => v..v + 1,
                    None if held => i..i,
                    None => i..i + 2,
                };
                for v in to {
                    if beside(a) {
                        ceilings[v] = ceilings[v].min(h - a.depth);
                    } else if h - a.base > a.band {
                        caps[v].push(h - a.depth);
                    }
                }
            }
        }
        // The frame and coping also have to fit under a deck at an opening.
        for (i, front) in [0, n - 1].into_iter().zip(fronts[t]) {
            ceilings[i] = ceilings[i].min(front.ceiling);
        }
        (caps, ceilings, reads)
    };
    // The metres along its arm of each lane of room t at the room's metres s.
    let lane_metres = |t: usize, s: f64| -> Vec<f64> {
        if rooms.lanes[t].len() < 2 {
            vec![rooms.from[t] + s]
        } else {
            rooms.places(t, s).iter().map(|p| p.s).collect()
        }
    };
    // The floor of an arm: the rule at the vertices of each room that it runs in, under the ways on top there; a
    // vertex of two rooms (on a seam's line) once, under the ways of both.
    let arm_floor = |arm: usize, out: &[Option<Floor>]| -> Floor {
        let mut samples: Vec<(f64, Vec<f64>, f64)> = Vec::new();
        let mut reads: Vec<(f64, f64)> = Vec::new();
        for &(t, k) in &lanes_of[arm] {
            let (caps, ceilings, got) = tops(t, out);
            for ((&s, cap), ceiling) in site(t).s.iter().zip(caps).zip(ceilings) {
                samples.push((lane_metres(t, s)[k], cap, ceiling));
            }
            // A room of lanes holds its roof in `lanes_floor`.
            if rooms.lanes[t].len() < 2 {
                reads.extend(got.into_iter().map(|(m, under)| (lane_metres(t, m)[k], under)));
            }
        }
        samples.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut merged: Vec<(f64, Vec<f64>, f64)> = Vec::new();
        for (m, cap, ceiling) in samples {
            match merged.last_mut() {
                Some(last) if m - last.0 < MERGE_M => {
                    last.1.extend(cap);
                    last.2 = last.2.min(ceiling);
                }
                _ => merged.push((m, cap, ceiling)),
            }
        }
        let a = &rooms.arms[arm];
        let s: Vec<f64> = merged.iter().map(|x| x.0).collect();
        let z: Vec<f64> = s.iter().map(|&m| a.curve.at(m).0.z).collect();
        let (caps, ceilings): (Vec<Vec<f64>>, Vec<f64>) = merged.into_iter().map(|x| (x.1, x.2)).unzip();
        let (grade, least) = rule(a);
        floor((&s, &z), (&caps, &ceilings, &reads), grade, (a.height, least), b.shell_m)
    };
    let mut out: Vec<Option<Floor>> = vec![None; tubes.len()];
    let mut arm_floors: Vec<Option<Floor>> = vec![None; rooms.arms.len()];
    let (mut lowered, mut low, mut at_least, mut lows) = (0, 0, 0, Vec::new());
    let (mut tops_count, mut clashes, mut tube_clashes) = (0, Vec::new(), Vec::new());
    for &x in &order {
        arm_floors[x] = Some(arm_floor(x, &out));
        let ready = |t: usize| out[t].is_none() && rooms.lanes[t].iter().all(|l| arm_floors[l.arm].is_some());
        let rooms_now: Vec<usize> = lanes_of[x].iter().map(|l| l.0).filter(|&t| ready(t)).collect();
        for t in rooms_now {
            let (site, tube) = (site(t), &tubes[t]);
            let (s0, s1) = (site.s[0], site.s[site.s.len() - 1]);
            // Each lane's floor, its inside height and the road solver's height at the room's vertices.
            let lanes: Vec<LaneFloor> = (rooms.lanes[t].iter().enumerate())
                .map(|(k, l)| {
                    let (a, f) = (&rooms.arms[l.arm], arm_floors[l.arm].as_ref().unwrap());
                    let at: Vec<f64> = site.s.iter().map(|&s| lane_metres(t, s)[k]).collect();
                    let (fl, h): (Vec<f64>, Vec<f64>) = at.iter().map(|&m| f.at(m)).unzip();
                    [fl, h, at.iter().map(|&m| a.curve.at(m).0.z).collect()]
                })
                .collect();
            let fl = if let [[f, h, _]] = &lanes[..] {
                Floor { s: site.s.clone(), z: site.z.clone(), f: f.clone(), h: h.clone(), lanes: Vec::new() }
            } else {
                let leasts: Vec<f64> = rooms.lanes[t].iter().map(|l| rule(&rooms.arms[l.arm]).1).collect();
                lanes_floor(rooms, (t, !boxed[t]), (&site.s, &lanes, &leasts), tops(t, &out), input)
            };
            // Over the floor as it is (past an opening, the chain), per way the most metres that the shell of the crown
            // rises over its underside where it lies over the floor by more than the band, and the point there. The
            // crown of chord i at metres x: its floor there and its height as the builder draws it.
            let ground =
                |a: &Above| if a.along >= s0 && a.along <= s1 { interp(a.along, &fl.s, &fl.f) } else { a.base };
            let crown = |x: f64| {
                let (f, h) = fl.at(x);
                f + h + b.shell_m
            };
            let mut over: Vec<Option<(f64, [f64; 2])>> = vec![None; site.ways.len()];
            for (_, got) in &site.reads {
                for (x, p, a) in got.iter().filter(|r| r.2.height(&out) - ground(&r.2) > r.2.band) {
                    let m = crown(*x) - (a.height(&out) - a.depth);
                    if over[a.way].is_none_or(|o| m > o.0) {
                        over[a.way] = Some((m, *p));
                    }
                }
            }
            lowered += usize::from(fl.f.iter().zip(&fl.z).any(|(f, z)| *f < z - 0.005));
            // A low stretch of a lone tube: a run of chords (the lesser height of their two vertices) under the tube's
            // height, and its lowest vertex. A room of lanes is as high as its lanes need at each vertex.
            let chords: Vec<f64> =
                if fl.lanes.is_empty() { fl.h.windows(2).map(|w| w[0].min(w[1])).collect() } else { Vec::new() };
            let mut run: Option<usize> = None;
            let least = rule(tube).1;
            for k in 0..=chords.len() {
                match (run, chords.get(k).filter(|&&h| h < height[t] - 0.005)) {
                    (None, Some(_)) => run = Some(if fl.h[k] <= fl.h[k + 1] { k } else { k + 1 }),
                    (Some(r), Some(_)) if fl.h[k + 1] < fl.h[r] => run = Some(k + 1),
                    (Some(r), None) => {
                        low += 1;
                        at_least += usize::from(fl.h[r] <= least + 0.005);
                        lows.push((height[t] - fl.h[r], site.xy[r], &tube.class));
                        run = None;
                    }
                    _ => {}
                }
            }
            for (c, &o) in site.ways.iter().enumerate() {
                let Some((m, p)) = over[c] else { continue };
                tops_count += usize::from(overs[o].room.is_none());
                if m > 0.005 {
                    let list = if overs[o].room.is_some() { &mut tube_clashes } else { &mut clashes };
                    list.push((m, p, &tube.class));
                }
            }
            out[t] = Some(fl);
        }
    }
    let places = |mut list: Vec<(f64, [f64; 2], &String)>, sign: f64| {
        list.sort_by(|x, y| y.0.total_cmp(&x.0));
        let shown =
            list.iter().take(10).map(|(m, p, class)| format!("{} {class} {:+.2} m", super::lat_lon(*p), sign * m));
        shown.collect::<Vec<_>>().join("; ")
    };
    let metrics = json!({
        "floors": with.len(),
        "tops": tops_count,
        "tubes_lowered": lowered,
        "low_stretches": low,
        "low_stretches_at_least_height": at_least,
        "lowest_stretches": places(lows, -1.0),
        "floor_clashes": clashes.len(),
        "floor_clash_places": places(clashes, 1.0),
        "tube_clashes": tube_clashes.len(),
        "tube_clash_places": places(tube_clashes, 1.0),
    });
    (out, metrics)
}

/// A lane's floor, its inside height and the road solver's height at the vertices of its room.
type LaneFloor = [Vec<f64>; 3];

/// The floor of room r of lanes (`round` or of box section) at its vertices `s`, of the floors of its lanes there (per
/// lane its floor, its inside height and the road solver's height, and its group's least height) under the undersides
/// of the ways on top: its floor the lowest of its lanes'. At a vertex the room is as high as its lanes need there;
/// where its crown's shell would rise over a way on top, its lanes are lower by as much, each to its least height, and
/// the room is as high as the ways on top let it be, at least as high as its lowered lanes need.
fn lanes_floor(
    rooms: &Rooms,
    (r, round): (usize, bool),
    (s, lanes, leasts): (&[f64], &[LaneFloor], &[f64]),
    under: Capped,
    input: &Input,
) -> Floor {
    let design = &obc_trailview_parts::Rules::embedded().design;
    let shell = input.rules.bake.shell_m;
    let places: Vec<Vec<Place>> = s.iter().map(|&m| rooms.places(r, m)).collect();
    let n = s.len();
    let low = |k: usize| (0..n).map(|i| lanes.iter().map(|l| l[k][i]).fold(f64::INFINITY, f64::min)).collect();
    let (f, z): (Vec<f64>, Vec<f64>) = (low(0), low(2));
    let (segments, arch) = (design.arch_segments * lanes.len(), design.arch_segments);
    let hold_at = |i: usize, heights: &[f64]| {
        let outlines: Vec<Outline> = (places[i].iter().zip(lanes).zip(heights))
            .map(|((p, l), &h)| (p.off, p.half, l[0][i] - f[i], h, arch))
            .collect();
        let wall = (outlines[0].2).max(outlines[outlines.len() - 1].2) + design.kerb_m;
        hold(round, rooms.tubes[r].half, design.spring, &outlines, segments, wall)
    };
    let mut heights: Vec<Vec<f64>> = lanes.iter().map(|l| l[1].clone()).collect();
    let h: Vec<f64> = (0..n)
        .map(|i| {
            let need = hold_at(i, &lanes.iter().map(|l| l[1][i]).collect::<Vec<f64>>());
            let top = under.0[i].iter().copied().fold(under.1[i], f64::min) - shell - f[i];
            let over = need - top;
            if over <= 0.0 {
                return need;
            }
            for (k, least) in leasts.iter().enumerate() {
                heights[k][i] = (lanes[k][1][i] - over).max(*least).min(lanes[k][1][i]);
            }
            hold_at(i, &heights.iter().map(|l| l[i]).collect::<Vec<f64>>()).max(top)
        })
        .collect();
    Floor { s: s.to_vec(), z, f, h, lanes: lanes.iter().map(|l| l[0].clone()).zip(heights).collect() }
}

const GRID: f64 = (1u64 << crate::tiles::MAX_ZOOM) as f64 * crate::tiles::EXTENT as f64;

/// A tunnel record on the zoom-13 grid in the builder's world units.
pub(super) fn grid(p: [f64; 2]) -> [f64; 2] {
    p.map(|x| (x * GRID).round_ties_even() * ((1u64 << 30) as f64 / GRID))
}

/// A hole on its record's frame line, with the heading as written.
pub(super) fn frame(p: [f64; 2], dir: [f64; 2], across: f64) -> Station {
    let heading = (dir[1].atan2(dir[0]) * 1000.0).round() / 1000.0;
    let mut st = Station::across(grid(p), 0.0, [heading.cos(), heading.sin()], 1.0);
    st.x += across * st.ax;
    st.y += across * st.ay;
    st
}

/// An end of a room as `unfold` reads it: its ring where a head or a seam sets one, the inside half-width there, and the
/// metres that its part runs in.
#[derive(Clone, Copy)]
struct End {
    ring: Option<Station>,
    half: f64,
    part_m: f64,
}

/// Whether a chord behind the chords of these `lengths` from an opening starts in the opening's part.
fn starts_in(mut lengths: impl Iterator<Item = f64>, part_m: f64) -> bool {
    let mut m = 0.0;
    part_m > 0.0
        && (part_m.is_infinite()
            || lengths.all(|l| {
                m += l;
                m < part_m
            }))
}

/// Takes vertices out of `s` until the two rings of each chord lie apart, as far out as the builder draws them: to the
/// outside of the shell along the part of an end, else to the inside half-width. The two vertices of a chord whose rings
/// cross become one between them, nearer to the sharper bend, so a hairpin keeps its tip. A `fixed` vertex stays: the
/// other one goes, and next to two fixed ones the neighbour that sets the sharper bend, if it can. A vertex that goes
/// lies within the inside half-width of the new line. Where that leaves no way out, the vertices stay as they came and
/// the chord stays crossed: the read-back of the records counts it.
fn unfold(
    s: &mut Vec<f64>,
    fixed: &[f64],
    at: impl Fn(f64) -> [f64; 2],
    ends: [End; 2],
    (half, shell): (f64, f64),
    stop: bool,
) {
    let limit = obc_trailview_parts::Rules::embedded().design.mitre_max;
    let on_grid = |s: &[f64]| -> Vec<[f64; 2]> { s.iter().map(|&m| grid(at(m))).collect() };
    let mut points = on_grid(s);
    let came: Vec<(f64, [f64; 2])> = s.iter().map(|&m| (m, at(m))).collect();
    // Whether the vertices as they came lie within the inside half-width of a run of vertices in their place.
    let holds = |run: &[f64]| {
        let line: Vec<[f64; 2]> = run.iter().map(|&m| at(m)).collect();
        (came.iter())
            .filter(|c| c.0 > run[0] && c.0 < run[run.len() - 1])
            .all(|c| line.windows(2).map(|w| super::segment_m(c.1, w[0], w[1])).fold(f64::INFINITY, f64::min) <= half)
    };
    // The heading and the metres of chord j.
    let chord = |points: &[[f64; 2]], j: usize| {
        let d = [points[j + 1][0] - points[j][0], points[j + 1][1] - points[j][1]];
        let l = d[0].hypot(d[1]).max(f64::MIN_POSITIVE);
        ([d[0] / l, d[1] / l], l * obc_trailview_parts::metres_per_unit(points[j][1]))
    };
    let crosses = |points: &[[f64; 2]], i: usize| {
        let last = points.len() - 1;
        let d = chord(points, i).0;
        let ring = |j: usize| {
            let [x, y] = points[j];
            if j == 0 || j == last {
                let end = ends[usize::from(j == last)];
                let r = end.ring.unwrap_or_else(|| Station::across([x, y], 0.0, d, 1.0));
                return (if r.ax * d[1] < r.ay * d[0] { r.turned() } else { r }, end.half);
            }
            (Station::mitre([x, y, 0.0], chord(points, j - 1).0, chord(points, j).0, d, limit), half)
        };
        let length = |j: usize| chord(points, j).1;
        let shelled =
            starts_in((0..i).map(length), ends[0].part_m) || starts_in((i + 1..last).rev().map(length), ends[1].part_m);
        let out = if shelled { shell } else { 0.0 };
        let ((a, wa), (b, wb)) = (ring(i), ring(i + 1));
        points[i] == points[i + 1] || !a.precedes(&b, [wa + out, wb + out])
    };
    // The vertices before the first change for a crossed chord, with that chord; and the chords that stay crossed.
    let mut tried: Option<(Vec<f64>, [f64; 2])> = None;
    let mut crossed: Vec<[f64; 2]> = Vec::new();
    let mut i = 0;
    while i + 1 < s.len() {
        let last = s.len() - 1;
        let here = [s[i], s[i + 1]];
        if crossed.contains(&here) || !crosses(&points, i) {
            tried = tried.filter(|t| here[0] <= t.1[1]);
            i += 1;
            continue;
        }
        let movable = |j: usize| {
            j > 0
                && j < last
                && !fixed.contains(&s[j])
                && !(stop && last == 2)
                && s[j + 1] - s[j - 1] < crate::tiles::BUFFER_M
        };
        let turn = |j: usize| {
            if j == 0 || j == last {
                return 0.0;
            }
            let (u, v) = (chord(&points, j - 1).0, chord(&points, j).0);
            (u[0] * v[1] - u[1] * v[0]).atan2(u[0] * v[0] + u[1] * v[1]).abs()
        };
        let (u, v) = (turn(i), turn(i + 1));
        let ways = match (movable(i), movable(i + 1)) {
            (true, true) => {
                let share = if u + v > 1e-6 { v / (u + v) } else { 0.5 };
                vec![(i, i + 1, Some(s[i] + share * (s[i + 1] - s[i])))]
            }
            (true, false) => vec![(i, i, None)],
            (false, true) => vec![(i + 1, i + 1, None)],
            (false, false) => {
                let mut beside = [i.wrapping_sub(1), i + 2];
                if v > u {
                    beside.reverse();
                }
                beside.into_iter().filter(|&j| j <= last && movable(j)).map(|j| (j, j, None)).collect()
            }
        };
        let way = ways.into_iter().find(|&(from, to, one)| {
            holds(&[Some(s[from - 1]), one, Some(s[to + 1])].into_iter().flatten().collect::<Vec<_>>())
        });
        let (before, first) = tried.get_or_insert_with(|| (s.clone(), here));
        if let Some((from, to, one)) = way {
            s.splice(from..=to, one);
            points.splice(from..=to, one.map(|m| grid(at(m))));
        } else {
            s.clone_from(before);
            points = on_grid(s);
            // A chord that crossed before the change has no part in it: the first one can still change.
            let own = s.windows(2).position(|w| w == here).is_some_and(|j| crosses(&points, j));
            crossed.push(if own { here } else { *first });
            tried = None;
        }
        i = i.saturating_sub(3);
    }
}

/// The metres of `kept`, sorted, with each of `more` in its order that lies `gap` or farther from every kept one.
pub(crate) fn spaced(more: &[f64], mut kept: Vec<f64>, gap: f64) -> Vec<f64> {
    kept.sort_by(f64::total_cmp);
    kept.dedup();
    for &x in more {
        let at = kept.partition_point(|&k| k < x);
        let far = |k: usize| kept.get(k).is_none_or(|&y| (y - x).abs() >= gap);
        if far(at) && (at == 0 || far(at - 1)) {
            kept.insert(at, x);
        }
    }
    kept
}

/// The points of a tube from metres a to b along its chain: a point at each end and the points of its curve between,
/// each metre once.
pub(crate) fn line(tube: &Tube, [a, b]: [f64; 2]) -> Vec<Point> {
    let mut out = vec![tube.curve.at(a).0];
    let inner = tube.curve.stretches.iter().flat_map(|(_, ps)| ps).filter(|q| q.s > a && q.s < b);
    for q in inner {
        if out.last().is_some_and(|l| l.s < q.s) {
            out.push(*q);
        }
    }
    out.push(tube.curve.at(b).0);
    out
}

/// `unfold` of a line in metres with its vertices at its corners: the metres of the corners, and what stays.
#[cfg(test)]
fn unfolded(line: &[[f64; 2]], fixed: &[usize], (half, part_m): (f64, f64)) -> (Vec<f64>, Vec<f64>) {
    let mut m = vec![0.0];
    for w in line.windows(2) {
        m.push(m[m.len() - 1] + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
    }
    let point = |x: f64| {
        let j = m.partition_point(|&k| k < x).clamp(1, m.len() - 1);
        let t = (x - m[j - 1]) / (m[j] - m[j - 1]);
        super::tests::at([0, 1].map(|i| line[j - 1][i] + t * (line[j][i] - line[j - 1][i])))
    };
    let fixed: Vec<f64> = fixed.iter().map(|&j| m[j]).collect();
    let mut s = m.clone();
    let end = End { ring: None, half, part_m };
    unfold(&mut s, &fixed, point, [end; 2], (half, 0.5), false);
    (m, s)
}

/// Two joins of ways 1 m apart with a 60° bend at the second: only the vertex that sets the bend goes. Where that one
/// is a join too, no other vertex helps, and each stays.
#[test]
fn between_two_fixed_stations_only_the_vertex_of_the_bend_goes() {
    let mut line: Vec<[f64; 2]> = (0..=5).map(|j| [2.0 * f64::from(j), 0.0]).collect();
    line.extend([[11.0, 0.0], [12.0, 3f64.sqrt()], [20.0, 3f64.sqrt()]]);
    let (m, s) = unfolded(&line, &[5, 6], (3.6, f64::INFINITY));
    assert_eq!(s, [&m[..7], &m[8..]].concat());
    line.reverse();
    let (m, s) = unfolded(&line, &[2, 3], (3.6, f64::INFINITY));
    assert_eq!(s, [&m[..1], &m[2..]].concat());
    let (m, s) = unfolded(&line, &[1, 2, 3], (3.6, f64::INFINITY));
    assert_eq!(s, m);
}

#[test]
fn a_departure_steeper_than_pair_max_needs_more_room_behind_the_seam() {
    use super::tests::at;
    let seam = frame(at([0.0, 0.0]), [1.0, 0.0], 0.0);
    for (angle, kept) in [(0f64, vec![0.0, 2.0, 8.0, 20.0]), (40.0, vec![0.0, 8.0, 20.0])] {
        let (sin, cos) = angle.to_radians().sin_cos();
        let mut s = vec![0.0, 2.0, 8.0, 20.0];
        let point = |x: f64| at([x * cos, x * sin]);
        // The 2 m station clears 3.6 × tan(25°), but not 3.6 × tan(40°).
        let ends = [Some(seam), None].map(|ring| End { ring, half: 3.6, part_m: 0.0 });
        unfold(&mut s, &[], point, ends, (3.6, 0.5), true);
        assert_eq!(s, kept);
    }
}

/// The one vertex of a room between a seam and its other end stays, crossed or not.
#[test]
fn a_room_at_a_seam_keeps_its_one_vertex() {
    let seam = frame(super::tests::at([0.0, 0.0]), [1.0, 0.0], 0.0);
    let (sin, cos) = 40f64.to_radians().sin_cos();
    for (stop, kept) in [(true, vec![0.0, 2.0, 20.0]), (false, vec![0.0, 20.0])] {
        let mut s = vec![0.0, 2.0, 20.0];
        let ends = [Some(seam), None].map(|ring| End { ring, half: 3.6, part_m: 0.0 });
        unfold(&mut s, &[], |x| super::tests::at([x * cos, x * sin]), ends, (3.6, 0.5), stop);
        assert_eq!(s, kept);
    }
}

/// Two bends of 60° that leave room for two bores and not for two shells: they merge where a part reaches them, and
/// stay deeper in, as do two that a chord of `BUFFER_M` would have to replace.
#[test]
fn two_bends_merge_where_the_shell_draws_and_the_chords_fit_a_tile() {
    let root = 3f64.sqrt();
    for (leg, part_m, left) in [(10.0, 0.0, 4), (10.0, 9.0, 4), (10.0, 12.0, 3), (39.5, f64::INFINITY, 4)] {
        let line = [[0.0, 0.0], [leg, 0.0], [leg + 1.0, root], [leg + 1.0 - leg / 2.0, root + leg * root / 2.0]];
        let (_, s) = unfolded(&line, &[], (1.5, part_m));
        assert_eq!(s.len(), left, "{leg} {part_m}: {s:?}");
    }
}

/// A footway that turns back by 150° between two parts, with vertices close to its tip: the tip stays and its
/// neighbours go. Two legs 2.4 m apart have room for the bores and not for two shells: in the hill each vertex stays,
/// and under a part, where only a cut far off the way would clear the shells, they stay too. Two close bends right
/// before such legs merge all the same.
#[test]
fn a_hairpin_keeps_its_tip_and_no_vertex_leaves_the_way() {
    let (sin, cos) = 150f64.to_radians().sin_cos();
    let back = |m: f64| [7.0 + m * cos, m * sin];
    let line = [[0.0, 0.0], [4.3, 0.0], [5.5, 0.0], [7.0, 0.0], back(1.5), back(2.7), back(7.0)];
    let (m, s) = unfolded(&line, &[], (0.9, f64::INFINITY));
    assert_eq!(s.len(), 3, "{s:?}");
    // Within a tile unit: the grid turns the straight legs a little.
    assert!((s[1] - m[3]).abs() < 0.2, "{s:?}");
    let legs = [[0.0, 0.0], [10.0, 0.0], [10.0, 2.4], [0.0, 2.4]];
    for part_m in [0.0, f64::INFINITY] {
        let (m, s) = unfolded(&legs, &[], (0.9, part_m));
        assert_eq!(s, m);
    }
    let (sin, cos) = 30f64.to_radians().sin_cos();
    let a = [-0.5 * cos, -0.5 * sin];
    let kink = [[a[0] - 5.0, a[1] - 5.0 * 3f64.sqrt()], a];
    let (m, s) = unfolded(&[&kink[..], &legs].concat(), &[], (0.9, f64::INFINITY));
    assert_eq!(s.len(), m.len() - 1, "{s:?}");
    assert_eq!(s[2..], m[3..]);
}
