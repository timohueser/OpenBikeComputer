//! The faces of ways beside each other at grade (`crate::beside`): where the carriageways of a pair overlap, a blend
//! face whose field is the two lines. It relabels the patches of both ways there, as a junction's region does, and a
//! junction's or a joint's region wins over it (its key goes after every region's of its rank).

use i_overlay::core::overlay_rule::OverlayRule;

use super::points::Part;
use super::stroke::{boolean, pieces_along, union};
use super::{legs, way_key, way_label, Cand, Ctx, HeightRule, Label, WayLine};
use crate::frame::{metres_per_unit, CELL_UNITS};
use crate::sections::HALF_MAX_M;
use crate::{beside, graph, CellInput};

/// The (line, leg) of a pair's better way and of the other, and the segments of each, in the pairs' order.
type Group = ((usize, u8, usize, u8), [Vec<usize>; 2]);

/// A region per pair of legs of two ways beside each other at grade, named by the better way: its label is that way's
/// carriageway by the blend rule, with the other way as its crossing line.
pub(super) fn regions(ctx: &Ctx, input: &CellInput, lines: &[WayLine], bx: [i32; 4]) -> Vec<Cand> {
    // The test reads every way line near the window, as the bake reads every way: a pair's overlap meets the window
    // within two carriageways of it, and the lines that join the pair lie within `REACH_M` of that.
    let mpu = metres_per_unit(ctx.origin.y + CELL_UNITS / 2);
    let g = ((beside::REACH_M + 2.0 * HALF_MAX_M) / mpu).ceil() as i32;
    let near = |b: [i32; 4]| b[0] - g <= bx[2] && b[2] + g >= bx[0] && b[1] - g <= bx[3] && b[3] + g >= bx[1];
    let ways: Vec<usize> = (0..lines.len()).filter(|&l| !lines[l].sec.water && near(lines[l].bbox)).collect();
    if !ways.iter().any(|&l| lines[l].level.contains(&true)) {
        return Vec::new();
    }
    let points: Vec<Vec<[f64; 2]>> = ways
        .iter()
        .map(|&l| lines[l].p.iter().map(|p| [f64::from(p[0]) * mpu, f64::from(p[1]) * mpu]).collect())
        .collect();
    let layer =
        |l: usize| graph::layer(input, ctx.graph.parts[ctx.graph.ways[lines[l].way as usize].part as usize].feature);
    let of: Vec<beside::Line> = (ways.iter().zip(&points))
        .map(|(&l, p)| beside::Line { points: p, level: &lines[l].level, half_m: lines[l].sec.half_m, layer: layer(l) })
        .collect();
    let mut groups: Vec<Group> = Vec::new();
    for [(x, i), (y, j)] in beside::pairs(&of) {
        // A rail's pair draws no face: a platform stands there.
        if lines[ways[x]].rail || lines[ways[y]].rail {
            continue;
        }
        let rank = |l: usize, i: usize| (way_key(ctx.rules, &lines[l]), lines[l].key[i]);
        let [(a, i), (b, j)] = if rank(ways[x], i) <= rank(ways[y], j) {
            [(ways[x], i), (ways[y], j)]
        } else {
            [(ways[y], j), (ways[x], i)]
        };
        let key = (a, legs::leg(&lines[a].cuts, i, 1), b, legs::leg(&lines[b].cuts, j, 1));
        let g = match groups.iter().position(|g| g.0 == key) {
            Some(g) => g,
            None => {
                groups.push((key, [Vec::new(), Vec::new()]));
                groups.len() - 1
            }
        };
        groups[g].1[0].push(i);
        groups[g].1[1].push(j);
    }
    let mut out = Vec::new();
    for ((a, leg_a, b, leg_b), mut segs) in groups {
        let anchor = lines[a].p[segs[0][0]];
        // The carriageway over each run of a line's segments, square at its ends.
        let stroke = |l: usize, segs: &mut Vec<usize>| {
            segs.sort_unstable();
            segs.dedup();
            let line = &lines[l];
            let mut rings = Vec::new();
            for run in segs.chunk_by(|x, y| y - x == 1) {
                let (first, last) = (run[0], run[run.len() - 1] + 2);
                pieces_along(
                    &line.p[first..last],
                    &line.h[first..last],
                    &[],
                    [&[], &[]],
                    [false; 2],
                    false,
                    &mut rings,
                );
            }
            union(&rings, anchor)
        };
        let [sa, sb] = &mut segs;
        let rings = boolean(&stroke(a, sa), &stroke(b, sb), OverlayRule::Intersect, anchor);
        if rings.is_empty() {
            continue;
        }
        let own = way_label(ctx.rules, &lines[a], leg_a).0;
        let label = Label { rule: HeightRule::Blend, crossing: Some(lines[b].way), legs: [leg_a, leg_b], ..own };
        let part =
            |l: usize, s: &[usize]| Part { line: l, lo: s[0] as f64, hi: (s[s.len() - 1] + 1) as f64, cuts: [None; 2] };
        out.push(Cand {
            rings,
            label,
            key: (way_key(ctx.rules, &lines[a]).0, u8::MAX, 3),
            glob: None,
            line: a,
            relabel: Some(vec![part(a, sa), part(b, sb)]),
            beyond: Vec::new(),
            fill: None,
            discs: Vec::new(),
        });
    }
    out
}
