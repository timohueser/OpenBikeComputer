//! The storeys over the ground in a cell's one near block: each storey's records follow storey 0's in every table, so a
//! corner's label names a label of any storey. A storey's lines (`STOREY`, after the ceiling lines) are its own; its
//! height segments, discs, blend edges and centre-line segments come last in each bin's lists.
//! The bins list no candidate item of a storey over the ground: the mesh names its faces' labels, and no reader
//! decides one by point.

use super::{
    boundaries, encode, BEYOND, BLEND, CAND, DISC, HEADER, JR, JR_ARM, LABEL, LEG_SHIFT, LINE, SAMPLE, STOREY,
};
use super::{BINS, JUNCTION};
use crate::faces::deck::{clearance, ends, mouths, DeckWay, Decks, Storeys, PIER_NEAR_M};
use crate::faces::{candidates, window, Rules, Sliced, LAYERS};
use crate::frame::CellKey;
use crate::graph::{Level, PointRef, WayGraph};
use crate::tile::Geometry;
use crate::CellInput;

/// The storeys over the ground near the cell, the lowest first, with their records merged into `near` (storey 0's
/// block). A storey with no deck near the cell has no plan; without the feature `storeys` there is none.
pub fn storeys(
    graph: &WayGraph,
    input: &CellInput,
    rules: &Rules,
    cell: CellKey,
    near: &mut Vec<u32>,
    mesh: bool,
) -> Storeys {
    if !cfg!(feature = "storeys") {
        return Storeys::default();
    }
    let decks = Decks::of(graph, input);
    let top = decks.storey.iter().copied().fold(0, i8::max);
    let mut out = Storeys::default();
    for k in 1..=top {
        let c = candidates(graph, input, rules, cell, k, LAYERS, true);
        if c.cands.is_empty() {
            continue;
        }
        let s = Sliced::new(&c);
        let sub = encode(
            cell,
            graph,
            input,
            rules,
            (&c.lines, &[]),
            (&c.cands, &c.walk_ends),
            boundaries(&s.map(), &s.labels),
            false,
        );
        if mesh {
            let faces = s.cell(&c, cell, k);
            for w in faces.faces.iter().filter_map(|f| f.material) {
                if let Err(k) = out.ways.binary_search_by_key(&w, |x| x.0) {
                    let clear = clearance(graph, input, rules, w);
                    let walk_stubs = crate::faces::walk::walk_stubs(graph, w);
                    out.ways
                        .insert(k, (w, DeckWay { clear, walk_stubs, ..DeckWay::of(graph, input, rules, w, &decks) }));
                }
            }
            out.plans.push(faces);
        }
        // The records also include ways in the margin without faces in this cell.
        *near = merge(near, &sub.words, k, &|w| match out.way(w) {
            Some(deck) => deck.finish_bits(),
            None => DeckWay::of(graph, input, rules, w, &decks).finish_bits(),
        });
    }
    if !out.plans.is_empty() {
        for (deck, stub, _) in ends(graph) {
            let origin = Some((deck.way, decks.storey[deck.way as usize]));
            let mut add = |way| {
                out.approaches
                    .entry(way)
                    .and_modify(|d| {
                        if *d != origin {
                            *d = None;
                        }
                    })
                    .or_insert(origin);
            };
            add(stub.way);
            // The bridge tag may end inside the approach. Follow its stroke through one joint.
            if let Some(PointRef::Joint(id)) = stub.next {
                let next = &graph.joints[id as usize];
                if let Some(a) = next.arms.iter().find(|a| next.stroke && a.way != stub.way && a.level == Level::Ground)
                {
                    add(a.way);
                }
            }
        }
        for (deck, _, id, _) in mouths(graph, input, rules) {
            let arms = graph.junctions[id as usize].arms.iter().filter(|a| a.level == Level::Ground);
            out.mouths.entry(deck.way).or_default().extend(arms.map(|a| a.way));
        }
        let o = cell.origin();
        let near_m = window(cell, PIER_NEAR_M);
        for f in input.features.iter().filter(|f| f.kind == "bridge-pier" && f.geometry == Geometry::Point) {
            for p in f.parts.iter().filter_map(|p| p.points.first()) {
                let at = [(p.x - o.x) as i32, (p.y - o.y) as i32];
                if (near_m[0]..=near_m[2]).contains(&at[0])
                    && (near_m[1]..=near_m[3]).contains(&at[1])
                    && !out.piers.contains(&at)
                {
                    out.piers.push(at);
                }
            }
        }
    }
    out
}

fn add(v: u32, by: u32) -> u32 {
    if v == u32::MAX {
        v
    } else {
        v + by
    }
}

/// Block `main` with the records of block `sub` of storey `storey` after its own in every table, their indices
/// moved past main's; a line of way w takes `bits(w)` into its finish word. Main's words keep their values, its
/// offsets move.
fn merge(main: &[u32], sub: &[u32], storey: i8, bits: &dyn Fn(u32) -> u32) -> Vec<u32> {
    let (l0, n0) = (main[2], main[3]);
    let x0 = main[12] - main[8];
    let j0 = main[13];
    let e0 = (main[14] - main[11]) / BLEND as u32;
    let s0 = (main[8] - main[7]) / SAMPLE as u32;
    let mut w = main[..main[4] as usize].to_vec();
    w[1] += sub[1];
    w[2] += sub[2];
    w[3] += sub[3];
    // Deck sidewalks have a full-width class row and no taper rules. Keep the ground rules
    // after the enlarged row table, leaving empty rows for intervening ceiling lines.
    if sub[sub[5] as usize..sub[6] as usize].chunks(LABEL).any(|l| l[0] & 255 == super::super::Surface::Sidewalk as u32)
    {
        let t = main[15] as usize;
        let s = sub[15] as usize;
        let first = t + 3 + super::WALK_LINE * main[t + 2] as usize;
        w.truncate(first);
        w.resize(t + 3 + super::WALK_LINE * n0 as usize, 0);
        w.extend(&sub[s + 3..s + 3 + super::WALK_LINE * sub[s + 2] as usize]);
        w[t + 2] = n0 + sub[s + 2];
        w.extend(&main[first..main[4] as usize]);
        w[4] = w.len() as u32;
    }
    // Candidates: the label, the line and the offsets into the extras.
    w.extend(&main[main[4] as usize..main[5] as usize]);
    let sub_cands = &sub[sub[4] as usize..sub[5] as usize];
    for k in sub_cands.chunks(CAND) {
        let mut k = k.to_vec();
        k[3] = add(k[3], l0);
        k[4] = add(k[4], n0);
        for at in [5, 7, 9] {
            k[at] += x0;
        }
        w.extend(k);
    }
    w[5] = w.len() as u32;
    w.extend(&main[main[5] as usize..main[6] as usize]);
    for l in sub[sub[5] as usize..sub[6] as usize].chunks(LABEL) {
        let mut l = l.to_vec();
        if (l[0] >> 8) & 0xff == JUNCTION {
            l[1] += j0;
        }
        for x in &mut l[2..] {
            *x = add(*x, n0);
        }
        w.extend(l);
    }
    w[6] = w.len() as u32;
    w.extend(&main[main[6] as usize..main[7] as usize]);
    for l in sub[sub[6] as usize..sub[7] as usize].chunks(LINE) {
        let mut l = l.to_vec();
        l[1] |= STOREY | bits(l[0]) | u32::from(storey as u8) << LEG_SHIFT;
        l[2] += s0;
        w.extend(l);
    }
    w[7] = w.len() as u32;
    w.extend(&main[main[7] as usize..main[8] as usize]);
    w.extend(&sub[sub[7] as usize..sub[8] as usize]);
    w[8] = w.len() as u32;
    w.extend(&main[main[8] as usize..main[12] as usize]);
    let mut extras = sub[sub[8] as usize..sub[12] as usize].to_vec();
    for k in sub_cands.chunks(CAND) {
        for d in 0..k[6] as usize {
            let at = k[5] as usize + DISC * d;
            extras[at + 3] = add(extras[at + 3], n0);
            extras[at + 4] = add(extras[at + 4], n0);
        }
        for b in 0..k[8] as usize {
            let at = k[7] as usize + BEYOND * b + 4;
            extras[at] = add(extras[at], l0);
        }
    }
    w.extend(extras);
    // Junctions: a table of offsets, then the records, whose arms name their lines in the low half word.
    w[12] = w.len() as u32;
    w[13] = j0 + sub[13];
    let record = |b: &[u32], k: u32| {
        let at = b[b[12] as usize + k as usize] as usize;
        b[at..at + JR + JR_ARM * (b[at + 2] & 0xff) as usize].to_vec()
    };
    let mut records: Vec<Vec<u32>> = (0..j0).map(|k| record(main, k)).collect();
    for k in 0..sub[13] {
        let mut r = record(sub, k);
        for a in r[JR..].chunks_mut(JR_ARM) {
            a[0] = (a[0] & !0xffff) | ((a[0] & 0xffff) + n0);
        }
        records.push(r);
    }
    let mut at = w.len() + records.len();
    for r in &records {
        w.push(at as u32);
        at += r.len();
    }
    w.extend(records.iter().flatten());
    w[11] = w.len() as u32;
    w.extend(&main[main[11] as usize..main[14] as usize]);
    for b in sub[sub[11] as usize..sub[14] as usize].chunks(BLEND) {
        w.extend(&b[..4]);
        w.extend([add(b[4], l0), add(b[5], l0)]);
    }
    w[14] = w.len() as u32;
    w.extend(&main[main[14] as usize..main[9] as usize]);
    // The bins: main's items; each list with the storey's after main's; main's outline edges.
    w[9] = w.len() as u32;
    let heads = w.len();
    let n_bins = (BINS * BINS) as usize;
    w.resize(heads + HEADER * n_bins, 0);
    let outline = main[14] < main[9];
    for b in 0..n_bins {
        let lists = |x: &[u32], outline: bool| -> [Vec<u32>; 5] {
            let h = x[9] as usize + HEADER * b;
            if x[h] == 0 {
                return Default::default();
            }
            let at = x[h] as usize;
            let (n_items, n_segs) = ((x[h + 3] >> 16) as usize, (x[h + 1] & 0xffff) as usize);
            let (n_hs, n_be) = (x[h + 2] as usize, (x[h + 3] & 0xffff) as usize);
            let mut k = at;
            let mut take = |n: usize| {
                let v = x[k..k + n].to_vec();
                k += n;
                v
            };
            let (items, segs, hs, be) = (take(n_items), take(n_segs), take(n_hs), take(n_be));
            let rest = if outline {
                let n = (x[k] & 0xffff) as usize;
                x[k..k + (n + 2) / 2].to_vec()
            } else {
                Vec::new()
            };
            [items, segs, hs, be, rest]
        };
        let [items, mut segs, mut hs, mut be, rest] = lists(main, outline);
        let [_, s_segs, s_hs, s_be, _] = lists(sub, false);
        let line = |v: &u32| (v & !0xffff) | ((v & 0xffff) + n0);
        segs.extend(s_segs.iter().map(line));
        hs.extend(s_hs.iter().map(line));
        be.extend(s_be.iter().map(|v| v + e0));
        if items.is_empty() && segs.is_empty() && hs.is_empty() && be.is_empty() && rest.is_empty() {
            continue;
        }
        assert!(segs.len() < 1 << 16 && be.len() < 1 << 16);
        let n_items = (main[main[9] as usize + HEADER * b + 1] >> 16) * u32::from(!items.is_empty());
        let h = heads + HEADER * b;
        w[h] = w.len() as u32;
        w[h + 1] = n_items << 16 | segs.len() as u32;
        w[h + 2] = hs.len() as u32;
        w[h + 3] = (items.len() as u32) << 16 | be.len() as u32;
        w.extend(items.iter().chain(&segs).chain(&hs).chain(&be));
        // A block with outline edges lists their count in every bin it lists.
        if outline {
            w.extend(if rest.is_empty() { vec![0] } else { rest });
        }
    }
    w
}
