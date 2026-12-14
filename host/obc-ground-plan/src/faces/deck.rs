//! The decks of the storeys over the ground: the ways that storey k ≥ 1 holds (the graph splits each bridge way at
//! the end lines that the tiles carry, `graph::level_tags::split`, so a deck is a whole way), their open ends, and the
//! stroke of a deck: its paved layers and the band about them (`edge_band_m`, `Surface::DeckEdge`).

use super::geom::P;
use super::{stroke, Cand, Ctx, Owner, Surface, WayLine, SLOPE};
use crate::frame::GlobalPoint;
use crate::graph::{level_tags, point, s_at, u_at, Arm, Family, Level, PointRef, WayGraph};
use crate::sections::Finish;
use crate::CellInput;
use i_overlay::core::overlay_rule::OverlayRule;

/// Only a ground stub split from the same road shares the deck's end line. A junction
/// within a deck half-width can reach across it.
pub(super) fn mouths<'a>(
    g: &'a WayGraph,
    input: &'a CellInput,
    rules: &'a super::Rules,
) -> impl Iterator<Item = (&'a Arm, P, u32, f64)> {
    g.joints.iter().filter_map(move |joint| {
        let deck = joint.arms.iter().find(|a| super::on_deck(g, a.way))?;
        let way = &g.ways[deck.way as usize];
        let stub = joint.arms.iter().find(|a| a.level == Level::Ground && g.ways[a.way as usize].part == way.part)?;
        let PointRef::Junction(id) = stub.next? else { return None };
        if way.family != Family::Road
            || !g.junctions[id as usize]
                .arms
                .iter()
                .any(|a| a.way != stub.way && !a.host && g.ways[a.way as usize].family == Family::Road)
        {
            return None;
        }
        let feature = &input.features[g.parts[way.part as usize].feature.0 as usize];
        let sec = rules.sections.way(&feature.kind, &feature.tags, false);
        let paved = sec.half_m
            + if super::walk::carries_walks(g, deck.way) {
                sec.sidewalk_m
            } else if sec.shoulder_paved {
                sec.shoulder_m
            } else {
                0.0
            };
        let half = paved + rules.structures.edge_band_m;
        (stub.room_m < half).then_some((deck, joint.pos, id, half))
    })
}

/// Give the corner crossed by a side street to the deck's carriageway. The ground apron
/// stops at the deck edge, so a full-width raised slab there would block the turn.
pub(super) fn pave_mouths(ctx: &Ctx, input: &CellInput, cands: &mut [Cand]) {
    let g = ctx.graph;
    for (deck, origin, id, half) in mouths(g, input, ctx.rules) {
        let surface = |c: &Cand, s| c.label.material == Some(deck.way) && c.label.surface == s;
        if !cands.iter().any(|c| surface(c, Surface::Sidewalk)) {
            continue;
        }
        let junction = &g.junctions[id as usize];
        let mut apron = Vec::new();
        for arm in junction.arms.iter().filter(|a| !a.host && a.level == Level::Ground) {
            let way = &g.ways[arm.way as usize];
            if way.family != Family::Road {
                continue;
            }
            let f = &input.features[g.parts[way.part as usize].feature.0 as usize];
            let width = ctx.rules.sections.way(&f.kind, &f.tags, false).half_m;
            let mut k = g.sample_near(arm.way, junction.pos);
            let (mut pts, mut widths) = (Vec::new(), Vec::new());
            while way.samples.contains(&k) {
                let s = &g.samples[k as usize];
                pts.push(s.pos);
                widths.push(ctx.units(width + s.widen_m, s.pos));
                let distance = libm::hypot(f64::from(s.pos[0] - origin[0]), f64::from(s.pos[1] - origin[1]));
                if distance > ctx.units(half + width, origin) {
                    break;
                }
                k = k.wrapping_add_signed(i32::from(arm.dir));
            }
            stroke::pieces_along(&pts, &widths, &[], [&[], &[]], [false; 2], false, &mut apron);
        }
        let Some(edge) = cands.iter().find(|c| surface(c, Surface::DeckEdge)) else { continue };
        let paved = stroke::boolean(&apron, &edge.rings, OverlayRule::Intersect, origin);
        if !paved.is_empty() {
            if let Some(c) = cands.iter_mut().find(|c| surface(c, Surface::Carriageway)) {
                c.rings = stroke::boolean(&c.rings, &paved, OverlayRule::Union, origin);
            }
        }
    }
}

/// Cut only a connected junction's arms where its apron would overlap the deck. A small
/// overlap at the band's outer rim keeps the surfaces joined after integer rounding.
pub(super) fn cut_mouths(ctx: &Ctx, input: &CellInput, cands: &mut [Cand]) {
    let g = ctx.graph;
    let mut affected = std::collections::BTreeMap::<Owner, Vec<usize>>::new();
    let mut cuts = Vec::new();
    for (deck, origin, id, half) in mouths(g, input, ctx.rules) {
        let way = &g.ways[deck.way as usize];
        let mut pts = Vec::new();
        let mut widths = Vec::new();
        let samples = way.samples.clone();
        for i in 0..samples.len() as u32 {
            let k = if deck.dir > 0 { samples.start + i } else { samples.end - 1 - i };
            let s = &g.samples[k as usize];
            pts.push(s.pos);
            widths.push(ctx.units(half + s.widen_m, s.pos) - super::DECK_END_UNITS);
            if libm::hypot(f64::from(s.pos[0] - origin[0]), f64::from(s.pos[1] - origin[1]))
                > ctx.units(ctx.rules.plan.extent_m, origin)
            {
                break;
            }
        }
        // Preserve the actual end line and its height samples on both sides.
        if pts.len() < 2 {
            continue;
        }
        for (coordinate, direction) in pts[0].iter_mut().zip(deck.heading) {
            *coordinate += libm::round(direction * (2.0 * super::DECK_END_UNITS)) as i32;
        }
        let mut mask = Vec::new();
        stroke::pieces_along(&pts, &widths, &[Some(deck.heading)], [&[], &[]], [false; 2], false, &mut mask);
        if mask.is_empty() {
            continue;
        }
        affected.entry(Owner::Junction(id)).or_default().push(cuts.len());
        for a in &g.junctions[id as usize].arms {
            affected.entry(Owner::Way(a.way)).or_default().push(cuts.len());
        }
        cuts.push((origin, mask));
    }
    if cuts.is_empty() {
        return;
    }
    for c in cands {
        if !matches!(c.label.surface, Surface::Shoulder | Surface::Carriageway) || c.relabel.is_some() {
            continue;
        }
        let owner = match c.label.owner {
            Owner::Terrain => c.label.material.map_or(Owner::Terrain, Owner::Way),
            o => o,
        };
        if let Some(indices) = affected.get(&owner) {
            for &i in indices {
                let (origin, mask) = &cuts[i];
                c.rings = stroke::boolean(&c.rings, mask, OverlayRule::Difference, *origin);
            }
        }
    }
}

/// The number of a tag of the feature of way w.
fn tag(g: &WayGraph, input: &CellInput, w: u32, key: &str) -> Option<f64> {
    let f = &input.features[g.parts[g.ways[w as usize].part as usize].feature.0 as usize];
    f.tags.get(key).and_then(|t| t.parse().ok())
}

/// The decks of a graph: per way its storey (0 for a way on no deck) and whether each of its ends is open.
pub(crate) struct Decks {
    pub storey: Vec<i8>,
    /// An open end meets a way that goes on past it on another storey: a way on the ground (storey 0 goes on) or a deck
    /// on another storey. The shell leaves it open; a free end is closed.
    pub open: Vec<[bool; 2]>,
}

impl Decks {
    /// A deck way's storey is its feature's (`level_tags::STOREY`, one more than each deck under it), 1 by default.
    pub(crate) fn of(g: &WayGraph, input: &CellInput) -> Decks {
        let deck_way = |w: u32| {
            let x = &g.ways[w as usize];
            x.level == Level::Deck && x.family != Family::Water
        };
        let mut storey: Vec<i8> = (0..g.ways.len() as u32)
            .map(|w| match () {
                _ if deck_way(w) => tag(g, input, w, level_tags::STOREY).map_or(1, |s| s as i8),
                _ => 0,
            })
            .collect();
        // A crossing on the lower bridge's short ground stub can still overlap the slab.
        // The baked storey only counts crossings inside both slabs.
        for c in &g.crossings {
            let Some(d) = c.deck else { continue };
            if g.parts[c.under.part as usize].level != Level::Deck {
                continue;
            }
            let deck = &g.decks[d as usize];
            if deck.ways.iter().all(|&w| storey[w as usize] == 1 && tag(g, input, w, "layer").is_some_and(|l| l > 1.0))
            {
                for &way in &deck.ways {
                    storey[way as usize] = 2;
                }
            }
        }
        let mut decks = Decks { storey, open: vec![[false; 2]; g.ways.len()] };
        let mut open = vec![[false; 2]; g.ways.len()];
        for arms in g.junctions.iter().map(|j| &j.arms[..]).chain(g.joints.iter().map(|j| &j.arms[..])) {
            for a in arms.iter().filter(|a| decks.storey[a.way as usize] != 0) {
                if arms.iter().any(|b| decks.goes_on(g, b.way, decks.storey[a.way as usize])) {
                    open[a.way as usize][usize::from(a.dir < 0)] = true;
                }
            }
        }
        decks.open = open;
        decks
    }

    /// Whether way w goes on at another level than storey k: a way on the ground (but water) or a deck on another
    /// storey.
    pub(crate) fn goes_on(&self, g: &WayGraph, w: u32, k: i8) -> bool {
        let x = &g.ways[w as usize];
        x.family != Family::Water && x.level != Level::Tunnel && self.storey[w as usize] != k
    }
}

/// A continuous sidewalk replaces the paved shoulder, starting at the same kerb as on the approach.
/// The parapet band is always outside the walking surface.
pub(super) fn deck_bands(line: &mut WayLine, ctx: &Ctx) {
    // A footbridge joins other decks at actual joints and junctions. Its surface has
    // no earth bank to blend toward a parallel road or railway.
    if line.sec.path {
        line.sec.return_grade = 0.0;
    }
    let walks = super::walk::carries_walks(ctx.graph, line.way);
    for i in 0..line.p.len() {
        let units = |m| ctx.units(m, line.p[i]);
        let paved = if walks { line.h[i] } else { line.bands[i][0] };
        let edge = if walks { paved + units(line.sec.sidewalk_m) } else { paved };
        line.bands[i] = [paved, edge, edge, edge, edge + units(ctx.rules.structures.edge_band_m)];
    }
    line.cuts.clear();
    line.spans.clear();
    line.round = [false; 2];
    line.deck = [false; 2];
}

/// The open end lines of a deck's line: the end point, the unit direction into the line and the half-width of its
/// stroke, its band included (units).
pub(crate) fn open_ends(line: &WayLine, open: [bool; 2]) -> Vec<[f64; 5]> {
    let n = line.p.len();
    let end = |at: usize, next: usize| {
        let (p, q) = (line.p[at], line.p[next]);
        let d = [f64::from(q[0] - p[0]), f64::from(q[1] - p[1])];
        let len = libm::hypot(d[0], d[1]).max(1e-9);
        [f64::from(p[0]), f64::from(p[1]), d[0] / len, d[1] / len, line.bands[at][SLOPE]]
    };
    let mut out = Vec::new();
    if n >= 2 && open[0] {
        out.push(end(0, 1));
    }
    if n >= 2 && open[1] {
        out.push(end(n - 1, n - 2));
    }
    out
}

/// A cell's storeys over the ground: their face plans (storey 1 first) and what their shells read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Storeys {
    pub plans: Vec<super::FacePlan>,
    /// Ground arms at each deck's adjoining junctions where a parapet might block a turn.
    pub mouths: std::collections::BTreeMap<u32, Vec<u32>>,
    /// Per deck way of the plans, by way: its slab, its edge feature and its piers.
    pub ways: Vec<(u32, DeckWay)>,
    /// The baked piers (`bridge-pier`) within `PIER_NEAR_M` of the cell, frame units from its origin.
    pub piers: Vec<[i32; 2]>,
    /// Both directions of each ground mesh edge on a deck end, with the ground label to its left.
    pub ground_ends: std::collections::BTreeMap<[[i32; 2]; 2], Option<u32>>,
    /// Storey 0's guard rails and delineators, which the shell meshes with the storeys (`mesh::edges`).
    pub edges: crate::mesh::edges::Edges,
    /// Storey 0's track and step details, whose rings are corners of the storey mesh (`mesh::details`).
    pub details: crate::mesh::details::Details,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeckWay {
    /// Matched ground ways at the ends of a deck carrying sidewalks.
    pub(crate) walk_stubs: Option<[u32; 2]>,
    /// Its storey over the ground.
    pub storey: i8,
    /// The slab under the deck's top: the tile's `deck` depth, on ladder step 2 down to the class's least.
    pub depth_m: f64,
    /// A railing on the free outline, else a parapet.
    pub railing: bool,
    /// A pier's length along the deck and its width across.
    pub pier_m: [f64; 2],
    /// What its slab and its edge feature are made of.
    pub build: Build,
    /// A top of planks.
    pub planks: bool,
    /// At its way's ends and at each whole metre along its stroke between them, in rising metres: those metres, and
    /// how far its top stands over the terrain past the class's at-grade band (`snap_height_m`), `f64::MAX` over an
    /// unknown terrain. A parapet or a railing stands only where that is more than 0 (`stands_clear`): on the ground
    /// it would be a stray fence. Empty until the deck is one of `Storeys::ways` (`clearance`).
    pub clear: Vec<[f64; 2]>,
}

/// What a deck's slab is made of: a road's on beams and a railway's are concrete, a hanging bridge's steel, any
/// other timber. Its railing is timber on timber, else steel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Build {
    Concrete = 0,
    Timber = 1,
    Steel = 2,
}

/// The `bridge:structure` of a bridge that hangs from cables, as `CABLES` of the viewer's `terrain/bins.ts`.
const CABLES: [&str; 3] = ["suspension", "simple-suspension", "cable-stayed"];

/// A pier's length along a road deck and a path deck, and its width as a share of the deck's paved width: the
/// crossing block's thickness table.
const PIER_ALONG_M: [f64; 2] = [1.6, 0.5];
const PIER_SHARE: f64 = 0.6;
/// A pier whose point lies this near the cell may reach into it.
pub const PIER_NEAR_M: f64 = 5.0;

impl Storeys {
    /// The deck way `w` of the plans.
    pub fn way(&self, w: u32) -> Option<&DeckWay> {
        self.ways.binary_search_by_key(&w, |x| x.0).ok().map(|k| &self.ways[k].1)
    }
}

impl DeckWay {
    /// Its build and its planks in a storey line's finish word (`records::BUILD_SHIFT`, `records::PLANKS`).
    pub(crate) fn finish_bits(&self) -> u32 {
        (self.build as u32) << super::records::BUILD_SHIFT | if self.planks { super::records::PLANKS } else { 0 }
    }

    pub(crate) fn of(g: &WayGraph, input: &CellInput, rules: &super::Rules, w: u32, decks: &Decks) -> DeckWay {
        let way = &g.ways[w as usize];
        let feature = &input.features[g.parts[way.part as usize].feature.0 as usize];
        let sec = rules.sections.way(&feature.kind, &feature.tags, false);
        let depth = g.deck_depth(input, w, &sec);
        let depth_m = tag(g, input, w, level_tags::SLAB).map_or(depth, |s| s.min(depth));
        let paved = sec.half_m + if sec.shoulder_paved { sec.shoulder_m } else { 0.0 };
        let width = 2.0 * (paved + rules.structures.edge_band_m);
        // The rule of `segment` in the viewer's structures/bridges.ts: a road on beams is a concrete bridge with
        // parapets; a covered bridge, one that hangs and a path's bridge have a railing, a railway's too. A top
        // that the viewer did not count as paved (`isPaved` of roads/decks.ts) is of planks on such a bridge.
        let text = |key: &str| feature.tags.get(key).map_or("", String::as_str);
        let (covered, cable) = (text("bridge") == "covered", CABLES.contains(&text("bridge:structure")));
        let rail = sec.group == "rail";
        let sidewalk = text("footway") == "sidewalk" && sec.finish == Some(Finish::Road);
        let beam_road = !covered && !cable && !sec.path;
        let build = if cable {
            Build::Steel
        } else if rail
            || beam_road
            || (sidewalk && !covered && text("material") != "wood" && text("bridge:material") != "wood")
        {
            Build::Concrete
        } else {
            Build::Timber
        };
        let paved_top = matches!(sec.finish, Some(Finish::Main | Finish::Road | Finish::Oneway));
        DeckWay {
            walk_stubs: None,
            storey: decks.storey[w as usize],
            depth_m,
            railing: sec.railing || !beam_road || width < rules.structures.railing_width_m,
            pier_m: [PIER_ALONG_M[usize::from(sec.path)], PIER_SHARE * 2.0 * paved],
            build,
            planks: !beam_road && !rail && !paved_top,
            clear: Vec::new(),
        }
    }

    /// Whether the deck at metres `m` along its line stands clear of the ground (`clear`, between its metres).
    pub fn stands_clear(&self, m: f64) -> bool {
        let c = &self.clear;
        let k = c.partition_point(|x| x[0] < m);
        let over = match (k.checked_sub(1).map(|i| c[i]), c.get(k).copied()) {
            (Some(a), Some(b)) if b[0] > a[0] => a[1] + (m - a[0]) / (b[0] - a[0]) * (b[1] - a[1]),
            (_, Some(x)) | (Some(x), None) => x[1],
            (None, None) => return true,
        };
        over > 0.0
    }
}

/// `DeckWay::clear` of way w: on the stroke's curve and the terrain there, which two cells read alike.
pub(crate) fn clearance(g: &WayGraph, input: &CellInput, rules: &super::Rules, w: u32) -> Vec<[f64; 2]> {
    let feature = &input.features[g.parts[g.ways[w as usize].part as usize].feature.0 as usize];
    let band_m = rules.sections.way(&feature.kind, &feature.tags, false).snap_height_m;
    let way = &g.ways[w as usize];
    let part = &g.parts[way.part as usize];
    let sign = if part.backward { -1.0 } else { 1.0 };
    let mut clear = Vec::new();
    for k in way.from.span..=way.to.span {
        let span = &part.spans[k as usize];
        let u0 = if k == way.from.span { way.from.u } else { 0.0 };
        let u1 = if k == way.to.span { way.to.u } else { 1.0 };
        let along = |u: f64| span.along0_m + sign * s_at(span, u);
        let (a0, a1) = (along(u0), along(u1));
        let wholes = (a0.min(a1).ceil() as i64..=a0.max(a1).floor() as i64)
            .map(|m| u_at(span, sign * (m as f64 - span.along0_m)));
        for u in [u0, u1].into_iter().chain(wholes) {
            let sp = point(part, k as usize, u);
            let v = part.vertices[k as usize].pos;
            let at = GlobalPoint {
                x: libm::round(v[0] as f64 + sp.d[0]) as i64,
                y: libm::round(v[1] as f64 + sp.d[1]) as i64,
            };
            clear.push([along(u), input.terrain.height(at).map_or(f64::MAX, |t| sp.z_m - t - band_m)]);
        }
    }
    clear.sort_by(|a, b| a[0].total_cmp(&b[0]));
    clear
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crossing_on_a_bridge_stub_keeps_the_upper_deck_and_its_sidewalks_together() {
        use crate::faces::{
            tests::{cell, input_of, line},
            Rules,
        };
        let upper = line(
            "road",
            &[
                ("highway", "unclassified"),
                ("layer", "2"),
                ("bridge", "yes"),
                ("deck", "1"),
                ("levels", "O 2 A D 58 A O"),
            ],
            &[[-30.0, 0.0], [30.0, 0.0]],
        );
        let mut lower = line(
            "road",
            &[("highway", "trunk"), ("layer", "1"), ("bridge", "yes"), ("deck", "1"), ("levels", "O 5 A D 19 A O")],
            &[[0.0, -4.0], [0.0, 20.0]],
        );
        lower.z.fill(494.0);
        let walk = |y, layer| {
            let mut path = line(
                "path",
                &[("highway", "footway"), ("footway", "sidewalk"), ("layer", layer)],
                &[[-30.0, y], [0.0, y], [30.0, y]],
            );
            path.z[1] = 490.0;
            path
        };
        let rules = Rules::embedded();
        for (layer, separate) in [("1", false), ("0", false), ("1", true)] {
            let mut input = input_of(cell(), &[upper.clone(), lower.clone(), walk(3.75, layer), walk(-3.75, "1")]);
            if separate {
                input.features[2].tags.insert("bridge".into(), "yes".into());
                input.features[2].tags.insert("deck".into(), "0.5".into());
                input.features[0].tags.insert("storey".into(), "3".into());
            }
            let g = crate::graph::build_levelled(cell(), &input, &rules.sections, rules.structures.edge_band_m);
            let decks = Decks::of(&g, &input);
            let way = |f| {
                g.ways.iter().find(|w| w.level == Level::Deck && g.parts[w.part as usize].feature.0 == f).unwrap().id
            };
            assert_eq!(decks.storey[way(0) as usize], if separate { 3 } else { 2 });
            assert_eq!(decks.storey[way(1) as usize], 1);
            let paired = layer == "1" && !separate;
            assert_eq!(crate::faces::walk::carries_walks(&g, way(0)), paired);
            assert_eq!(g.parts.iter().any(|p| p.family == Family::Path), !paired);
        }
    }

    #[cfg(feature = "storeys")]
    #[test]
    fn a_footbridge_stays_level_beside_a_higher_rail_bridge() {
        use crate::faces::{
            heights, records,
            tests::{cell, input_of, line},
            Rules,
        };
        let deck = [("bridge", "yes"), ("deck", "0.5")];
        let span = |y| [[-30.0, y], [30.0, y]];
        let path = line("path", &[deck[0], deck[1], ("highway", "path")], &span(0.0));
        let mut rail = line("railway", &[deck[0], deck[1], ("railway", "rail")], &span(4.0));
        rail.z.fill(501.0);
        let input = input_of(cell(), &[path, rail]);
        let rules = Rules::embedded();
        let graph = crate::graph::build_levelled(cell(), &input, &rules.sections, rules.structures.edge_band_m);
        let mut words = records::near(&graph, &input, rules, cell(), 0, true).1.words;
        let decks = records::storeys(&graph, &input, rules, cell(), &mut words, true);
        let faces = &decks.plans[0].faces;
        let path = faces.iter().position(|f| f.surface == Surface::Carriageway).unwrap();
        let label = crate::mesh::face_labels(faces, &words)[path].unwrap();
        let mid = crate::frame::CELL_UNITS as f64 / 2.0;
        let h = heights::height_at(&words, [mid; 2], Some(label), 490.0);
        assert!((h.h - 500.0).abs() < 0.001, "{}", h.h);
    }

    #[test]
    fn a_deck_stands_clear_past_the_band_and_over_an_unknown_terrain() {
        let way = |clear: Vec<[f64; 2]>| DeckWay {
            walk_stubs: None,
            storey: 1,
            depth_m: 1.0,
            railing: true,
            pier_m: [1.0, 1.0],
            build: Build::Timber,
            planks: false,
            clear,
        };
        // From 0.5 m under the band at 0 m to 0.5 m over it at 10 m: clear past 5 m, and past the ends as at them.
        let rising = way(vec![[0.0, -0.5], [10.0, 0.5]]);
        assert!(!rising.stands_clear(-1.0) && !rising.stands_clear(4.9));
        assert!(rising.stands_clear(5.1) && rising.stands_clear(11.0));
        // An unknown terrain from 10 m on: clear there, on its metres and between them.
        let unknown = way(vec![[0.0, -0.5], [10.0, f64::MAX], [11.0, f64::MAX]]);
        assert!(!unknown.stands_clear(0.0) && unknown.stands_clear(9.9));
        assert!(unknown.stands_clear(10.0) && unknown.stands_clear(10.5) && unknown.stands_clear(12.0));
    }
}
