//! The data and the search of the route package on one bake of a town: with its cost tables and
//! with each cell open, on installs of some or all cells, and on two layouts.

use planner_router::cells::Directory;
use planner_router::compare::{self, Outcome};
use planner_router::host::{self, Part};
use planner_router::install;
use planner_router::model::{height, Point, Profile, Road, Surface, BIKE, FOOT, PUSH};
use planner_router::overlay::{Query, Seed};
use planner_router::region::{Endpoint, Region};
use planner_router::snap::{self, Candidates, Policy, REACH_M};
use planner_router::{Control, Error, Request, Route, Router};
use planner_router_build::cells::{write, Info, Input};
use planner_router_build::source::{Builder, Tags, Ways};
use planner_router_build::tables::Tables;
use planner_router_build::{base, Graph, Turn};
use std::cell::Cell;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

fn xorshift(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

const SIDE: u32 = 20;

/// A town of 20 × 20 junctions about 350 m apart, each moved a little: two-way and one-way roads
/// with gaps and diagonals, three surfaces, smooth heights, forbidden turns for each mode, some
/// roads for walkers only, two closures, and one paved two-way road of about 10.5 km between two
/// far junctions.
fn town(sizes: &[u32]) -> Graph {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let ground = |lat: i32, lon: i32| {
        height((5_000.0 + 1_200.0 * ((lat as f32) * 2e-5).sin() * ((lon as f32) * 3e-5).cos()) as i32)
    };
    let points: Vec<Point> = (0..SIDE * SIDE)
        .map(|i| {
            let lat = 46_500_000 + (i / SIDE) as i32 * 3_150 + (xorshift(&mut state) % 1_200) as i32 - 600;
            let lon = 7_500_000 + (i % SIDE) as i32 * 4_600 + (xorshift(&mut state) % 1_800) as i32 - 900;
            Point { lat, lon, elevation: ground(lat, lon) }
        })
        .collect();
    let mut pairs: Vec<(u32, u32)> = Vec::new();
    for i in 0..SIDE * SIDE {
        let (row, column) = (i / SIDE, i % SIDE);
        if column + 1 < SIDE && !xorshift(&mut state).is_multiple_of(13) {
            pairs.push((i, i + 1));
        }
        if row + 1 < SIDE && !xorshift(&mut state).is_multiple_of(13) {
            pairs.push((i, i + SIDE));
        }
        if row + 1 < SIDE && column + 1 < SIDE && xorshift(&mut state).is_multiple_of(7) {
            pairs.push((i, i + SIDE + 1));
        }
    }
    let long = pairs.len();
    pairs.push((0, SIDE - 1));
    let (mut roads, mut ways) = (Vec::new(), Builder::<Ways>::default());
    for (k, &(a, b)) in pairs.iter().enumerate() {
        let way = 1000 + k as i64;
        let random = xorshift(&mut state);
        let (highway, surface, tag) = match random % 3 {
            _ if k == long => ("residential", Surface::Paved, "asphalt"),
            0 => ("residential", Surface::Paved, "asphalt"),
            1 => ("track", Surface::Gravel, "gravel"),
            _ => ("path", Surface::Dirt, "dirt"),
        };
        let mut tags = vec![("highway", highway), ("surface", tag)];
        match k {
            7 => tags.push(("access", "permit")),
            23 => tags.push(("bicycle:conditional", "no @ (Nov-Mar)")),
            _ => {}
        }
        ways.push(way, &[i64::from(a), i64::from(b)], &Tags::from_pairs(tags));
        let one_way = k != long && random.is_multiple_of(5);
        let access = if k != long && random.is_multiple_of(11) { FOOT } else { BIKE | FOOT | PUSH };
        let (pa, pb) = (points[a as usize], points[b as usize]);
        let middle = if k == long {
            // About 4 km south of the first row, so the road is longer than 10 km.
            Point { lat: pa.lat - 36_000, lon: (pa.lon + pb.lon) / 2, elevation: 0.0 }
        } else {
            let lat = (pa.lat + pb.lat) / 2 + (xorshift(&mut state) % 400) as i32 - 200;
            let lon = (pa.lon + pb.lon) / 2 + (xorshift(&mut state) % 400) as i32 - 200;
            Point { lat, lon, elevation: 0.0 }
        };
        let middle = Point { elevation: ground(middle.lat, middle.lon), ..middle };
        let directions: &[(u32, u32)] = if one_way { &[(a, b)] } else { &[(a, b), (b, a)] };
        for &(from, to) in directions {
            let shape = if from == a { vec![pa, middle, pb] } else { vec![pb, middle, pa] };
            let length = shape.windows(2).map(|p| p[0].distance(p[1])).sum::<f64>().round() as u32;
            roads.push(Road {
                from,
                to,
                way,
                reversed: from > to,
                length_m: length,
                surface,
                class: [1, 3, 4][(random % 3) as usize],
                access,
                difficulty: 255,
                hiking_difficulty: None,
                shape,
                ..Road::default()
            });
        }
    }
    assert!(roads.iter().any(|road| road.length_m > 10_400), "the long road");
    let mut forbidden = Vec::new();
    let mut forbidden_foot = Vec::new();
    for (a, before) in roads.iter().enumerate() {
        for (b, after) in roads.iter().enumerate() {
            if before.to == after.from && a != b {
                match xorshift(&mut state) % 17 {
                    0 => forbidden.push(Turn { from: a as u32, to: b as u32 }),
                    1 => forbidden_foot.push(Turn { from: a as u32, to: b as u32 }),
                    _ => {}
                }
            }
        }
    }
    let junctions = points.len();
    let mut graph = Graph {
        points: points.into_iter().collect(),
        node_ids: (0..junctions as i64).collect(),
        node_access: std::iter::repeat_n(BIKE | FOOT | PUSH, junctions).collect(),
        signals: std::iter::repeat_n(0, junctions).collect(),
        node_risks: std::iter::repeat_n(0, junctions).collect(),
        node_closures: std::iter::repeat_n(u32::MAX, junctions).collect(),
        roads: roads.into_iter().collect(),
        forbidden: forbidden.into_iter().collect(),
        forbidden_foot: forbidden_foot.into_iter().collect(),
        ..Graph::default()
    };
    planner_router_build::layout::order(&mut graph, sizes, None).unwrap();
    graph.osm.ways = ways.finish().0;
    graph.link_ways();
    graph
}

/// A folder of the test that `Drop` removes.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// One bake of `town()`: the package with its cost tables in `objects`, and the package with each
/// cell open (reader rule 3 of specs/route-package.md) in `open`, as objects that `install` reads.
const SIZES: [u32; 3] = [8, 32, 128];

struct Bake {
    graph: Graph,
    scratch: Scratch,
    directory: Vec<u8>,
}

fn bake(name: &str) -> Bake {
    bake_with(name, &SIZES)
}

/// A bake with the cell sizes `sizes`.
fn bake_with(name: &str, sizes: &[u32]) -> Bake {
    let graph = town(sizes);
    let profiles = Profile::presets();
    assert_eq!(profiles.len(), 11);
    let bounds = [7.4, 46.4, 7.7, 46.6];
    let topology = base::Topology::new(&graph.roads, graph.points.len()).unwrap();
    let costs = planner_router_build::costs(&graph, &topology, &profiles).unwrap();
    let (first, head) = (topology.first.values(), topology.head.values());
    let tables = planner_router_build::tables::build(&graph.cells, first, head, &costs.columns(), 16).unwrap();
    let scratch = Scratch(std::env::temp_dir().join(format!("obc-engines-{name}-{}", std::process::id())));
    let _ = fs::remove_dir_all(&scratch.0);
    let open = Tables::none(&graph.cells, profiles.len());
    for (folder, tables) in [("objects", &tables), ("open", &open)] {
        let info = Info { region: "town".into(), bounds, source_sha256: vec![], attribution: "test".into() };
        let input =
            Input { graph: &graph, topology: &topology, costs: &costs, tables, download_level: 2, info, level: 3 };
        write(&input, &scratch.0.join(folder)).unwrap();
    }
    let directory = fs::read(scratch.0.join("objects").join("directory.bin")).unwrap();
    Bake { graph, scratch, directory }
}

impl Bake {
    /// The folder of an install of the download cells `cells`, or all, of the package in `folder`.
    fn install_of(&self, folder: &str, cells: Option<&[u32]>) -> PathBuf {
        let target = self.scratch.0.join(format!("install-{folder}-{}", cells.map_or(0, |c| c.len())));
        let objects = self.scratch.0.join(folder);
        let read = |file: &str| fs::read(objects.join(file)).unwrap();
        let fetch = |name: &str| File::open(objects.join(name));
        install::install(&target, (&read("directory.bin"), &read("package.json")), (cells, None), 2, fetch).unwrap();
        target
    }

    /// The folder of an install of the download cells `cells`, or all.
    fn install(&self, cells: Option<&[u32]>) -> PathBuf {
        self.install_of("objects", cells)
    }

    /// The data of an install of the download cells `cells`, or all, through memory maps.
    fn region(&self, cells: Option<&[u32]>) -> Region<host::Maps> {
        planner_router::open(&self.install(cells), false).unwrap()
    }

    /// The data of the install of all cells of the package in `folder`, held in memory.
    fn memory(&self, folder: &str) -> Region<host::Memory> {
        memory(&self.install_of(folder, None))
    }
}

/// The data of the install in `target`, held in memory.
fn memory(target: &Path) -> Region<host::Memory> {
    let (directory, plan) = install::installed(target).unwrap();
    let mut memory = host::Memory::default();
    for item in &plan.files {
        let bytes = fs::read(target.join(install::CELLS).join(&item.name)).unwrap();
        memory.insert(Part { record: item.record, part: item.part }, bytes);
    }
    let read = |name: &str| fs::read(target.join(name)).unwrap();
    Region::open(memory, directory, read("package.json"), &read(install::MARKER)).unwrap()
}

fn departures(endpoint: &Endpoint) -> Vec<(u32, u64)> {
    let mut list: Vec<_> = endpoint.departures.iter().map(|d| (d.state, d.penalty)).collect();
    list.sort_unstable();
    list
}

/// The road, the fraction bits, the projected point and the distance bits of each candidate.
type Snapped = (bool, Vec<(u32, u64, i32, i32, u64)>);

fn candidates(found: &Candidates) -> Snapped {
    let list = found.retained.iter().map(|c| {
        let p = c.position;
        (p.road, p.fraction.to_bits(), c.projected.lat, c.projected.lon, c.snap_distance_m.to_bits())
    });
    (found.truncated, list.collect())
}

/// The middle and the last point of each 5th road, and 50 points off the roads.
fn snap_points(graph: &Graph) -> Vec<Point> {
    let mut points: Vec<Point> = (0..graph.roads.len())
        .step_by(5)
        .flat_map(|id| {
            let shape = graph.roads.shape(id);
            [shape[shape.len() / 2], shape[shape.len() - 1]]
        })
        .collect();
    let long = (0..graph.roads.len()).find(|&id| graph.roads.attributes(id).length_m > 10_000).unwrap();
    points.extend([graph.roads.shape(long)[1], graph.roads.shape(long)[0]]);
    let mut state = 77u64;
    points.extend((0..50).map(|_| Point {
        lat: 46_498_000 + (xorshift(&mut state) % 64_000) as i32,
        lon: 7_498_000 + (xorshift(&mut state) % 92_000) as i32,
        elevation: 0.0,
    }));
    points
}

#[test]
fn a_missing_cell_is_a_missing_region_and_gives_no_turn() {
    let bake = bake("missing");
    let directory = Directory::new(&bake.directory).unwrap();
    let downloads = directory.downloads();
    let ids: Vec<u32> = (0..downloads / 2).map(|record| directory.cell(record).unwrap().id).collect();
    let (full, half) = (bake.region(None), bake.region(Some(&ids)));
    let installed = |road: u32| directory.download_of_road(road).unwrap().unwrap() < downloads / 2;
    let profile = "touring";
    for radius_m in [Policy::default().radius_m, REACH_M] {
        let policy = Policy { radius_m, ..Policy::default() };
        let (mut missing, mut found) = (0, 0);
        for point in snap_points(&bake.graph) {
            // A download cell whose box meets the window and that the install lacks.
            let window = snap::window(point, radius_m).unwrap();
            let lacks = directory.meeting(window).unwrap().iter().any(|&record| record >= downloads / 2);
            let all = full.snap(point, profile, policy).unwrap();
            match half.snap(point, profile, policy) {
                Err(Error::MissingRegion(_)) if lacks => missing += 1,
                Ok(some) if !lacks => {
                    assert!(some.retained.iter().all(|c| installed(c.position.road)));
                    if all.retained.iter().all(|c| installed(c.position.road)) {
                        assert_eq!(candidates(&some), candidates(&all), "{point:?} {radius_m} m");
                    }
                    found += 1;
                }
                other => panic!(
                    "{point:?} {radius_m} m: {:?} where a cell is missing: {lacks}",
                    other.map(|c| c.retained.len())
                ),
            }
        }
        assert!(missing > 0 && found > 0, "{radius_m} m: {missing} missing, {found} found");
    }
    let mut cut = 0;
    for road in (0..bake.graph.roads.len() as u32).filter(|&road| installed(road)) {
        let (a, b) = (full.endpoint(profile, road).unwrap(), half.endpoint(profile, road).unwrap());
        // The roads that enter a road all arrive at its departure junction, in one download cell.
        if a.departures.iter().all(|d| installed(d.state)) {
            assert_eq!(departures(&a), departures(&b));
        } else {
            assert!(b.departures.is_empty(), "road {road}");
            cut += 1;
        }
    }
    assert!(cut > 0, "a road enters the install from a missing cell");
    let outside = (0..bake.graph.roads.len() as u32).find(|&road| !installed(road)).unwrap();
    assert!(matches!(half.with_road(outside, |_| ()), Err(Error::MissingRegion(_))));
}

#[test]
fn a_snap_gives_the_same_candidates_cold_and_warm() {
    let bake = bake("warm");
    let warm = bake.region(None);
    let roads: Vec<u32> = warm.road_ids().filter(|&road| warm.allowed("touring", road).unwrap()).collect();
    for radius_m in [Policy::default().radius_m, REACH_M] {
        let policy = Policy { radius_m, ..Policy::default() };
        for point in snap_points(&bake.graph) {
            // Each road that the profile can use, with no window and no box test.
            let project = |road| warm.with_road(road, |decoded| snap::project(road, &decoded.shape, point, radius_m));
            let all = roads.iter().filter_map(|&road| project(road).unwrap()).collect();
            let reference = candidates(&snap::select(all, policy));
            let cold = warm.fork().snap(point, "touring", policy).unwrap();
            assert_eq!(candidates(&cold), reference, "{point:?} {radius_m} m");
            assert_eq!(candidates(&warm.snap(point, "touring", policy).unwrap()), reference, "{point:?} {radius_m} m");
        }
    }
}

#[test]
fn a_route_costs_what_its_pieces_and_turns_cost() {
    let bake = bake("cost");
    let graph = &bake.graph;
    let mut router = Router::new(bake.region(None));
    let coordinate = |p: Point| [p.lon as f64 * 1e-6, p.lat as f64 * 1e-6];
    let junction = |k: u32| coordinate(graph.points.values()[k as usize]);
    let middle = |road: usize| coordinate(graph.roads.shape(road)[1]);
    let check = |router: &mut Router<host::Maps>, request: &Request| {
        let Ok(route) = router.route(request, &Control::default()) else { return None };
        assert_eq!(router.cost(&route, &request.profile).unwrap(), Some(route.cost), "{request:?}");
        Some(route)
    };
    let mut routes = 0;
    let points = graph.points.len() as u32;
    for (k, profile) in Profile::presets().iter().enumerate() {
        for step in 0..6u32 {
            let (a, b, c) = (k as u32 * 37 + step * 11, k as u32 * 53 + step * 97 + 140, step * 131 + 7);
            let request = |points: Vec<[f64; 2]>| -> Request {
                serde_json::from_value(serde_json::json!({"points": points, "profile": profile.name})).unwrap()
            };
            let via = middle((c * 7) as usize % graph.roads.len());
            let shapes = [
                vec![junction(a % points), junction(b % points)],
                vec![middle(a as usize % graph.roads.len()), via, junction(b % points)],
                vec![junction(c % points), junction(a % points), middle(b as usize % graph.roads.len())],
            ];
            routes += shapes.into_iter().filter_map(|points| check(&mut router, &request(points))).count();
        }
    }
    assert!(routes > 100, "{routes} routes");
    // A leg from the end of one road to the start of the road after it: no piece, one turn. And a
    // leg whose two points are one place of one road: no turn.
    let selection = router.package().fork();
    let (mut turn, mut place) = (false, false);
    for k in 0..points {
        let found = selection.snap(graph.points.values()[k as usize], "touring", Policy::default()).unwrap();
        let ends = found.retained.iter().filter(|c| c.position.fraction == 1.0);
        let starts = || found.retained.iter().filter(|c| c.position.fraction == 0.0);
        let Some((from, to)) = ends.flat_map(|from| starts().map(move |to| (from, to))).find(|(from, to)| {
            let entry = selection.endpoint("touring", to.position.road).unwrap();
            entry.departures.iter().any(|d| d.state == from.position.road)
        }) else {
            continue;
        };
        let mut request: Request = serde_json::from_value(serde_json::json!({
            "points": [junction(k), junction(k)], "profile": "touring",
            "start_position": from.position.id(), "end_position": to.position.id(),
        }))
        .unwrap();
        let route = check(&mut router, &request).unwrap();
        let leg = &route.legs[0];
        assert!(leg.pieces.is_empty() && leg.start.road != leg.end.road, "{leg:?}");
        turn = true;
        request.points = vec![middle(k as usize), middle(k as usize)];
        (request.start_position, request.end_position) = (None, None);
        let route = check(&mut router, &request).unwrap();
        assert_eq!(route.cost, 0);
        place = true;
        break;
    }
    assert!(turn && place);
}

#[test]
fn tables_give_the_costs_and_candidates_of_open_cells() {
    let bake = bake("search");
    let mut old = Router::new(bake.memory("open"));
    let mut new = Router::new(bake.memory("objects"));
    // The two ends of the long road. The road is a candidate at both, so its cost is the ceiling of
    // the search of the other candidates.
    let graph = &bake.graph;
    let long = (0..graph.roads.len()).find(|&id| graph.roads.attributes(id).length_m > 10_000).unwrap();
    let ends =
        [graph.roads.shape(long)[0], graph.roads.shape(long)[2]].map(|p| [p.lon as f64 * 1e-6, p.lat as f64 * 1e-6]);
    let (mut requests, mut ties, mut routed) = (0, 0, 0);
    // The requests of each kind, and the long road alone as the answer, with a label that a cost
    // table set.
    let (mut tables, mut under_ceiling) = ([0; 8], 0);
    for profile in Profile::presets() {
        let mut set = compare::requests(&old, &profile.name, 40, 17, 0.0, 10_000.0);
        for points in [[ends[0], ends[1]], [ends[1], ends[0]]] {
            set.push(serde_json::from_value(serde_json::json!({"points": points, "profile": profile.name})).unwrap());
        }
        for (k, request) in set.iter().enumerate() {
            new.package().take_stats();
            let (outcome, _) =
                compare::check(&mut old, &mut new, request).unwrap_or_else(|e| panic!("{request:?}: {e}"));
            let crossed = new.package().take_stats().levels[1..].iter().sum::<usize>() > 0;
            ties += usize::from(outcome == Outcome::Tie);
            let route = old.route(request, &Control::default());
            routed += usize::from(route.is_ok());
            requests += 1;
            let long = |route: Route| {
                route.pieces().count() == 1
                    && graph.roads.attributes(route.legs[0].pieces[0].road as usize).length_m > 10_000
            };
            if k < 40 {
                tables[k % 8] += usize::from(crossed);
            } else if route.is_ok_and(long) {
                under_ceiling += usize::from(crossed);
            }
        }
    }
    assert_eq!(requests, 462);
    assert!(routed > 300, "{routed} of {requests} requests give a route");
    assert!(ties * 20 <= requests, "{ties} ties in {requests} requests");
    assert!(tables[2] > 0 && tables[3] > 0 && tables[4] > 0, "requests with a label of a table, by kind: {tables:?}");
    assert!(under_ceiling > 0, "no search under the ceiling of the long road set a label by a table");
}

#[test]
fn a_far_point_attaches_to_its_nearest_road_unless_the_install_lacks_its_cells() {
    let bake = bake("far");
    let directory = Directory::new(&bake.directory).unwrap();
    let ids = [directory.cell(0).unwrap().id];
    let (full, one) = (bake.region(None), bake.region(Some(&ids)));
    // Kilometres south-west of the town, in the bounds of the package.
    let point = Point { lat: 46_420_000, lon: 7_420_000, elevation: 0.0 };
    let found = full.nearest(point, "touring").unwrap().retained;
    assert!(found[0].snap_distance_m > REACH_M, "{found:?}");
    let empty = Policy::default();
    assert!(full.snap(point, "touring", Policy { radius_m: REACH_M, ..empty }).unwrap().retained.is_empty());
    assert!(one.nearest(point, "touring").unwrap().retained.is_empty());
    let request: Request = serde_json::from_value(serde_json::json!({
        "points": [[7.42, 46.42], [7.43, 46.43]],
        "profile": "touring",
    }))
    .unwrap();
    assert!(matches!(Router::new(one).route(&request, &Control::default()), Err(Error::NoSnap(0))));
}

#[test]
fn an_install_of_some_cells_routes_on_its_roads() {
    let bake = bake("some");
    let directory = Directory::new(&bake.directory).unwrap();
    let half = directory.downloads() / 2;
    let ids: Vec<u32> = (0..half).map(|record| directory.cell(record).unwrap().id).collect();
    let installed = |road: u32| directory.download_of_road(road).unwrap().unwrap() < half;
    let on_installed = |route: &Route| route.pieces().all(|piece| installed(piece.road));
    let mut full = Router::new(bake.region(None));
    let mut some = Router::new(bake.region(Some(&ids)));
    // Points whose snap windows meet only installed cells.
    let points: Vec<[f64; 2]> = snap_points(&bake.graph)
        .into_iter()
        .filter(|&point| directory.meeting(snap::window(point, REACH_M).unwrap()).unwrap().iter().all(|&r| r < half))
        .map(|p| [p.lon as f64 * 1e-6, p.lat as f64 * 1e-6])
        .collect();
    let (mut same, mut dearer) = (0, 0);
    for pair in points.windows(2).step_by(3) {
        let request: Request =
            serde_json::from_value(serde_json::json!({"points": pair, "profile": "touring"})).unwrap();
        let all = full.route(&request, &Control::default());
        match (some.route(&request, &Control::default()), all) {
            (Ok(route), Ok(all)) => {
                assert!(on_installed(&route), "{request:?}");
                if on_installed(&all) {
                    assert_eq!(route.cost, all.cost, "{request:?}");
                    same += 1;
                } else {
                    assert!(route.cost >= all.cost, "{request:?}");
                    dearer += 1;
                }
            }
            (Err(Error::NoPath(_)), Ok(all)) => assert!(!on_installed(&all), "{request:?}"),
            (Err(Error::NoPath(_)), Err(Error::NoPath(_))) => {}
            (route, all) => panic!("{request:?}: {:?} against {:?}", route.map(|r| r.cost), all.map(|r| r.cost)),
        }
    }
    assert!(same > 0, "{same} routes as on the full install, {dearer} dearer");
}

#[test]
fn only_the_chosen_legs_are_unpacked() {
    let bake = bake("unpack");
    let points = bake.graph.points.values();
    let junction = |k: usize| [points[k].lon as f64 * 1e-6, points[k].lat as f64 * 1e-6];
    let mut router = Router::new(bake.region(None));
    // The via point is a junction, so each road at it is a candidate and the first leg runs one
    // search for each.
    let request: Request = serde_json::from_value(serde_json::json!({
        "points": [junction(0), junction(points.len() / 2), junction(points.len() - 1)], "profile": "touring",
    }))
    .unwrap();
    router.package().take_stats();
    let route = router.route(&request, &Control::default()).unwrap();
    let stats = router.package().take_stats();
    assert!(stats.searches > 3, "{stats:?}");
    assert_eq!(stats.legs, 2, "{stats:?}");
    assert!(route.legs.iter().all(|leg| leg.pieces.len() > 1));
    // Each piece but the last of a leg is a road of its leg, and a leg has at most one road before
    // its first piece.
    let pieces = route.pieces().count();
    assert!((pieces - 2..=pieces + 2).contains(&stats.roads), "{stats:?} for {pieces} pieces");
    // The roads of the chosen legs and the steps of one search have their own limits.
    for control in [Control { max_roads: 1, ..Control::default() }, Control { max_steps: 1, ..Control::default() }] {
        assert!(matches!(router.route(&request, &control), Err(Error::Limit)));
    }
    // So does the space of one search.
    let mut region = bake.region(None);
    region.set_search_limit(stats.peak_bytes / 2);
    assert!(matches!(Router::new(region).route(&request, &Control::default()), Err(Error::Limit)));
}

#[test]
fn a_cancellation_stops_a_search_and_an_unpacking_midway() {
    let bake = bake("cancel");
    let points = bake.graph.points.values();
    let junction = |k: usize| [points[k].lon as f64 * 1e-6, points[k].lat as f64 * 1e-6];
    let request: Request = serde_json::from_value(serde_json::json!({
        "points": [junction(0), junction(points.len() - 1)], "profile": "touring",
    }))
    .unwrap();
    let route = Router::new(bake.memory("objects")).route(&request, &Control::default()).unwrap();
    let seed = |node, cost| [Seed { node, cost, choice: 0 }];
    // The cost of the end seed makes the search one-sided: the start side settles each road that
    // is nearer than the end.
    let (starts, ends) =
        (seed(route.pieces().next().unwrap().road, 0), seed(route.pieces().last().unwrap().road, 1 << 40));
    // Counts its calls and cancels each call after the first `stop`.
    let (calls, stop) = (Cell::new(0), Cell::new(usize::MAX));
    let cancelled = || {
        calls.set(calls.get() + 1);
        calls.get() > stop.get()
    };
    let rerun = |at: usize| (stop.set(at), calls.set(0));
    let query = Query { starts: &starts, ends: &ends, ceiling: u64::MAX, max_steps: usize::MAX, cancelled: &cancelled };
    // Each cell of the open package is open, so its search settles more than 1024 labels and polls
    // again after them.
    let mut open = bake.memory("open");
    open.search("touring", query).unwrap().unwrap();
    assert!(calls.get() > 1, "{} calls", calls.get());
    rerun(calls.get() - 1);
    assert!(matches!(open.search("touring", query), Err(Error::Cancelled)));
    // The unpacking polls at each step of a cost table.
    let mut region = bake.memory("objects");
    rerun(usize::MAX);
    let found = region.search("touring", query).unwrap().unwrap();
    let control = Control { cancelled: &cancelled, ..Control::default() };
    rerun(usize::MAX);
    region.unpack("touring", &[&found], &control).unwrap();
    assert!(calls.get() > 1, "{} calls", calls.get());
    rerun(calls.get() - 1);
    assert!(matches!(region.unpack("touring", &[&found], &control), Err(Error::Cancelled)));
}

#[test]
fn two_layouts_of_one_bake_give_the_same_routes() {
    let (a, b) = (bake("layout-a"), bake_with("layout-b", &[4, 16, 64]));
    let mut old = Router::new(a.region(None));
    let mut new = Router::new(b.region(None));
    let (min_m, max_m) = (3_000.0, 10_000.0);
    let (mut pinned, mut moved_ids, mut same) = (0, 0, 0);
    for profile in Profile::presets() {
        let set = compare::requests(&old, &profile.name, 15, 17, min_m, max_m);
        assert!(set.len() >= 5, "{}: {} requests", profile.name, set.len());
        for (k, request) in set.iter().enumerate() {
            // No request stays on one road; the projected points of the kinds 0 and 4 lie in the
            // band, up to the snap reach of both points.
            assert!(compare::kind(k, min_m) < 5);
            let [first, last] = [request.points[0], request.points[request.points.len() - 1]].map(|[lon, lat]| Point {
                lat: (lat * 1e6).round() as i32,
                lon: (lon * 1e6).round() as i32,
                ..Point::default()
            });
            if [0, 4].contains(&compare::kind(k, min_m)) {
                assert!(first.distance(last) >= min_m - 2.0 * REACH_M, "{request:?}");
            }
            let moved = compare::repin(old.package(), new.package(), request).expect("a candidate at each pin");
            let (x, y) = (compare::route(&mut old, request), compare::route(&mut new, &moved));
            let outcome = compare::verdict(&old, &new, &x, &y, true).unwrap_or_else(|e| panic!("{request:?}: {e}"));
            assert_ne!(outcome, Outcome::Tie);
            same += usize::from(outcome == Outcome::Same && x.result.is_ok());
            // Each route starts at its pin, and `verdict` found the two starts at one coordinate.
            if let (Some(pin), Ok(rx), Ok(ry)) = (&request.start_position, &x.result, &y.result) {
                let moved_pin = moved.start_position.as_ref().expect("a moved pin");
                assert_eq!((&rx.legs[0].start.id(), &ry.legs[0].start.id()), (pin, moved_pin));
                pinned += 1;
                moved_ids += usize::from(moved_pin != pin);
            }
        }
    }
    // 140 of the 150 requests are compared, 30 pinned, each pin on another road ID.
    assert!(same >= 120 && pinned >= 10 && moved_ids > 0, "{same} compared, {pinned} pinned, {moved_ids} moved");
}

#[test]
fn the_table_for_the_download_level_counts_the_files_of_the_install() {
    let bake = bake("areas");
    let target = bake.install(None);
    let (_, plan) = install::installed(&target).unwrap();
    let directory = Directory::new(&bake.directory).unwrap();
    let (header, records) = (directory.header, directory.len() as f64);
    let rows = compare::areas(&target).unwrap();
    assert_eq!(rows.iter().map(|row| row.level).collect::<Vec<_>>(), (2..=header.levels).collect::<Vec<_>>());
    let row = &rows[usize::from(header.download_level) - 2];
    assert_eq!((row.cells, row.objects), (directory.downloads(), plan.files.len() as u64));
    let scale = 1e9 / f64::from(header.roads);
    assert_eq!(row.world_files, plan.files.len() as f64 * scale);
    let record = planner_router::cells::record_bytes(header.groups.into()) as f64;
    assert_eq!(row.world_directory, 64.0 + records * scale * record);
    assert!(rows.windows(2).all(|pair| pair[0].cells >= pair[1].cells && pair[0].roads[1] <= pair[1].roads[1]));
}
