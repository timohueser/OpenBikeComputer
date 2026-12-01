//! The ways at grade with no shared vertex: an end that stops within `snap_m` of another way, and two ways that cross.
//! Before the solve the bake gives each such pair one vertex, the same point in both, so the junction rules give them
//! one height and the tiles carry the relation as every junction (specs/trailview-features.md, At grade). The rules
//! mirror the ground plan's snap (`graph::snap`) on the ways of OSM.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use obc_ground_plan::graph::SNAP_REACH_M;
use obc_ground_plan::sections::GRAZE_DEG;

use super::{Classes, Feature};
use crate::geometry::{bounds, key, Boxes};
use crate::metres;

/// An end nearer than this to a way's chord lies on it: the way takes the end's own point.
const ON_CHORD_M: f64 = 0.01;

/// The order of an end's targets: the nearest edge, the better class, the lesser foot.
type Order = (f64, usize, [u64; 2]);

/// The pairs that `join` gave a vertex: ends joined end to end, ends joined to a way, and crossings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Joined {
    pub ends: usize,
    pub feet: usize,
    pub crossings: usize,
}

struct Seg {
    f: usize,
    part: usize,
    i: usize,
    a: [f64; 2],
    b: [f64; 2],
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

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn metres_between(a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = sub(b, a);
    d[0].hypot(d[1]) * metres((a[1] + b[1]) / 2.0)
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

/// Gives the pairs at grade of `ways` and `beyond` (numbered on from the ways) their vertices: the ways on the
/// ground (no bridge, tunnel or indoor way), of one `layer`.
/// - Two ends of roads or paths within the lesser `snap_m` of each other, each the other's nearest: the lesser end
///   (the later class, then the greater point) runs on to the better one.
/// - Any other end of a road or path within its `snap_m` of the carriageway of a road or path of its class or a better
///   one, and within `SNAP_REACH_M` of its line: it runs on to its foot on the nearest, which that way takes as a
///   vertex, or to a vertex of that way within `snap_m` of the foot. A way that the end's way meets within
///   `SNAP_REACH_M` along it does not count.
/// - No end runs on across another way.
/// - Two ways of any class that cross at `GRAZE_DEG` or more with no shared vertex: both take the crossing point.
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

fn find(all: &[&Feature], classes: &Classes) -> (BTreeMap<(usize, usize), Edit>, Joined) {
    let ground = |f: usize| !all[f].free && !all[f].tunnel && !all[f].indoor;
    let snap = |f: usize| classes.rows[all[f].rule].snap_m;
    let way = |f: usize| ground(f) && !classes.rows[all[f].rule].rail;
    let mut seen: HashMap<[u64; 2], Vec<usize>> = HashMap::new();
    let mut segs = Vec::new();
    for f in (0..all.len()).filter(|&f| ground(f)) {
        for (part, points) in all[f].parts.iter().enumerate() {
            for (i, &p) in points.iter().enumerate() {
                seen.entry(key(p)).or_default().push(f);
                if let Some(&b) = points.get(i + 1) {
                    segs.push(Seg { f, part, i, a: p, b });
                }
            }
        }
    }
    let boxes = Boxes::new(&segs.iter().map(|s| bounds([&s.a, &s.b])).collect::<Vec<_>>());
    let around = |p: [f64; 2], m: f64| {
        let r = m / metres(p[1]);
        boxes.overlapping([p[0] - r, p[1] - r, p[0] + r, p[1] + r])
    };
    let crossed = |p: [f64; 2], q: [f64; 2], skip: [usize; 2]| {
        let b = bounds([&p, &q]);
        boxes.overlapping(b).into_iter().any(|k| {
            let s = &segs[k];
            !skip.contains(&s.f) && all[s.f].layer == all[skip[0]].layer && crossing(p, q, s.a, s.b).is_some()
        })
    };
    let mut ends = Vec::new();
    for f in (0..all.len()).filter(|&f| way(f)) {
        for (part, points) in all[f].parts.iter().enumerate().filter(|(_, p)| p.len() >= 2) {
            for (p, last) in [(points[0], false), (points[points.len() - 1], true)] {
                if seen[&key(p)].len() == 1 {
                    ends.push(End { f, part, last, p });
                }
            }
        }
    }
    let ends_at = Boxes::new(&ends.iter().map(|e| [e.p[0], e.p[1], e.p[0], e.p[1]]).collect::<Vec<_>>());
    let mut edits: BTreeMap<(usize, usize), Edit> = BTreeMap::new();
    let mut joined = Joined::default();
    let order = |e: &End| (all[e.f].rule, key(e.p));
    // End to end: each the other's nearest.
    let nearest = |i: usize| {
        let e = &ends[i];
        let r = snap(e.f) / metres(e.p[1]);
        (ends_at.overlapping([e.p[0] - r, e.p[1] - r, e.p[0] + r, e.p[1] + r]).into_iter())
            .filter(|&j| ends[j].f != e.f && all[ends[j].f].layer == all[e.f].layer)
            .map(|j| (metres_between(e.p, ends[j].p), j))
            .filter(|&(d, j)| d <= snap(e.f).min(snap(ends[j].f)))
            .min_by(|a, b| a.0.total_cmp(&b.0).then(key(ends[a.1].p).cmp(&key(ends[b.1].p))))
            .map(|(_, j)| j)
    };
    let mut done = vec![false; ends.len()];
    for i in 0..ends.len() {
        let Some(j) = nearest(i).filter(|&j| j > i && nearest(j) == Some(i)) else { continue };
        let (better, lesser) = if order(&ends[i]) <= order(&ends[j]) { (i, j) } else { (j, i) };
        let (b, l) = (&ends[better], &ends[lesser]);
        if crossed(l.p, b.p, [l.f, b.f]) {
            continue;
        }
        edits.entry((l.f, l.part)).or_default().ends[usize::from(l.last)] = Some(b.p);
        (done[i], done[j]) = (true, true);
        joined.ends += 1;
    }
    // End to a carriageway: the nearest edge, then the better class, then the lesser foot.
    for e in (0..ends.len()).filter(|&i| !done[i]).map(|i| &ends[i]) {
        let reached = reached(all, &seen, e);
        let mut best: Option<(Order, usize, f64, [f64; 2])> = None;
        for k in around(e.p, SNAP_REACH_M) {
            let s = &segs[k];
            let t = &all[s.f];
            if s.f == e.f || !way(s.f) || t.layer != all[e.f].layer || t.rule > all[e.f].rule || reached.contains(&s.f)
            {
                continue;
            }
            let (ab, ae) = (sub(s.b, s.a), sub(e.p, s.a));
            let len2 = ab[0] * ab[0] + ab[1] * ab[1];
            let u = if len2 > 0.0 { ((ae[0] * ab[0] + ae[1] * ab[1]) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let foot = [s.a[0] + u * ab[0], s.a[1] + u * ab[1]];
            let d = metres_between(e.p, foot);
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
        let on_chord = metres_between(e.p, foot) < ON_CHORD_M;
        // A vertex of the way within `snap_m` of the foot takes the end; else the foot, or the end on the chord.
        let near = [s.a, s.b]
            .into_iter()
            .map(|v| (metres_between(foot, v), v))
            .filter(|&(d, _)| !on_chord && d <= snap(e.f))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, v)| v);
        let point = near.unwrap_or(if on_chord { e.p } else { foot });
        if point != e.p && crossed(e.p, point, [e.f, s.f]) {
            continue;
        }
        if near.is_none() {
            edits.entry((s.f, s.part)).or_default().inserts.push((s.i, u, point));
        }
        if point != e.p {
            edits.entry((e.f, e.part)).or_default().ends[usize::from(e.last)] = Some(point);
        }
        joined.feet += 1;
    }
    // Crossings with no shared vertex.
    let graze = GRAZE_DEG.to_radians().sin();
    for s in &segs {
        for k in boxes.overlapping(bounds([&s.a, &s.b])) {
            let o = &segs[k];
            if o.f <= s.f || all[o.f].layer != all[s.f].layer {
                continue;
            }
            let Some((t, u)) = crossing(s.a, s.b, o.a, o.b) else { continue };
            let (r, q) = (sub(s.b, s.a), sub(o.b, o.a));
            if cross(r, q).abs() < graze * r[0].hypot(r[1]) * q[0].hypot(q[1]) {
                continue;
            }
            let p = [s.a[0] + t * r[0], s.a[1] + t * r[1]];
            edits.entry((s.f, s.part)).or_default().inserts.push((s.i, t, p));
            edits.entry((o.f, o.part)).or_default().inserts.push((o.i, u, p));
            joined.crossings += 1;
        }
    }
    (edits, joined)
}

/// The ways that the way of end `e` meets within `SNAP_REACH_M` along its part from the end.
fn reached(all: &[&Feature], seen: &HashMap<[u64; 2], Vec<usize>>, e: &End) -> BTreeSet<usize> {
    let points = &all[e.f].parts[e.part];
    let walk: Box<dyn Iterator<Item = &[f64; 2]>> =
        if e.last { Box::new(points.iter().rev()) } else { Box::new(points.iter()) };
    let (mut out, mut along, mut prev) = (BTreeSet::new(), 0.0, e.p);
    for &p in walk.skip(1) {
        along += metres_between(prev, p);
        if along > SNAP_REACH_M {
            break;
        }
        out.extend(seen.get(&key(p)).into_iter().flatten().copied().filter(|&f| f != e.f));
        prev = p;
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

    fn shared(a: &Feature, b: &Feature) -> usize {
        a.parts[0].iter().filter(|p| b.parts[0].contains(p)).count()
    }

    #[test]
    fn an_end_beside_a_road_runs_on_to_a_vertex_that_both_hold() {
        let place = engelberg();
        // A path that stops 3 m from a road's middle line: 0.5 m past its 2.5 m half-width.
        let mut ways = vec![road(&place, &[(-50.0, 0.0), (50.0, 0.0)]), path(&place, &[(0.0, 30.0), (0.0, 3.0)])];
        let joined = join(&mut ways, &mut [], &table().1);
        assert_eq!(joined, Joined { feet: 1, ..Joined::default() });
        assert_eq!(shared(&ways[0], &ways[1]), 1);
        assert_eq!(ways[1].parts[0].last(), Some(&ways[0].parts[0][1]));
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
        assert_eq!(join(&mut far, &mut [], &table().1), Joined::default());
        let mut up = vec![road(&place, &[(-50.0, 0.0), (50.0, 0.0)]), path(&place, &[(0.0, 30.0), (0.0, 3.0)])];
        up[1].layer = 1;
        assert_eq!(join(&mut up, &mut [], &table().1), Joined::default());
        assert_eq!(up[1].parts[0].len(), 2);
    }

    #[test]
    fn two_ends_near_each_other_meet_at_the_better_one() {
        let place = engelberg();
        let mut ways = vec![road(&place, &[(-50.0, 0.0), (0.0, 0.0)]), path(&place, &[(0.5, 0.0), (40.0, 10.0)])];
        let joined = join(&mut ways, &mut [], &table().1);
        assert_eq!(joined, Joined { ends: 1, ..Joined::default() });
        assert_eq!(ways[1].parts[0][0], ways[0].parts[0][1]);
    }

    #[test]
    fn ways_that_cross_on_the_ground_share_the_crossing_and_a_bridge_does_not() {
        let place = engelberg();
        let crossing = |edit: fn(&mut Feature)| {
            let mut upper = road(&place, &[(0.0, -50.0), (0.0, 50.0)]);
            edit(&mut upper);
            let mut ways = vec![road(&place, &[(-50.0, 0.0), (50.0, 0.0)]), upper];
            (join(&mut ways, &mut [], &table().1), shared(&ways[0], &ways[1]))
        };
        assert_eq!(crossing(plain), (Joined { crossings: 1, ..Joined::default() }, 1));
        assert_eq!(crossing(super::super::tests::bridge), (Joined::default(), 0));
    }
}
