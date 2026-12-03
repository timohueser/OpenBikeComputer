//! Ways beside each other at grade (specs/trailview-features.md, Beside): two segments are a pair where each lies on a
//! bed (both its vertices have the bit), their carriageways overlap, their ways are on one `layer`, and the two lines
//! do not connect within `REACH_M` along them through shared vertices, where a junction's or a joint's face joins
//! them. The bake clears the bits of a pair that it did not level, and the faces blend every pair: both read this one
//! test.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};

/// The metres along the lines within which two lines that share a vertex are no pair, as the graph's snap reaches.
pub const REACH_M: f64 = crate::graph::SNAP_REACH_M;

/// A way's line.
pub struct Line<'a> {
    /// Metres in one plane.
    pub points: &'a [[f64; 2]],
    /// Per vertex: the segment from it on lies on a bed.
    pub level: &'a [bool],
    /// The carriageway's half-width.
    pub half_m: f64,
    pub layer: i64,
}

/// A pair: the line and the segment of each, the lesser line first.
pub type Pair = [(usize, usize); 2];

/// Every pair of the lines, in order.
pub fn pairs(lines: &[Line]) -> Vec<Pair> {
    let mut segs: Vec<(f64, f64, usize, usize)> = Vec::new();
    for (l, line) in lines.iter().enumerate() {
        for i in (0..line.points.len().saturating_sub(1)).filter(|&i| line.level[i]) {
            let (a, b) = (line.points[i], line.points[i + 1]);
            segs.push((a[0].min(b[0]) - line.half_m, a[0].max(b[0]) + line.half_m, l, i));
        }
    }
    segs.sort_by(|a, b| a.0.total_cmp(&b.0).then((a.2, a.3).cmp(&(b.2, b.3))));
    let shared = shared(lines);
    let mut reached: BTreeMap<(usize, usize), BTreeSet<usize>> = BTreeMap::new();
    let mut reaches = |(l, i): (usize, usize), other: usize| {
        reached.entry((l, i)).or_insert_with(|| reach(lines, &shared, l, i)).contains(&other)
    };
    let mut out = Vec::new();
    for (k, &(_, x1, l, i)) in segs.iter().enumerate() {
        for &(x0, _, m, j) in segs[k + 1..].iter().take_while(|s| s.0 <= x1) {
            let (a, b) = (&lines[l], &lines[m]);
            let ([p, q], [r, s]) = ([a.points[i], a.points[i + 1]], [b.points[j], b.points[j + 1]]);
            if l == m || a.layer != b.layer || x0 > x1 || segment_distance(p, q, r, s) >= a.half_m + b.half_m {
                continue;
            }
            let pair = if l < m { [(l, i), (m, j)] } else { [(m, j), (l, i)] };
            if !reaches(pair[0], pair[1].0) && !reaches(pair[1], pair[0].0) {
                out.push(pair);
            }
        }
    }
    out.sort_unstable();
    out
}

/// The vertices of each point that two lines or more share.
fn shared(lines: &[Line]) -> BTreeMap<[u64; 2], Vec<(usize, usize)>> {
    let mut at: BTreeMap<[u64; 2], Vec<(usize, usize)>> = BTreeMap::new();
    for (l, line) in lines.iter().enumerate() {
        for (v, p) in line.points.iter().enumerate() {
            at.entry(p.map(f64::to_bits)).or_default().push((l, v));
        }
    }
    at.retain(|_, v| v.iter().any(|x| x.0 != v[0].0));
    at
}

/// The lines that segment i of line l reaches within `REACH_M` along the lines through shared vertices.
fn reach(lines: &[Line], shared: &BTreeMap<[u64; 2], Vec<(usize, usize)>>, l: usize, i: usize) -> BTreeSet<usize> {
    let mut best: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    let mut queue = BinaryHeap::from([(Reverse(0u64), l, i), (Reverse(0u64), l, i + 1)]);
    let mut out = BTreeSet::new();
    // Non-negative metres order as their bits.
    while let Some((Reverse(bits), l, v)) = queue.pop() {
        let d = f64::from_bits(bits);
        if best.get(&(l, v)).is_some_and(|&b| b <= d) {
            continue;
        }
        best.insert((l, v), d);
        out.insert(l);
        let points = lines[l].points;
        let along = [v.checked_sub(1), (v + 1 < points.len()).then_some(v + 1)];
        let next = along.into_iter().flatten().map(|w| (w, d + distance(points[v], points[w])));
        let across = shared.get(&points[v].map(f64::to_bits)).into_iter().flatten().map(|&(m, w)| (m, w, d));
        for (m, w, d) in next.map(|(w, d)| (l, w, d)).chain(across) {
            if d <= REACH_M && best.get(&(m, w)).is_none_or(|&b| d < b) {
                queue.push((Reverse(d.to_bits()), m, w));
            }
        }
    }
    out
}

fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    libm::hypot(b[0] - a[0], b[1] - a[1])
}

fn point_segment(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if l2 > 0.0 { ((ap[0] * ab[0] + ap[1] * ab[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
    distance(p, [a[0] + t * ab[0], a[1] + t * ab[1]])
}

/// The least distance between segments pq and rs: 0 where they cross.
fn segment_distance(p: [f64; 2], q: [f64; 2], r: [f64; 2], s: [f64; 2]) -> f64 {
    let side = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let crosses = side(p, q, r) * side(p, q, s) < 0.0 && side(r, s, p) * side(r, s, q) < 0.0;
    if crosses {
        return 0.0;
    }
    point_segment(p, r, s).min(point_segment(q, r, s)).min(point_segment(r, p, q)).min(point_segment(s, p, q))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line<'a>(points: &'a [[f64; 2]], level: &'a [bool], layer: i64) -> Line<'a> {
        Line { points, level, half_m: 2.0, layer }
    }

    #[test]
    fn two_beds_side_by_side_pair_where_they_overlap_on_one_layer_and_do_not_meet() {
        let road = [[0.0, 0.0], [50.0, 0.0], [100.0, 0.0]];
        // A footway 3 m beside the road from x = 0 to 100; on a bed over its first segment only.
        let path = [[0.0, 3.0], [50.0, 3.0], [100.0, 3.0]];
        let (all, first) = ([true; 3], [true, false, false]);
        let pairs_of = |a: Line, b: Line| pairs(&[a, b]);
        // The road's second segment meets the footway's first at x = 50 too.
        assert_eq!(pairs_of(line(&road, &all, 0), line(&path, &first, 0)), vec![[(0, 0), (1, 0)], [(0, 1), (1, 0)]]);
        assert!(pairs_of(line(&road, &all, 0), line(&path, &first, 1)).is_empty(), "another layer");
        let far = [[0.0, 4.5], [50.0, 4.5], [100.0, 4.5]];
        assert!(pairs_of(line(&road, &all, 0), line(&far, &all, 0)).is_empty(), "carriageways 0.5 m apart");
        // The footway leaves the road at its vertex at x = 0: no pair within REACH_M of it, a pair past.
        let joined = [[0.0, 0.0], [10.0, 3.0], [50.0, 3.0], [100.0, 3.0]];
        let pairs = pairs_of(line(&road, &all, 0), line(&joined, &[true; 4], 0));
        assert_eq!(pairs, vec![[(0, 1), (1, 2)]]);
    }
}
