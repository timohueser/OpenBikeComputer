//! The bake's own pass of the reader's pair test (`obc_ground_plan::beside`): a pair of segments on beds that the
//! solve did not level within `APART_M` loses its bits, so the faces blend only the pairs that lie at grade.

use obc_ground_plan::beside::{pairs, Line, Pair};

use super::network::{hypot, sub};
use super::{Network, APART_M};
use crate::metres;

/// Clears `level` at the vertices of each pair of `net` that `parted` finds in the heights `z` (per variable): the first
/// vertex of each such pair.
pub(super) fn unlevel(net: &Network, z: &[f64], level: &mut [bool]) -> Vec<usize> {
    let ways = 0..net.way_first.len();
    let scale = metres(net.vertex_xy.iter().map(|p| p[1]).sum::<f64>() / net.vertex_xy.len().max(1) as f64);
    let points: Vec<Vec<[f64; 2]>> = (ways.clone())
        .map(|w| (net.way_first[w]..=net.way_last[w]).map(|v| net.vertex_xy[v].map(|c| c * scale)).collect())
        .collect();
    let bits: Vec<Vec<bool>> = (ways.clone())
        .map(|w| {
            (net.way_first[w]..=net.way_last[w]).map(|v| v < net.way_last[w] && level[v] && level[v + 1]).collect()
        })
        .collect();
    let lines: Vec<Line> = (ways.zip(points.iter().zip(&bits)))
        .map(|(w, (points, level))| Line { points, level, half_m: net.half[w], layer: net.layer[w] })
        .collect();
    let height = |w: usize, i: usize| z[net.vertex_var[net.way_first[w] + i]];
    let parted = parted(&lines, height);
    for &[(l, i), (m, j)] in &parted {
        for v in [net.way_first[l] + i, net.way_first[m] + j] {
            (level[v], level[v + 1]) = (false, false);
        }
    }
    parted.iter().map(|p| net.way_first[p[0].0] + p[0].1).collect()
}

/// The pairs of `lines` whose heights (per line and vertex) part by more than `APART_M` where one segment's end lies
/// beside the other; with no end beside, at the nearest ends (two segments that meet end to end). An unknown height is
/// apart.
fn parted(lines: &[Line], height: impl Fn(usize, usize) -> f64) -> Vec<Pair> {
    let gap = |(l, i): (usize, usize), (m, j): (usize, usize)| {
        let (p, [a, b]) = (lines[l].points[i], [lines[m].points[j], lines[m].points[j + 1]]);
        let t = foot(p, a, b);
        let s = t.clamp(0.0, 1.0);
        let at = height(m, j) * (1.0 - s) + height(m, j + 1) * s;
        let f = [a[0] + s * (b[0] - a[0]), a[1] + s * (b[1] - a[1])];
        (s == t, hypot(sub(p, f)), (height(l, i) - at).abs().is_nan() || (height(l, i) - at).abs() > APART_M)
    };
    let parts = |&[(l, i), (m, j)]: &Pair| {
        let ends = [gap((l, i), (m, j)), gap((l, i + 1), (m, j)), gap((m, j), (l, i)), gap((m, j + 1), (l, i))];
        match ends.iter().any(|e| e.0) {
            true => ends.iter().any(|e| e.0 && e.2),
            false => ends.iter().min_by(|a, b| a.1.total_cmp(&b.1)).is_some_and(|e| e.2),
        }
    };
    pairs(lines).into_iter().filter(parts).collect()
}

/// The share along ab of p's foot.
fn foot(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (d, q) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let len = d[0] * d[0] + d[1] * d[1];
    if len == 0.0 {
        return 0.0;
    }
    (q[0] * d[0] + q[1] * d[1]) / len
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pair_parts_where_an_end_beside_the_other_lies_more_than_apart_m_off_it() {
        // Two beds 3 m apart, their carriageways 4 m wide: the second line's vertices lie between the first's.
        let (a, b) = ([[0.0, 0.0], [20.0, 0.0], [40.0, 0.0]], [[10.0, 3.0], [30.0, 3.0]]);
        let level = [true, true, false];
        let lines = [
            Line { points: &a, level: &level, half_m: 2.0, layer: 0 },
            Line { points: &b, level: &level[1..], half_m: 2.0, layer: 0 },
        ];
        // Both climb 1 % along; the second's far end lies `far` over that.
        let at = |far: f64| move |l: usize, v: usize| [a[v][0], b[v.min(1)][0]][l] * 0.01 + far * (l * v) as f64;
        assert!(parted(&lines, at(0.0)).is_empty());
        assert!(parted(&lines, at(0.04)).is_empty());
        // Only the end beside the first line's second segment parts.
        assert_eq!(parted(&lines, at(0.06)), [[(0, 1), (1, 0)]]);
        // An unknown height parts every pair that reads it.
        assert_eq!(parted(&lines, at(f64::NAN)), [[(0, 0), (1, 0)], [(0, 1), (1, 0)]]);
    }
}
