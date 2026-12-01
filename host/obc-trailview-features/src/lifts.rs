//! The aerialways of the TrailView feature tiles: their stations and pylons. OSM maps the stations of
//! a lift at the ends of its way and a pylon at each vertex between, but often maps no pylon. The bake
//! adds a pylon in a span that is longer than its rig allows, or under whose cable a carrier comes
//! nearer the terrain than its clearance. The pylon stands where the carrier comes nearest, as a real
//! pylon stands on a knoll, off the roads, paths and water. A way that runs through the end of another
//! lift splits there: that vertex is a station, not a pylon. The lifts that end at one point share a
//! station, which stands in place of a building that OSM maps around the end or on its outline.

use std::collections::HashSet;

use crate::geometry::{bounds, contains, key, Boxes};
use crate::parts::segment_m;
use crate::structures::KeepOut;
use crate::{metres, world_reach, Part, Tags, Terrain};

/// Per rig: the height of the cable over the ground at a pylon and at a station, the longest span,
/// the sag at mid-span as a share of the span, and how far a carrier hangs under the cable and the
/// clearance that it keeps over the terrain. As RIGS of builder/web/src/lib/trailview/kinds/aerialway.ts
/// and its CABLE_AT_STATION_M of models/aerialways.ts.
struct Rig {
    pylon: f64,
    station: f64,
    span: f64,
    sag: f64,
    drop: f64,
    clear: f64,
}

const CABLE_CAR: Rig = Rig { pylon: 30.0, station: 8.4, span: f64::INFINITY, sag: 0.04, drop: 5.3, clear: 10.0 };
const GONDOLA: Rig = Rig { pylon: 14.0, station: 6.0, span: 300.0, sag: 0.02, drop: 3.7, clear: 4.0 };
const CHAIR_LIFT: Rig = Rig { pylon: 10.0, station: 4.2, span: 180.0, sag: 0.02, drop: 4.0, clear: 2.5 };
const DRAG_LIFT: Rig = Rig { pylon: 7.0, station: 4.5, span: 120.0, sag: 0.01, drop: 2.9, clear: 1.0 };

/// The rig of an `aerialway` value.
fn rig(aerialway: &str) -> Option<&'static Rig> {
    match aerialway {
        "cable_car" => Some(&CABLE_CAR),
        "gondola" | "mixed_lift" => Some(&GONDOLA),
        "chair_lift" => Some(&CHAIR_LIFT),
        "drag_lift" | "t-bar" | "j-bar" | "platter" => Some(&DRAG_LIFT),
        _ => None,
    }
}

/// Samples of the terrain per span; an added pylon stands at least GAP_M from the pylons beside it,
/// and a lift has at most MOST pylons.
const SAMPLES: usize = 16;
const GAP_M: f64 = 25.0;
const MOST: usize = 200;
/// An end this near a ring counts as inside it: OSM often ends a lift on a node of its station's
/// outline, where the even-odd test falls either way.
const TOUCH_M: f64 = 0.5;

/// Whether this module sets the points of a feature.
pub fn solves(kind: &str, tags: &Tags) -> bool {
    kind == "aerialway" && tags.get("aerialway").is_some_and(|a| rig(a).is_some())
}

/// The vertices of a lift's way with the added pylons. An added pylon on the ground of `keep` slides
/// along its span to the nearest place off it at least GAP_M from both ends, or the span takes none.
fn pylons(tags: &Tags, points: &[[f64; 2]], terrain: &dyn Terrain, keep: &KeepOut) -> Vec<[f64; 2]> {
    let rig = rig(&tags["aerialway"]).expect("a lift of a rig");
    let mut out = points.to_vec();
    let ends = |i: usize, n: usize| if i == 0 || i == n - 1 { rig.station } else { rig.pylon };
    let ground = terrain.heights(&out);
    let mut z: Vec<f64> = ground.iter().enumerate().map(|(i, g)| g + ends(i, out.len())).collect();
    let t: Vec<f64> = (1..SAMPLES).map(|k| k as f64 / SAMPLES as f64).collect();
    let mut i = 0;
    while i + 1 < out.len() && out.len() < MOST {
        let ([ax, ay], [bx, by]) = (out[i], out[i + 1]);
        let span = (bx - ax).hypot(by - ay) * metres((ay + by) / 2.0);
        let sag = 4.0 * rig.sag * span;
        let under: Vec<[f64; 2]> = t.iter().map(|&u| [ax + (bx - ax) * u, ay + (by - ay) * u]).collect();
        let below: Vec<f64> = terrain
            .heights(&under)
            .iter()
            .zip(&t)
            .map(|(&g, &u)| g + rig.drop + rig.clear - (z[i] + (z[i + 1] - z[i]) * u - sag * u * (1.0 - u)))
            .collect();
        let room: Vec<bool> =
            below.iter().zip(&t).map(|(b, &u)| b.is_finite() && span * u.min(1.0 - u) >= GAP_M).collect();
        let roomy = room.contains(&true);
        let mut worst = 0;
        for k in 0..below.len() {
            let value = |k: usize| if room[k] { below[k] } else { f64::NEG_INFINITY };
            if value(k) > value(worst) {
                worst = k;
            }
        }
        let long = span > rig.span;
        let at = if long { 0.5 } else { t[worst] };
        let point = |u: f64| [ax + (bx - ax) * u, ay + (by - ay) * u];
        // The nearest place along the span off the ground of `keep`, back before ahead at each metre.
        let wanted = long || roomy && below[worst] > 0.0;
        let off = || {
            (0..=span as usize)
                .flat_map(|k| [at - k as f64 / span, at + k as f64 / span])
                .filter(|&u| span * u.min(1.0 - u) >= GAP_M)
                .find(|&u| !keep.holds(point(u)))
        };
        if let Some(u) = wanted.then(off).flatten() {
            let p = point(u);
            out.insert(i + 1, p);
            z.insert(i + 1, terrain.height(p) + rig.pylon);
        } else {
            i += 1;
        }
    }
    out
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Metrics {
    pub lifts: usize,
    pub added_pylons: usize,
    pub shared_ends: usize,
}

/// A lift: its tags and points.
pub type Lift = (Tags, Vec<[f64; 2]>);

/// The ends of the lifts.
pub struct Ends {
    points: Vec<[f64; 2]>,
    boxes: Boxes,
}

impl Ends {
    pub fn new(ways: &[Lift]) -> Self {
        let points: Vec<[f64; 2]> = ways.iter().flat_map(|(_, p)| [p[0], p[p.len() - 1]]).collect();
        let boxes = Boxes::new(&points.iter().map(|&[x, y]| [x, y, x, y]).collect::<Vec<_>>());
        Self { points, boxes }
    }

    /// Whether an outer ring of the parts holds an end, on its outline too: the station of the lift
    /// stands for such a building.
    pub fn within(&self, parts: &[Part]) -> bool {
        parts.iter().filter(|p| p.outer).any(|p| {
            let ring = &p.points;
            let [x0, y0, x1, y1] = bounds(ring);
            let pad = world_reach(TOUCH_M, y0, y1);
            let near = self.boxes.overlapping([x0 - pad, y0 - pad, x1 + pad, y1 + pad]);
            near.into_iter().map(|k| self.points[k]).any(|end| {
                contains(&[ring.as_slice()], end)
                    || (0..ring.len()).any(|i| segment_m(end, ring[i], ring[(i + 1) % ring.len()]) <= TOUCH_M)
            })
        })
    }
}

/// The lifts (tags, points) as the tiles keep them: each way split at its vertices where another lift
/// ends, with the pylons that it lacks on the `terrain`, and the tag `stations` where an end has no
/// station of its own: a lift before it in the list has its station there.
pub fn rigged(ways: &[Lift], terrain: &dyn Terrain, keep: &KeepOut) -> (Vec<Lift>, Metrics) {
    let ends: HashSet<[u64; 2]> =
        ways.iter().flat_map(|(_, points)| [points[0], points[points.len() - 1]]).map(key).collect();
    let mut split = Vec::new();
    for (tags, points) in ways {
        let last = points.len() - 1;
        let mut cut = vec![0];
        cut.extend((1..last).filter(|&i| ends.contains(&key(points[i]))));
        cut.push(last);
        split.extend(cut.windows(2).map(|c| (tags, &points[c[0]..=c[1]])));
    }
    let mut held = HashSet::new();
    let mut metrics = Metrics { lifts: split.len(), ..Metrics::default() };
    let mut out = Vec::new();
    for (tags, points) in split {
        let own = [points[0], points[points.len() - 1]].map(|p| held.insert(key(p)));
        metrics.shared_ends += own.iter().filter(|own| !**own).count();
        let rig = pylons(tags, points, terrain, keep);
        metrics.added_pylons += rig.len() - points.len();
        let stations = match own {
            [true, false] => Some("start"),
            [false, true] => Some("end"),
            [false, false] => Some("none"),
            [true, true] => None,
        };
        let mut tags = tags.clone();
        if let Some(stations) = stations {
            tags.insert("stations".into(), stations.into());
        }
        out.push((tags, rig));
    }
    (out, metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A point at Engelberg in world coordinates, and the metres of a world unit there.
    fn origin() -> (f64, f64, f64) {
        let x0 = (8.4 + 180.0) / 360.0;
        let y0 =
            0.5 - (std::f64::consts::FRAC_PI_4 + 46.8f64.to_radians() / 2.0).tan().ln() / (2.0 * std::f64::consts::PI);
        (x0, y0, metres(y0))
    }

    /// The world point `east` and `south` metres from the origin.
    fn at(east: f64, south: f64) -> [f64; 2] {
        let (x0, y0, scale) = origin();
        [x0 + east / scale, y0 + south / scale]
    }

    fn east(point: [f64; 2]) -> f64 {
        let (x0, _, scale) = origin();
        (point[0] - x0) * scale
    }

    /// The f32 terrain of a function of metres east of the origin.
    fn terrain(height: impl Fn(f64) -> f64 + Sync) -> impl Fn(f64, f64) -> f64 + Sync {
        move |x, _| f64::from(height(east([x, 0.0])) as f32)
    }

    fn open() -> KeepOut<'static> {
        KeepOut::new([], Vec::new())
    }

    fn lift(aerialway: &str) -> Tags {
        Tags::from([("aerialway".into(), aerialway.into())])
    }

    #[test]
    fn a_cable_over_a_valley_keeps_its_stations_only() {
        let valley = terrain(|e| 1500.0 - 400.0 * (std::f64::consts::PI * e.clamp(0.0, 1000.0) / 1000.0).sin());
        let points = [at(0.0, 0.0), at(1000.0, 0.0)];
        assert_eq!(pylons(&lift("cable_car"), &points, &valley, &open()), points);
    }

    #[test]
    fn a_knoll_under_a_chair_lift_gets_a_pylon_on_it() {
        let knoll = terrain(|e| 1000.0 + 0.3 * e + 25.0 * (-((e - 70.0) / 15.0).powi(2)).exp());
        let out = pylons(&lift("chair_lift"), &[at(0.0, 0.0), at(160.0, 0.0)], &knoll, &open());
        assert_eq!(out.len(), 3);
        assert!((east(out[1]) - 70.0).abs() <= 12.0);
    }

    #[test]
    fn a_long_gondola_stands_on_pylons_no_farther_apart_than_its_rig_allows() {
        let slope = terrain(|e| 1000.0 + 0.4 * e);
        let out = pylons(&lift("gondola"), &[at(0.0, 0.0), at(2000.0, 0.0)], &slope, &open());
        assert!(out.windows(2).all(|s| east(s[1]) - east(s[0]) <= GONDOLA.span + 1e-6));
        assert_eq!((out[0], out[out.len() - 1]), (at(0.0, 0.0), at(2000.0, 0.0)));
    }

    #[test]
    fn a_steep_rise_by_a_station_gets_a_pylon_that_keeps_the_cable_over_the_ground() {
        // The ground rises 12 m in the first 20 m from the station, then gently: the worst point lies
        // too near the station for a pylon.
        let rise = |e: f64| 1000.0 + if e < 20.0 { 0.6 * e } else { 12.0 + 0.1 * (e - 20.0) };
        let out = pylons(&lift("chair_lift"), &[at(0.0, 0.0), at(170.0, 0.0)], &terrain(rise), &open());
        assert!(out.len() > 2);
        let rig = &CHAIR_LIFT;
        let stops: Vec<f64> = out.iter().map(|&p| east(p)).collect();
        let n = out.len();
        let heights: Vec<f64> = (0..n)
            .map(|i| f64::from(rise(stops[i]) as f32) + if i == 0 || i == n - 1 { rig.station } else { rig.pylon })
            .collect();
        for k in 0..=340 {
            let e = k as f64 / 2.0;
            let span = (stops.partition_point(|&s| s <= e).clamp(1, n - 1)) - 1;
            let length = stops[span + 1] - stops[span];
            let u = (e - stops[span]) / length;
            let cable =
                heights[span] + (heights[span + 1] - heights[span]) * u - 4.0 * rig.sag * length * u * (1.0 - u);
            assert!(cable - f64::from(rise(e) as f32) > 0.0, "the cable at {e} m");
        }
    }

    #[test]
    fn an_added_pylon_slides_off_a_road_and_a_span_over_a_lake_takes_none() {
        let flat = terrain(|_| 1000.0);
        let stops = |keep: &KeepOut| -> Vec<f64> {
            pylons(&lift("gondola"), &[at(0.0, 0.0), at(400.0, 0.0)], &flat, keep)
                .iter()
                .map(|&p| east(p).round())
                .collect()
        };
        assert!(stops(&open()).contains(&200.0));
        // A road at 200 m, held within 3.5 + 1 m.
        let road = [at(200.0, -100.0), at(200.0, 100.0)];
        let keep = KeepOut::new([(3.5, road.as_slice())], Vec::new());
        let slid = stops(&keep);
        assert!(slid.contains(&195.0) && slid.iter().all(|e| (e - 200.0).abs() > 4.5), "{slid:?}");
        let lake = [at(20.0, -100.0), at(380.0, -100.0), at(380.0, 100.0), at(20.0, 100.0)];
        let keep = KeepOut::new([], vec![vec![lake.as_slice()]]);
        assert_eq!(pylons(&lift("gondola"), &[at(0.0, 0.0), at(400.0, 0.0)], &flat, &keep).len(), 2);
    }

    #[test]
    fn unknown_terrain_adds_no_pylon() {
        let points = [at(0.0, 0.0), at(100.0, 0.0)];
        assert_eq!(pylons(&lift("drag_lift"), &points, &|_: f64, _: f64| f64::NAN, &open()), points);
    }

    #[test]
    fn a_way_through_the_end_of_another_lift_splits_there_and_one_station_stands() {
        let (a, m, b, c) = (at(0.0, 0.0), at(100.0, 0.0), at(200.0, 0.0), at(100.0, 100.0));
        let ways = [(lift("gondola"), vec![a, m, b]), (lift("chair_lift"), vec![m, c])];
        let (out, metrics) = rigged(&ways, &|_: f64, _: f64| f64::NAN, &open());
        assert_eq!(out.iter().map(|(_, p)| p.clone()).collect::<Vec<_>>(), [vec![a, m], vec![m, b], vec![m, c]]);
        let stations: Vec<Option<&str>> = out.iter().map(|(t, _)| t.get("stations").map(String::as_str)).collect();
        assert_eq!(stations, [None, Some("end"), Some("end")]);
        assert_eq!(metrics.shared_ends, 2);
    }

    #[test]
    fn the_outer_rings_of_a_building_decide_whether_it_holds_an_end() {
        let ring = |east: f64, half: f64, outer: bool| Part {
            outer,
            points: vec![at(east - half, -half), at(east + half, -half), at(east + half, half), at(east - half, half)],
            z: None,
            plan: None,
        };
        let ends = Ends::new(&[(lift("drag_lift"), vec![at(0.0, 0.0), at(100.0, 0.0)])]);
        assert!(ends.within(&[ring(0.0, 10.0, true), ring(0.0, 5.0, false)]), "an end in a courtyard");
        assert!(ends.within(&[ring(300.0, 10.0, true), ring(100.0, 10.0, true)]), "the second outer ring");
        assert!(ends.within(&[ring(10.0, 10.0, true)]), "an end on a corner");
        assert!(ends.within(&[ring(10.3, 10.0, true)]), "an end 30 cm outside a wall");
        assert!(!ends.within(&[ring(11.0, 10.0, true)]), "an end 1 m outside a wall");
        assert!(!ends.within(&[ring(50.0, 10.0, true)]), "a building under the cable");
    }
}
