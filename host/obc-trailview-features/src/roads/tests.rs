//! The road solver on synthetic terrain.

use super::*;
use crate::crossings::On;
use crate::geometry::interp;
use crate::metres;

/// The curve of the kept vertices leaves the heights of the solve by at most this.
pub(super) const KEEP_M: f64 = 0.5;

/// The class table in its order.
pub(super) fn table() -> (Vec<String>, Classes) {
    let rows = serde_json::from_str(include_str!("../../../../data/trailview/roads.json")).unwrap();
    crate::kinds::classes(&crate::kinds::solver_rows(&rows)).unwrap()
}

/// A place: world coordinates of (east, north) metres from it.
#[derive(Clone, Copy)]
pub(super) struct Place {
    pub x0: f64,
    pub y0: f64,
    pub unit: f64,
}

pub(super) fn engelberg() -> Place {
    let y0 = (1.0 - 46.82f64.to_radians().tan().asinh() / std::f64::consts::PI) / 2.0;
    Place { x0: (8.40 + 180.0) / 360.0, y0, unit: 1.0 / metres(y0) }
}

impl Place {
    pub(super) fn at(&self, east: f64, north: f64) -> [f64; 2] {
        [self.x0 + east * self.unit, self.y0 - north * self.unit]
    }

    pub(super) fn east_north(&self, [x, y]: [f64; 2]) -> (f64, f64) {
        ((x - self.x0) / self.unit, (self.y0 - y) / self.unit)
    }

    /// Points through (east, north) corners, with a vertex every `step` metres between them.
    pub(super) fn line(&self, corners: &[(f64, f64)], step: Option<f64>) -> Vec<[f64; 2]> {
        let mut out = Vec::new();
        for pair in corners.windows(2) {
            let ((e0, n0), (e1, n1)) = (pair[0], pair[1]);
            let count = step.map_or(1, |s| ((e1 - e0).hypot(n1 - n0) / s).round_ties_even().max(1.0) as usize);
            for i in 0..count {
                let f = i as f64 / count as f64;
                out.push(self.at(e0 + (e1 - e0) * f, n0 + (n1 - n0) * f));
            }
        }
        let (e, n) = corners[corners.len() - 1];
        out.push(self.at(e, n));
        out
    }

    /// The terrain as a function of metres east and north.
    pub(super) fn terrain(&self, height: impl Fn(f64, f64) -> f64 + Sync) -> impl Fn(f64, f64) -> f64 + Sync {
        let place = *self;
        move |x, y| {
            let (e, n) = place.east_north([x, y]);
            height(e, n)
        }
    }

    /// The curve of a solved way.
    fn curve(&self, part: &Option<Way>) -> crate::Part {
        let way = part.as_ref().unwrap();
        let (points, z, plan) = (way.points.clone(), Some(way.z.clone()), Some(way.plan.clone()));
        polyline(&crate::Part { outer: false, points, z, plan })
    }

    /// Metres along the curve of a solved way and its heights.
    pub(super) fn profile(&self, part: &Option<Way>) -> (Vec<f64>, Vec<f64>) {
        let curve = self.curve(part);
        let mut along = vec![0.0];
        for pair in curve.points.windows(2) {
            let d = [pair[1][0] - pair[0][0], pair[1][1] - pair[0][1]];
            along.push(along[along.len() - 1] + d[0].hypot(d[1]) / self.unit);
        }
        (along, curve.z.unwrap())
    }
}

/// A way of a class with the half-widths of a road without a width; `edit` sets its other facts.
pub(super) fn way(class: &str, points: Vec<[f64; 2]>, edit: impl FnOnce(&mut Feature)) -> Feature {
    let (names, _) = table();
    let rule = names.iter().position(|n| n == class).unwrap();
    let mut feature = Feature { rule, half: 3.0, outer: 3.0, parts: vec![points], ..Default::default() };
    edit(&mut feature);
    feature
}

pub(super) fn plain(_: &mut Feature) {}

pub(super) fn bridge(feature: &mut Feature) {
    feature.free = true;
}

fn tunnel(feature: &mut Feature) {
    feature.free = true;
    feature.tunnel = true;
}

pub(super) fn run(features: &[Feature], terrain: &dyn Terrain, rivers: &[River]) -> Solved {
    let refs: Vec<&Feature> = features.iter().collect();
    let near = Near { rivers: rivers.iter().collect(), ..Default::default() };
    solve(&refs, terrain, &near, &table().1, None)
}

/// `run` with kept vertices whose curve holds the fit and the solve within 5 mm: the solver's own heights, which
/// the tiles keep within `keep_m`.
fn run_solved(features: &[Feature], terrain: &dyn Terrain) -> Solved {
    let (_, mut tight) = table();
    tight.rows.iter_mut().for_each(|row| row.keep_m = 0.005);
    let refs: Vec<&Feature> = features.iter().collect();
    solve(&refs, terrain, &Near::default(), &tight, None)
}

/// The rule of each crossing of a solve.
fn rules(solved: &Solved) -> Vec<Rule> {
    solved.crossings.iter().map(|c| c.rule).collect()
}

fn height_at(part: &Option<Way>, point: [f64; 2]) -> f64 {
    let way = part.as_ref().unwrap();
    way.z[way.points.iter().position(|&p| p == point).unwrap()]
}

#[test]
fn a_road_on_a_noisy_slope_follows_the_slope_and_not_the_noise() {
    let place = engelberg();
    let terrain = place.terrain(|e, _| {
        let spike = if (e - 250.0).abs() < 2.0 { 3.0 } else { 0.0 };
        1000.0 + 0.10 * e + 0.3 * (e * 1.7).sin() + spike
    });
    let road = way("residential", place.line(&[(0.0, 0.0), (500.0, 0.0)], Some(50.0)), plain);
    let (along, z) = place.profile(&run(&[road], &terrain, &[]).ways[0][0]);
    for i in 0..z.len() {
        assert!((z[i] - (1000.0 + 0.10 * along[i])).abs() < 0.15);
        if i > 0 {
            assert!(((z[i] - z[i - 1]) / (along[i] - along[i - 1])).abs() <= 0.20 + 1e-4);
        }
    }
}

#[test]
fn a_hairpin_climbs_within_the_grade_of_its_class() {
    let place = engelberg();
    let terrain = place.terrain(|_, n| 1000.0 + 0.30 * n);
    let corners = [(0.0, 0.0), (300.0, 36.0), (312.0, 41.0), (316.0, 46.0), (312.0, 51.0), (300.0, 56.0), (0.0, 92.0)];
    let road = way("tertiary", place.line(&corners, Some(20.0)), plain);
    let solved = run(&[road], &terrain, &[]);
    let curve = place.curve(&solved.ways[0][0]);
    let z = curve.z.unwrap();
    for k in 1..z.len() {
        let (a, b) = (place.east_north(curve.points[k - 1]), place.east_north(curve.points[k]));
        let grade = (z[k] - z[k - 1]) / (b.0 - a.0).hypot(b.1 - a.1);
        assert!(grade > 0.0);
        // The solve holds the grade on the line of OSM. The fit shortens the tip, and the heights stay.
        let tip = ((a.0 + b.0) / 2.0 - 316.0).hypot((a.1 + b.1) / 2.0 - 46.0);
        assert!(tip < 25.0 || grade <= 0.15 + 1e-4, "{grade} at {tip} m from the tip");
    }
    assert!((z[0] - 1000.0).abs() < 0.5);
    assert!((z[z.len() - 1] - (1000.0 + 0.30 * 92.0)).abs() < 0.5);
}

#[test]
fn a_road_across_a_steep_slope_keeps_its_grade_where_the_terrain_under_its_line_humps() {
    // A slope that rises 2 m per metre north, with a nose 15 m high under the line of the road: the terrain
    // across the road's width spans 16 m, and the nose is not the base of the road.
    let place = engelberg();
    let height = |e: f64, n: f64| 1000.0 + 2.0 * n + 15.0 * (-((e - 250.0) / 8.0).powi(2)).exp();
    let road = way("primary", place.line(&[(0.0, 0.0), (500.0, 0.0)], Some(20.0)), |f| f.half = 4.0);
    let curve = place.curve(&run(&[road], &place.terrain(height), &[]).ways[0][0]);
    let z = curve.z.unwrap();
    let at: Vec<(f64, f64)> = curve.points.iter().map(|&p| place.east_north(p)).collect();
    for k in 1..z.len() {
        let grade = (z[k] - z[k - 1]) / (at[k].0 - at[k - 1].0).hypot(at[k].1 - at[k - 1].1);
        assert!(grade.abs() <= 0.12 + 1e-3, "grade {grade} at {} m east", at[k].0);
    }
    // Each vertex lies within GROUND_M of the terrain across the road.
    for (&(e, n), &z) in at.iter().zip(&z) {
        let (low, high) = (height(e, n - 4.0), height(e, n + 4.0));
        assert!(z >= low - GROUND_M - KEEP_M && z <= high + GROUND_M + KEEP_M, "{z} at {e} m east");
    }
}

#[test]
fn a_side_road_between_two_near_junctions_holds_its_grade() {
    // A secondary ends at J on flat ground at 1000 m, where a residential runs on north. 4.4 m on, a
    // path leaves the residential on flat ground at 1002 m. The residential is a side at J, but the
    // path's junction is too near for a pin: nothing but its grade ties J to the path's junction.
    let place = engelberg();
    let terrain = place.terrain(|_, n| 1000.0 + 2.0 * (n / 4.4).clamp(0.0, 1.0));
    let secondary = way("secondary", place.line(&[(-100.0, 0.0), (0.0, 0.0)], Some(20.0)), plain);
    let residential =
        way("residential", place.line(&[(0.0, -100.0), (0.0, 0.0), (0.0, 4.4), (0.0, 100.0)], Some(20.0)), plain);
    let path = way("path", place.line(&[(0.0, 4.4), (60.0, 4.4)], Some(20.0)), plain);
    let solved = run(&[secondary, residential, path], &terrain, &[]);
    let rise = height_at(&solved.ways[1][0], place.at(0.0, 4.4)) - height_at(&solved.ways[1][0], place.at(0.0, 0.0));
    assert!(rise.abs() <= 0.20 * 4.4 + 0.01, "{rise} m over 4.4 m");
}

#[test]
fn a_shallow_fork_stays_on_the_road_through_its_shoulder_then_leaves_at_grade() {
    let place = engelberg();
    let through = way("secondary", place.line(&[(-60., 0.), (0., 0.), (6., 0.), (80., 0.)], None), |w| w.outer = 4.);
    // The overlap ends on the second segment of each way, where the side's cross-section leaves the 4 m band:
    // 4 m + 1 m · cos 14° off the through road, past ROUND_RUN_M, which holds the corner round 14° wide. Draw the side
    // backwards.
    let side = way("residential", place.line(&[(100., 25.), (8., 2.), (0., 0.)], None), |w| w.half = 1.);
    let terrain = place.terrain(|e, n| 1000. + 0.02 * e + 1.2 * n);
    let solved = run(&[through, side], &terrain, &[]);
    let fork = solved.ways[1][0].as_ref().unwrap();
    let n_end = 4. + 4. / 17f64.sqrt();
    let e_end = 8. + 4. * (n_end - 2.);
    let end = fork
        .points
        .iter()
        .position(|&p| {
            let (e, n) = place.east_north(p);
            (e - e_end).hypot(n - n_end) < 0.01
        })
        .expect("the alignment keeps the cut");
    let (along, z) = place.profile(&solved.ways[0][0]);
    assert!((fork.z[end] - interp(60. + e_end, &along, &z)).abs() < KEEP_M);
    let rise = fork.z[end - 1] - fork.z[end];
    let span = hypot(sub(fork.points[end - 1], fork.points[end])) / place.unit;
    assert!(rise > 0. && rise <= 0.2 * span + 0.01, "{rise} over {span}");
}

#[test]
fn a_fork_ends_at_first_separation_or_the_bed_distance_and_never_extends_across_levels() {
    let place = engelberg();
    let extent = |corners: &[(f64, f64)], side: &[(f64, f64)], layer: i64, deck: Option<&[(f64, f64)]>| {
        let road = way("residential", place.line(corners, None), plain);
        let path = way("path", place.line(side, None), |w| {
            w.half = 1.;
            w.layer = layer;
        });
        let deck = deck.map(|d| way("path", place.line(d, None), bridge));
        let ways: Vec<&Feature> = [&road, &path].into_iter().chain(&deck).collect();
        let net = Network::new(&ways, &table().1).unwrap();
        let i = (0..net.sides.occurrence.len()).find(|&i| net.osm_way[net.sides.occurrence[i]] == 1).unwrap();
        net.sides.fork[i].map(|f| f.length)
    };
    let along = [(0., 0.), (60., 0.)];
    // A bend parts the arms and brings them together again within one segment of the path. The path's round, 1 m
    // across and 2 m off its line, clears the 3 m carriageway of the bend's first segment, which climbs 12 in 8.
    let bend = [(-40., 0.), (0., 0.), (8., 0.), (16., 12.), (24., 0.), (60., 0.)];
    let clear = 8. + (4. * 208f64.sqrt() + 2. * 8.) / 12.;
    assert!((extent(&bend, &along, 0, None).unwrap() - clear).abs() < 0.01);
    // Where the bend leaves too little room for the round, the arms never part: the side holds to the bed distance.
    let tight = [(-40., 0.), (0., 0.), (8., 0.), (14., 8.), (20., 0.), (60., 0.)];
    assert_eq!(extent(&tight, &along, 0, None), Some(BESIDE_MIN_M));
    let straight = [(-40., 0.), (0., 0.), (60., 2.)];
    assert_eq!(extent(&straight, &along, 0, None), Some(BESIDE_MIN_M));
    assert_eq!(extent(&straight, &along, 1, None), None);
    // The band of a road that ends at the junction ends there: a path straight on keeps its approach.
    assert_eq!(extent(&[(-40., 0.), (0., 0.)], &along, 0, None), None);
    // OSM draws the side's first 3 m across the road; then it runs on 3 m beside it.
    let kinked = [(0., 0.), (0., 3.), (60., 3.)];
    assert!((extent(&straight, &kinked, 0, None).unwrap() - BESIDE_MIN_M).abs() < 0.01);
    // The side ends on a bridge: its approach stops at the vertex before the bridge's end.
    let onto = [(0., 0.), (0., 3.), (10., 3.), (20., 3.)];
    assert!((extent(&straight, &onto, 0, Some(&[(20., 3.), (40., 3.)])).unwrap() - 13.).abs() < 0.01);
}

#[test]
fn two_paths_hold_only_while_their_bands_overlap() {
    let place = engelberg();
    let path = |points: &[(f64, f64)]| {
        way("path", place.line(points, None), |w| {
            w.half = 1.;
            w.outer = 1.;
        })
    };
    let through = path(&[(-40., 0.), (0., 0.), (60., 0.)]);
    let side = path(&[(0., 0.), (60., 10.)]);
    let net = Network::new(&[&through, &side], &table().1).unwrap();
    // At separation the near edge of the side is one metre from the through line.
    let length = net.sides.fork[0].as_ref().unwrap().length;
    assert!((length - (37f64.sqrt() + 6.)).abs() < 0.01);
}

#[test]
fn the_round_run_is_the_ground_plans_arm_extent() {
    let plan: serde_json::Value = serde_json::from_str(include_str!("../../../../data/trailview/plan.json")).unwrap();
    assert_eq!(plan["extent_m"].as_f64(), Some(ROUND_RUN_M));
}

#[test]
fn opposing_approaches_pin_only_their_own_end_of_a_sparse_link() {
    let place = engelberg();
    let line = |p: &[(f64, f64)]| place.line(p, None);
    let south = way("primary", line(&[(-60., 0.), (0., 0.), (60., 0.)]), plain);
    let north = way("primary", line(&[(-60., 3.), (12., 3.), (60., 3.)]), plain);
    let link = way("service", line(&[(0., 0.), (12., 3.)]), plain);
    let classes = table().1;
    let net = Network::new(&[&south, &north, &link], &classes).unwrap();
    let (pins, _, _) = rows::approaches(&net, &classes);
    let (a, b) = (net.way_first[2], net.way_last[2]);
    let heights: Vec<_> = (a..=b)
        .filter_map(|v| {
            let row = pins.variables.iter().find(|row| row[0] == net.vertex_var[v])?;
            Some((v, row[1]))
        })
        .collect();
    assert_eq!(heights.len(), 2);
    for &(v, leader) in &heights {
        let on_south = place.east_north(net.vertex_xy[v]).0 < 6.;
        let w = if on_south { 0 } else { 1 };
        assert!((net.way_first[w]..=net.way_last[w]).any(|i| net.vertex_var[i] == leader));
    }
}

#[test]
fn a_path_leaves_a_road_as_a_ramp_and_climbs_on_with_the_terrain() {
    // A road on a terrace 2 m over flat ground, with its edge 1 m beside it, and a path that leaves it
    // north: past the approach, the path runs down as a ramp. On a hillside of 50 % instead, the path
    // is back on the terrain at the ramp's end.
    let place = engelberg();
    let terrace = place.terrain(|_, n| if n < 1.0 { 1002.0 } else { 1000.0 });
    let hill = place.terrain(|_, n| 1000.0 + 0.5 * n);
    for (terrain, steep) in [(&terrace as &dyn Terrain, false), (&hill, true)] {
        let road = way("residential", place.line(&[(-100.0, 0.0), (100.0, 0.0)], Some(20.0)), plain);
        let path = way("path", place.line(&[(0.0, 0.0), (0.0, 60.0)], Some(2.0)), plain);
        let (along, z) = place.profile(&run_solved(&[road, path], terrain).ways[1][0]);
        if steep {
            for (&a, &z) in along.iter().zip(&z).filter(|(&a, _)| a >= RAMP_M) {
                assert!((z - 1000.0 - 0.5 * a).abs() < 0.3, "{} m at {a} m", z - 1000.0 - 0.5 * a);
            }
        } else {
            let ramp =
                (interp(RAMP_M, &along, &z) - interp(APPROACH_M + 1.0, &along, &z)) / (RAMP_M - APPROACH_M - 1.0);
            assert!((-RAMP_GRADE - 0.01..-0.05).contains(&ramp), "{ramp}");
        }
    }
}

#[test]
fn a_road_split_on_a_slope_keeps_the_slope() {
    // OSM cuts a residential on an 8 % slope into two ways, with a vertex 3 m before the cut: the
    // way that continues it is not a way beside it.
    let place = engelberg();
    let terrain = place.terrain(|e, _| 1000.0 + 0.08 * e);
    let west = way("residential", place.line(&[(-100.0, 0.0), (-3.0, 0.0), (0.0, 0.0)], Some(20.0)), plain);
    let east = way("residential", place.line(&[(0.0, 0.0), (100.0, 0.0)], Some(20.0)), plain);
    let solved = run(&[west, east], &terrain, &[]);
    for (f, start) in [(0, -100.0), (1, 0.0)] {
        let (along, z) = place.profile(&solved.ways[f][0]);
        assert!(along.iter().zip(&z).all(|(&a, &z)| (z - 1000.0 - 0.08 * (start + a)).abs() < 0.05));
    }
}

#[test]
fn steps_that_meet_a_footway_below_a_deck_do_not_move_the_deck() {
    // A residential bridge 6 m over a valley floor, and steps from its middle that meet a footway on
    // the floor some metres on. The smoothing of the steps alone draws the deck down by 0.61 m; their
    // ramp bends the steps, and moves neither the deck nor the footway.
    let place = engelberg();
    let terrain = place.terrain(|e, _| if e.abs() > 30.0 { 1006.0 } else { 1000.0 });
    for long in [12.0, 16.0, 20.0, 30.0] {
        let solve = |steps: bool| {
            let mut features = vec![
                way("residential", place.line(&[(-100.0, 0.0), (-30.0, 0.0)], Some(10.0)), plain),
                way("residential", place.line(&[(-30.0, 0.0), (0.0, 0.0), (30.0, 0.0)], Some(10.0)), bridge),
                way("residential", place.line(&[(30.0, 0.0), (100.0, 0.0)], Some(10.0)), plain),
                way("footway", place.line(&[(-20.0, long), (0.0, long), (20.0, long)], Some(2.0)), plain),
            ];
            if steps {
                features.push(way("steps", place.line(&[(0.0, 0.0), (0.0, long)], Some(2.0)), plain));
            }
            let solved = run(&features, &terrain, &[]);
            let [(da, dz), (fa, fz)] = [1, 3].map(|f| place.profile(&solved.ways[f][0]));
            (interp(30.0, &da, &dz), interp(20.0, &fa, &fz))
        };
        let ((alone, floor), (with, foot)) = (solve(false), solve(true));
        assert!(with - alone > -0.65, "at {long} m the deck moves from {alone} to {with}");
        assert!((foot - floor).abs() < 0.3, "at {long} m the footway moves from {floor} to {foot}");
    }
}

#[test]
fn a_short_link_with_a_footway_off_its_middle_does_not_move_its_roads() {
    // A residential link of 9 m between two secondaries 3 m apart in height, with a footway that
    // leaves the link at its middle: the link is a side at both of its ends.
    let place = engelberg();
    let terrain = place.terrain(|_, n| 1000.0 + if n > 4.5 { 3.0 } else { 0.0 });
    let features = [
        way("secondary", place.line(&[(-100.0, 0.0), (0.0, 0.0), (100.0, 0.0)], Some(20.0)), plain),
        way("secondary", place.line(&[(-100.0, 9.0), (0.0, 9.0), (100.0, 9.0)], Some(20.0)), plain),
        way("residential", place.line(&[(0.0, 0.0), (0.0, 4.5), (0.0, 9.0)], None), plain),
        way("footway", place.line(&[(0.0, 4.5), (40.0, 4.5)], Some(10.0)), plain),
    ];
    let solved = run(&features, &terrain, &[]);
    assert!((height_at(&solved.ways[0][0], place.at(0.0, 0.0)) - 1000.0).abs() < 0.05);
    assert!((height_at(&solved.ways[1][0], place.at(0.0, 9.0)) - 1003.0).abs() < 0.05);
}

#[test]
fn a_side_road_meets_the_through_road_flat_and_on_one_height() {
    // The through road climbs east at 2 %, and from the junction on at 10 %, on a hillside that rises
    // north at 15 %; OSM splits it at the junction.
    let place = engelberg();
    let terrain = place.terrain(|e, n| 1000.0 + 0.02 * e + 0.08 * e.max(0.0) + 0.15 * n);
    let west = way("secondary", place.line(&[(-100.0, 0.0), (0.0, 0.0)], Some(20.0)), plain);
    let east = way("secondary", place.line(&[(0.0, 0.0), (100.0, 0.0)], Some(20.0)), plain);
    let side = way("residential", place.line(&[(0.0, 0.0), (0.0, 100.0)], Some(25.0)), plain);
    let solved = run(&[west, east, side], &terrain, &[]);
    let junction = place.at(0.0, 0.0);
    let heights: Vec<f64> = (0..3).map(|f| height_at(&solved.ways[f][0], junction)).collect();
    assert!(heights.iter().all(|&h| (h - heights[0]).abs() < 1e-9));
    // The side road's first metres lie on the through road's surface, which is level across it, to the foot of the
    // round of the residential's 4 m radius past the secondary's 3 m half.
    let (along, z) = place.profile(&solved.ways[2][0]);
    let approach: Vec<usize> = (0..along.len()).filter(|&i| (along[i] - 7.0).abs() <= 0.01).collect();
    assert_eq!(approach.len(), 1);
    assert!((z[approach[0]] - z[0]).abs() < 0.01);
    assert!(solved.metrics.approaches > 0);
    // The through road runs on smoothly from one way into the other: the kink of the terrain spreads.
    let ((aw, zw), (ae, ze)) = (place.profile(&solved.ways[0][0]), place.profile(&solved.ways[1][0]));
    let n = aw.len();
    let before = (zw[n - 1] - zw[n - 2]) / (aw[n - 1] - aw[n - 2]);
    let after = (ze[1] - ze[0]) / ae[1];
    assert!((after - before).abs() < 0.025);
}

#[test]
fn a_junction_in_a_short_gully_lies_where_its_roads_cross_it_and_no_way_that_meets_or_follows_them_pulls_it_down() {
    // A primary road crosses a gully 15 m deep and about 50 m wide, split at a junction at its bottom, where a
    // tertiary road leaves and climbs out of it to the north. The gully's sides rise faster than either grade, so
    // the ground band reaches up to its rims: the fit of the roads sets the junction, more than GROUND_M over the
    // bottom.
    let place = engelberg();
    let gully = |e: f64, n: f64| 15.0 * (-(e / 18.0).powi(2) - (n / 18.0).powi(2)).exp();
    let terrain = place.terrain(move |e, n| 500.0 - gully(e, n));
    let line = |corners: &[(f64, f64)]| place.line(corners, Some(10.0));
    let roads = [
        way("primary", line(&[(-300.0, 0.0), (0.0, 0.0)]), plain),
        way("primary", line(&[(0.0, 0.0), (300.0, 0.0)]), plain),
        way("tertiary", line(&[(0.0, 0.0), (0.0, 200.0)]), plain),
    ];
    let junction = |features: &[Feature]| height_at(&run(features, &terrain, &[]).ways[0][0], place.at(0.0, 0.0));
    let alone = junction(&roads);
    assert!(alone > 485.0 + GROUND_M + 3.0, "{alone}");
    // A footway that crosses the junction, which has no grade and so no rims; a service road that ends there, whose
    // approach lies on the primary; a footway on a bed beside the tertiary, which runs on alone where its leader
    // ends at the junction; and a sidewalk on a bed beside the primary, with a footway that leaves it at the
    // bottom. Each holds a vertex that the roads' band sets, and only its fit pulls on it.
    let others = [
        vec![way("footway", line(&[(0.0, -60.0), (0.0, 0.0)]), plain)],
        vec![way("service", line(&[(0.0, 0.0), (0.0, -100.0)]), plain)],
        vec![way("footway", line(&[(-6.0, 200.0), (-6.0, -60.0)]), plain)],
        vec![
            way("footway", line(&[(-200.0, -6.0), (0.0, -6.0)]), plain),
            way("footway", line(&[(0.0, -6.0), (200.0, -6.0)]), plain),
            way("footway", line(&[(0.0, -6.0), (0.0, -80.0)]), plain),
        ],
    ];
    for other in others {
        let with = junction(&[roads.to_vec(), other].concat());
        assert!((with - alone).abs() < 1.0, "{with} {alone}");
    }
}

#[test]
fn a_path_beside_a_road_follows_it_over_a_pit_by_its_portal() {
    // A primary road crosses the gully 40 m before the portal of its tunnel, and a footway beside it, 5.5 m off
    // its centre line, ends 20 m before the portal. The road lies over the pit on its rims, so the portal's ramp
    // reaches no farther: the footway lies on the road's bed over the pit, and its band, which reaches the road's
    // rims there, does not pull the road down where it leaves its bed.
    let place = engelberg();
    let gully = |e: f64, n: f64| 15.0 * (-(e / 18.0).powi(2) - (n / 18.0).powi(2)).exp();
    let terrain = place.terrain(move |e, n| 500.0 - gully(e, n));
    let line = |corners: &[(f64, f64)]| place.line(corners, Some(10.0));
    let road = |f: &mut Feature| f.half = 3.0;
    let roads = [
        way("primary", line(&[(-300.0, 0.0), (40.0, 0.0)]), road),
        way("primary", line(&[(40.0, 0.0), (200.0, 0.0)]), |f| (f.free, f.tunnel, f.half) = (true, true, 3.0)),
        way("primary", line(&[(200.0, 0.0), (400.0, 0.0)]), road),
    ];
    let path = way("footway", line(&[(-200.0, -5.5), (20.0, -5.5)]), |f| f.half = 1.0);
    // Heights at metres east, the road's from its start 300 m west, the footway's from its start 200 m west.
    let at = |part: &Option<Way>, from: f64, e: f64| {
        let (along, z) = place.profile(part);
        interp(e + from, &along, &z)
    };
    let alone = at(&run(&roads, &terrain, &[]).ways[0][0], 300.0, 0.0);
    let solved = run(&[roads.to_vec(), vec![path]].concat(), &terrain, &[]);
    let with = at(&solved.ways[0][0], 300.0, 0.0);
    assert!(alone > 485.0 + GROUND_M + 3.0 && (with - alone).abs() < 1.0, "{alone} {with}");
    // 10 m west of the bottom the terrain under the footway lies at 490 m. The kept curves, not the bed, part the
    // two by a little.
    let (beside, road) = (at(&solved.ways[3][0], 200.0, -10.0), at(&solved.ways[0][0], 300.0, -10.0));
    assert!((beside - road).abs() < 1.0 && beside > 494.0, "{beside} {road}");
}

#[test]
fn a_short_link_of_a_lower_class_does_not_move_its_roads() {
    // Two primary roads on the two levels of a terrace step of 2.4 m, and a residential link between
    // them, steeper than its class: its grade, its smoothness and its two ends give way.
    let place = engelberg();
    for gap in [4.5, 8.0, 9.5] {
        let terrain = place.terrain(move |_, n| 1000.0 + if n > gap / 2.0 { 2.4 } else { 0.0 });
        let lower = way("primary", place.line(&[(-100.0, 0.0), (0.0, 0.0), (100.0, 0.0)], Some(20.0)), plain);
        let upper = way("primary", place.line(&[(-100.0, gap), (0.0, gap), (100.0, gap)], Some(20.0)), plain);
        let link = way("residential", place.line(&[(0.0, 0.0), (0.0, gap)], None), plain);
        let solved = run(&[lower, upper, link], &terrain, &[]);
        assert!((height_at(&solved.ways[0][0], place.at(0.0, 0.0)) - 1000.0).abs() < 0.2, "gap {gap}");
        assert!((height_at(&solved.ways[1][0], place.at(0.0, gap)) - 1002.4).abs() < 0.2, "gap {gap}");
    }
}

#[test]
fn a_ford_lies_under_the_water_and_a_low_short_bridge_is_a_culvert() {
    let place = engelberg();
    let terrain = place.terrain(|e, n| {
        let gully = if (e - 115.0).abs() < 10.0 { 8.0 } else { 0.0 };
        if e > 251.0 && n > 60.0 {
            f64::NAN
        } else {
            1000.0 - gully
        }
    });
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let crossing = place.at(50.0, 0.0);
    let features = [
        way("track", line(&[(0.0, 0.0), (50.0, 0.0), (100.0, 0.0)]), plain),
        way("track", line(&[(30.0, 50.0), (36.0, 50.0)]), bridge),
        way("track", line(&[(100.0, 0.0), (130.0, 0.0)]), bridge),
        // A way tagged as a ford that crosses a stream between two of its vertices, 10 m along it.
        way("track", line(&[(60.0, 30.0), (66.0, 30.0), (74.0, 30.0), (84.0, 30.0)]), |f| f.ford = true),
        // A bridge that only roads in unknown terrain join to the known terrain.
        way("track", line(&[(200.0, 80.0), (250.0, 80.0)]), plain),
        way("track", line(&[(250.0, 80.0), (300.0, 80.0)]), plain),
        way("track", line(&[(320.0, 80.0), (350.0, 80.0)]), plain),
        way("track", line(&[(300.0, 80.0), (320.0, 80.0)]), bridge),
    ];
    // Water wider than a culvert's: a track's ford there stays a ford.
    let streams = [
        River {
            points: vec![place.at(50.0, -10.0), crossing, place.at(50.0, 10.0)],
            levels: vec![999.1, 999.0, 998.9],
            half: 2.0,
            cover: 1.0,
            lift: 1.5,
            untagged_culvert: false,
        },
        River {
            points: vec![place.at(70.0, 20.0), place.at(70.0, 40.0)],
            levels: vec![998.6, 998.4],
            half: 2.0,
            cover: 1.0,
            lift: 1.5,
            untagged_culvert: false,
        },
    ];
    let solved = run(&features, &terrain, &streams);
    assert!((height_at(&solved.ways[0][0], crossing) - (999.0 - FORD_M)).abs() < 0.01);
    let (along, z) = place.profile(&solved.ways[3][0]);
    assert!((interp(10.0, &along, &z) - (998.5 - FORD_M)).abs() < 0.01);
    assert_eq!(solved.culverts, BTreeSet::from([1]));
    // The bridge runs straight over the gully between its ends.
    let (along, z) = place.profile(&solved.ways[2][0]);
    let last = along.len() - 1;
    for i in 0..z.len() {
        assert!((z[i] - interp(along[i], &[along[0], along[last]], &[z[0], z[last]])).abs() < 0.05);
    }
    assert!(solved.ways[7][0].as_ref().unwrap().z.iter().all(|z| z.is_nan()));
}

#[test]
fn a_path_fords_water_at_a_shared_vertex_or_a_tagged_crossing_only_where_that_water_lies_near_the_terrain() {
    let place = engelberg();
    let terrain = place.terrain(|_, _| 1000.0);
    let crossing = place.at(50.0, 0.0);
    let path = way("path", place.line(&[(0.0, 0.0), (50.0, 0.0), (100.0, 0.0)], Some(10.0)), plain);
    // A path tagged as a ford that crosses the stream between two of its vertices, 10 m along it.
    let tagged =
        way("path", place.line(&[(40.0, 30.0), (46.0, 30.0), (54.0, 30.0), (60.0, 30.0)], None), |f| f.ford = true);
    // Water 20 m over the terrain, as a reservoir's level over its dry bed, is no ford: it would lift the path.
    for (depth, fords, height) in [(0.4, 2, 999.6 - FORD_M), (18.0, 0, 1000.0), (-20.0, 0, 1000.0)] {
        let stream = River {
            points: vec![place.at(50.0, -10.0), crossing, place.at(50.0, 40.0)],
            levels: vec![1000.0 - depth; 3],
            half: 0.5,
            cover: 1.0,
            lift: 1.5,
            untagged_culvert: true,
        };
        let solved = run(&[path.clone(), tagged.clone()], &terrain, &[stream]);
        assert_eq!(solved.metrics.fords, fords, "depth {depth}");
        assert!((height_at(&solved.ways[0][0], crossing) - height).abs() < 0.01, "depth {depth}");
        let (along, z) = place.profile(&solved.ways[1][0]);
        assert!((interp(10.0, &along, &z) - height).abs() < 0.01, "depth {depth}");
    }
}

#[test]
fn a_tunnel_that_ends_in_the_mountain_is_level_from_the_road_that_it_leaves() {
    let place = engelberg();
    let terrain = place.terrain(|e, _| 1000.0 + 0.3 * e.max(0.0));
    let features = [
        way("residential", place.line(&[(0.0, -300.0), (0.0, 300.0)], Some(20.0)), plain),
        way("footway", place.line(&[(0.0, 0.0), (400.0, 0.0)], Some(5.0)), tunnel),
    ];
    let (_, z) = place.profile(&run(&features, &terrain, &[]).ways[1][0]);
    assert!(z.iter().all(|h| (h - z[0]).abs() < 1e-3));
}

#[test]
fn a_tunnel_that_ends_in_the_mountain_does_not_tilt_under_a_path_by_its_portal() {
    // A path on the ground crosses 8 m from the portal, where the tunnel must lie under the portal's height
    // to pass under it. Held only by its portal, the straight tunnel would tilt down to its dead end.
    let place = engelberg();
    let terrain = place.terrain(|e, _| 1000.0 + 0.3 * e.max(0.0));
    let features = [
        way("residential", place.line(&[(0.0, -300.0), (0.0, 300.0)], Some(20.0)), plain),
        way("footway", place.line(&[(0.0, 0.0), (400.0, 0.0)], Some(5.0)), tunnel),
        way("path", place.line(&[(8.0, -47.0), (8.0, 53.0)], None), plain),
    ];
    let (_, z) = along_east(&place, &run(&features, &terrain, &[]).ways[1][0]);
    assert!((z[z.len() - 1] - z[0]).abs() < 0.5, "{} m at the dead end", z[z.len() - 1] - z[0]);
}

#[test]
fn a_way_on_the_ground_of_a_higher_layer_passes_over_and_one_indoors_stays_on_the_terrain() {
    let place = engelberg();
    let terrain = place.terrain(|_, _| 1000.0);
    let street = way("residential", place.line(&[(-100.0, 0.0), (100.0, 0.0)], Some(20.0)), plain);
    let over = |f: &mut Feature| (f.layer, f.layered) = (1, true);
    let indoor = |f: &mut Feature| (f.layer, f.layered, f.indoor) = (-1, true, true);
    for (edit, rise) in [(&over as &dyn Fn(&mut Feature), CLEAR_ROAD_M + DECK_PATH_M), (&indoor, 0.0)] {
        let corridor = way("footway", place.line(&[(5.0, -50.0), (5.0, 50.0)], None), edit);
        let solved = run(&[street.clone(), corridor], &terrain, &[]);
        let (ca, cz) = place.profile(&solved.ways[1][0]);
        let (sa, sz) = place.profile(&solved.ways[0][0]);
        let above = interp(50.0, &ca, &cz) - interp(105.0, &sa, &sz);
        assert_eq!(solved.metrics.passes, usize::from(rise > 0.0));
        assert_eq!(rules(&solved), [if rise > 0.0 { Rule::Met } else { Rule::Indoor }]);
        assert!(above >= rise - KEEP_M && above < rise + 0.5);
    }
}

#[test]
fn the_tracks_of_a_double_line_on_noisy_ground_lie_at_one_height() {
    let place = engelberg();
    let terrain = place.terrain(|e, n| 500.0 + 0.02 * e + 0.2 * (e / 7.0).sin() * n.signum());
    let features = [
        way("rail", place.line(&[(0.0, 2.0), (400.0, 2.0)], Some(10.0)), plain),
        way("rail", place.line(&[(0.0, -2.0), (400.0, -2.0)], Some(10.0)), plain),
    ];
    let solved = run(&features, &terrain, &[]);
    let ((na, nz), (sa, sz)) = (place.profile(&solved.ways[0][0]), place.profile(&solved.ways[1][0]));
    assert!(sa.iter().zip(&sz).all(|(&a, &z)| (interp(a, &na, &nz) - z).abs() < 0.01));
}

#[test]
fn a_road_whose_carriageway_overlaps_another_lies_at_its_height() {
    // A service road and a track 4.5 m apart on a slope across them: their carriageways overlap, and
    // the terrain under them differs by 0.45 m. A footway whose edge lies 2.5 m from the track's, past
    // BESIDE_GAP_M, keeps its own height.
    let place = engelberg();
    let terrain = place.terrain(|e, n| 500.0 + 0.02 * e + 0.1 * n);
    let narrow = |f: &mut Feature| f.half = 1.0;
    let features = [
        way("service", place.line(&[(0.0, 2.25), (300.0, 2.25)], Some(10.0)), plain),
        way("track", place.line(&[(0.0, -2.25), (300.0, -2.25)], Some(10.0)), plain),
        way("footway", place.line(&[(0.0, -8.75), (300.0, -8.75)], Some(10.0)), narrow),
    ];
    let solved = run(&features, &terrain, &[]);
    let [(na, nz), (sa, sz), (fa, fz)] = [0, 1, 2].map(|f| place.profile(&solved.ways[f][0]));
    // Without the rule they lie 0.45 m apart; the kept curves leave the solve by a few centimetres.
    assert!(sa.iter().zip(&sz).all(|(&a, &z)| (interp(a, &na, &nz) - z).abs() < 0.1));
    assert!(fa.iter().zip(&fz).all(|(&a, &z)| (interp(a, &sa, &sz) - z).abs() > 0.3));
}

#[test]
fn a_path_keeps_its_ground_near_an_opening_that_it_does_not_share_with_the_road() {
    // A footway on a shelf 5 m under a road, its edge 1.5 m from the road's: it leaves its own tunnel and
    // ends 10 m before the road's bridge. Within the reach of each opening, 40 m for a residential road,
    // it keeps its own ground; between them it lies on the road's bed.
    let place = engelberg();
    let terrain = place.terrain(|e, n| if (n - 5.0).abs() < 1.5 && e < 245.0 { 495.0 } else { 500.0 });
    let line = |corners: &[(f64, f64)]| place.line(corners, Some(10.0));
    let road = |f: &mut Feature| f.half = 2.5;
    let path = |f: &mut Feature| f.half = 1.0;
    let features = [
        way("residential", line(&[(-50.0, 0.0), (250.0, 0.0)]), road),
        way("residential", line(&[(250.0, 0.0), (270.0, 0.0)]), |f| (f.free, f.half) = (true, 2.5)),
        way("residential", line(&[(270.0, 0.0), (400.0, 0.0)]), road),
        way("footway", line(&[(-100.0, 5.0), (0.0, 5.0)]), |f| (f.free, f.tunnel, f.half) = (true, true, 1.0)),
        way("footway", line(&[(0.0, 5.0), (240.0, 5.0)]), path),
    ];
    let solved = run(&features, &terrain, &[]);
    let (along, z) = place.profile(&solved.ways[4][0]);
    for e in [20.0, 230.0] {
        assert!((interp(e, &along, &z) - 495.0).abs() < 0.3, "at {e} m east");
    }
    // The bed runs from the first vertex more than 40 m past the footway's portal to the last one more than
    // 40 m before the road's bridge.
    assert!((solved.metrics.bed_m - 150.0).abs() < 0.1);
}

#[test]
fn a_path_keeps_its_ground_by_its_own_portal_round_a_corner() {
    // A footway on a shelf 5 m under a road, its edge 1.5 m from the road's, ends at the portal of its own
    // tunnel. Nothing on the ground runs on from that end, so it is an opening at any angle of the tunnel.
    let place = engelberg();
    let terrain = place.terrain(|e, n| if (n - 5.0).abs() < 1.5 && e > -1.0 && e < 245.0 { 495.0 } else { 500.0 });
    let line = |corners: &[(f64, f64)]| place.line(corners, Some(10.0));
    for degrees in [0.0f64, 90.0] {
        let far = (-100.0 * degrees.to_radians().cos(), 5.0 + 100.0 * degrees.to_radians().sin());
        let features = [
            way("residential", line(&[(-150.0, 0.0), (400.0, 0.0)]), |f| f.half = 2.5),
            way("footway", line(&[far, (0.0, 5.0)]), |f| (f.free, f.tunnel, f.half) = (true, true, 1.0)),
            way("footway", line(&[(0.0, 5.0), (240.0, 5.0)]), |f| f.half = 1.0),
        ];
        let solved = run_solved(&features, &terrain);
        let (along, z) = place.profile(&solved.ways[2][0]);
        for e in [5.0, 20.0] {
            assert!((interp(e, &along, &z) - 495.0).abs() < 0.3, "tunnel at {degrees}°: at {e} m east");
        }
    }
}

#[test]
fn a_tunnel_or_a_bridge_that_leaves_at_a_split_does_not_part_a_bed() {
    // A footway 4 m beside a street, on a strip 1.5 m lower. At 100 m a subway leaves the footway square to
    // it, and a side street leaves the street there on a bridge. Neither runs on from the street or the
    // footway, so the bed is the same whether OSM splits the footway or the street there or not.
    let place = engelberg();
    let terrain = place.terrain(|_, n| if (n - 4.0).abs() < 1.0 { 498.5 } else { 500.0 });
    let line = |corners: &[(f64, f64)]| place.line(corners, Some(10.0));
    let (street, walk) = (|f: &mut Feature| f.half = 2.5, |f: &mut Feature| f.half = 1.0);
    let pieces = |split: bool, n: f64, west: f64, east: f64| -> Vec<Vec<[f64; 2]>> {
        if split {
            vec![line(&[(west, n), (100.0, n)]), line(&[(100.0, n), (east, n)])]
        } else {
            vec![line(&[(west, n), (100.0, n), (east, n)])]
        }
    };
    let mut beds = Vec::new();
    for (split_walk, split_street) in [(false, false), (true, false), (false, true)] {
        let mut features: Vec<Feature> =
            pieces(split_street, 0.0, -200.0, 400.0).into_iter().map(|p| way("residential", p, street)).collect();
        let first_walk = features.len();
        features.extend(pieces(split_walk, 4.0, -150.0, 350.0).into_iter().map(|p| way("footway", p, walk)));
        features.extend([
            way("footway", line(&[(100.0, 4.0), (100.0, 60.0)]), |f| (f.free, f.tunnel, f.half) = (true, true, 1.0)),
            way("footway", line(&[(100.0, 60.0), (100.0, 120.0)]), walk),
            way("residential", line(&[(100.0, 0.0), (100.0, -40.0)]), |f| (f.free, f.half) = (true, 2.5)),
            way("residential", line(&[(100.0, -40.0), (100.0, -100.0)]), street),
        ]);
        let solved = run(&features, &terrain, &[]);
        let [(ra, rz), (wa, wz)] = [0, first_walk].map(|f| along_east(&place, &solved.ways[f][0]));
        for e in [60.0, 80.0] {
            let off = interp(e, &wa, &wz) - interp(e, &ra, &rz);
            assert!(off.abs() < 0.05, "split footway {split_walk}, street {split_street}: {off:.2} m at {e} m");
        }
        beds.push(solved.metrics.bed_m);
    }
    assert!(beds.iter().all(|&b| (b - beds[0]).abs() < 0.5), "{beds:?}");
}

#[test]
fn a_sidewalk_that_merges_into_its_road_does_not_move_the_road() {
    // The sidewalk ends on the road at 100 m, and the road has a vertex 3 m on: no segment of the road holds
    // the junction that the road shares with the sidewalk, and the road keeps its own line.
    let place = engelberg();
    let terrain = place.terrain(|e, _| 500.0 + 0.1 * e);
    let corners = [(-200.0, 0.0), (100.0, 0.0), (103.0, 0.0), (400.0, 0.0)];
    let road = way("residential", place.line(&corners, Some(10.0)), |f| f.half = 2.5);
    let sidewalk =
        way("footway", place.line(&[(-100.0, 3.0), (90.0, 3.0), (100.0, 0.0)], Some(10.0)), |f| f.half = 1.0);
    let alone = run(std::slice::from_ref(&road), &terrain, &[]);
    let solved = run(&[road, sidewalk], &terrain, &[]);
    let [(ra, rz), (aa, az)] = [&solved.ways[0][0], &alone.ways[0][0]].map(|part| along_east(&place, part));
    assert!(ra.iter().zip(&rz).all(|(&e, &z)| (interp(e, &aa, &az) - z).abs() < 0.02));
    assert!(solved.metrics.bed_m > 150.0);
}

/// Metres east and the heights of the kept vertices of a solved way.
fn along_east(place: &Place, part: &Option<Way>) -> (Vec<f64>, Vec<f64>) {
    let way = part.as_ref().unwrap();
    way.points.iter().zip(&way.z).map(|(&p, &z)| (place.east_north(p).0, z)).unzip()
}

#[test]
fn a_path_beside_a_road_on_a_slope_lies_at_the_road_and_does_not_move_it() {
    // A footway with its line 4 m from a residential road, on a slope of 30 % across them: its own terrain
    // lies 1.2 m over the road's.
    let place = engelberg();
    let terrain = place.terrain(|e, n| 1000.0 + 0.05 * e + 0.3 * n);
    let road = way("residential", place.line(&[(-100.0, 0.0), (200.0, 0.0)], Some(10.0)), |f| f.half = 2.5);
    let footway = way("footway", place.line(&[(0.0, 4.0), (100.0, 4.0)], Some(10.0)), |f| f.half = 1.0);
    let alone = run(std::slice::from_ref(&road), &terrain, &[]);
    let solved = run(&[road, footway], &terrain, &[]);
    let [(ra, rz), (fa, fz), (aa, az)] =
        [&solved.ways[0][0], &solved.ways[1][0], &alone.ways[0][0]].map(|part| along_east(&place, part));
    assert!(fa.iter().zip(&fz).all(|(&e, &z)| (interp(e, &ra, &rz) - z).abs() < 0.01));
    assert!(ra.iter().zip(&rz).all(|(&e, &z)| (interp(e, &aa, &az) - z).abs() < 0.01));
    assert!(solved.ways[1][0].as_ref().unwrap().bed.iter().all(|&bed| bed));
    assert!((solved.metrics.bed_m - 100.0).abs() < 0.1 && solved.metrics.beds_apart == 0);
    // Both are level with each other along the bed (`Plan::level`): the footway, and the road beside it alone.
    let level = |f: usize| {
        let way = solved.ways[f][0].as_ref().unwrap();
        way.points.iter().zip(&way.plan).map(|(&p, plan)| (place.east_north(p).0, plan.level)).collect::<Vec<_>>()
    };
    assert!(level(1).iter().all(|&(_, level)| level));
    let road = level(0);
    assert!(road.iter().all(|&(e, level)| !level || (-10.0..=110.0).contains(&e)), "{road:?}");
    assert!(road.iter().any(|&(e, level)| level && e <= 0.0) && road.iter().any(|&(e, level)| level && e >= 99.0));
}

#[test]
fn a_street_across_a_bed_is_not_level_with_it() {
    // A side street crosses a road and the footway on a bed beside it, at a vertex of each: the bed's vertices there
    // are the road's and the footway's own, not the street's.
    let place = engelberg();
    let terrain = place.terrain(|e, n| 1000.0 + 0.05 * e + 0.3 * n);
    let road = way("residential", place.line(&[(-100.0, 0.0), (200.0, 0.0)], Some(10.0)), |f| f.half = 2.5);
    let footway = way("footway", place.line(&[(0.0, 4.0), (100.0, 4.0)], Some(10.0)), |f| f.half = 1.0);
    let street = way("residential", place.line(&[(50.0, -40.0), (50.0, 0.0), (50.0, 4.0), (50.0, 40.0)], None), |f| {
        f.half = 2.5
    });
    let solved = run(&[road, footway, street], &terrain, &[]);
    let way = solved.ways[2][0].as_ref().unwrap();
    assert!(way.plan.iter().all(|plan| !plan.level), "{:?}", way.plan.iter().map(|p| p.level).collect::<Vec<_>>());
    assert!(solved.ways[1][0].as_ref().unwrap().plan.iter().any(|plan| plan.level));
}

#[test]
fn a_path_that_leaves_a_road_climbs_as_a_ramp_to_its_own_terrain() {
    // The footway runs 4 m beside the road for 40 m, then turns 45° up the slope of 30 %.
    let place = engelberg();
    let height = |_: f64, n: f64| 1000.0 + 0.3 * n;
    let road = way("residential", place.line(&[(-100.0, 0.0), (200.0, 0.0)], Some(10.0)), |f| f.half = 2.5);
    let up = 60.0 / 2f64.sqrt();
    let line = place.line(&[(0.0, 4.0), (40.0, 4.0), (40.0 + up, 4.0 + up)], Some(2.0));
    let footway = way("footway", line, |f| f.half = 1.0);
    let solved = run(&[road, footway], &place.terrain(height), &[]);
    let (ra, rz) = along_east(&place, &solved.ways[0][0]);
    let way = solved.ways[1][0].as_ref().unwrap();
    for (&p, &z) in way.points.iter().zip(&way.z) {
        let (e, n) = place.east_north(p);
        if e <= 30.0 {
            assert!((z - interp(e, &ra, &rz)).abs() < APART_M, "{z} on the bed at {e} m east");
        }
        if (e - 40.0) * 2f64.sqrt() >= 30.0 {
            assert!((z - height(e, n)).abs() < 0.3, "{z} past the bed at {e} m east");
        }
    }
    // The terrain climbs 21 % along the leg: the ramp at most RAMP_GRADE more, not a step.
    let (along, z) = place.profile(&solved.ways[1][0]);
    let steepest = (1..z.len()).map(|k| (z[k] - z[k - 1]) / (along[k] - along[k - 1])).fold(0.0, f64::max);
    assert!(steepest <= 0.3 / 2f64.sqrt() + RAMP_GRADE + 0.02, "{steepest}");
}

#[test]
fn a_path_tunnel_beside_a_road_tunnel_lies_at_the_road_where_a_bed_on_the_ground_runs_into_it() {
    // An underpass under a street on flat ground: a road and a footway 4 m beside it, on the ground for
    // 40 m before and after. The footway's openings lie 6 m before the road's. By its own bore the footway
    // would lie 2.4 m over the road under the street.
    let place = bridges();
    let flat = place.terrain(|_, _| 500.0);
    let under = |f: &mut Feature| (f.free, f.tunnel, f.layer, f.layered, f.half) = (true, true, -1, true, 2.5);
    let line = |corners: &[(f64, f64)]| place.line(corners, Some(10.0));
    let features = [
        way("residential", line(&[(-40.0, 0.0), (0.0, 0.0)]), |f| f.half = 2.5),
        way("residential", line(&[(0.0, 0.0), (100.0, 0.0)]), under),
        way("residential", line(&[(100.0, 0.0), (140.0, 0.0)]), |f| f.half = 2.5),
        way("footway", line(&[(-46.0, 4.0), (-6.0, 4.0)]), |f| f.half = 1.0),
        way("footway", line(&[(-6.0, 4.0), (0.0, 4.0), (90.0, 4.0), (94.0, 4.0)]), |f| {
            under(f);
            f.half = 1.0;
        }),
        way("footway", line(&[(94.0, 4.0), (134.0, 4.0)]), |f| f.half = 1.0),
        way("residential", place.line(&[(55.0, -100.0), (55.0, 100.0)], None), plain),
    ];
    let solved = run(&features, &flat, &[]);
    let [(ra, rz), (fa, fz)] = [1, 4].map(|f| along_east(&place, &solved.ways[f][0]));
    let pairs: Vec<(f64, f64)> = (ra.iter().zip(&rz))
        .filter_map(|(&e, &z)| Some((z, fz[fa.iter().position(|&f| (f - e).abs() < 0.05)?])))
        .collect();
    assert!(pairs.len() >= 10);
    assert!(pairs.iter().all(|(road, foot)| (road - foot).abs() < 0.01), "{pairs:?}");
    assert!(interp(55.0, &ra, &rz) <= 500.0 - BORE_M - COVER_M + 0.01);
}

#[test]
fn a_bed_of_two_ways_beside_each_other_keeps_its_bits() {
    let place = engelberg();
    // A footway 3 m beside a road on a slope across them: their carriageways overlap, and the solve levels them.
    let slope = place.terrain(|e, n| 1000.0 + 0.02 * e + 0.05 * n);
    let features = [
        way("residential", place.line(&[(-100.0, 0.0), (300.0, 0.0)], Some(10.0)), |f| f.half = 2.5),
        way("footway", place.line(&[(0.0, 3.0), (200.0, 3.0)], Some(10.0)), |f| f.half = 1.0),
    ];
    let solved = run(&features, &slope, &[]);
    for way in [0, 1].map(|f| solved.ways[f][0].as_ref().unwrap()) {
        assert!(way.plan.windows(2).any(|p| p[0].level && p[1].level));
    }
    assert!(solved.metrics.bed_m > 0.0);
    assert_eq!(solved.metrics.beside_apart, 0);
}

#[test]
fn ways_at_two_levels_side_by_side_lie_on_no_bed() {
    let place = engelberg();
    // A footway on an embankment that climbs 10 % beside a level road: the trend parts them.
    let embankment = place.terrain(|e, n| 1000.0 + if n > 2.0 { 0.1 * e.clamp(0.0, 200.0) } else { 0.0 });
    let features = [
        way("residential", place.line(&[(-100.0, 0.0), (300.0, 0.0)], Some(10.0)), |f| f.half = 2.5),
        way("footway", place.line(&[(0.0, 4.0), (200.0, 4.0)], Some(10.0)), |f| f.half = 1.0),
    ];
    let solved = run(&features, &embankment, &[]);
    let (fa, fz) = along_east(&place, &solved.ways[1][0]);
    assert!((interp(150.0, &fa, &fz) - 1015.0).abs() < 0.3);
    assert_eq!(solved.metrics.bed_m, 0.0);
    // Only the matched road can override the cliff trend.
    let mut galleries = features;
    galleries[0].gallery_bed = Some((0, 0));
    galleries[1].gallery_bed = Some((2, 0));
    assert_eq!(run(&galleries, &embankment, &[]).metrics.bed_m, 0.0);
    galleries[1].gallery_bed = galleries[0].gallery_bed;
    assert!(run(&galleries, &embankment, &[]).metrics.bed_m > 150.0);
    // Two primaries with overlapping carriageways, one 6 m over the other behind a wall, run on into two
    // tunnels: the test across parts them on the ground, and the tunnels have no bed to continue.
    let wall = place.terrain(|_, n| if n > 0.0 { 1006.0 } else { 1000.0 });
    let road = |n: f64, from: f64, to: f64, edit: fn(&mut Feature)| {
        way("primary", place.line(&[(from, n), (to, n)], Some(10.0)), edit)
    };
    let mut features = Vec::new();
    for n in [2.5, -2.5] {
        features.extend([road(n, -200.0, 0.0, plain), road(n, 0.0, 300.0, tunnel), road(n, 300.0, 500.0, plain)]);
    }
    let solved = run(&features, &wall, &[]);
    for (upper, e) in [(0, -100.0), (1, 150.0), (2, 400.0)] {
        let [(ua, uz), (la, lz)] = [upper, upper + 3].map(|f| along_east(&place, &solved.ways[f][0]));
        assert!((interp(e, &ua, &uz) - interp(e, &la, &lz) - 6.0).abs() < 0.3, "at {e} m east");
    }
    assert_eq!(solved.metrics.bed_m, 0.0);
    // A track that climbs 8 m in 300 m beside a kilometre of level track, 4 m apart: the level part is a
    // bed, and the ramp leaves it where the terrain under it lies BESIDE_RISE_M over the level track's.
    let ramp = place.terrain(|e, n| 500.0 + if n > 2.0 { 8.0 * ((e - 50.0) / 300.0).clamp(0.0, 1.0) } else { 0.0 });
    let features = [
        way("rail", place.line(&[(-700.0, 0.0), (400.0, 0.0)], Some(10.0)), plain),
        way("rail", place.line(&[(-700.0, 4.0), (400.0, 4.0)], Some(10.0)), plain),
    ];
    let solved = run(&features, &ramp, &[]);
    let [(la, lz), (ra, rz)] = [0, 1].map(|f| along_east(&place, &solved.ways[f][0]));
    assert!((interp(-300.0, &ra, &rz) - interp(-300.0, &la, &lz)).abs() < 0.01);
    assert!(interp(380.0, &ra, &rz) > 507.5);
}

#[test]
fn a_road_bridge_clears_the_track_under_it() {
    let place = engelberg();
    let terrain = place.terrain(|_, _| 500.0);
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("rail", place.line(&[(-300.0, 0.0), (300.0, 0.0)], Some(10.0)), plain),
        way("tertiary", line(&[(0.0, -150.0), (0.0, -30.0)]), plain),
        way("tertiary", line(&[(0.0, -30.0), (0.0, 30.0)]), bridge),
        way("tertiary", line(&[(0.0, 30.0), (0.0, 150.0)]), plain),
    ];
    let solved = run(&features, &terrain, &[]);
    assert_eq!(solved.metrics.clearances_low_over_1cm, 0);
    let (along, z) = place.profile(&solved.ways[2][0]);
    let (ra, rz) = place.profile(&solved.ways[0][0]);
    assert!(interp(30.0, &along, &z) - interp(300.0, &ra, &rz) >= CLEAR_RAIL_M + DECK_M - 0.01);
}

/// Metres east and north of a point at about 46.7° N.
fn bridges() -> Place {
    let y0 = 0.3218;
    Place { x0: 0.53, y0, unit: 1.0 / metres(y0) }
}

fn flat(_: f64, _: f64) -> f64 {
    500.0
}

#[test]
fn a_road_over_a_culvert_holds_its_cover_a_path_keeps_its_height_and_no_cover_lifts_too_far() {
    let place = engelberg();
    let features = [
        way("residential", place.line(&[(-100.0, 0.0), (100.0, 0.0)], Some(20.0)), plain),
        way("footway", place.line(&[(-100.0, 200.0), (100.0, 200.0)], Some(20.0)), plain),
        way("residential", place.line(&[(-100.0, 400.0), (100.0, 400.0)], Some(20.0)), plain),
        way("residential", place.line(&[(-100.0, 600.0), (100.0, 600.0)], Some(20.0)), plain),
    ];
    // Each culvert part falls by 0.2 m: 499.7 m under the way, but 503.7 m, over the terrain, under the
    // third. The last asks a cover of 2 m: a lift of 1.7 m, past the most of 1.5 m.
    let culvert = |north: f64| River {
        points: vec![place.at(0.0, north - 5.0), place.at(0.0, north + 5.0)],
        levels: if north > 300.0 { vec![503.8, 503.6] } else { vec![499.8, 499.6] },
        half: 0.5,
        cover: 1.0,
        lift: 1.5,
        untagged_culvert: true,
    };
    let culverts = [culvert(0.0), culvert(200.0), culvert(400.0), River { cover: 2.0, ..culvert(600.0) }];
    let refs: Vec<&Feature> = features.iter().collect();
    let near = Near { culverts: culverts.iter().collect(), ..Default::default() };
    let solved = solve(&refs, &flat, &near, &table().1, None);
    let at_culvert = |f: usize| {
        let (along, z) = place.profile(&solved.ways[f][0]);
        interp(100.0, &along, &z)
    };
    assert!(at_culvert(0) > 499.7 + 1.0 - 0.01, "{}", at_culvert(0));
    assert!((at_culvert(1) - 500.0).abs() < 0.01, "{}", at_culvert(1));
    assert!((at_culvert(2) - 500.0).abs() < 0.01, "{}", at_culvert(2));
    assert!((at_culvert(3) - 500.0).abs() < 0.01, "{}", at_culvert(3));
    assert_eq!((solved.metrics.covers, solved.metrics.covers_lifted), (1, 1));
}

#[test]
fn a_culvert_bridge_of_a_road_clears_its_water() {
    let place = engelberg();
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("residential", line(&[(-100.0, 0.0), (0.0, 0.0)]), plain),
        way("residential", line(&[(0.0, 0.0), (6.0, 0.0)]), bridge),
        way("residential", line(&[(6.0, 0.0), (100.0, 0.0)]), plain),
    ];
    let stream = River {
        points: vec![place.at(3.0, -50.0), place.at(3.0, 50.0)],
        levels: vec![499.7, 499.7],
        half: 0.5,
        cover: 1.0,
        lift: 1.5,
        untagged_culvert: true,
    };
    let solved = run(&features, &flat, &[stream]);
    assert_eq!(solved.culverts, BTreeSet::from([1]));
    let (along, z) = place.profile(&solved.ways[1][0]);
    assert!(interp(3.0, &along, &z) >= 499.7 + CLEAR_WATER_M + DECK_M - KEEP_M, "{z:?}");
    assert_eq!((rules(&solved), solved.metrics.covers), (vec![Rule::Met], 0));
}

#[test]
fn a_deck_rises_over_the_water_and_the_road_that_it_crosses() {
    let place = bridges();
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("residential", line(&[(-100.0, 0.0), (0.0, 0.0)]), plain),
        way("residential", line(&[(0.0, 0.0), (60.0, 0.0)]), bridge),
        way("residential", line(&[(60.0, 0.0), (160.0, 0.0)]), plain),
        way("tertiary", line(&[(45.0, -80.0), (45.0, 80.0)]), plain),
    ];
    let river = River {
        points: vec![place.at(20.0, -100.0), place.at(20.0, 100.0)],
        levels: vec![499.0, 499.0],
        half: 1.0,
        cover: 1.0,
        lift: 1.5,
        untagged_culvert: true,
    };
    let solved = run(&features, &flat, &[river]);
    // The water has one row, the road one at its middle and at each edge.
    assert_eq!((solved.metrics.clearances, solved.metrics.clearances_low_over_1cm), (1 + 3, 0));
    let (along, z) = place.profile(&solved.ways[1][0]);
    assert!(interp(20.0, &along, &z) >= 499.0 + CLEAR_WATER_M + DECK_M - KEEP_M);
    let (below_along, below_z) = place.profile(&solved.ways[3][0]);
    // The row holds the deck and the road at the crossing; the tiles keep their curves within KEEP_M of it.
    let below = interp(80.0, &below_along, &below_z);
    assert!(interp(45.0, &along, &z) - below >= CLEAR_ROAD_M + DECK_M - 2.0 * KEEP_M);
}

#[test]
fn a_steep_deck_clears_both_edges_of_the_road_under_it_but_not_an_edge_that_it_comes_down_beside() {
    let place = bridges();
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let terrain = place.terrain(|e, _| 500.0 + 0.15 * e);
    let features = |end: f64| {
        [
            way("residential", line(&[(-150.0, 0.0), (-40.0, 0.0)]), plain),
            way("residential", line(&[(-40.0, 0.0), (end, 0.0)]), bridge),
            way("residential", line(&[(end, 0.0), (150.0, 0.0)]), plain),
            way("residential", place.line(&[(0.0, -80.0), (0.0, 80.0)], Some(10.0)), plain),
        ]
    };
    let solved = run_solved(&features(40.0), &terrain);
    let [(da, dz), (ra, rz)] = [1, 3].map(|f| place.profile(&solved.ways[f][0]));
    for edge in [37.0, 43.0] {
        assert!(interp(edge, &da, &dz) - interp(80.0, &ra, &rz) >= CLEAR_ROAD_M + DECK_M - 0.02);
    }
    assert_eq!(solved.metrics.clearances, 3);
    // A bridge that ends 6.5 m past the road, on the terrain, has no row at the edge on that side.
    let mut short = features(6.5).to_vec();
    short.remove(2);
    assert_eq!(run(&short, &terrain, &[]).metrics.clearances, 2);
}

#[test]
fn a_deck_clears_a_lake_from_shore_to_shore() {
    let place = bridges();
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("residential", line(&[(-100.0, 0.0), (0.0, 0.0)]), plain),
        way("residential", line(&[(0.0, 0.0), (60.0, 0.0)]), bridge),
        way("residential", line(&[(60.0, 0.0), (160.0, 0.0)]), plain),
    ];
    let lake = Lake { rings: vec![line(&[(5.0, -50.0), (55.0, -50.0), (55.0, 50.0), (5.0, 50.0)])], level: 499.7 };
    let refs: Vec<&Feature> = features.iter().collect();
    let near = Near { lakes: vec![&lake], ..Default::default() };
    let (along, z) = place.profile(&solve(&refs, &flat, &near, &table().1, None).ways[1][0]);
    for at in [5.0, 30.0, 55.0] {
        assert!(interp(at, &along, &z) >= 499.7 + CLEAR_WATER_M + DECK_M - KEEP_M, "{z:?}");
    }
}

#[test]
fn a_stream_by_the_end_of_a_footbridge_neither_levers_it_up_nor_lifts_it_off_the_path_that_it_leaves() {
    let place = bridges();
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let path = |points, edit: fn(&mut Feature)| {
        way("footway", points, |f| {
            f.half = 1.0;
            edit(f);
        })
    };
    let least = 500.0 + CLEAR_WATER_M + DECK_PATH_M;
    let river = River {
        points: vec![place.at(1.0, -50.0), place.at(1.0, 50.0)],
        levels: vec![500.0, 500.0],
        half: 1.0,
        cover: 1.0,
        lift: 1.5,
        untagged_culvert: true,
    };
    let features = [path(line(&[(-50.0, 0.0), (0.0, 0.0)]), plain), path(line(&[(0.0, 0.0), (9.0, 0.0)]), bridge)];
    let solved = run(&features, &flat, &[river]);
    // The deck clears the stream, and its free end stands on the terrain.
    let (along, z) = place.profile(&solved.ways[1][0]);
    assert!(interp(1.0, &along, &z) >= least - 0.01);
    assert!(z.iter().copied().fold(f64::MIN, f64::max) < least + 0.5);
    assert!(interp(9.0, &along, &z) < 501.0);
    // As a side of a path, the bridge lands on it: 0.8 m on it cannot climb the clearance.
    let river = River {
        points: vec![place.at(-50.0, 0.8), place.at(50.0, 0.8)],
        levels: vec![500.0, 500.0],
        half: 1.0,
        cover: 1.0,
        lift: 1.5,
        untagged_culvert: true,
    };
    let features = [path(line(&[(-50.0, 0.0), (50.0, 0.0)]), plain), path(line(&[(0.0, 0.0), (0.0, 9.0)]), bridge)];
    let solved = run(&features, &flat, &[river]);
    assert!(solved.ways[1][0].as_ref().unwrap().z.iter().all(|&z| z < 500.05));
    assert_eq!(rules(&solved), [Rule::Landed, Rule::Tip]);
    // A bridge whose end lies on a road, within its half-width, meets it and does not pass over it.
    let road = way("residential", line(&[(0.5, -50.0), (0.5, 50.0)]), plain);
    let features =
        [path(line(&[(-50.0, 0.0), (0.0, 0.0)]), plain), path(line(&[(0.0, 0.0), (9.0, 0.0)]), bridge), road];
    let solved = run(&features, &flat, &[]);
    assert_eq!((solved.metrics.clearances, rules(&solved)), (0, vec![Rule::Tip]));
}

#[test]
fn a_short_bridge_over_a_ditch_clears_its_water_and_one_on_the_ground_is_a_culvert() {
    let place = bridges();
    let terrain = place.terrain(|e, n| if e.abs() < 2.0 && n < 25.0 { 498.0 } else { 500.0 });
    let mut features = Vec::new();
    for north in [0.0, 50.0] {
        for (ends, edit) in [((-100.0, -3.0), plain as fn(&mut Feature)), ((-3.0, 3.0), bridge), ((3.0, 100.0), plain)]
        {
            features.push(way("track", place.line(&[(ends.0, north), (ends.1, north)], None), edit));
        }
    }
    let rivers: Vec<River> = [(0.0, 498.2), (50.0, 499.9)]
        .iter()
        .map(|&(north, level)| River {
            points: vec![place.at(0.0, north - 20.0), place.at(0.0, north + 20.0)],
            levels: vec![level, level],
            half: 1.0,
            cover: 1.0,
            lift: 1.5,
            untagged_culvert: true,
        })
        .collect();
    let solved = run(&features, &terrain, &rivers);
    assert_eq!(solved.culverts, BTreeSet::from([4]));
    assert_eq!(rules(&solved), [Rule::Met, Rule::Met]);
    let (along, z) = place.profile(&solved.ways[1][0]);
    assert!(interp(3.0, &along, &z) >= 498.2 + CLEAR_WATER_M + DECK_M - KEEP_M);
}

#[test]
fn a_short_bridge_on_the_ground_rises_over_a_path_and_is_a_culvert_where_it_lands_on_one() {
    // A stream and a path pass under a bridge of 6 m that lies on the terrain.
    let place = bridges();
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let stream = River {
        points: vec![place.at(1.5, -20.0), place.at(1.5, 20.0)],
        levels: vec![499.9, 499.9],
        half: 0.5,
        cover: 1.0,
        lift: 1.5,
        untagged_culvert: true,
    };
    let path = |east: f64| way("path", line(&[(east, -60.0), (east, 60.0)]), |f| (f.half, f.outer) = (0.5, 0.5));
    let mut features = vec![
        way("track", line(&[(-100.0, 0.0), (0.0, 0.0)]), plain),
        way("track", line(&[(0.0, 0.0), (6.0, 0.0)]), bridge),
        path(4.0),
        way("track", line(&[(6.0, 0.0), (100.0, 0.0)]), plain),
    ];
    let over = run(&features, &flat, std::slice::from_ref(&stream));
    assert_eq!((rules(&over), over.culverts.len()), (vec![Rule::Met, Rule::Met], 0));
    // A bridge that ends on the path has no rule there.
    features.truncate(2);
    features.push(path(5.7));
    let on = run(&features, &flat, &[stream]);
    assert_eq!((rules(&on), on.culverts), (vec![Rule::Met, Rule::Tip], BTreeSet::from([1])));
}

#[test]
fn a_deck_over_a_sidewalk_keeps_the_road_clear_at_its_free_end() {
    let place = bridges();
    let line = |points: &[(f64, f64)]| place.line(points, None);
    let mut ways = vec![
        way("service", line(&[(-80.0, 0.0), (-6.0, 0.0)]), plain),
        way("service", line(&[(-6.0, 0.0), (3.5, 0.0)]), bridge),
        way("residential", line(&[(0.0, -75.0), (0.0, 75.0)]), |f| f.outer = 4.0),
        way("footway", line(&[(-4.0, -75.0), (-4.0, 75.0)]), |f| (f.half, f.outer) = (1.0, 1.0)),
    ];
    let solved = run(&ways, &flat, &[]);
    assert_eq!(rules(&solved), [Rule::Met, Rule::Met]);
    let (along, deck) = place.profile(&solved.ways[1][0]);
    for (i, at, clear) in [(2, 6.0, CLEAR_ROAD_M), (3, 2.0, CLEAR_PATH_M)] {
        let (north, below) = place.profile(&solved.ways[i][0]);
        let room = interp(at, &along, &deck) - interp(75.0, &north, &below);
        assert!(room >= clear + DECK_M - KEEP_M, "{room}");
    }
    // A real junction at the end still holds the landing.
    ways.push(way("service", line(&[(3.5, 0.0), (3.5, 50.0)]), plain));
    assert!(rules(&run(&ways, &flat, &[])).contains(&Rule::Tip));
}

#[test]
fn a_deck_that_leaves_a_bed_names_the_rules_that_the_bed_drops() {
    // Two decks 5 m apart for 70 m, of which the second one then turns away, over a footway every 5 m.
    let place = bridges();
    let road = |corners: &[(f64, f64)], edit: fn(&mut Feature)| way("primary", place.line(corners, Some(10.0)), edit);
    let mut features = vec![
        road(&[(0.0, 0.0), (140.0, 0.0)], bridge),
        road(&[(0.0, 5.0), (70.0, 5.0), (140.0, 45.0)], bridge),
        road(&[(-100.0, 0.0), (0.0, 0.0)], plain),
        road(&[(-100.0, 5.0), (0.0, 5.0)], plain),
    ];
    for k in 0..24 {
        let east = 12.5 + 5.0 * f64::from(k);
        features.push(way("footway", place.line(&[(east, -60.0), (east, 60.0)], None), |f| f.half = 1.0));
    }
    let solved = run(&features, &flat, &[]);
    let of = |deck: usize| {
        let mut found: Vec<_> = solved.crossings.iter().filter(|c| c.upper == On::Way(deck)).collect();
        found.sort_by(|a, b| a.place[0].total_cmp(&b.place[0]));
        let mut rules: Vec<Rule> = found.iter().map(|c| c.rule).collect();
        rules.dedup();
        rules
    };
    assert_eq!((of(0), of(1)), (vec![Rule::Met], vec![Rule::Met, Rule::BedEnd, Rule::Met]));
}

#[test]
fn each_of_two_decks_on_one_bed_clears_the_road_under_it() {
    // Two decks 5 m apart over one road that climbs 12 % under them: the second one lies at the height of the first,
    // and the road lies higher under it.
    let place = bridges();
    let terrain = place.terrain(|e, n| if (e - 43.0).abs() < 25.0 { 500.0 + 0.12 * n } else { 500.0 });
    let mut features = vec![way("residential", place.line(&[(43.0, -83.0), (43.0, 87.0)], Some(10.0)), plain)];
    for north in [0.0, 5.0] {
        let road = |from: f64, to: f64, edit: fn(&mut Feature)| {
            way("primary", place.line(&[(from, north), (to, north)], Some(10.0)), edit)
        };
        features.extend([road(-100.0, 0.0, plain), road(0.0, 90.0, bridge), road(90.0, 190.0, plain)]);
    }
    let solved = run_solved(&features, &terrain);
    let decks = [2, 5].map(|f| {
        let (e, z) = along_east(&place, &solved.ways[f][0]);
        interp(43.0, &e, &z)
    });
    let road = solved.ways[0][0].as_ref().unwrap();
    let (n, z): (Vec<f64>, Vec<f64>) =
        road.points.iter().zip(&road.z).map(|(&p, &z)| (place.east_north(p).1, z)).unzip();
    let rooms = [decks[0] - interp(0.0, &n, &z), decks[1] - interp(5.0, &n, &z)];
    assert!((decks[0] - decks[1]).abs() < APART_M && rooms[1] < rooms[0], "{decks:?} {rooms:?}");
    assert!(rooms.iter().all(|&room| room >= CLEAR_ROAD_M + DECK_M - 0.02), "{rooms:?}");
}

#[test]
fn two_tunnels_two_bridges_of_one_structure_and_water_without_a_level_cross_with_no_rule() {
    let place = bridges();
    let line = |corners: &[(f64, f64)]| place.line(corners, Some(20.0));
    let bore = |layer: i64| move |f: &mut Feature| (f.free, f.tunnel, f.layer, f.layered) = (true, true, layer, true);
    let tunnels = [
        way("primary", line(&[(-85.0, 0.0), (95.0, 0.0)]), bore(-2)),
        way("primary", line(&[(0.0, -85.0), (0.0, 95.0)]), bore(-1)),
    ];
    let solved = run(&tunnels, &flat, &[]);
    assert_eq!((rules(&solved), solved.crossings[0].upper), (vec![Rule::Tunnels], On::Way(1)));
    let spiral = [
        way("footway", line(&[(0.0, 0.0), (60.0, 0.0), (60.0, 60.0)]), bridge),
        way("footway", line(&[(60.0, 60.0), (25.0, 60.0), (25.0, -30.0)]), bridge),
    ];
    assert_eq!(rules(&run(&spiral, &flat, &[])), [Rule::Structure]);
    let river = |level: f64| River {
        points: [-50.0, 0.0, 50.0].map(|north| place.at(0.0, north)).to_vec(),
        levels: vec![level; 3],
        half: 1.0,
        cover: 1.0,
        lift: 1.5,
        untagged_culvert: true,
    };
    let deck = [way("residential", line(&[(-40.0, 0.0), (40.0, 0.0)]), bridge)];
    assert_eq!(rules(&run(&deck, &flat, &[river(f64::NAN)])), [Rule::WaterLevel]);
    // A vertex of both lines has a row for each pair of their segments, and is one crossing.
    let solved = run(&deck, &flat, &[river(499.0)]);
    assert_eq!((solved.metrics.clearances, rules(&solved)), (4, vec![Rule::Met]));
}

#[test]
fn only_the_lower_of_independent_layered_tunnels_dips_between_its_portals() {
    let place = bridges();
    let terrain = place.terrain(|e, n| 500.0 + (200.0 - 0.5 * e.abs().max(n.abs())).max(0.0));
    let line = |a, b| place.line(&[a, b], Some(32.0));
    let bore = |layer| move |f: &mut Feature| (f.free, f.tunnel, f.layer, f.layered) = (true, true, layer, true);
    let mut ways = vec![
        way("narrow_gauge", line((-600.0, 0.0), (-400.0, 0.0)), plain),
        way("narrow_gauge", line((-400.0, 0.0), (400.0, 0.0)), bore(-3)),
        way("narrow_gauge", line((400.0, 0.0), (600.0, 0.0)), plain),
        way("trunk_link", line((0.0, -600.0), (0.0, -400.0)), plain),
        way("trunk_link", line((0.0, -400.0), (0.0, 400.0)), bore(-1)),
        way("trunk_link", line((0.0, 400.0), (0.0, 600.0)), plain),
    ];
    let solved = run(&ways, &terrain, &[]);
    assert_eq!(rules(&solved), [Rule::Met]);
    let [lower, upper] = [1, 4].map(|i| {
        let (along, z) = place.profile(&solved.ways[i][0]);
        for portal in [z[0], z[z.len() - 1]] {
            assert!((portal - 500.0).abs() < 1.0, "{i} {portal}");
        }
        interp(400.0, &along, &z)
    });
    assert!((upper - 500.0).abs() < KEEP_M);
    assert!((upper - lower - BORE_RAIL_M - COVER_M).abs() < KEEP_M);
    assert!(solved.underpasses.is_empty());

    (ways[4].layered, ways[4].layer) = (false, 0);
    assert_eq!(rules(&run(&ways, &terrain, &[])), [Rule::Tunnels]);
    ways[4].layered = true;
    ways[4].layer = -3;
    assert_eq!(rules(&run(&ways, &terrain, &[])), [Rule::Tunnels]);
    ways[4].layer = -1;
    ways.push(way("service", line((-400.0, 0.0), (0.0, 400.0)), tunnel));
    assert_eq!(rules(&run(&ways, &terrain, &[])), [Rule::Tunnels]);
    ways.pop();
    ways[1] = way("service", line((-400.0, 0.0), (400.0, 0.0)), bore(-3));
    assert_eq!(rules(&run(&ways, &terrain, &[])), [Rule::Tunnels]);
    ways[0] = way("narrow_gauge", line((-600.0, 0.0), (-40.0, 0.0)), plain);
    ways[1] = way("narrow_gauge", line((-40.0, 0.0), (400.0, 0.0)), bore(-3));
    assert_eq!(rules(&run(&ways, &flat, &[])), [Rule::Tunnels]);
}

#[test]
fn of_two_bridges_at_one_layer_the_better_class_passes_over_and_moves_less() {
    let place = bridges();
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let layered = |f: &mut Feature| (f.free, f.layer, f.layered) = (true, 1, true);
    let features = [
        way("motorway", line(&[(-200.0, 0.0), (-50.0, 0.0)]), plain),
        way("motorway", line(&[(-50.0, 0.0), (50.0, 0.0)]), layered),
        way("motorway", line(&[(50.0, 0.0), (200.0, 0.0)]), plain),
        way("service", line(&[(0.0, -200.0), (0.0, -30.0)]), plain),
        way("service", line(&[(0.0, -30.0), (0.0, 30.0)]), layered),
        way("service", line(&[(0.0, 30.0), (0.0, 200.0)]), plain),
    ];
    let solved = run(&features, &flat, &[]);
    let (oa, oz) = place.profile(&solved.ways[1][0]);
    let (ua, uz) = place.profile(&solved.ways[4][0]);
    let (over, under) = (interp(50.0, &oa, &oz), interp(30.0, &ua, &uz));
    assert!(over - under >= CLEAR_ROAD_M + DECK_M - KEEP_M);
    assert!((over - 500.0).abs() < (under - 500.0).abs());
    assert_eq!((solved.metrics.passes, solved.metrics.passes_low_over_1cm), (3, 0));
}

#[test]
fn a_long_tunnel_runs_straight_between_its_portals_and_a_shaft_does_not_lift_it() {
    let place = bridges();
    let terrain = place.terrain(|e, _| if e.abs() < 2995.0 { 2500.0 } else { 1000.0 });
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("primary", line(&[(-3200.0, 0.0), (-3000.0, 0.0)]), plain),
        way("primary", line(&[(-3000.0, 0.0), (-1000.0, 0.0), (0.0, 0.0)]), tunnel),
        way("primary", line(&[(0.0, 0.0), (3000.0, 0.0)]), tunnel),
        way("primary", line(&[(3000.0, 0.0), (3200.0, 0.0)]), plain),
        way("service", line(&[(-1000.0, 0.0), (-1000.0, 300.0)]), tunnel),
        way("service", line(&[(-1000.0, 300.0), (-1000.0, 500.0)]), plain),
    ];
    let solved = run(&features, &terrain, &[]);
    let vertices: Vec<(f64, f64)> = [1, 2]
        .iter()
        .flat_map(|&f| {
            let way = solved.ways[f][0].as_ref().unwrap();
            way.points.iter().zip(&way.z).map(|(&p, &z)| (place.east_north(p).0, z)).collect::<Vec<_>>()
        })
        .collect();
    // The straight line weighs less than the ground (`BORE`): the shaft moves it by a centimetre or two.
    let (first, last) = (vertices[0].1, vertices[vertices.len() - 1].1);
    for &(e, z) in &vertices {
        assert!((z - interp(e, &[-3000.0, 3000.0], &[first, last])).abs() < 0.02);
    }
    assert!(vertices.iter().all(|&(_, z)| z < 1001.0));
}

#[test]
fn a_short_underpass_is_level_under_the_two_tracks_over_it() {
    let place = bridges();
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("footway", line(&[(-100.0, 0.0), (0.0, 0.0)]), plain),
        way("footway", line(&[(0.0, 0.0), (40.0, 0.0)]), tunnel),
        way("footway", line(&[(40.0, 0.0), (140.0, 0.0)]), plain),
        way("rail", line(&[(8.0, -200.0), (8.0, 200.0)]), plain),
        way("rail", line(&[(32.0, -200.0), (32.0, 200.0)]), plain),
    ];
    let (_, z) = place.profile(&run(&features, &flat, &[]).ways[1][0]);
    let [low, high] = z.iter().fold([f64::MAX, f64::MIN], |[l, h], &z| [l.min(z), h.max(z)]);
    assert!(high - low < 0.5, "{low} {high}");
}

#[test]
fn a_bridge_between_two_heights_keeps_the_grade_of_its_class() {
    // The ground rises 14 m under a bridge of 100 m, where a motorway climbs 6 m: the ground gives way at both ends.
    let place = bridges();
    let terrain = place.terrain(|e, _| if e < 50.0 { 500.0 } else { 514.0 });
    let line = |corners: &[(f64, f64)]| place.line(corners, Some(10.0));
    let features = [
        way("motorway", line(&[(-400.0, 0.0), (0.0, 0.0)]), plain),
        way("motorway", line(&[(0.0, 0.0), (100.0, 0.0)]), bridge),
        way("motorway", line(&[(100.0, 0.0), (500.0, 0.0)]), plain),
    ];
    let (along, z) = place.profile(&run(&features, &terrain, &[]).ways[1][0]);
    let steepest = (1..z.len()).map(|k| ((z[k] - z[k - 1]) / (along[k] - along[k - 1])).abs()).fold(0.0, f64::max);
    assert!(steepest <= 0.065, "{steepest}");
}

#[test]
fn a_way_over_one_end_of_a_long_tunnel_does_not_move_its_other_end() {
    // The east end of the tunnel meets a bridge, so the ground does not hold it. The street crosses 60 m inside the
    // west portal.
    let place = bridges();
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let street = way("residential", line(&[(60.0, -200.0), (60.0, 200.0)]), plain);
    let main = [
        way("motorway", line(&[(-300.0, 0.0), (0.0, 0.0)]), plain),
        way("motorway", line(&[(0.0, 0.0), (1500.0, 0.0)]), tunnel),
        way("motorway", line(&[(1500.0, 0.0), (1600.0, 0.0)]), bridge),
        way("motorway", line(&[(1600.0, 0.0), (1900.0, 0.0)]), plain),
    ];
    let mouth = |features: &[Feature]| *run(features, &flat, &[]).ways[1][0].as_ref().unwrap().z.last().unwrap();
    let alone = mouth(&main);
    let crossed = mouth(&main.into_iter().chain([street]).collect::<Vec<_>>());
    assert!((crossed - alone).abs() < 1.0, "{alone} {crossed}");
}

#[test]
fn a_tunnel_sinks_under_the_whole_width_of_the_road_over_it_and_the_road_stays() {
    // The north portal lies just past the motorway's edge, its half-width from its centreline. The
    // motorway runs on a bank 3 m high, so its tunnel's portals lie within GROUND_M of the terrain.
    let place = bridges();
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let main_half = 6.0;
    let bank = place.terrain(move |_, n| if n.abs() <= main_half { 503.0 } else { 500.0 });
    let features = [
        way("motorway", line(&[(-200.0, 0.0), (200.0, 0.0)]), |f| f.half = main_half),
        way("unclassified", line(&[(5.0, -200.0), (5.0, -20.0)]), plain),
        way("unclassified", line(&[(5.0, -20.0), (5.0, 7.0)]), tunnel),
        way("unclassified", line(&[(5.0, 7.0), (5.0, 200.0)]), plain),
    ];
    let solved = run(&features, &bank, &[]);
    assert_eq!(solved.underpasses, BTreeSet::from([2]));
    let (ra, rz) = place.profile(&solved.ways[0][0]);
    assert!((interp(205.0, &ra, &rz) - 503.0).abs() < 0.05);
    let (ta, tz) = place.profile(&solved.ways[2][0]);
    for north in [-main_half, 0.0, main_half] {
        assert!(interp(north + 20.0, &ta, &tz) <= 503.0 - BORE_M - COVER_M + 0.01);
    }
}

/// Whether each vertex of the curve of a solved way lies within GROUND_M of the terrain, and the
/// curve's KEEP_M off the heights of the solve.
fn on_the_ground(place: &Place, part: &Option<Way>, terrain: &dyn Terrain) -> bool {
    let curve = place.curve(part);
    let ground = terrain.heights(&curve.points);
    curve.z.unwrap().iter().zip(ground).all(|(z, h)| (z - h).abs() <= GROUND_M + KEEP_M)
}

#[test]
fn a_road_over_a_tunnel_by_its_portal_does_not_lever_its_far_portal_off_the_terrain() {
    // A slope with a mountain over the tunnel; the road crosses 20 m from the lower portal, where the
    // tunnel's straight line lies too near it.
    let place = bridges();
    let height = |e: f64| {
        let inside = (e.clamp(-1000.0, 1000.0) + 1000.0) / 2000.0;
        500.0 + 400.0 * inside + 100.0 * (std::f64::consts::PI * inside).sin()
    };
    let terrain = place.terrain(move |e, _| height(e));
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("primary", line(&[(-1200.0, 0.0), (-1000.0, 0.0)]), plain),
        way("primary", line(&[(-1000.0, 0.0), (1000.0, 0.0)]), tunnel),
        way("primary", line(&[(1000.0, 0.0), (1200.0, 0.0)]), plain),
        way("unclassified", line(&[(-980.0, -100.0), (-980.0, 100.0)]), plain),
    ];
    let solved = run(&features, &terrain, &[]);
    for f in [0, 2, 3] {
        assert!(on_the_ground(&place, &solved.ways[f][0], &terrain), "way {f}");
    }
}

#[test]
fn a_bridge_that_meets_a_tunnel_stands_on_the_terrain_at_the_portal() {
    // As above, but the upper portal opens onto a bridge: the portal stands on the terrain, and the tunnel's line
    // does not lever the deck.
    let place = bridges();
    let height = |e: f64| {
        let inside = (e.clamp(-1000.0, 1000.0) + 1000.0) / 2000.0;
        500.0 + 400.0 * inside + 100.0 * (std::f64::consts::PI * inside).sin()
    };
    let terrain = place.terrain(move |e, _| height(e));
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("primary", line(&[(-1200.0, 0.0), (-1000.0, 0.0)]), plain),
        way("primary", line(&[(-1000.0, 0.0), (1000.0, 0.0)]), tunnel),
        way("primary", line(&[(1000.0, 0.0), (1100.0, 0.0)]), bridge),
        way("primary", line(&[(1100.0, 0.0), (1300.0, 0.0)]), plain),
        way("unclassified", line(&[(-980.0, -100.0), (-980.0, 100.0)]), plain),
    ];
    let solved = run(&features, &terrain, &[]);
    let deck = solved.ways[2][0].as_ref().unwrap();
    assert!((deck.z[0] - height(1000.0)).abs() <= GROUND_M + KEEP_M, "{}", deck.z[0]);
    for f in [0, 3, 4] {
        assert!(on_the_ground(&place, &solved.ways[f][0], &terrain), "way {f}");
    }
}

#[test]
fn a_path_that_meets_a_tunnel_inside_the_mountain_is_a_portal_and_stays_on_the_ground() {
    let place = bridges();
    let terrain = place.terrain(|e, _| if e.abs() < 995.0 { 700.0 } else { 500.0 });
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("primary", line(&[(-1200.0, 0.0), (-1000.0, 0.0)]), plain),
        way("primary", line(&[(-1000.0, 0.0), (0.0, 0.0), (1000.0, 0.0)]), tunnel),
        way("primary", line(&[(1000.0, 0.0), (1200.0, 0.0)]), plain),
        way("path", line(&[(0.0, 0.0), (0.0, 200.0)]), plain),
    ];
    let solved = run(&features, &terrain, &[]);
    assert!(on_the_ground(&place, &solved.ways[3][0], &terrain));
    // The tunnel runs straight from each portal to the path, but for the smoothness of its class, which rounds
    // the kink at the path: the straight line weighs less (`BORE`).
    let (along, z) = place.profile(&solved.ways[1][0]);
    let (low, top) = (interp(0.0, &along, &z), interp(1000.0, &along, &z));
    assert!((interp(500.0, &along, &z) - (low + top) / 2.0).abs() < 0.5);
}

/// The steepest climb of a solved way over any 10 m of its curve.
fn steepest(place: &Place, part: &Option<Way>) -> f64 {
    let (along, z) = place.profile(part);
    let mut most: f64 = 0.0;
    for i in 0..along.len() {
        if let Some(j) = (i + 1..along.len()).find(|&j| along[j] - along[i] >= 10.0) {
            most = most.max((z[j] - z[i]).abs() / (along[j] - along[i]));
        }
    }
    most
}

#[test]
fn a_tunnel_on_a_slope_steeper_than_its_grade_keeps_its_portals_on_the_terrain_and_climbs_as_the_terrain() {
    // A primary tunnel of 1000 m between two portals that the terrain lifts by 20 %, past the 12 % of its class,
    // with a mountain over it: the grade between portals holds the tunnel and never pulls a portal off the terrain.
    let place = bridges();
    let height = |e: f64| {
        let inside = (e.clamp(-500.0, 500.0) + 500.0) / 1000.0;
        500.0 + 200.0 * inside + 100.0 * (std::f64::consts::PI * inside).sin()
    };
    let terrain = place.terrain(move |e, _| height(e));
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("primary", line(&[(-700.0, 0.0), (-500.0, 0.0)]), plain),
        way("primary", line(&[(-500.0, 0.0), (500.0, 0.0)]), tunnel),
        way("primary", line(&[(500.0, 0.0), (700.0, 0.0)]), plain),
    ];
    let solved = run(&features, &terrain, &[]);
    for f in [0, 2] {
        assert!(on_the_ground(&place, &solved.ways[f][0], &terrain), "way {f}");
    }
    // The fit rounds the kinks at the portals within the smoothing length of the class, so the curve between them
    // climbs a little steeper than the terrain's rise: 0.01 of grade.
    let steepest = steepest(&place, &solved.ways[1][0]);
    assert!(steepest <= 0.2 + 0.01, "{steepest}");
}

#[test]
fn a_road_in_a_gully_by_a_portal_bends_the_tunnel_under_it_within_its_grade() {
    // The slope of the lever test, 20 % from portal to portal, and a road across the tunnel 10 m from its lower
    // portal in a gully 5 m deep: the pass needs the tunnel lower than its portals' band gives. The grade between
    // the portals spreads the drop along the tunnel; without it the tunnel digs a step under the road.
    let place = bridges();
    let height = |e: f64| {
        let inside = (e.clamp(-1000.0, 1000.0) + 1000.0) / 2000.0;
        let gully = 5.0 * (-((e + 990.0) / 4.0).powi(2)).exp();
        500.0 + 400.0 * inside + 100.0 * (std::f64::consts::PI * inside).sin() - gully
    };
    let terrain = place.terrain(move |e, _| height(e));
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("primary", line(&[(-1200.0, 0.0), (-1000.0, 0.0)]), plain),
        way("primary", line(&[(-1000.0, 0.0), (1000.0, 0.0)]), tunnel),
        way("primary", line(&[(1000.0, 0.0), (1200.0, 0.0)]), plain),
        way("unclassified", line(&[(-990.0, -100.0), (-990.0, 100.0)]), plain),
    ];
    let solved = run(&features, &terrain, &[]);
    assert!(on_the_ground(&place, &solved.ways[3][0], &terrain));
    // The portals give way to the pass past GROUND_M, as the ground gives way to every other limit, but not past
    // HARD_M.
    for f in [0, 2] {
        let curve = place.curve(&solved.ways[f][0]);
        let ground = terrain.heights(&curve.points);
        assert!(curve.z.unwrap().iter().zip(ground).all(|(z, h)| (z - h).abs() <= HARD_M + KEEP_M), "way {f}");
    }
    // The pass and the grade are costs of one tier, so the grade gives way a little where the pass pushes.
    let steepest = steepest(&place, &solved.ways[1][0]);
    assert!(steepest <= 0.2 + 0.02, "{steepest}");
}

#[test]
fn a_road_runs_on_to_its_bridge_over_the_edge_of_the_gap_that_the_grid_rounds_off() {
    let place = bridges();
    // The terrain falls by 3 m in the last 6 m before each end of the bridge.
    let terrain = place.terrain(|e, _| 500.0 - (0.5 * (6.0 + (15.0 - (e - 15.0).abs()))).clamp(0.0, 10.0));
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("residential", line(&[(-100.0, 0.0), (0.0, 0.0)]), plain),
        way("residential", line(&[(0.0, 0.0), (30.0, 0.0)]), bridge),
        way("residential", line(&[(30.0, 0.0), (130.0, 0.0)]), plain),
    ];
    let solved = run(&features, &terrain, &[]);
    let z = &solved.ways[1][0].as_ref().unwrap().z;
    assert!(z.iter().all(|z| (z - 500.0).abs() < 0.3), "{z:?}");
}

#[test]
fn a_short_path_between_a_bridge_and_a_tunnel_keeps_to_its_terrain() {
    let place = bridges();
    // The path falls by 6 m over the 12 m from the bridge to the portal.
    let terrain = place.terrain(|e, _| 500.0 - (0.5 * e).clamp(0.0, 6.0));
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("footway", line(&[(-100.0, 0.0), (-4.0, 0.0)]), plain),
        way("footway", line(&[(-4.0, 0.0), (0.0, 0.0)]), bridge),
        way("footway", line(&[(0.0, 0.0), (12.0, 0.0)]), plain),
        way("footway", line(&[(12.0, 0.0), (100.0, 0.0)]), tunnel),
    ];
    let solved = run(&features, &terrain, &[]);
    let (along, z) = place.profile(&solved.ways[2][0]);
    for at in [0.0, 6.0, 12.0] {
        assert!((interp(at, &along, &z) - (500.0 - 0.5 * at)).abs() < 0.6, "{at}: {z:?}");
    }
}

#[test]
fn a_level_over_the_terrain_does_not_lift_a_bridge() {
    let place = bridges();
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("track", line(&[(-100.0, 0.0), (0.0, 0.0)]), plain),
        way("track", line(&[(0.0, 0.0), (6.0, 0.0)]), bridge),
        way("track", line(&[(6.0, 0.0), (100.0, 0.0)]), plain),
    ];
    let stream = River {
        points: vec![place.at(3.0, -50.0), place.at(3.0, 50.0)],
        levels: vec![504.0, 504.0],
        half: 0.5,
        cover: 1.0,
        lift: 1.5,
        untagged_culvert: true,
    };
    let (along, z) = place.profile(&run(&features, &flat, &[stream]).ways[1][0]);
    let top = interp(3.0, &along, &z);
    assert!((top - (500.0 + CLEAR_WATER_M + DECK_M)).abs() < 0.1, "{top}");
}

#[test]
fn a_short_steep_path_does_not_lever_a_long_footbridge_up() {
    let place = bridges();
    // The path climbs 4 m in the 13 m before the bridge, whose ends lie at one height.
    let terrain = place.terrain(|e, _| 500.0 + (4.0 / 13.0 * e).clamp(-4.0, 0.0));
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("footway", line(&[(-60.0, 0.0), (-13.0, 0.0), (0.0, 0.0)]), plain),
        way("footway", line(&[(0.0, 0.0), (200.0, 0.0)]), bridge),
        way("footway", line(&[(200.0, 0.0), (260.0, 0.0)]), plain),
    ];
    let solved = run(&features, &terrain, &[]);
    let (along, z) = place.profile(&solved.ways[1][0]);
    let top = (0..=20).map(|k| interp(10.0 * f64::from(k), &along, &z)).fold(f64::MIN, f64::max);
    assert!(top < 505.0, "{top}");
}

#[test]
fn a_footbridge_over_a_gorge_does_not_sag_under_its_ends() {
    let place = bridges();
    let terrain = place.terrain(|e, _| {
        if e < 0.0 {
            500.0 - 0.3 * e
        } else if e > 30.0 {
            500.0 + 0.05 * (e - 30.0)
        } else {
            470.0
        }
    });
    let line = |corners: &[(f64, f64)]| place.line(corners, None);
    let features = [
        way("path", line(&[(-100.0, 0.0), (0.0, 0.0)]), plain),
        way("path", line(&[(0.0, 0.0), (15.0, 8.0), (30.0, 0.0)]), bridge),
        way("path", line(&[(30.0, 0.0), (130.0, 0.0)]), plain),
    ];
    let solved = run(&features, &terrain, &[]);
    let z = &solved.ways[1][0].as_ref().unwrap().z;
    assert!(z.iter().copied().fold(f64::MAX, f64::min) >= z[0].min(z[z.len() - 1]) - 0.05);
}

#[test]
fn a_path_between_two_decks_on_a_cliff_lies_on_their_line() {
    // Two footbridges on terrain that rises 10 % east, and between them a footway on the ground over a rock 10 m
    // high, on a slope that rises across it. On a cliff, 2.5 m in 1 m, and shorter than two ramps, it sees the
    // terrain only at its ends and lies on the line between them; on a slope of 20 %, or 40 m long, it keeps its
    // own ground and climbs the rock.
    let place = bridges();
    let off_line = |length: f64, across: f64| {
        let rock = move |e: f64| {
            if (0.0..length).contains(&e) {
                10.0 * (std::f64::consts::PI * e / length).sin()
            } else {
                0.0
            }
        };
        let terrain = place.terrain(move |e, n| 500.0 + 0.1 * e + across * n + rock(e));
        let line = |corners: &[(f64, f64)]| place.line(corners, None);
        let features = [
            way("footway", line(&[(-60.0, 0.0), (-50.0, 0.0)]), plain),
            way("footway", line(&[(-50.0, 0.0), (0.0, 0.0)]), bridge),
            way("footway", line(&[(0.0, 0.0), (length, 0.0)]), plain),
            way("footway", line(&[(length, 0.0), (length + 50.0, 0.0)]), bridge),
            way("footway", line(&[(length + 50.0, 0.0), (length + 60.0, 0.0)]), plain),
        ];
        let (along, z) = place.profile(&run(&features, &terrain, &[]).ways[2][0]);
        along
            .iter()
            .zip(&z)
            .map(|(e, z)| z - (500.0 + 0.1 * e))
            .fold(0.0, |m: f64, d| if d.abs() > m.abs() { d } else { m })
    };
    for (length, across, ledge) in [(16.0, 2.5, true), (16.0, 0.2, false), (40.0, 2.5, false)] {
        let off = off_line(length, across);
        assert!(if ledge { off.abs() < 0.3 } else { off > 2.5 }, "{length} {across} {off}");
    }
}

/// The networks of a region one zoom-10 tile wide around a corner of four areas.
fn corner_network(place: &Place) -> (Vec<Feature>, Vec<River>, impl Fn(f64, f64) -> f64 + Sync) {
    let n = (1u64 << area::AREA_ZOOM) as f64;
    let corner = (((place.x0 * n).floor() + 1.0) / n - place.x0) / place.unit;
    let corner = (corner, (place.y0 - (place.y0 * n).floor() / n) / place.unit);
    let near = |points: &[(f64, f64)]| points.iter().map(|&(e, n)| (corner.0 + e, corner.1 + n)).collect::<Vec<_>>();
    // A fixed pseudo-random ground roughness.
    let noise: Vec<f64> =
        (0..20000u64).map(|i| ((i.wrapping_mul(2654435761) % 1000) as f64 / 1000.0 - 0.5) * 0.8).collect();
    let terrain =
        place.terrain(move |e, n| 1000.0 + 0.15 * e - 0.03 * n + noise[((e + 3.0 * n).abs() / 0.5) as usize % 20000]);
    let features = vec![
        way("secondary", place.line(&near(&[(-600.0, -400.0), (0.0, 0.0), (600.0, 300.0)]), Some(40.0)), plain),
        way("residential", place.line(&near(&[(0.0, 0.0), (-200.0, 300.0), (-300.0, 500.0)]), Some(30.0)), plain),
        way("track", place.line(&near(&[(200.0, -300.0), (220.0, -200.0)]), Some(10.0)), bridge),
        way("track", place.line(&near(&[(-500.0, 200.0), (-100.0, 200.0)]), Some(50.0)), plain),
        way("residential", place.line(&near(&[(-300.0, -100.0), (300.0, -100.0)]), Some(60.0)), tunnel),
        way("track", place.line(&near(&[(40.0, 100.0), (46.0, 100.0)]), None), bridge),
    ];
    let stream = near(&[(210.0, -260.0), (180.0, -240.0)]).iter().map(|&(e, n)| place.at(e, n)).collect();
    (
        features,
        vec![River {
            points: stream,
            levels: vec![990.0, 989.5],
            half: 1.0,
            cover: 1.0,
            lift: 1.5,
            untagged_culvert: true,
        }],
        terrain,
    )
}

#[test]
fn the_jobs_of_four_areas_that_each_hold_the_whole_network_stitch_into_its_one_solve_and_its_sidewalks() {
    let place = engelberg();
    let (features, rivers, terrain) = corner_network(&place);
    let refs: Vec<&Feature> = features.iter().collect();
    let areas: BTreeSet<(i64, i64)> = features.iter().flat_map(|f| &f.parts[0]).map(|&p| area::area_of(p)).collect();
    assert_eq!(areas.len(), 4);
    // Houses east of the residential way through the corner give it a sidewalk in each area.
    let houses: Vec<rstar::primitives::Rectangle<[f64; 2]>> = features[1].parts[0]
        .iter()
        .flat_map(|&[x, y]| [-10.0, 0.0, 10.0].map(|north| [x + 15.0 * place.unit, y - north * place.unit]))
        .map(|p| rstar::primitives::Rectangle::from_corners(p, p))
        .collect();
    let buildings = rstar::RTree::bulk_load(houses);
    let near = Near { rivers: rivers.iter().collect(), buildings: Some(&buildings), ..Default::default() };
    let mut whole = solve(&refs, &terrain, &near, &table().1, None);
    align::measure(&mut whole.ways, &whole.joins);
    assert!(whole.ways[1][0].as_ref().unwrap().plan.iter().any(|p| p.walk != 0));
    let around = Surroundings { rivers: rivers.clone(), buildings: buildings.clone(), ..Default::default() };
    let apart = solve_by_area(&refs, &[], &terrain, &around, &table().1, usize::MAX);
    assert_eq!(whole.ways, apart.ways);
    assert_eq!((whole.culverts, whole.underpasses), (apart.culverts, apart.underpasses));
    // The jobs add the metres of sidewalk in another order: they agree to the micrometre.
    let mm = |m: f64| (m * 1e6).round();
    let sums = |m: &Metrics| {
        let w = m.sidewalks;
        Metrics {
            residual_p99_m: 0.0,
            sidewalks: Walks {
                tagged_m: mm(w.tagged_m),
                built_m: mm(w.built_m),
                bend_m: mm(w.bend_m),
                footprint_m: mm(w.footprint_m),
                short_m: mm(w.short_m),
            },
            ..m.clone()
        }
    };
    assert_eq!(sums(&whole.metrics), sums(&apart.metrics));
}

#[test]
fn a_tunnel_runs_straight_to_its_portal_on_a_road_past_the_region_and_one_that_the_input_cuts_has_none() {
    let place = engelberg();
    let terrain = place.terrain(|e, _| 1000.0 - 0.02 * e + if (e - 3000.0).abs() < 2900.0 { 800.0 } else { 0.0 });
    let features = [
        way("residential", place.line(&[(-300.0, 0.0), (0.0, 0.0)], Some(20.0)), plain),
        way("residential", place.line(&[(0.0, 0.0), (2000.0, 0.0)], Some(50.0)), tunnel),
    ];
    let beyond = [
        way("residential", place.line(&[(2000.0, 0.0), (6000.0, 0.0)], Some(50.0)), tunnel),
        way("residential", place.line(&[(6000.0, -300.0), (6000.0, 0.0), (6000.0, 300.0)], Some(20.0)), plain),
        way("residential", place.line(&[(0.0, 5000.0), (300.0, 5000.0)], Some(20.0)), plain),
    ];
    let (context_of, cut) = context(&features, &beyond, &|_| true);
    assert_eq!((context_of.clone(), cut), (vec![0, 1], BTreeSet::new()));
    let refs: Vec<&Feature> = features.iter().collect();
    let context_refs: Vec<&Feature> = context_of.iter().map(|&i| &beyond[i]).collect();
    let solved = solve_by_area(&refs, &context_refs, &terrain, &Surroundings::default(), &table().1, usize::MAX);
    let (along, z) = place.profile(&solved.ways[1][0]);
    for i in 0..z.len() {
        assert!((z[i] - interp(along[i], &[0.0, 6000.0], &[1000.0, 880.0])).abs() < 0.5);
    }
    let (_, cut) = context(&features, &beyond[..1], &|p| place.east_north(p).0 < 5000.0);
    assert_eq!(cut, BTreeSet::from([1]));
}

/// A stream from (east, north) to (east, north) at 499.7 m, 1 m wide.
fn stream(place: &Place, from: (f64, f64), to: (f64, f64)) -> River {
    let points = place.line(&[from, to], None);
    River { levels: vec![499.7; points.len()], points, half: 0.5, cover: 1.0, lift: 1.5, untagged_culvert: true }
}

#[test]
fn a_road_over_a_narrow_stream_holds_its_cover_tagged_as_a_ford_or_not_and_a_path_a_wide_river_and_a_grazing_line_do_not(
) {
    let place = bridges();
    let road = |class: &str, north: f64, edit: fn(&mut Feature)| {
        way(class, place.line(&[(-100.0, north), (100.0, north)], Some(20.0)), edit)
    };
    let shared = |class: &str, north: f64, edit: fn(&mut Feature)| {
        way(class, place.line(&[(-100.0, north), (0.0, north), (100.0, north)], None), edit)
    };
    let features = [
        road("residential", 0.0, plain),
        road("footway", 200.0, plain),
        way("residential", place.line(&[(-95.0, 400.0), (100.0, 400.0)], None), |f| f.ford = true),
        road("residential", 600.0, plain),
        road("residential", 800.0, plain),
        // Shares a vertex with a stream, crosses another 4 m on and a third 300 m on.
        way("residential", place.line(&[(-100.0, 1000.0), (0.0, 1000.0), (400.0, 1000.0)], None), plain),
        shared("rail", 1200.0, plain),
        shared("rail", 1400.0, plain),
        shared("residential", 1600.0, plain),
        shared("footway", 1800.0, |f| f.stones = true),
        shared("rail", 2000.0, plain),
        road("residential", 2200.0, plain),
    ];
    let across = |north: f64| stream(&place, (0.0, north - 10.0), (0.0, north + 10.0));
    let through = |north: f64| River {
        points: vec![place.at(0.0, north - 10.0), place.at(0.0, north), place.at(0.0, north + 10.0)],
        levels: vec![499.7; 3],
        ..across(north)
    };
    let rivers = [
        across(0.0),
        across(200.0),
        across(400.0),
        // 10° to the road.
        stream(&place, (-100.0, 600.0 - 17.6), (100.0, 600.0 + 17.6)),
        River { half: 2.5, untagged_culvert: false, ..across(800.0) },
        through(1000.0),
        stream(&place, (4.0, 990.0), (4.0, 1010.0)),
        stream(&place, (300.0, 990.0), (300.0, 1010.0)),
        through(1200.0),
        // Ends on the railway and on the road.
        stream(&place, (0.0, 1390.0), (0.0, 1400.0)),
        stream(&place, (0.0, 1590.0), (0.0, 1600.0)),
        through(1800.0),
        stream(&place, (20.0, 1790.0), (20.0, 1810.0)),
        // Two parts that meet on the railway.
        stream(&place, (0.0, 1990.0), (0.0, 2000.0)),
        stream(&place, (0.0, 2000.0), (0.0, 2010.0)),
        River { cover: 2.0, ..across(2200.0) },
    ];
    let solved = run(&features, &flat, &rivers);
    let at = |f: usize, east: f64| {
        let (along, z) = place.profile(&solved.ways[f][0]);
        let start = place.east_north(solved.ways[f][0].as_ref().unwrap().points[0]).0;
        interp(east - start, &along, &z)
    };
    // A limit is a cost: the stiff line of a railway meets its cover within 2 cm.
    let lifted = |z: f64| z > 499.7 + 1.0 - 0.02;
    let level = |z: f64, want: f64| (z - want).abs() < 0.01;
    assert!(lifted(at(0, 0.0)), "{}", at(0, 0.0));
    assert!(level(at(1, 0.0), 500.0) && level(at(3, 0.0), 500.0) && level(at(4, 0.0), 500.0));
    // A road tagged as a ford, and one that shares a vertex with the stream, over narrow water.
    assert!(lifted(at(2, 0.0)), "{}", at(2, 0.0));
    assert!(lifted(at(5, 0.0)) && lifted(at(5, 300.0)), "{} {}", at(5, 0.0), at(5, 300.0));
    assert!(lifted(at(6, 0.0)) && level(at(7, 0.0), 500.0) && level(at(8, 0.0), 500.0));
    assert!(level(at(9, 0.0), 500.0) && level(at(9, 20.0), 500.0));
    assert!(lifted(at(10, 0.0)) && level(at(11, 0.0), 500.0));
    let m = &solved.metrics;
    // The ford's crossing, the shared vertex and the stream 4 m on: that one lies under the shared one's lift.
    assert_eq!((m.covers_untagged, m.covers_untagged_lifted, m.covers_untagged_capped, m.covers_capped), (7, 6, 1, 0));
    assert_eq!((m.covers, m.covers_lifted, m.fords), (7, 6, 0));
    assert!(m.cover_lift_top_m > 0.69 && m.cover_lift_top_m < 0.71, "{}", m.cover_lift_top_m);
}

#[test]
fn a_sidewalk_runs_on_over_an_untagged_culvert_and_not_along_a_stream_beside_it() {
    let place = bridges();
    let road = way("residential", place.line(&[(-100.0, 0.0), (300.0, 0.0)], Some(20.0)), |f| {
        (f.half, f.outer, f.sidewalks) = (2.5, 4.0, [Some(true); 2]);
    });
    let rivers = [stream(&place, (0.0, -20.0), (0.0, 20.0)), stream(&place, (100.0, 3.5), (160.0, 3.5))];
    let solved = run(&[road], &flat, &rivers);
    let way = solved.ways[0][0].as_ref().unwrap();
    // The sides of the kept segment at `east`.
    let walk = |east: f64| {
        let at = way.points.iter().rposition(|&p| place.east_north(p).0 <= east).unwrap();
        way.plan[at].walk
    };
    for east in [-5.0, -1.0, 0.0, 1.0, 5.0] {
        assert_eq!(walk(east), crate::WALK_LEFT | crate::WALK_RIGHT, "{east} m");
    }
    for east in [110.0, 130.0, 150.0] {
        assert_eq!(walk(east), crate::WALK_RIGHT, "{east} m");
    }
}

#[test]
fn a_slanted_stream_that_ends_on_a_road_vertex_is_no_crossing_and_one_through_a_railway_vertex_is_one() {
    let place = bridges();
    let features = [
        way("residential", place.line(&[(-7.0, -18.0 * 0.037), (0.0, 0.0), (7.0, 0.9)], None), plain),
        way("rail", place.line(&[(-100.0, 263.1), (0.0, 300.0), (100.0, 338.7)], None), plain),
    ];
    let rivers = [
        // The parameters of this pair miss both ends by a rounding.
        stream(&place, (-19.0 * 1.3, 61.3), (0.0, 0.0)),
        River {
            points: place.line(&[(-27.1, 247.9), (0.0, 300.0), (23.3, 352.9)], None),
            levels: vec![499.7; 3],
            ..stream(&place, (0.0, 0.0), (1.0, 1.0))
        },
    ];
    let solved = run(&features, &flat, &rivers);
    let m = &solved.metrics;
    assert_eq!((m.covers_untagged, m.covers_untagged_lifted, m.fords), (1, 1, 0));
    assert!((height_at(&solved.ways[0][0], place.at(0.0, 0.0)) - 500.0).abs() < 0.01);
    assert!(height_at(&solved.ways[1][0], place.at(0.0, 300.0)) > 499.7 + 1.0 - 0.01);
}
