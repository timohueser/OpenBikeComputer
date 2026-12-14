//! Resolve a span once, before the graph divides it into deck and approach ways.
use super::parts::Rule;
use super::{Family, Level, Part, Span, SIDE_BACK, SIDE_ON};
use crate::frame::metres_per_unit;
use crate::sections::Finish;
use crate::CellInput;
use obc_trailview_parts::{walks, DeckBuild};

pub(super) fn apply(parts: &mut Vec<(Part, Rule)>, input: &CellInput) {
    let tags = |p: &Part| &input.features[p.feature.0 as usize].tags;
    let mut tips = Vec::new();
    let mut ids = Vec::new();
    let mut spans = Vec::new();
    for (i, (p, rule)) in parts.iter().enumerate() {
        if p.level != Level::Deck || !matches!(p.family, Family::Road | Family::Path) {
            continue;
        }
        let sec = rule.way();
        let tag = |key: &str| tags(p).get(key).map_or("", String::as_str);
        let path = p.family == Family::Path;
        let levels = tag("levels");
        if !levels.contains('D') || levels.contains('H') || sec.deck(tags(p)).build != DeckBuild::Concrete {
            continue;
        }
        if path {
            if tag("highway") != "footway" || !matches!(tag("bridge:structure"), "" | "beam") {
                continue;
            }
        } else if sec.sidewalk_m == 0.0
            || sec.half_m < 2.0
            || !matches!(sec.finish, Some(Finish::Main | Finish::Road | Finish::Oneway))
        {
            continue;
        }
        let v = &p.vertices;
        if v[0].side & SIDE_ON != 0 || v.last().unwrap().side & SIDE_BACK != 0 {
            continue;
        }
        tips.push(v[0].pos);
        tips.push(v.last().unwrap().pos);
        ids.push(i);
        spans.push(walks::Span {
            points: p.vertices.iter().map(|v| [v.pos[0] as f64, v.pos[1] as f64, v.z_m, v.bank]).collect(),
            unit: metres_per_unit(p.vertices[0].pos[1]),
            half_m: sec.half_m,
            walk_m: if path { 0.0 } else { sec.sidewalk_m },
            class: p.class,
            layer: tag("layer").parse().unwrap_or(0),
            storey: tag("storey").parse().unwrap_or(1),
        });
    }
    if spans.is_empty() {
        return;
    }
    let mut arms = Vec::new();
    let mut ends = Vec::new();
    for (i, (p, _)) in parts.iter().enumerate() {
        if p.level != Level::Ground || !matches!(p.family, Family::Road | Family::Path) {
            continue;
        }
        let v = &p.vertices;
        for k in [0, v.len() - 1] {
            let back = k != 0;
            if !tips.contains(&v[k].pos) || v[k].side & if back { SIDE_BACK } else { SIDE_ON } != 0 {
                continue;
            }
            arms.push(walks::Arm {
                at: v[k].pos.map(|x| x as f64),
                class: p.class,
                back,
                bits: v[k.saturating_sub(1)].walk,
            });
            ends.push((i, k));
        }
    }
    let (masks, joins) = walks::resolve(&spans, &arms);
    for (&i, bits) in ids.iter().zip(masks) {
        for v in &mut parts[i].0.vertices {
            v.walk |= bits;
        }
    }
    for join in joins {
        for (arm, [x, y, z]) in join.ends {
            let (i, k) = ends[arm];
            let p = &mut parts[i].0;
            p.landed[usize::from(k != 0)] = true;
            p.vertices[k].pos = [x, y].map(|a| libm::round(a) as i64);
            p.vertices[k].z_m = z;
            p.vertices[k].grade = 0.0;
            let j = k.saturating_sub(1);
            let s = &mut p.spans[j];
            *s = Span { owner: s.owner, ..Span::new(&p.vertices[j], &p.vertices[j + 1], s.chord, s.along0_m) };
        }
        parts[ids[join.path]].0.vertices.clear();
    }
    parts.retain(|(p, _)| !p.vertices.is_empty());
}
