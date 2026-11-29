//! The census of the ground plan over the TrailView fixture: each cell builds once, and the checks of its faces,
//! records, heights, mesh and graph read that build. The checks over the whole census run each on its own thread,
//! so one that fails does not stop the others; a panic while a cell builds stops the census.

#[path = "../fixture/mod.rs"]
mod fixture;

mod faces;
mod graph;
mod heights;
mod mesh;
mod records;

use std::collections::{BTreeMap, BTreeSet};

use fixture::{default_dir, Fixture};
use obc_ground_plan::faces::check::feature_names;
use obc_ground_plan::faces::{FacePlan, Rules};
use obc_ground_plan::frame::CellKey;
use obc_ground_plan::graph::WayGraph;
use obc_ground_plan::sections::Sections;
use obc_ground_plan::CellInput;

/// A fixture cell whose feature tiles the fixture holds, built once, and what each check finds in it alone.
pub struct Cell {
    pub input: CellInput,
    /// `graph::build`, which the faces, the records and the heights read.
    pub graph: WayGraph,
    /// The graph with its levels (`graph::levels`), which the graph checks read.
    pub levelled: WayGraph,
    /// `faces::build` of the graph.
    pub plan: FacePlan,
    /// `records::build` of the graph.
    pub built: obc_ground_plan::faces::records::Built,
    pub names: Vec<[u32; 3]>,
    pub faces: faces::Found,
    pub records: records::Found,
    pub heights: heights::Found,
    pub mesh: mesh::Found,
    pub ways: graph::Found,
}

pub struct Census {
    pub cells: BTreeMap<CellKey, Cell>,
    /// The cells of the heights' places past the fixture's bounds: their near words and input, for the ripple only.
    pub places: BTreeMap<CellKey, (Vec<u32>, CellInput)>,
}

impl Census {
    fn build() -> Census {
        let dir = default_dir();
        let mut fixture = Fixture::open(&dir);
        let rules = Rules::embedded();
        let cells: Vec<CellKey> = (fixture.cells().into_iter())
            .filter(|k| k.feature_tiles().iter().all(|&(c, r)| fixture::feature_tile(&dir, c, r).is_some()))
            .collect();
        // The cells that the faces and the records build a second time, and those that the graph does (G6).
        let again: BTreeSet<CellKey> = cells.iter().step_by(17).copied().collect();
        let g6: BTreeSet<CellKey> = cells.iter().copied().collect::<BTreeSet<_>>().into_iter().step_by(7).collect();
        let built = fixture.map(&cells, |key, input| {
            let graph = obc_ground_plan::graph::build(key, &input, &rules.sections);
            let mut levelled = graph.clone();
            obc_ground_plan::graph::levels(&mut levelled, &input, Sections::embedded(), &rules.structures);
            let plan = obc_ground_plan::faces::build(&graph, &input, rules, key, 0, true);
            let built = obc_ground_plan::faces::records::build(&graph, &input, rules, key, 0, true);
            let cell = Cell {
                faces: faces::cell(key, &input, &graph, &plan, again.contains(&key)),
                records: records::cell(key, &input, &graph, &plan, &built, again.contains(&key)),
                heights: heights::cell(key, &input, &built.near.words),
                mesh: mesh::cell(key, &input, &built),
                ways: graph::cell(key, &input, &levelled, g6.contains(&key)),
                names: feature_names(&input),
                input,
                graph,
                levelled,
                plan,
                built,
            };
            (key, cell)
        });
        let places = heights::places(&cells);
        let words = fixture.map(&places, |key, input| {
            let graph = obc_ground_plan::graph::build(key, &input, &rules.sections);
            (obc_ground_plan::faces::records::build(&graph, &input, rules, key, 0, true).near.words, input)
        });
        Census { cells: built.into_iter().collect(), places: places.into_iter().zip(words).collect() }
    }
}

/// A check over the whole census, which panics on a fault.
type Check = fn(&Census);

#[test]
fn every_fixture_cell_builds_once_for_the_checks_of_its_faces_records_heights_mesh_and_graph() {
    let start = std::time::Instant::now();
    let census = Census::build();
    println!(
        "{} cells and {} place cells built in {:.1} s",
        census.cells.len(),
        census.places.len(),
        start.elapsed().as_secs_f64()
    );
    let checks: [(&str, Check); 7] = [
        ("faces", faces::every_fixture_cell_is_a_planar_partition_that_its_neighbours_agree_with),
        ("records", records::every_fixture_cell_gives_its_points_the_faces_labels_alike_near_far_and_across_borders),
        ("heights", heights::every_fixture_cell_keeps_its_steps_on_face_edges_and_agrees_with_its_neighbours),
        ("mesh", mesh::every_fixture_cell_meshes_validly_with_the_records_labels_and_agrees_with_its_neighbours),
        ("graph G1 to G4 and G6", graph::every_fixture_cell_holds_g1_to_g4_and_g6),
        ("graph G5", graph::neighbouring_cells_agree_near_their_border_g5),
        ("graph levels", graph::the_tiles_carry_the_levels_of_each_cell),
    ];
    let failed: Vec<&str> = std::thread::scope(|s| {
        let runs: Vec<_> = (checks.iter())
            .map(|&(name, check)| {
                let census = &census;
                let run = move || {
                    let start = std::time::Instant::now();
                    check(census);
                    println!("{name}: {:.1} s", start.elapsed().as_secs_f64());
                };
                (name, std::thread::Builder::new().name(name.into()).spawn_scoped(s, run).unwrap())
            })
            .collect();
        runs.into_iter().filter_map(|(name, run)| run.join().is_err().then_some(name)).collect()
    });
    assert!(failed.is_empty(), "the checks {failed:?} fail");
}
