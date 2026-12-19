//! The ways at grade with no shared vertex: an end that stops within `snap_m` of another way, and two ways that cross.
//! Before the solve the bake gives each such pair one vertex, the same point in both, so the junction rules give them
//! one height and the tiles carry the relation as every junction (specs/trailview-features.md, At grade). The rules
//! mirror the ground plan's snap (`graph::snap`) on the ways of OSM.

use std::collections::{BTreeMap, BTreeSet};

use obc_ground_plan::graph::SNAP_REACH_M;
use obc_ground_plan::sections::GRAZE_DEG;

use super::network::sub;
use super::rows::{clearance, deck};
use super::{Classes, Feature};
use crate::crossings::{Crossing, On, Rule};
use crate::geometry::{bounds, key, Boxes};
use crate::metres;
use crate::parts::distance;

/// An end nearer than this to a way's chord lies on it: the way takes the end's own point.
const ON_CHORD_M: f64 = 0.01;
/// A crossing this near, along either way, to a vertex that a bridge, a tunnel or an indoor way holds is no crossing at
/// grade: the way goes over or under there, as OSM often draws it a little short. The reach of an opening of the beds
/// (specs/trailview-features.md, Road solver, rule 8).
const OPENING_M: f64 = 10.0;

/// Per part (way, part), the crossings on it: (segment, share, the other way).
type Crossings = BTreeMap<(usize, usize), Vec<(usize, f64, usize)>>;

/// The order of an end's targets: the nearest edge, the better class, the lesser foot.
type Order = (f64, usize, [u64; 2]);

/// The pairs that `join` gave a vertex: ends joined end to end, ends joined to a way, and crossings, and each vertex
/// with its rule (`end`, `foot`, `crossing`), for the bake's log. Last the crossings on one layer that it leaves apart.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Joined {
    pub ends: usize,
    pub feet: usize,
    pub crossings: usize,
    pub places: Vec<(&'static str, [f64; 2])>,
    pub apart: Vec<Crossing>,
}

/// A segment of a way on the ground: its way, part and first vertex, 12 bytes, as a region holds millions.
#[derive(Clone, Copy)]
struct Seg {
    f: u32,
    part: u32,
    i: u32,
}

impl Seg {
    fn f(self) -> usize {
        self.f as usize
    }

    fn part(self) -> usize {
        self.part as usize
    }

    fn i(self) -> usize {
        self.i as usize
    }

    fn a(self, all: &[&Feature]) -> [f64; 2] {
        all[self.f()].parts[self.part()][self.i()]
    }

    fn b(self, all: &[&Feature]) -> [f64; 2] {
        all[self.f()].parts[self.part()][self.i() + 1]
    }
}

struct End {
    f: usize,
    part: usize,
    last: bool,
    p: [f64; 2],
}

/// The edits of one part: points inserted into its segments (segment, share, point), and points added before its
/// first and after its last vertex.
#[derive(Default)]
struct Edit {
    inserts: Vec<(usize, f64, [f64; 2])>,
    ends: [Option<[f64; 2]>; 2],
}

fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// The shares along ab and cd where they cross, both strictly inside.
fn crossing(a: [f64; 2], b: [f64; 2], c: [f64; 2], d: [f64; 2]) -> Option<(f64, f64)> {
    let (r, s) = (sub(b, a), sub(d, c));
    let den = cross(r, s);
    if den == 0.0 {
        return None;
    }
    let q = sub(c, a);
    let (t, u) = (cross(q, s) / den, cross(q, r) / den);
    (t > 0.0 && t < 1.0 && u > 0.0 && u < 1.0).then_some((t, u))
}

/// Gives the pairs at grade of `ways` and `beyond` (numbered on from the ways) their vertices, by the rules of
/// specs/trailview-features.md, At grade: the ways on the ground (no bridge, tunnel or indoor way), of one `layer`.
/// Crossings first, as the graph finds them before it snaps; then ends to ends, then ends to carriageways.
pub fn join(ways: &mut [Feature], beyond: &mut [Feature], classes: &Classes) -> Joined {
    let n = ways.len();
    let all: Vec<&Feature> = ways.iter().chain(beyond.iter()).collect();
    let (edits, joined) = find(&all, classes);
    for ((f, part), edit) in edits {
        let feature = if f < n { &mut ways[f] } else { &mut beyond[f - n] };
        apply(&mut feature.parts[part], edit);
    }
    joined
}

fn apply(points: &mut Vec<[f64; 2]>, mut edit: Edit) {
    edit.inserts.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut out = Vec::with_capacity(points.len() + edit.inserts.len() + 2);
    out.extend(edit.ends[0]);
    let mut k = 0;
    for (i, &p) in points.iter().enumerate() {
        out.push(p);
        while k < edit.inserts.len() && edit.inserts[k].0 == i {
            if out.last() != Some(&edit.inserts[k].2) {
                out.push(edit.inserts[k].2);
            }
            k += 1;
        }
    }
    out.extend(edit.ends[1]);
    *points = out;
}

/// Every vertex of every way, sorted by point: (point, way, part, vertex).
struct Vertices(Vec<([u64; 2], u32, u32, u32)>);

impl Vertices {
    fn at(&self, p: [f64; 2]) -> &[([u64; 2], u32, u32, u32)] {
        let k = key(p);
        let lo = self.0.partition_point(|v| v.0 < k);
        let hi = lo + self.0[lo..].partition_point(|v| v.0 == k);
        &self.0[lo..hi]
    }
}

fn find(all: &[&Feature], classes: &Classes) -> (BTreeMap<(usize, usize), Edit>, Joined) {
    let ground = |f: usize| !all[f].free && !all[f].tunnel && !all[f].indoor;
    let rail = |f: usize| classes.rows[all[f].rule].rail;
    let snap = |f: usize| classes.rows[all[f].rule].snap_m;
    let way = |f: usize| ground(f) && !rail(f);
    // A vertex that a bridge, a tunnel or an indoor way holds is no end either.
    let mut vertices = Vec::new();
    let mut segs = Vec::new();
    for (f, feature) in all.iter().enumerate() {
        for (part, points) in feature.parts.iter().enumerate() {
            for (i, &p) in points.iter().enumerate() {
                vertices.push((key(p), f as u32, part as u32, i as u32));
                if i + 1 < points.len() && ground(f) {
                    segs.push(Seg { f: f as u32, part: part as u32, i: i as u32 });
                }
            }
        }
    }
    vertices.sort_unstable();
    let vertices = Vertices(vertices);
    let boxes = Boxes::new(&segs.iter().map(|s| bounds([&s.a(all), &s.b(all)])).collect::<Vec<_>>());
    let around = |p: [f64; 2], m: f64| {
        let r = m / metres(p[1]);
        boxes.overlapping([p[0] - r, p[1] - r, p[0] + r, p[1] + r])
    };
    let crossed = |p: [f64; 2], q: [f64; 2], skip: [usize; 2]| {
        let b = bounds([&p, &q]);
        boxes.overlapping(b).into_iter().any(|k| {
            let s = &segs[k];
            !skip.contains(&s.f())
                && all[s.f()].layer == all[skip[0]].layer
                && crossing(p, q, s.a(all), s.b(all)).is_some()
        })
    };
    // Whether a point at share t of a segment lies within OPENING_M along its way of a vertex that a way off the ground
    // holds: there it goes over or under what it crosses.
    let at_opening = |s: &Seg, t: f64| {
        let points = &all[s.f()].parts[s.part()];
        let off = |p: [f64; 2]| vertices.at(p).iter().any(|v| !ground(v.1 as usize));
        let p = {
            let [a, b] = [s.a(all), s.b(all)];
            [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
        };
        [(s.i(), -1isize), (s.i() + 1, 1)].into_iter().any(|(mut k, dir)| {
            let (mut along, mut prev) = (0.0, p);
            loop {
                along += distance(prev, points[k]);
                if along > OPENING_M {
                    return false;
                }
                if off(points[k]) {
                    return true;
                }
                prev = points[k];
                match k.checked_add_signed(dir).filter(|&n| n < points.len()) {
                    Some(n) => k = n,
                    None => return false,
                }
            }
        })
    };
    let mut edits: BTreeMap<(usize, usize), Edit> = BTreeMap::new();
    let mut joined = Joined::default();
    // Crossings first, as the graph finds them before it snaps: an end past a way that it crosses meets it there.
    let mut crossings: Crossings = BTreeMap::new();
    let graze = GRAZE_DEG.to_radians().sin();
    for s in &segs {
        let [sa, sb] = [s.a(all), s.b(all)];
        for k in boxes.overlapping(bounds([&sa, &sb])) {
            let o = &segs[k];
            let [oa, ob] = [o.a(all), o.b(all)];
            if o.f() <= s.f() || all[o.f()].layer != all[s.f()].layer {
                continue;
            }
            let Some((t, u)) = crossing(sa, sb, oa, ob) else { continue };
            let (r, q) = (sub(sb, sa), sub(ob, oa));
            let p = [sa[0] + t * r[0], sa[1] + t * r[1]];
            let grazes = cross(r, q).abs() < graze * r[0].hypot(r[1]) * q[0].hypot(q[1]);
            if rail(s.f()) && rail(o.f()) || grazes || at_opening(s, t) || at_opening(o, u) {
                // The shares of a vertex of both can lie inside by a rounding: there the two meet.
                if ![oa, ob].contains(&sa) && ![oa, ob].contains(&sb) {
                    joined.apart.push(apart(all, classes, (s.f(), o.f()), p));
                }
                continue;
            }
            // A crossing within ON_CHORD_M of a vertex of either way is that vertex, which the other way takes.
            let vertex = [(s, 0.0, sa), (s, 1.0, sb), (o, 0.0, oa), (o, 1.0, ob)]
                .into_iter()
                .map(|(g, at, v)| (distance(p, v), g.f(), at, v))
                .filter(|c| c.0 < ON_CHORD_M)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let (pt, ts, uo) = match vertex {
                Some((_, f, at, v)) if f == s.f() => (v, at, u),
                Some((_, _, at, v)) => (v, t, at),
                None => (p, t, u),
            };
            for (g, share) in [(s, ts), (o, uo)] {
                let held = (share == 0.0 && pt == g.a(all)) || (share == 1.0 && pt == g.b(all));
                if !held {
                    edits.entry((g.f(), g.part())).or_default().inserts.push((g.i(), share, pt));
                }
            }
            crossings.entry((s.f(), s.part())).or_default().push((s.i(), ts, o.f()));
            crossings.entry((o.f(), o.part())).or_default().push((o.i(), uo, s.f()));
            joined.crossings += 1;
            joined.places.push(("crossing", pt));
        }
    }
    let mut ends = Vec::new();
    for f in (0..all.len()).filter(|&f| way(f)) {
        for (part, points) in all[f].parts.iter().enumerate().filter(|(_, p)| p.len() >= 2) {
            for (p, last) in [(points[0], false), (points[points.len() - 1], true)] {
                if vertices.at(p).len() == 1 {
                    ends.push(End { f, part, last, p });
                }
            }
        }
    }
    let ends_at = Boxes::new(&ends.iter().map(|e| [e.p[0], e.p[1], e.p[0], e.p[1]]).collect::<Vec<_>>());
    let order = |e: &End| (all[e.f].rule, key(e.p));
    let reach: Vec<BTreeSet<usize>> = ends.iter().map(|e| reached(all, &vertices, &crossings, e)).collect();
    // End to end: each the other's nearest.
    let nearest = |i: usize| {
        let e = &ends[i];
        let r = snap(e.f) / metres(e.p[1]);
        (ends_at.overlapping([e.p[0] - r, e.p[1] - r, e.p[0] + r, e.p[1] + r]).into_iter())
            .filter(|&j| ends[j].f != e.f && all[ends[j].f].layer == all[e.f].layer && !reach[i].contains(&ends[j].f))
            .map(|j| (distance(e.p, ends[j].p), j))
            .filter(|&(d, j)| d <= snap(e.f).min(snap(ends[j].f)))
            .min_by(|a, b| a.0.total_cmp(&b.0).then(key(ends[a.1].p).cmp(&key(ends[b.1].p))))
            .map(|(_, j)| j)
    };
    let mut done = vec![false; ends.len()];
    for i in 0..ends.len() {
        let Some(j) = nearest(i).filter(|&j| j > i && nearest(j) == Some(i)) else { continue };
        (done[i], done[j]) = (true, true);
        let (better, lesser) = if order(&ends[i]) <= order(&ends[j]) { (i, j) } else { (j, i) };
        let (b, l) = (&ends[better], &ends[lesser]);
        if crossed(l.p, b.p, [l.f, b.f]) {
            continue;
        }
        edits.entry((l.f, l.part)).or_default().ends[usize::from(l.last)] = Some(b.p);
        joined.ends += 1;
        joined.places.push(("end", b.p));
    }
    // End to a carriageway: the nearest edge, then the better class, then the lesser foot.
    for (n, e) in ends.iter().enumerate().filter(|(n, _)| !done[*n]) {
        let mut best: Option<(Order, usize, f64, [f64; 2])> = None;
        for k in around(e.p, SNAP_REACH_M) {
            let s = &segs[k];
            let t = &all[s.f()];
            if s.f() == e.f
                || !way(s.f())
                || t.layer != all[e.f].layer
                || t.rule > all[e.f].rule
                || reach[n].contains(&s.f())
            {
                continue;
            }
            let [sa, sb] = [s.a(all), s.b(all)];
            let ((d, u), ab) = (crate::parts::nearest(e.p, sa, sb), sub(sb, sa));
            let foot = [sa[0] + u * ab[0], sa[1] + u * ab[1]];
            let edge = d - t.half;
            if d > SNAP_REACH_M || edge > snap(e.f) {
                continue;
            }
            let rank = (edge, t.rule, key(foot));
            if best.as_ref().is_none_or(|(b, ..)| rank.partial_cmp(b) == Some(std::cmp::Ordering::Less)) {
                best = Some((rank, k, u, foot));
            }
        }
        let Some((_, k, u, foot)) = best else { continue };
        let s = &segs[k];
        let on_chord = distance(e.p, foot) < ON_CHORD_M;
        // A vertex of the way within `snap_m` of the foot takes the end; else the foot, or the end on the chord.
        let near = [s.a(all), s.b(all)]
            .into_iter()
            .map(|v| (distance(foot, v), v))
            .filter(|&(d, _)| !on_chord && d <= snap(e.f))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, v)| v);
        let point = near.unwrap_or(if on_chord { e.p } else { foot });
        if point != e.p && crossed(e.p, point, [e.f, s.f()]) {
            continue;
        }
        if near.is_none() {
            edits.entry((s.f(), s.part())).or_default().inserts.push((s.i(), u, point));
        }
        if point != e.p {
            edits.entry((e.f, e.part)).or_default().ends[usize::from(e.last)] = Some(point);
        }
        joined.feet += 1;
        joined.places.push(("foot", point));
    }
    (edits, joined)
}

/// The crossing of two ways on the ground of one layer that get no vertex: the better class counts as the upper one,
/// of one class the later way.
fn apart(all: &[&Feature], classes: &Classes, (a, b): (usize, usize), place: [f64; 2]) -> Crossing {
    let rule = |f: usize| all[f].rule;
    let (upper, lower) = if rule(b) <= rule(a) { (b, a) } else { (a, b) };
    let by = if rule(a) == rule(b) { "order" } else { "class" };
    let deck = deck(classes, rule(upper));
    let (asked, solved) = (clearance(classes, rule(lower)) + deck, f64::NAN);
    Crossing { place, upper: On::Way(upper), lower: On::Way(lower), by, asked, deck, rule: Rule::OneLayer, solved }
}

/// The ways that end `e` reaches within `SNAP_REACH_M` along the ways from it, through their shared vertices, and the
/// ways that the ways on that walk cross there: as the graph's `reached`.
fn reached(all: &[&Feature], vertices: &Vertices, crossings: &Crossings, e: &End) -> BTreeSet<usize> {
    let start = if e.last { all[e.f].parts[e.part].len() - 1 } else { 0 };
    let mut out = BTreeSet::from([e.f]);
    let mut best: BTreeMap<(usize, usize, usize), f64> = BTreeMap::new();
    let mut queue = vec![(e.f, e.part, start, SNAP_REACH_M)];
    while let Some((f, part, i, left)) = queue.pop() {
        if best.get(&(f, part, i)).is_some_and(|&b| b >= left) {
            continue;
        }
        best.insert((f, part, i), left);
        out.insert(f);
        let points = &all[f].parts[part];
        let on = crossings.get(&(f, part));
        for dir in [-1isize, 1] {
            let (mut j, mut rest) = (i, left);
            while let Some(next) = j.checked_add_signed(dir).filter(|&n| n < points.len()) {
                let step = distance(points[j], points[next]);
                let seg = j.min(next);
                // A crossing on the segment within the rest: its way is reached there.
                for &(_, share, other) in on.into_iter().flatten().filter(|c| c.0 == seg) {
                    let at = if dir > 0 { share } else { 1.0 - share };
                    if step * at <= rest {
                        out.insert(other);
                    }
                }
                rest -= step;
                if rest < 0.0 {
                    break;
                }
                for &(_, g, gp, gi) in vertices.at(points[next]) {
                    let (g, gp, gi) = (g as usize, gp as usize, gi as usize);
                    if (g, gp, gi) != (f, part, next) {
                        queue.push((g, gp, gi, rest));
                    }
                }
                j = next;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::{engelberg, plain, run, table, way, Place};
    use super::*;

    fn path(place: &Place, corners: &[(f64, f64)]) -> Feature {
        way("path", place.line(corners, None), |f| f.half = 1.0)
    }

    fn road(place: &Place, corners: &[(f64, f64)]) -> Feature {
        way("residential", place.line(corners, None), |f| f.half = 2.5)
    }

    fn counts(j: Joined) -> (usize, usize, usize) {
        (j.ends, j.feet, j.crossings)
    }

    fn shared(a: &Feature, b: &Feature) -> usize {
        a.parts[0].iter().filter(|p| b.parts[0].contains(p)).count()
    }

    #[test]
    fn an_end_beside_a_road_runs_on_to_a_vertex_that_both_hold() {
        let place = engelberg();
        // A path that stops 3 m from a road's middle line: 0.5 m past its 2.5 m half-width.
        let mut ways = vec![road(&place, &[(-50.0, 0.0), (50.0, 0.0)]), path(&place, &[(0.0, 30.0), (0.0, 3.0)])];
        let joined = join(&mut ways, &mut [], &table().1);
        assert_eq!(counts(joined), (0, 1, 0));
        assert_eq!(shared(&ways[0], &ways[1]), 1);
        assert_eq!(ways[1].parts[0].last(), Some(&ways[0].parts[0][1]));
    }

    #[test]
    fn two_tracks_that_cross_stay_apart_and_are_named() {
        let place = engelberg();
        let track = |corners: &[(f64, f64)]| way("rail", place.line(corners, None), plain);
        let mut ways = vec![track(&[(-50.0, 0.0), (50.0, 0.0)]), track(&[(0.0, -50.0), (0.0, 50.0)])];
        let joined = join(&mut ways, &mut [], &table().1);
        assert_eq!((joined.crossings, joined.apart.len()), (0, 1));
        let c = &joined.apart[0];
        assert_eq!((c.upper, c.lower, c.by, c.rule), (On::Way(1), On::Way(0), "order", Rule::OneLayer));
        // Two that end on one vertex meet there, also where the shares of the vertex lie inside by a rounding.
        let mut inside = 0;
        for k in 0..20 {
            let north = 3.0 + f64::from(k);
            let mut fork = vec![track(&[(-50.0, 0.0), (50.0, 7.0)]), track(&[(-50.0, north), (50.0, 7.0)])];
            let [a, b] = [&fork[0].parts[0], &fork[1].parts[0]];
            inside += usize::from(crossing(a[0], a[1], b[0], b[1]).is_some());
            assert_eq!(join(&mut fork, &mut [], &table().1).apart, []);
        }
        assert!(inside > 0);
    }

    #[test]
    fn the_solve_gives_a_joined_end_its_roads_height() {
        // On a hillside that rises 15 % north, a path stops 3 m north of a road's middle line: 0.45 m higher on the
        // plain terrain. Joined, it ends on the road.
        let place = engelberg();
        let terrain = place.terrain(|_, n| 1000.0 + 0.15 * n);
        let mut ways = vec![
            way("residential", place.line(&[(-100.0, 0.0), (100.0, 0.0)], Some(20.0)), |f| f.half = 2.5),
            way("path", place.line(&[(0.0, 60.0), (0.0, 3.0)], Some(19.0)), |f| f.half = 1.0),
        ];
        join(&mut ways, &mut [], &table().1);
        let solved = run(&ways, &terrain, &[]);
        let at = |f: usize, p: [f64; 2]| {
            let w = solved.ways[f][0].as_ref().unwrap();
            w.z[w.points.iter().position(|&q| q == p).unwrap()]
        };
        let foot = *ways[1].parts[0].last().unwrap();
        assert!((at(0, foot) - at(1, foot)).abs() < 1e-9);
    }

    #[test]
    fn an_end_on_another_layer_or_out_of_reach_stays_apart() {
        let place = engelberg();
        let mut far = vec![road(&place, &[(-50.0, 0.0), (50.0, 0.0)]), path(&place, &[(0.0, 30.0), (0.0, 4.0)])];
        assert_eq!(counts(join(&mut far, &mut [], &table().1)), (0, 0, 0));
        let mut up = vec![road(&place, &[(-50.0, 0.0), (50.0, 0.0)]), path(&place, &[(0.0, 30.0), (0.0, 3.0)])];
        up[1].layer = 1;
        assert_eq!(counts(join(&mut up, &mut [], &table().1)), (0, 0, 0));
        assert_eq!(up[1].parts[0].len(), 2);
    }

    #[test]
    fn a_road_that_goes_on_as_a_bridge_has_no_end_there() {
        let place = engelberg();
        let deck = way("residential", place.line(&[(0.0, 3.0), (0.0, -30.0)], None), |f| {
            f.half = 2.5;
            f.free = true;
        });
        let mut ways = vec![road(&place, &[(-50.0, 0.0), (50.0, 0.0)]), road(&place, &[(0.0, 30.0), (0.0, 3.0)]), deck];
        assert_eq!(counts(join(&mut ways, &mut [], &table().1)), (0, 0, 0));
    }

    #[test]
    fn an_end_past_a_way_it_crosses_meets_it_at_the_crossing_and_turns_back_nowhere() {
        let place = engelberg();
        let mut ways = vec![road(&place, &[(-50.0, 0.0), (50.0, 0.0)]), path(&place, &[(0.0, 30.0), (0.0, -0.5)])];
        let joined = join(&mut ways, &mut [], &table().1);
        assert_eq!(counts(joined), (0, 0, 1));
        let path = &ways[1].parts[0];
        assert_eq!(path.len(), 3);
        assert_eq!(path[1], ways[0].parts[0][1]);
    }

    #[test]
    fn a_path_that_leaves_a_tunnel_just_short_of_a_road_takes_no_crossing() {
        // OSM draws the tunnel under the road 4 m short: the path on the ground crosses the road just past its end.
        let place = engelberg();
        let tube = way("path", place.line(&[(0.0, -10.0), (0.0, -4.0)], None), |f| {
            f.free = true;
            f.tunnel = true;
        });
        let mut ways =
            vec![road(&place, &[(-50.0, 0.0), (50.0, 0.0)]), path(&place, &[(0.0, -4.0), (0.0, 30.0)]), tube];
        assert_eq!(counts(join(&mut ways, &mut [], &table().1)), (0, 0, 0));
    }

    #[test]
    fn two_ends_near_each_other_meet_at_the_better_one() {
        let place = engelberg();
        let mut ways = vec![road(&place, &[(-50.0, 0.0), (0.0, 0.0)]), path(&place, &[(0.5, 0.0), (40.0, 10.0)])];
        let joined = join(&mut ways, &mut [], &table().1);
        assert_eq!(counts(joined), (1, 0, 0));
        assert_eq!(ways[1].parts[0][0], ways[0].parts[0][1]);
    }

    #[test]
    fn ways_that_cross_on_the_ground_share_the_crossing_and_a_bridge_does_not() {
        let place = engelberg();
        let crossing = |edit: fn(&mut Feature)| {
            let mut upper = road(&place, &[(0.0, -50.0), (0.0, 50.0)]);
            edit(&mut upper);
            let mut ways = vec![road(&place, &[(-50.0, 0.0), (50.0, 0.0)]), upper];
            (counts(join(&mut ways, &mut [], &table().1)), shared(&ways[0], &ways[1]))
        };
        assert_eq!(crossing(plain), ((0, 0, 1), 1));
        assert_eq!(crossing(super::super::tests::bridge), ((0, 0, 0), 0));
    }
}
