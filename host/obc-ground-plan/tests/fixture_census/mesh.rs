//! The near mesh over every cell of the TrailView fixture: valid topology, the records' labels, the end
//! faces on the deck end lines with whole ground about them, and two neighbouring cells with the same
//! corners and heights on their shared line.

use std::collections::BTreeMap;

use obc_ground_plan::faces::{records, FacePlan, Rules};
use obc_ground_plan::frame::CellKey;
use obc_ground_plan::graph;
use obc_ground_plan::mesh::{check, mesh_cell, Reads, Rim};
use obc_ground_plan::openings;
use obc_ground_plan::CellInput;

use crate::Census;

/// Ground triangles within `check::NEAR_END_M` of a deck end line steeper than a rock face where the terrain is not
/// (`check::deck_ends`), measured on the revision 16 fixture with line water: the rock-face fall of an outline edge's
/// cone past its end's normal at a paved end's corner, which the round slope end bares, and a water bank at its
/// steepest beside a deck end: the count must not grow.
const STEEP_NEAR_END_MAX: usize = 52;

/// The faces and near words of a cell as the device builds it, where they are not the census's records; and their rim.
pub struct Found {
    own: Option<(FacePlan, Vec<u32>)>,
    rim: Rim,
}

/// As the device builds a cell: the ways of the built tunnel ends on the ground up to their openings. Without a
/// built end, that graph is `graph::build`'s, so the census's records are the device's.
pub fn cell(key: CellKey, input: &CellInput, built: &records::Built) -> Found {
    let rules = Rules::embedded();
    let ends = openings::built(input);
    let own = (!ends.open.is_empty() || !ends.mouths.is_empty()).then(|| {
        let mut graph = graph::build_open(key, input, &rules.sections, None, &ends.open);
        graph.mouths = ends.mouths;
        let built = records::build(&graph, input, rules, key, 0, true);
        (built.faces, built.near.words)
    });
    let rim = Rim::of(own.as_ref().map_or(&built.faces, |o| &o.0));
    Found { own, rim }
}

pub fn every_fixture_cell_meshes_validly_with_the_records_labels_and_agrees_with_its_neighbours(census: &Census) {
    let built: Vec<(CellKey, &FacePlan, &Vec<u32>, _)> = (census.cells.iter())
        .map(|(&key, c)| {
            let (plan, words) = c.mesh.own.as_ref().map_or((&c.built.faces, &c.built.near.words), |o| (&o.0, &o.1));
            (key, plan, words, &c.input.terrain)
        })
        .collect();
    let rims: BTreeMap<CellKey, Rim> = census.cells.iter().map(|(&k, c)| (k, c.mesh.rim.clone())).collect();
    // Each cell meshes with the rims of its neighbours, on every core.
    let meshed = crate::fixture::map_items(&built, |&(key, plan, words, _)| {
        let around: Vec<Rim> = (-1..=1i64)
            .flat_map(|dy| {
                (-1..=1i64).map(move |dx| CellKey { x: (key.x as i64 + dx) as u32, y: (key.y as i64 + dy) as u32 })
            })
            .filter_map(|k| rims.get(&k).cloned())
            .collect();
        mesh_cell(plan, words, &Reads::of(plan, &around), &mut || 0.0)
    });
    let mut faults = Vec::new();
    let mut meshes = BTreeMap::new();
    let mut labels = check::Labels::default();
    let (mut end_faces, mut misses, mut steeps) = (0, 0, 0);
    for (&(key, _, words, terrain), mesh) in built.iter().zip(meshed) {
        let mesh = match mesh {
            Ok(m) => m,
            Err(e) => {
                faults.push(format!("{key:?}: {e:?}"));
                continue;
            }
        };
        let s = &mesh.stats;
        if s.outside_d + s.unlabelled + s.split_edges > 0 {
            faults.push(format!("{key:?}: {s:?}"));
        }
        faults.extend(check::validity(&mesh).into_iter().map(|f| format!("{key:?}: {f}")));
        let (stray, missed, steep) = check::deck_ends(&mesh, words, terrain, key);
        end_faces += mesh.end_faces;
        faults.extend(stray.into_iter().map(|f| format!("{key:?}: {f}")));
        (misses, steeps) = (misses + missed.len(), steeps + steep.len());
        let l = check::labels(&mesh, words);
        labels.sharp_wrong += l.sharp_wrong;
        labels.ground_wrong += l.ground_wrong;
        labels.ground_other += l.ground_other;
        labels.first.extend(l.first.into_iter().map(|f| format!("{key:?} {f}")));
        meshes.insert(key, (mesh, words, terrain));
    }
    let cell = |k: CellKey| {
        let (mesh, words, terrain) = &meshes[&k];
        check::Cell { key: k, mesh, words, terrain }
    };
    let (mut lines, mut sub_mm) = (0, 0);
    for &key in meshes.keys() {
        for (east, other) in [(true, CellKey { x: key.x + 1, y: key.y }), (false, CellKey { x: key.x, y: key.y + 1 })] {
            if meshes.contains_key(&other) {
                let (f, s) = check::border(&cell(key), &cell(other), east);
                (lines, sub_mm) = (lines + 1, sub_mm + s);
                faults.extend(f);
            }
        }
    }
    println!(
        "{} cells meshed, {lines} shared lines ({sub_mm} points with a sub-mm step); labels {labels:?}; {end_faces} end face slots, {misses} slots on an end line not end faces, {steeps} steep ground triangles near an end line",
        meshes.len()
    );
    assert!(end_faces > 0, "no end face in the fixture");
    assert!(steeps <= STEEP_NEAR_END_MAX, "{steeps} steep ground triangles near a deck end line");
    assert!(faults.is_empty(), "{} faults: {:#?}", faults.len(), &faults[..faults.len().min(20)]);
    assert_eq!(labels.ground_wrong, 0, "{:#?}", labels.first);
}
