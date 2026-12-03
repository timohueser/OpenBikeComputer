//! The faces of ways beside each other at grade (`crate::beside`): where the carriageways of a pair overlap, a blend
//! face whose field is the two lines. It relabels the patches of both ways there, as a junction's region does, and a
//! junction's or a joint's region wins over it (a point's key goes before a way's).

use std::collections::BTreeMap;

use i_overlay::core::overlay_rule::OverlayRule;

use super::points::Part;
use super::stroke::{boolean, pieces_along, union};
use super::{legs, way_key, way_label, Cand, Ctx, HeightRule, Label, WayLine};
use crate::frame::{metres_per_unit, CELL_UNITS};
use crate::{beside, graph, CellInput};

/// A region per pair of legs of two ways beside each other at grade, named by the better way: its label is that way's
/// carriageway by the blend rule, with the other way as its crossing line.
pub(super) fn regions(ctx: &Ctx, input: &CellInput, lines: &[WayLine]) -> Vec<Cand> {
    let ways: Vec<usize> =
        (0..lines.len()).filter(|&l| !lines[l].sec.water && !lines[l].rail && lines[l].level.contains(&true)).collect();
    if ways.len() < 2 {
        return Vec::new();
    }
    let mpu = metres_per_unit(ctx.origin.y + CELL_UNITS / 2);
    let points: Vec<Vec<[f64; 2]>> = ways
        .iter()
        .map(|&l| lines[l].p.iter().map(|p| [f64::from(p[0]) * mpu, f64::from(p[1]) * mpu]).collect())
        .collect();
    let layer =
        |l: usize| graph::layer(input, ctx.graph.parts[ctx.graph.ways[lines[l].way as usize].part as usize].feature);
    let of: Vec<beside::Line> = (ways.iter().zip(&points))
        .map(|(&l, p)| beside::Line { points: p, level: &lines[l].level, half_m: lines[l].sec.half_m, layer: layer(l) })
        .collect();
    // Per (line, leg) of the better way and of the other: the segments of each.
    let mut groups: BTreeMap<(usize, u8, usize, u8), [Vec<usize>; 2]> = BTreeMap::new();
    for [(x, i), (y, j)] in beside::pairs(&of) {
        let rank = |l: usize, i: usize| (way_key(ctx.rules, &lines[l]), lines[l].key[i]);
        let [(a, i), (b, j)] = if rank(ways[x], i) <= rank(ways[y], j) {
            [(ways[x], i), (ways[y], j)]
        } else {
            [(ways[y], j), (ways[x], i)]
        };
        let g = groups.entry((a, legs::leg(&lines[a].cuts, i, 1), b, legs::leg(&lines[b].cuts, j, 1))).or_default();
        g[0].push(i);
        g[1].push(j);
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
            key: way_key(ctx.rules, &lines[a]),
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
