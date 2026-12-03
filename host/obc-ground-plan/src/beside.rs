//! Ways beside each other at grade (specs/trailview-features.md, Beside): two segments are a pair where each lies on a
//! bed (both its vertices have the bit), their carriageways overlap, their ways are on one `layer`, and the two lines
//! do not connect within `REACH_M` along them through shared vertices, where a junction's or a joint's face joins
//! them. The bake clears the bits of a pair that it did not level, and the faces blend every pair: both read this one
//! test.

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

/// A key that sorts as `f64::total_cmp`: the sort of `([i64; 2], u32)` is one the graph already has.
fn key(x: f64) -> i64 {
    let b = x.to_bits() as i64;
    b ^ (((b >> 63) as u64) >> 1) as i64
}

/// Every pair of the lines, in a fixed order.
pub fn pairs(lines: &[Line]) -> Vec<Pair> {
    // Per segment on a bed: the keys of its least and greatest x of the carriageway, and its line and index.
    let mut at = Vec::new();
    let mut segs: Vec<([i64; 2], u32)> = Vec::new();
    for (l, line) in lines.iter().enumerate() {
        for i in (0..line.points.len().saturating_sub(1)).filter(|&i| line.level[i]) {
            let (a, b) = (line.points[i], line.points[i + 1]);
            segs.push(([key(a[0].min(b[0]) - line.half_m), key(a[0].max(b[0]) + line.half_m)], at.len() as u32));
            at.push((l, i));
        }
    }
    segs.sort_unstable();
    let shared = Shared::new(lines);
    let mut out = Vec::new();
    for (k, &([_, x1], n)) in segs.iter().enumerate() {
        let (l, i) = at[n as usize];
        for &(_, o) in segs[k + 1..].iter().take_while(|s| s.0[0] <= x1) {
            let (m, j) = at[o as usize];
            let (a, b) = (&lines[l], &lines[m]);
            let ([p, q], [r, s]) = ([a.points[i], a.points[i + 1]], [b.points[j], b.points[j + 1]]);
            if l == m || a.layer != b.layer || segment_distance(p, q, r, s) >= a.half_m + b.half_m {
                continue;
            }
            let pair = if l < m { [(l, i), (m, j)] } else { [(m, j), (l, i)] };
            if !shared.reaches(lines, pair[0], pair[1].0) && !shared.reaches(lines, pair[1], pair[0].0) {
                out.push(pair);
            }
        }
    }
    out
}

/// Every vertex by the keys of its point, so the vertices of one point lie together, and each one's line and index.
struct Shared {
    keys: Vec<([i64; 2], u32)>,
    at: Vec<(usize, usize)>,
}

impl Shared {
    fn new(lines: &[Line]) -> Self {
        let (mut keys, mut at) = (Vec::new(), Vec::new());
        for (l, line) in lines.iter().enumerate() {
            for (v, p) in line.points.iter().enumerate() {
                keys.push(([key(p[0]), key(p[1])], at.len() as u32));
                at.push((l, v));
            }
        }
        keys.sort_unstable();
        Shared { keys, at }
    }

    /// Whether segment i of line l reaches line `other` within `REACH_M` along the lines through shared vertices.
    fn reaches(&self, lines: &[Line], (l, i): (usize, usize), other: usize) -> bool {
        // The vertices found, each with its least metres and whether it is done; the nearest open one goes next.
        let mut found: Vec<(usize, usize, f64, bool)> = vec![(l, i, 0.0, false), (l, i + 1, 0.0, false)];
        while let Some(k) = (0..found.len()).filter(|&k| !found[k].3).min_by(|&a, &b| found[a].2.total_cmp(&found[b].2))
        {
            found[k].3 = true;
            let (m, v, d, _) = found[k];
            if m == other {
                return true;
            }
            let points = lines[m].points;
            let along = [v.checked_sub(1), (v + 1 < points.len()).then_some(v + 1)].into_iter().flatten();
            let along = along.map(|w| (m, w, d + distance(points[v], points[w])));
            let point = [key(points[v][0]), key(points[v][1])];
            let first = self.keys.partition_point(|s| s.0 < point);
            let same = self.keys[first..].iter().take_while(|s| s.0 == point);
            let across = same.map(|s| (self.at[s.1 as usize].0, self.at[s.1 as usize].1, d));
            for (n, w, e) in along.chain(across).filter(|x| x.2 <= REACH_M) {
                match found.iter_mut().find(|f| (f.0, f.1) == (n, w)) {
                    Some(f) if !f.3 => f.2 = f.2.min(e),
                    Some(_) => {}
                    None => found.push((n, w, e, false)),
                }
            }
        }
        false
    }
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
