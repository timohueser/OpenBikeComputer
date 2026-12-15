//! Decide on the whole crossing, while the bake still has the tags and both banks.
use super::{
    bounds, is_bridge, key, layer, metres, roads::turned, sidewalks, structures, Boxes, HashMap, Options, Part, Tags,
};
use crate::{SIDE_BACK, SIDE_ON, WALK_LEFT, WALK_RIGHT};
use obc_ground_plan::sections::{Finish, Widths};
use obc_trailview_parts::{Deck, DeckBuild};

type Way = (usize, Tags, Vec<Part>);
type End = (usize, usize);

fn orient(mask: u8, back: bool) -> u8 {
    if back {
        turned(mask)
    } else {
        mask
    }
}

fn tag<'a>(tags: &'a Tags, name: &str) -> &'a str {
    tags.get(name).map_or("", String::as_str)
}

fn eligible(kind: &str, tags: &Tags, w: Widths, path: bool, spans: usize) -> bool {
    let structure = tag(tags, "bridge:structure");
    let sidewalk = tag(tags, "footway") == "sidewalk"
        && tag(tags, "highway") == "footway"
        && tag(tags, "material") != "wood"
        && tag(tags, "bridge:material") != "wood";
    let deck = Deck::of(structure, tag(tags, "bridge") == "covered", path, false, w.finish.name(), sidewalk);
    deck.build == DeckBuild::Concrete
        && if path {
            kind == "path" && sidewalk && spans == 1 && matches!(structure, "" | "beam")
        } else {
            matches!(kind, "road" | "main-road")
                && w.sidewalk_m > 0.0
                && matches!(w.finish, Finish::Main | Finish::Road | Finish::Oneway)
        }
}

pub(super) fn apply(ways: &mut [Way], decks: &mut Vec<usize>, options: &Options) {
    let kind = |i: usize| options.kinds[i].kind.as_str();
    let width = |(e, t, _): &Way| options.widths.way(kind(*e), t, false);
    let lines: Vec<_> = decks.iter().map(|&i| ways[i].2[0].points.as_slice()).collect();
    let chains = structures::chains(&lines);
    let mut arms = HashMap::<_, Vec<End>>::new();
    for line in lines {
        for p in [line[0], line[line.len() - 1]] {
            arms.entry(key(p)).or_default();
        }
    }
    for (i, (e, t, parts)) in ways.iter().enumerate() {
        let [p] = parts.as_slice() else { continue };
        if !matches!(kind(*e), "road" | "main-road" | "path") || is_bridge(kind(*e), t) || p.z.is_none() {
            continue;
        }
        let Some(plan) = &p.plan else { continue };
        for (k, side) in [(0, SIDE_ON), (plan.len() - 1, SIDE_BACK)] {
            if let Some(ends) = arms.get_mut(&key(p.points[k])) {
                if plan[k].side & side == 0 {
                    ends.push((i, k));
                }
            }
        }
    }

    let (mut roads, mut paths) = (Vec::new(), Vec::new());
    'span: for chain in chains {
        let first = decks[chain[0].0];
        let w = width(&ways[first]);
        let path = kind(ways[first].0) == "path";
        let mut allowed = WALK_LEFT | WALK_RIGHT;
        let mut tips = [[0.0; 2]; 2];
        for (j, &(d, back)) in chain.iter().enumerate() {
            let i = decks[d];
            let (e, t, parts) = &ways[i];
            let [p] = parts.as_slice() else { continue 'span };
            let Some(plan) = &p.plan else { continue 'span };
            let last = plan.len() - 1;
            let section = width(&ways[i]);
            if section.rank != w.rank
                || layer(t) != layer(&ways[first].1)
                || plan[0].side & SIDE_ON != 0
                || plan[last].side & SIDE_BACK != 0
                || !eligible(kind(*e), t, section, path, chain.len())
            {
                continue 'span;
            }
            if !path {
                let [l, r] = sidewalks(kind(*e), t);
                allowed &= orient(u8::from(l != Some(false)) | (u8::from(r != Some(false)) << 1), back);
            }
            let start = p.points[if back { last } else { 0 }];
            if j == 0 {
                tips[0] = start;
            } else if !arms[&key(start)].is_empty() {
                continue 'span;
            }
            tips[1] = p.points[if back { 0 } else { last }];
        }
        let ends = tips.map(|at| {
            let mut same = arms[&key(at)].iter().copied().filter(|&(i, _)| width(&ways[i]).rank == w.rank);
            let one = same.next()?;
            same.next().is_none().then_some(one)
        });
        let [Some(a), Some(b)] = ends else { continue };
        if a.0 == b.0 || tips[0] == tips[1] {
            continue;
        }
        if path {
            if tips.iter().all(|&p| arms[&key(p)].len() == 1)
                && [a, b].iter().all(|&(i, _)| tag(&ways[i].1, "footway") == "sidewalk")
            {
                paths.push((first, w, [a, b]));
            }
            continue;
        }
        let outward = |(i, k): End| orient(ways[i].2[0].plan.as_ref().unwrap()[k.saturating_sub(1)].walk, k != 0);
        let through = allowed & turned(outward(a)) & outward(b);
        if chain.len() == 1 {
            roads.push((first, w));
        }
        for (d, back) in chain {
            add_walk(&mut ways[decks[d]].2[0], orient(through, back));
        }
    }

    if paths.is_empty() {
        return;
    }
    let boxes = Boxes::new(
        &roads
            .iter()
            .map(|&(i, w)| {
                let [x, y, a, b] = bounds(&ways[i].2[0].points);
                let r = w.outer_m() / metres(y);
                [x - r, y - r, a + r, b + r]
            })
            .collect::<Vec<_>>(),
    );
    // Require a unique host and a unique path on that side. Keep the indices
    // of the other ways stable for the underpass and pier passes.
    let mut joins = HashMap::new();
    for (i, w, ends) in paths {
        let path = &ways[i].2[0];
        let mut matches = boxes.overlapping(bounds(&path.points)).into_iter().filter_map(|j| {
            let (road, r) = roads[j];
            let (e, t, parts) = &ways[road];
            if layer(t) != layer(&ways[i].1) || 2.0 * w.half_m > r.sidewalk_m {
                return None;
            }
            let (side, land) = alongside(&parts[0], r, path, w.half_m)?;
            let declared = sidewalks(kind(*e), t)[usize::from(side == WALK_RIGHT)] == Some(true);
            // Staggering must not pull the path back over its previous vertex.
            let forward = ends.into_iter().zip(land).all(|((arm, k), [x, y, _])| {
                let p = &ways[arm].2[0].points;
                let [a, b] = p[if k == 0 { 1 } else { k - 1 }];
                (p[k][0] - a) * (x - a) + (p[k][1] - b) * (y - b) > 0.0
            });
            (declared && forward).then_some(((road, side), land))
        });
        if let Some((id, land)) = matches.next().filter(|_| matches.next().is_none()) {
            joins.entry(id).and_modify(|v| *v = None).or_insert(Some((i, ends, land)));
        }
    }
    for ((road, side), join) in joins {
        let Some((i, ends, land)) = join else { continue };
        add_walk(&mut ways[road].2[0], side);
        ways[i].2.clear();
        for ((arm, k), [x, y, z]) in ends.into_iter().zip(land) {
            let p = &mut ways[arm].2[0];
            p.points[k] = [x, y];
            p.z.as_mut().unwrap()[k] = z;
            let v = &mut p.plan.as_mut().unwrap()[k];
            v.grade = 0.0;
            v.landed = true;
        }
    }
    decks.retain(|&i| !ways[i].2.is_empty());
}

fn add_walk(p: &mut Part, mask: u8) {
    for v in p.plan.as_mut().unwrap() {
        v.walk |= mask;
    }
}

/// A short, straight, unsupported crossing. The path must follow the same kerb
/// throughout, allowing staggered ends but no turns over 15° or distinct level.
fn alongside(road: &Part, w: Widths, path: &Part, half: f64) -> Option<(u8, [[f64; 3]; 2])> {
    let last = road.points.len() - 1;
    let [x, y] = road.points[0];
    let (dx, dy) = (road.points[last][0] - x, road.points[last][1] - y);
    let unit = metres(y);
    let len = dx.hypot(dy) * unit;
    if len <= 2.0 * w.half_m || len + 2.0 * w.half_m > structures::FOOT_SPAN_M {
        return None;
    }
    let scale = unit * unit / len;
    let local = |[a, b]: [f64; 2]| [((a - x) * dx + (b - y) * dy) * scale, ((a - x) * dy - (b - y) * dx) * scale];
    let z = road.z.as_ref()?;
    let height = |s: f64| z[0] + (z[last] - z[0]) * (s / len).clamp(0.0, 1.0);
    for (&p, &h) in road.points.iter().zip(z) {
        let [s, t] = local(p);
        if !h.is_finite() || t.abs() > 0.05 || (h - height(s)).abs() > 0.1 {
            return None;
        }
    }
    let [a, t] = local(path.points[0]);
    let b = local(*path.points.last()?)[0];
    if a.min(b).abs() > w.half_m || (a.max(b) - len).abs() > w.half_m {
        return None;
    }
    let sign = t.signum();
    let mut prev = [a, t];
    for (&p, &h) in path.points.iter().zip(path.z.as_ref()?) {
        let [s, t] = local(p);
        if !h.is_finite()
            || (s - prev[0]) * (b - a) < 0.0
            || (t - prev[1]).abs() > (s - prev[0]).abs() * 0.268
            || (sign * t - w.half_m).abs() > half
            || (h - height(s)).abs() >= 1.0
        {
            return None;
        }
        prev = [s, t];
    }
    // Meet the middle of the lowered walk at the banked kerb. Overlap the
    // square ends by 10 cm to accommodate different end normals.
    let across = sign * (w.half_m + w.sidewalk_m / 2.0);
    let bank = road.plan.as_ref()?;
    let land = if a > b { [last, 0] } else { [0, last] };
    Some((
        if sign > 0.0 { WALK_LEFT } else { WALK_RIGHT },
        land.map(|k| {
            let along = if k == 0 { 0.1 } else { -0.1 };
            [
                road.points[k][0] + (dy * across + dx * along) / len,
                road.points[k][1] + (-dx * across + dy * along) / len,
                z[k] + sign * w.half_m * bank[k].bank,
            ]
        }),
    ))
}
