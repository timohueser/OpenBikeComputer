//! The records over every cell of the TrailView fixture: each sampled point gets its face's label,
//! the far level keeps every label but the band layers' and water's, the far block holds the near way lines
//! in reach and is the far-only build's, two neighbouring cells give one label on their shared line, an
//! outline end with a turn has one edge going on at its paved height, and a second build gives the same words.

use std::collections::BTreeMap;

use obc_ground_plan::faces::records;
use obc_ground_plan::faces::records::check::{
    agreement, border, far_agreement, far_matches_near, outline_border, outline_turns, Agreement, Overlay,
};
use obc_ground_plan::faces::{FacePlan, Rules};
use obc_ground_plan::frame::CellKey;
use obc_ground_plan::graph::{self, WayGraph};
use obc_ground_plan::CellInput;

use crate::Census;

/// Sample points per bin side.
const SAMPLES: i32 = 5;
/// A miss this near an edge between two labels is the slice's precision: `MERGE` (4 units) and
/// the snap rounding of the overlay.
const EDGE_UNITS: f64 = 8.0;

/// What the records check finds in one cell alone.
pub struct Found {
    agreement: Agreement,
    far: [u64; 2],
    /// Whether the viewer's cell-only pass gives the records' faces.
    same: bool,
    /// The far block's faults and its counts by case.
    lines: Vec<String>,
    counts: BTreeMap<&'static str, usize>,
    /// The fault of a second build.
    again: Option<String>,
}

/// `plan`: `faces::build` of the graph; `again`: the cell builds a second time.
pub fn cell(
    key: CellKey,
    input: &CellInput,
    graph: &WayGraph,
    plan: &FacePlan,
    built: &records::Built,
    again: bool,
) -> Found {
    let rules = Rules::embedded();
    let (near, far) = (&built.near.words, &built.far_records.words);
    let same =
        plan.vertices == built.faces.vertices && plan.faces == built.faces.faces && plan.edges == built.faces.edges;
    let a = agreement(near, &built.faces, &Overlay::new(graph, input, rules, key, true), SAMPLES, EDGE_UNITS);
    let f = far_agreement(near, far, SAMPLES);
    let (mut lines, counts) = match &built.far_block {
        Ok(block) => far_matches_near(near, block, key),
        Err(e) => (vec![e.clone()], BTreeMap::new()),
    };
    if records::far_block(graph, input, rules, key) != built.far_block {
        lines.push("the far-only build's far block differs".into());
    }
    let again = again.then(|| {
        let graph = graph::build(key, input, &rules.sections);
        (records::build(&graph, input, rules, key, 0, true).near.words != *near)
            .then(|| format!("{key:?}: a second build differs"))
    });
    Found { agreement: a, far: f, same, lines, counts, again: again.flatten() }
}

pub fn every_fixture_cell_gives_its_points_the_faces_labels_alike_near_far_and_across_borders(census: &Census) {
    let cells_of = &census.cells;
    assert!(cells_of.len() > 100, "{} cells", cells_of.len());
    let (mut points, mut edge, mut arc, mut patch, mut faults) = (0, 0, 0, 0, Vec::new());
    let mut far = [0u64; 2];
    let mut blocks: BTreeMap<&str, usize> = BTreeMap::new();
    for (key, cell) in cells_of {
        let Found { agreement: a, far: f, same, lines, counts, .. } = &cell.records;
        if !same {
            faults.push(format!("{key:?}: faces::build differs from the records' faces"));
        }
        faults.extend(lines.iter().map(|l| format!("{key:?} far block: {l}")));
        faults.extend(outline_turns(&cell.built.near.words).iter().map(|l| format!("{key:?} outline {l}")));
        counts.iter().for_each(|(case, n)| *blocks.entry(case).or_default() += n);
        (points, edge, arc, patch) = (points + a.points, edge + a.edge, arc + a.arc, patch + a.patch);
        faults
            .extend(a.area.iter().map(|m| format!("{key:?} at {:?}: face {:?}, records {:?}", m.q, m.face, m.records)));
        far = [far[0] + f[0], far[1] + f[1]];
    }
    println!("{points} points: {edge} near an edge, {arc} on an arc, {patch} by a patch rule; far {far:?}");
    println!("far blocks: {blocks:?}");
    let (mut borders, mut outline, mut past) = ((0, 0, 0), 0, Vec::new());
    for (&key, a) in cells_of {
        let a_near = &a.built.near.words;
        for (east, other) in [(true, CellKey { x: key.x + 1, y: key.y }), (false, CellKey { x: key.x, y: key.y + 1 })] {
            let Some(b) = cells_of.get(&other) else { continue };
            let b_near = &b.built.near.words;
            let (n, blend, differ) = border((a_near, &a.graph, &a.names), (b_near, &b.graph, &b.names), east, 64);
            borders = (borders.0 + 1, borders.1 + n, borders.2 + blend);
            faults.extend(differ.iter().map(|d| format!("{key:?}|{other:?} at {}: {} | {}", d.0, d.1, d.2)));
            let (n, [near, far]) = outline_border((a_near, key), (b_near, other));
            outline += n;
            faults.extend(near.iter().map(|d| format!("{key:?}|{other:?} outline edge {d}")));
            past.extend(far);
        }
    }
    println!("{} borders, {} points, {} with a blend edge near", borders.0, borders.1, borders.2);
    // Past MARGIN_M the paved field at an outline edge's end is the neighbour's own only as far as this
    // shows (`records::outline_m`).
    println!(
        "{outline} outline edges near a shared line, {} differ past MARGIN_M: {:?}",
        past.len(),
        &past[..past.len().min(3)]
    );
    faults.extend(cells_of.values().filter_map(|c| c.records.again.clone()));
    assert_eq!(far[1], 0, "far labels differ on {} of {} points", far[1], far[0]);
    assert!(edge * 1000 < points, "{edge} of {points} points near an edge");
    assert!(faults.is_empty(), "{} faults: {:?}", faults.len(), &faults[..faults.len().min(8)]);
}
