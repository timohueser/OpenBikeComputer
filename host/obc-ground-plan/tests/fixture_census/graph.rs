//! The way graph over every cell of the TrailView fixture: the invariants G1 to G4 of `check` and G7
//! to G9 of `check_levels`, equal graphs and levels near the border of two neighbouring cells (G5),
//! the same bytes twice (G6), and the levels that the tiles carry.

use std::collections::{BTreeMap, BTreeSet};

use obc_ground_plan::faces::Rules;
use obc_ground_plan::frame::{metres_per_unit, CellKey, CELL_UNITS};
use obc_ground_plan::graph::{
    build, build_levelled, check, check_levels, level_tags, levels, s_at, Arm, Level, Run, Sample, State, Station,
    WayGraph,
};
use obc_ground_plan::sections::Sections;
use obc_ground_plan::tile::Tags;
use obc_ground_plan::CellInput;

use crate::Census;

/// The band on each side of a shared border where two cells must agree.
const BAND_M: f64 = 100.0;

/// What the graph checks find in one cell alone: the faults of G1 to G4 and of the levels, the owned junctions and
/// crossings, the fault of a second build (G6); and of the levels that the tiles carry, what the cell finds for the
/// bake's merge, the ways of the storeys' graph on a carried stretch, the end lines and the faults.
pub struct Found {
    faults: Vec<String>,
    junctions: usize,
    crossings: usize,
    g6: Option<String>,
    tags: level_tags::Cell,
    ways: usize,
    ends: usize,
    carried: Vec<String>,
}

/// `computed`: the cell's graph with its levels; `again`: it builds a second time (G6).
pub fn cell(key: CellKey, input: &CellInput, computed: &WayGraph, again: bool) -> Found {
    let lv = check_levels(computed, input, Sections::embedded(), &Rules::embedded().structures);
    let faults = check(computed).into_iter().chain(lv).map(|f| format!("{key:?} {}: {}", f.check, f.what)).collect();
    let g6 = again
        .then(|| {
            let mut again = build(key, input, Sections::embedded());
            levels(&mut again, input, Sections::embedded(), &Rules::embedded().structures);
            (format!("{again:?}") != format!("{computed:?}")).then(|| format!("G6: {key:?} builds twice the same"))
        })
        .flatten();
    let (ways, ends, carried) = carried_levels(key, input, computed);
    Found {
        faults,
        junctions: computed.junctions.iter().filter(|j| j.owned).count(),
        crossings: computed.crossings.iter().filter(|c| c.owned).count(),
        g6,
        tags: level_tags::found(computed, input, Sections::embedded()),
        ways,
        ends,
        carried,
    }
}

pub fn every_fixture_cell_holds_g1_to_g4_and_g6(census: &Census) {
    let graphs = &census.cells;
    assert!(graphs.len() > 100, "{} cells", graphs.len());
    let faults: Vec<&String> = graphs.values().flat_map(|c| &c.ways.faults).collect();
    let junctions: usize = graphs.values().map(|c| c.ways.junctions).sum();
    let crossings: usize = graphs.values().map(|c| c.ways.crossings).sum();
    println!("{} cells, {junctions} owned junctions, {crossings} owned crossings", graphs.len());
    let shown: Vec<&str> = faults[..faults.len().min(40)].iter().map(|f| f.as_str()).collect();
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), shown.join("\n"));
    if let Some(g6) = graphs.values().find_map(|c| c.ways.g6.as_ref()) {
        panic!("{g6}");
    }
    assert!(junctions > 100 && crossings > 10);
}

/// What two cells must agree on near a border, keyed by global position, as text.
fn band(graph: &WayGraph, near: &dyn Fn([i64; 2]) -> bool) -> BTreeSet<String> {
    let o = graph.cell.origin();
    let global = |p: [i32; 2]| [o.x + i64::from(p[0]), o.y + i64::from(p[1])];
    let mut out = BTreeSet::new();
    for way in &graph.ways {
        let part = &graph.parts[way.part as usize];
        for s in &graph.samples[way.samples.start as usize..way.samples.end as usize] {
            if near(global(s.pos)) {
                let span = s.span as usize;
                let start = part.vertices[span].pos;
                let end = part.vertices.get(span + 1).map(|v| v.pos);
                out.insert(format!(
                    "sample {start:?} {end:?} {:?} {:?} u {} z {} t {:?} g {} b {} w {} walk {} {:?}",
                    s.s_m.to_bits(),
                    global(s.pos),
                    s.u,
                    s.z_m,
                    s.tangent,
                    s.grade,
                    s.bank,
                    s.widen_m,
                    s.walk,
                    s.kind
                ));
            }
        }
        if graph.decks.iter().any(|d| d.synthetic && d.ways.contains(&way.id)) {
            let first = &graph.samples[way.samples.start as usize];
            let last = &graph.samples[way.samples.end as usize - 1];
            if near(global(first.pos)) || near(global(last.pos)) {
                out.insert(format!("stretch {:?} {:?}", global(first.pos), global(last.pos)));
            }
        }
    }
    let arms = |arms: &[Arm]| -> Vec<String> {
        arms.iter()
            .map(|a| {
                format!("{} {} {:?} {} {}", a.dir, a.host, a.level, a.room_m, graph.ways[a.way as usize].family as u8)
            })
            .collect()
    };
    for j in graph.junctions.iter().filter(|j| near(global(j.pos))) {
        out.insert(format!(
            "junction {:?} {:?} {:?} {} {:?}",
            global(j.pos),
            j.network,
            j.host_rule,
            j.implicit,
            arms(&j.arms)
        ));
    }
    for j in graph.joints.iter().filter(|j| near(global(j.pos))) {
        out.insert(format!(
            "joint {:?} {:?} {} {} {:?}",
            global(j.pos),
            j.network,
            j.turn_rad,
            j.stroke,
            arms(&j.arms)
        ));
    }
    for e in graph.ends.iter().filter(|e| near(global(e.pos))) {
        out.insert(format!("end {:?} {:?} {:?}", global(e.pos), e.network, arms(std::slice::from_ref(&e.arm))));
    }
    for c in graph.crossings.iter().filter(|c| near(global(c.pos))) {
        // The step and whether the upper way is the one that ends.
        let step = c.ladder.as_ref().map(|l| (l.step, l.ends.map(|e| e == l.upper)));
        out.insert(format!("crossing {:?} {:?} {:?} {} {step:?}", global(c.pos), c.kind, c.source, c.angle_rad));
    }
    // The levels: the state at each sample of a way with a state, and the end lines.
    for r in &graph.levels.runs {
        let way = &graph.ways[r.way as usize];
        let inside = |s: &&Sample| (s.span, s.u) >= (r.from.span, r.from.u) && (s.span, s.u) <= (r.to.span, r.to.u);
        for s in graph.samples[way.samples.start as usize..way.samples.end as usize].iter().filter(inside) {
            if near(global(s.pos)) {
                out.insert(format!("state {:?} {:?}", global(s.pos), r.state));
            }
        }
    }
    for l in &graph.levels.end_lines {
        let ends = [global(l.ends[0]), global(l.ends[1])];
        if near(ends[0]) || near(ends[1]) {
            out.insert(format!("end line {:?} {ends:?}", l.kind));
        }
    }
    out
}

pub fn neighbouring_cells_agree_near_their_border_g5(census: &Census) {
    let graphs = &census.cells;
    assert!(graphs.len() > 100, "{} cells", graphs.len());
    let (mut pairs, mut compared, mut faults) = (0, 0, Vec::new());
    for (&a, ca) in graphs {
        let ga = &ca.levelled;
        for b in [CellKey { x: a.x + 1, y: a.y }, CellKey { x: a.x, y: a.y + 1 }] {
            let Some(gb) = graphs.get(&b).map(|c| &c.levelled) else { continue };
            let o = b.origin();
            let band_units = (BAND_M / metres_per_unit(o.y)) as i64;
            let east = b.x != a.x;
            // Within the band of the shared border line, along the border's length.
            let near = |p: [i64; 2]| {
                let (across, along, start) = if east { (p[0] - o.x, p[1], o.y) } else { (p[1] - o.y, p[0], o.x) };
                across.abs() <= band_units && (start - band_units..=start + CELL_UNITS + band_units).contains(&along)
            };
            let (sa, sb) = (band(ga, &near), band(gb, &near));
            pairs += 1;
            compared += sa.len();
            for only in sa.symmetric_difference(&sb).take(6) {
                let side = if sa.contains(only) { "only in" } else { "not in" };
                faults.push(format!("{a:?} | {b:?}: {side} {a:?}: {only}"));
            }
        }
    }
    println!("{pairs} borders, {compared} elements compared");
    assert!(pairs > 100 && compared > 10_000);
    assert!(faults.is_empty(), "{} differences:\n{}", faults.len(), faults[..faults.len().min(40)].join("\n"));
}

/// A cut of the storeys' graph lies this near its end line (metres): `level_tags::split` merges closer stations.
const CUT_M: f64 = 1e-6;
/// Whether the graph of the storeys splits the tunnel ways by their states (the feature `bores`).
const BORES: bool = cfg!(feature = "bores");

/// Of the levels that a cell's graph `computed` gives: the ways of the storeys' graph on a carried stretch, the end
/// lines of a carried stretch, and the faults.
fn carried_levels(key: CellKey, input: &CellInput, computed: &WayGraph) -> (usize, usize, Vec<String>) {
    let (mut faults, mut ways, mut ends) = (Vec::new(), 0, 0);
    // The graph of the storeys gives each stretch the level of its state, and holds no HIDDEN stretch.
    let levelled = build_levelled(key, input, Sections::embedded(), Rules::embedded().structures.edge_band_m);
    let k = |st: &Station| (st.span, st.u);
    let state = |st: &Station| {
        let run =
            computed.levels.runs.iter().find(|r| r.from.part == st.part && k(&r.from) <= k(st) && k(st) <= k(&r.to));
        run.map(|r| r.state)
    };
    // A point strictly inside the way: an end sample lies on a run boundary, where rounding picks either run.
    let middle = |g: &WayGraph, w: u32| {
        let (a, b) = (g.ways[w as usize].from, g.ways[w as usize].to);
        let u = if a.span == b.span { (a.u + b.u) / 2.0 } else { (a.u + 1.0) / 2.0 };
        Station { u, ..a }
    };
    for w in (0..levelled.ways.len() as u32).filter(|&w| level_tags::inside(&levelled, w)) {
        let way = &levelled.ways[w as usize];
        let part = &levelled.parts[way.part as usize];
        if (!BORES && part.level == Level::Tunnel) || (way.level == Level::Deck && part.level != Level::Deck) {
            continue;
        }
        let want = match state(&middle(&levelled, w)) {
            Some(State::Deck) => Level::Deck,
            Some(State::Bore) => Level::Tunnel,
            Some(State::Open) => Level::Ground,
            Some(State::Hidden) => {
                faults.push(format!("{key:?} way {w}: it lies on a HIDDEN stretch"));
                continue;
            }
            _ => continue,
        };
        ways += 1;
        if way.level != want {
            faults.push(format!("{key:?} way {w}: on {:?}, its stretch's state gives {want:?}", way.level));
        }
    }
    // Each end line of a carried stretch cuts its way where the cell computes it: a way of the storeys' graph on
    // its part ends there, within the merge's 1e-6 m.
    let along = |g: &WayGraph, st: &Station| {
        let part = &g.parts[st.part as usize];
        let span = &part.spans[st.span as usize];
        span.along0_m + if part.backward { -1.0 } else { 1.0 } * s_at(span, st.u)
    };
    let structure = |g: &WayGraph, part: u32| match g.parts[part as usize].level {
        Level::Deck => true,
        Level::Tunnel => BORES,
        Level::Ground => false,
    };
    let cuts: Vec<(u32, f64)> = (levelled.ways.iter())
        .filter(|w| structure(&levelled, w.part))
        .flat_map(|w| [(w.part, along(&levelled, &w.from)), (w.part, along(&levelled, &w.to))])
        .collect();
    for l in computed.levels.end_lines.iter().filter(|l| level_tags::inside(computed, l.way)) {
        let m = along(computed, &l.at);
        // A tunnel's line between two HIDDEN stretches (a closed end of two cells' runs) bounds no way.
        let drawn = computed.parts[l.at.part as usize].level != Level::Tunnel
            || (computed.levels.runs.iter().filter(|r| r.way == l.way && r.state != State::Hidden))
                .any(|r| [r.from, r.to].iter().any(|st| (along(computed, st) - m).abs() <= CUT_M));
        if !structure(computed, l.at.part) || !drawn {
            continue;
        }
        ends += 1;
        if !cuts.iter().any(|&(p, c)| p == l.at.part && (c - m).abs() <= CUT_M) {
            faults.push(format!("{key:?} way {}: no way of the storeys' graph ends at its end line ({m} m)", l.way));
        }
    }
    let tunnel = |part: u32| computed.parts[part as usize].level == Level::Tunnel;
    let hidden = |r: &&Run| r.state == State::Hidden && level_tags::inside(computed, r.way);
    for r in computed.levels.runs.iter().filter(hidden).filter(|r| BORES || !tunnel(r.from.part)) {
        let st = Station { part: r.from.part, span: (r.from.span + r.to.span) / 2, u: 0.5 };
        if k(&st) > k(&r.from) && k(&st) < k(&r.to) && levelled.way_at(&st, Level::Ground).is_some() {
            faults.push(format!("{key:?} way {}: a way of the storeys' graph lies on its HIDDEN stretch", r.way));
        }
    }
    (ways, ends, faults)
}

/// The levels that the fixture's tiles carry are those that `levels` gives the cells: the tags of each feature are
/// those that the bake's merge (`level_tags::merge`) gives of what the cells find, storey and slab included; and the
/// graph of the storeys (`build_levelled`) gives every way inside a cell's square the level of its stretch's state,
/// with no way on a HIDDEN stretch, and cuts each bridge at its end lines; with the bores each tunnel too (without them
/// a tunnel way keeps its level). A change of the levels or of their rules takes a new bake of the fixture.
pub fn the_tiles_carry_the_levels_of_each_cell(census: &Census) {
    let (mut faults, mut ways, mut ends) = (Vec::new(), 0, 0);
    // A feature by its kind and tags, the same in each tile that holds it; and its level tags.
    let (mut ids, mut carried_tags) = (BTreeMap::<String, u32>::new(), BTreeMap::<u32, Tags>::new());
    let (mut found, mut groups, mut over) = (BTreeMap::<u32, Vec<level_tags::Found>>::new(), Vec::new(), Vec::new());
    let mut links = Vec::new();
    for c in census.cells.values() {
        let (input, cell) = (&c.input, &c.ways.tags);
        let mut id = |[c, r, index]: [u32; 3]| {
            let f = input.features.iter().find(|f| f.parts[0].tile == (c, r) && f.index == index).unwrap();
            let next = ids.len() as u32;
            let id = *ids.entry(format!("{} {:?}", f.kind, f.tags)).or_insert(next);
            let own = [level_tags::LEVELS, level_tags::STOREY, level_tags::SLAB];
            let tags = f.tags.iter().filter(|(k, _)| own.contains(&k.as_str()));
            carried_tags.insert(id, tags.map(|(k, v)| (k.clone(), v.clone())).collect());
            id
        };
        for (&k, f) in &cell.found {
            found.entry(id(k)).or_default().push(f.clone());
        }
        groups.extend(cell.groups.iter().map(|g| g.iter().map(|&k| id(k)).collect::<Vec<_>>()));
        over.extend(cell.over.iter().map(|&(l, u)| (id(l), id(u))));
        links.extend(cell.links.iter().map(|&(a, ma, da, b, mb, db)| (id(a), ma, da, id(b), mb, db)));
        (ways, ends) = (ways + c.ways.ways, ends + c.ways.ends);
        faults.extend(c.ways.carried.iter().cloned());
    }
    let merged = level_tags::merge(&found, &groups, &over, &links, &Rules::embedded().structures);
    let mut counts = BTreeMap::<String, usize>::new();
    for (id, carried) in &carried_tags {
        let want = merged.get(id).cloned().unwrap_or_default();
        for k in want.keys() {
            *counts.entry(k.clone()).or_default() += 1;
        }
        if want != *carried {
            faults.push(format!("feature {id}: the cells give {want:?}, the tiles carry {carried:?}"));
        }
    }
    println!("{ways} ways of the storeys' graph on a carried stretch, {ends} end lines; tags of the cells' features {counts:?}");
    assert!(ways > 10 && ends > 10, "the fixture's bridges and tunnels");
    assert!(faults.is_empty(), "{} faults:\n{}", faults.len(), faults[..faults.len().min(10)].join("\n"));
}
