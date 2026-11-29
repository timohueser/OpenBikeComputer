//! The face plans over every cell of the TrailView fixture: the planar partition (check 1), the same
//! borders in two neighbouring cells (check 2) and the same bytes twice (check 4); and the land
//! between the legs of a hairpin of the fixture.

use obc_ground_plan::faces::check::{artefacts, lone_slabs, neighbours, partition};
use obc_ground_plan::faces::{self, window, FacePlan, Rules, Surface};
use obc_ground_plan::frame::{from_lon_lat, CellKey};
use obc_ground_plan::graph::{self, WayGraph};
use obc_ground_plan::CellInput;

use crate::fixture::{default_dir, Fixture};
use crate::Census;

/// Slab faces under `check::LONE_SLAB_M2` that touch no other slab face (`check::lone_slabs`), measured on the revision
/// 23 fixture: one sliver about a millimetre wide where a slab's edge meets a culvert's cover within a unit, which no
/// view shows. The count must not grow.
const LONE_SLABS_MAX: usize = 1;

/// What the faces check finds in one cell alone: the faults of check 1 and of check 4, the artefacts and the lone
/// slabs.
pub struct Found {
    faults: Vec<String>,
    thin: usize,
    lone: usize,
}

/// `again`: the cell builds a second time (check 4).
pub fn cell(key: CellKey, input: &CellInput, graph: &WayGraph, plan: &FacePlan, again: bool) -> Found {
    let rules = Rules::embedded();
    let mut faults: Vec<String> =
        partition(plan, window(key, 0.0)).into_iter().map(|f| format!("{key:?} 1: {}", f.what)).collect();
    if again {
        let graph = graph::build(key, input, &rules.sections);
        if format!("{:?}", faces::build(&graph, input, rules, key, 0, true)) != format!("{plan:?}") {
            faults.push(format!("{key:?} 4: a second build differs"));
        }
    }
    Found { faults, thin: artefacts(plan, graph).len(), lone: lone_slabs(plan).len() }
}

pub fn every_fixture_cell_is_a_planar_partition_that_its_neighbours_agree_with(census: &Census) {
    let plans = &census.cells;
    assert!(plans.len() > 100, "{} cells", plans.len());
    let mut faults = Vec::new();
    let (mut thin, mut lone) = (0, 0);
    for cell in plans.values() {
        faults.extend(cell.faces.faults.iter().cloned());
        thin += cell.faces.thin;
        lone += cell.faces.lone;
    }
    println!("{} cells, {thin} artefacts, {lone} lone slabs", plans.len());
    let mut borders = 0;
    for (&key, a) in plans {
        for (east, other) in [(true, CellKey { x: key.x + 1, y: key.y }), (false, CellKey { x: key.x, y: key.y + 1 })] {
            if let Some(b) = plans.get(&other) {
                borders += 1;
                let found = neighbours((&a.plan, &a.graph, &a.names), (&b.plan, &b.graph, &b.names), east);
                faults.extend(found.into_iter().map(|f| format!("{key:?}|{other:?} 2: {}", f.what)));
            }
        }
    }
    println!("{borders} borders");
    for check in [" 1: ", " 2: ", " 4: "] {
        let of: Vec<&String> = faults.iter().filter(|f| f.contains(check)).collect();
        println!("check{check}{} faults", of.len());
        for f in of.iter().take(8) {
            println!("  {f}");
        }
    }
    assert!(faults.is_empty(), "{} faults", faults.len());
    assert!(lone <= LONE_SLABS_MAX, "{lone} lone slab faces");
}

/// The surface of a plan at a global point.
fn surface_at(plan: &FacePlan, lat: f64, lon: f64) -> Surface {
    let g = from_lon_lat(lon, lat);
    let o = plan.cell.origin();
    let q = [2 * (g.x - o.x), 2 * (g.y - o.y)];
    let inside = |ring: &[u32]| {
        let mut w = 0;
        for i in 0..ring.len() {
            let a = plan.vertices[ring[i] as usize].map(|v| 2 * i64::from(v));
            let b = plan.vertices[ring[(i + 1) % ring.len()] as usize].map(|v| 2 * i64::from(v));
            let side =
                i128::from(b[0] - a[0]) * i128::from(q[1] - a[1]) - i128::from(q[0] - a[0]) * i128::from(b[1] - a[1]);
            if a[1] <= q[1] && b[1] > q[1] && side > 0 {
                w += 1;
            } else if a[1] > q[1] && b[1] <= q[1] && side < 0 {
                w -= 1;
            }
        }
        w
    };
    let face = plan.faces.iter().find(|f| f.rings.iter().map(|r| inside(r)).sum::<i32>() != 0);
    face.map_or(Surface::Terrain, |f| f.surface)
}

#[test]
fn the_land_between_the_legs_of_the_i07_hairpin_stays_land_past_its_turn() {
    let mut fixture = Fixture::open(&default_dir());
    let rules = Rules::embedded();
    // Between the legs of its two hairpins, past their turns, and the lower turn itself.
    let between = [(46.8217509, 8.4048884), (46.8217678, 8.4050035)];
    let turn = (46.8216499, 8.4049561);
    let key = CellKey::of(from_lon_lat(turn.1, turn.0));
    let input = fixture.cell(key);
    let graph = graph::build(key, &input, &rules.sections);
    let plan = faces::build(&graph, &input, rules, key, 0, true);
    for (lat, lon) in between {
        let s = surface_at(&plan, lat, lon);
        assert!(!matches!(s, Surface::Carriageway | Surface::Crossing), "{s:?} at {lat}, {lon}");
    }
    assert_eq!(surface_at(&plan, turn.0, turn.1), Surface::Carriageway);
}
