//! The wall and hedge lines of the TrailView feature tiles. A line is cut where it crosses the paved
//! outline of a way on the ground, and where it runs through the ring that a tunnel part takes from
//! the ground. A run of a line inside a way's outline is cut only where it crosses the way's middle:
//! the drawn widths are estimates, so a wall that runs along a way inside its outline stays. A piece
//! shorter than MIN_M goes.

use crate::geometry::{bounds, contains, Boxes};
use crate::parts::{distance, segment_m};
use crate::world_reach;

/// Whether this module cuts the lines of a kind.
pub fn cuts(kind: &str) -> bool {
    matches!(kind, "wall" | "hedge")
}

const MIN_M: f64 = 1.0;
/// The step at which a cut grows from a crossing to the edge of an outline, and at which a line is
/// sampled in a ring.
const STEP_M: f64 = 0.1;

/// The ground that cuts the lines: the ways on the ground (outer half-width, curve) and the rings of the
/// tunnel parts.
pub struct Ground<'a> {
    ways: Vec<(f64, &'a [[f64; 2]])>,
    way_boxes: Boxes,
    rings: Vec<Vec<[f64; 2]>>,
    ring_boxes: Boxes,
}

impl<'a> Ground<'a> {
    pub fn new(ways: Vec<(f64, &'a [[f64; 2]])>, rings: Vec<Vec<[f64; 2]>>) -> Self {
        let way_boxes: Vec<[f64; 4]> = ways
            .iter()
            .map(|&(half, points)| {
                let [x0, y0, x1, y1] = bounds(points);
                let r = world_reach(half, y0, y1);
                [x0 - r, y0 - r, x1 + r, y1 + r]
            })
            .collect();
        let ring_boxes: Vec<[f64; 4]> = rings.iter().map(bounds).collect();
        Ground { ways, way_boxes: Boxes::new(&way_boxes), rings, ring_boxes: Boxes::new(&ring_boxes) }
    }

    /// The pieces of a line that stand: the whole line where nothing cuts it.
    pub fn cut(&self, line: &[[f64; 2]]) -> Vec<Vec<[f64; 2]>> {
        if line.len() < 2 {
            return vec![line.to_vec()];
        }
        let mut along = vec![0.0];
        for s in line.windows(2) {
            along.push(along[along.len() - 1] + distance(s[0], s[1]));
        }
        let total = along[along.len() - 1];
        let at = |s: f64| {
            let k = (along.partition_point(|&a| a <= s).max(1) - 1).min(line.len() - 2);
            let u = ((s - along[k]) / (along[k + 1] - along[k]).max(1e-12)).clamp(0.0, 1.0);
            [line[k][0] + u * (line[k + 1][0] - line[k][0]), line[k][1] + u * (line[k + 1][1] - line[k][1])]
        };
        let samples = || (0..=(total / STEP_M).ceil() as usize).map(|i| (i as f64 * STEP_M).min(total));
        let mut cuts: Vec<(f64, f64)> = Vec::new();
        let b = bounds(line);
        for i in self.way_boxes.overlapping(b) {
            let (half, way) = self.ways[i];
            let inside = |s: f64| way.windows(2).any(|w| segment_m(at(s), w[0], w[1]) <= half);
            for k in 0..line.len() - 1 {
                for w in way.windows(2) {
                    let Some(t) = crossing([line[k], line[k + 1]], [w[0], w[1]]) else { continue };
                    let s = along[k] + t * (along[k + 1] - along[k]);
                    let (mut lo, mut hi) = (s, s);
                    while lo > 0.0 && inside((lo - STEP_M).max(0.0)) {
                        lo = (lo - STEP_M).max(0.0);
                    }
                    while hi < total && inside((hi + STEP_M).min(total)) {
                        hi = (hi + STEP_M).min(total);
                    }
                    cuts.push((lo, hi));
                }
            }
        }
        for i in self.ring_boxes.overlapping(b) {
            let ring = [self.rings[i].as_slice()];
            let mut run: Option<(f64, f64)> = None;
            for s in samples() {
                match (contains(&ring, at(s)), run) {
                    (true, None) => run = Some((s, s)),
                    (true, Some((lo, _))) => run = Some((lo, s)),
                    (false, Some(r)) => {
                        cuts.push(r);
                        run = None;
                    }
                    (false, None) => {}
                }
            }
            cuts.extend(run);
        }
        if cuts.is_empty() {
            return vec![line.to_vec()];
        }
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut pieces = Vec::new();
        let mut from = 0.0;
        for (lo, hi) in cuts.into_iter().chain([(total, total)]) {
            if lo - from >= MIN_M {
                let mut piece = vec![at(from)];
                piece.extend((0..line.len()).filter(|&k| along[k] > from && along[k] < lo).map(|k| line[k]));
                piece.push(at(lo));
                pieces.push(piece);
            }
            from = from.max(hi);
        }
        pieces
    }
}

/// Where segment `a` crosses segment `b`: the share of `a` at the crossing.
fn crossing([p, q]: [[f64; 2]; 2], [r, s]: [[f64; 2]; 2]) -> Option<f64> {
    let (d, e) = ([q[0] - p[0], q[1] - p[1]], [s[0] - r[0], s[1] - r[1]]);
    let denominator = d[0] * e[1] - d[1] * e[0];
    if denominator == 0.0 {
        return None;
    }
    let f = [r[0] - p[0], r[1] - p[1]];
    let t = (f[0] * e[1] - f[1] * e[0]) / denominator;
    let u = (f[0] * d[1] - f[1] * d[0]) / denominator;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metres;

    const Y: f64 = 0.3218;

    /// The world point `east` and `north` metres from a point at about 46.7° N.
    fn at(east: f64, north: f64) -> [f64; 2] {
        let m = 1.0 / metres(Y);
        [0.53 + east * m, Y - north * m]
    }

    fn lengths(pieces: &[Vec<[f64; 2]>]) -> Vec<f64> {
        pieces.iter().map(|p| (p.windows(2).map(|s| distance(s[0], s[1])).sum::<f64>() * 10.0).round() / 10.0).collect()
    }

    #[test]
    fn a_wall_across_a_road_is_cut_over_its_outline_and_one_along_it_stays() {
        let road = [at(50.0, -100.0), at(50.0, 100.0)];
        let ground = Ground::new(vec![(4.0, road.as_slice())], Vec::new());
        // Across the road: cut from 4 m before its middle to 4 m after, to the step.
        let across = [at(0.0, 0.0), at(100.0, 0.0)];
        let pieces = ground.cut(&across);
        assert_eq!(pieces.len(), 2);
        for length in lengths(&pieces) {
            assert!((length - 46.0).abs() <= STEP_M + 0.05, "{length}");
        }
        // A garden wall 0.8 m off the road's middle, along it: it stays whole.
        let along = [at(50.8, -20.0), at(50.8, 20.0)];
        assert_eq!(ground.cut(&along), vec![along.to_vec()]);
        // A wall that ends in the outline, short of the middle, stays; a stub under MIN_M past a crossing goes.
        let ending = [at(0.0, 10.0), at(48.0, 10.0)];
        assert_eq!(ground.cut(&ending), vec![ending.to_vec()]);
        let stub = [at(0.0, 20.0), at(54.5, 20.0)];
        assert_eq!(ground.cut(&stub).len(), 1);
    }

    #[test]
    fn a_wall_through_a_parts_ring_is_cut_out_of_it() {
        let ring = vec![at(40.0, -5.0), at(60.0, -5.0), at(60.0, 5.0), at(40.0, 5.0)];
        let ground = Ground::new(Vec::new(), vec![ring]);
        let pieces = ground.cut(&[at(0.0, 0.0), at(100.0, 0.0)]);
        for length in lengths(&pieces) {
            assert!((length - 40.0).abs() <= STEP_M + 0.05, "{length}");
        }
        assert_eq!(pieces.len(), 2);
    }
}
