//! Properties over generated routes. Each one holds for every route the generator makes, so one
//! test stands for a family of examples. The generator is a fixed xorshift stream: a failure
//! names its seed, and the same seed makes the same route again.

use obc_elevation::DeadBand;
use obc_formats::io::SliceSource;
use obc_map_scene::ground_dist_m;
use obc_route::{RouteIndex, RouteMatch, RoutePoint, RouteReader};

use crate::common::{convert, route_points};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// A value in `lo..hi`.
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn chance(&mut self, percent: f64) -> bool {
        self.range(0.0, 100.0) < percent
    }
}

/// One raw track point: µdeg and an optional whole-metre height.
type Raw = (i32, i32, Option<i16>);

const LAT0: i32 = 48_000_000;
const M_PER_UDEG: f64 = 0.111_32;

/// What a generated track contains besides ordinary steps.
#[derive(Clone, Copy)]
struct Shape {
    /// The heading stays within this many radians of east, so the track never meets itself.
    max_turn: f64,
    /// Steps of 1.5 to 6 km, which the converter must split to fit its 16-bit deltas.
    long_spans: bool,
    /// Runs of points with no `<ele>`.
    gaps: bool,
    /// A coordinate repeated with another height: a step of no length.
    repeats: bool,
}

fn track(rng: &mut Rng, n: usize, shape: Shape) -> Vec<Raw> {
    let cos_lat = (LAT0 as f64 * 1e-6).to_radians().cos();
    let (mut lon, mut lat, mut ele) = (7_800_000.0_f64, LAT0 as f64, 400.0_f64);
    let (mut heading, mut gap) = (0.0_f64, 0u32);
    let mut out: Vec<Raw> = Vec::with_capacity(n);
    for _ in 0..n {
        if shape.gaps && gap == 0 && rng.chance(4.0) {
            gap = rng.range(1.0, 7.0) as u32;
        }
        let height = (gap == 0).then_some(ele.round() as i16);
        gap = gap.saturating_sub(1);
        out.push((lon.round() as i32, lat.round() as i32, height));
        if shape.repeats && rng.chance(8.0) {
            let &(lon, lat, _) = out.last().unwrap();
            ele = (ele + rng.range(-80.0, 80.0)).clamp(0.0, 3000.0);
            out.push((lon, lat, Some(ele.round() as i16)));
        }
        heading = (heading + rng.range(-0.6, 0.6)).clamp(-shape.max_turn, shape.max_turn);
        let step_m =
            if shape.long_spans && rng.chance(3.0) { rng.range(1_500.0, 6_000.0) } else { rng.range(5.0, 120.0) };
        lon += step_m * heading.cos() / (M_PER_UDEG * cos_lat);
        lat += step_m * heading.sin() / M_PER_UDEG;
        ele = (ele + rng.range(-6.0, 6.0)).clamp(0.0, 3000.0);
    }
    out
}

fn gpx(raw: &[Raw]) -> String {
    let degrees = |udeg: i32| format!("{}.{:06}", udeg / 1_000_000, udeg % 1_000_000);
    let mut s = String::from("<gpx><trk><trkseg>");
    for &(lon, lat, ele) in raw {
        s.push_str(&format!("<trkpt lat=\"{}\" lon=\"{}\">", degrees(lat), degrees(lon)));
        if let Some(ele) = ele {
            s.push_str(&format!("<ele>{ele}</ele>"));
        }
        s.push_str("</trkpt>");
    }
    s.push_str("</trkseg></trk></gpx>");
    s
}

/// Metres from `p` to the segment `a`-`b`, on the local flat metric.
fn seg_dist_m(p: (i32, i32), a: (i32, i32), b: (i32, i32)) -> f64 {
    let cos_lat = (p.1 as f64 * 1e-6).to_radians().cos();
    let metres = |q: (i32, i32)| ((q.0 - p.0) as f64 * M_PER_UDEG * cos_lat, (q.1 - p.1) as f64 * M_PER_UDEG);
    let ((ax, ay), (bx, by)) = (metres(a), metres(b));
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { (-(ax * dx + ay * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    (ax + t * dx).hypot(ay + t * dy)
}

/// The nearest of the `span` segments of `line` from segment `from` on: its index and metres to it.
fn nearest_m(p: (i32, i32), line: &[RoutePoint], from: usize, span: usize) -> (usize, f64) {
    if line.len() == 1 {
        return (0, seg_dist_m(p, (line[0].lon, line[0].lat), (line[0].lon, line[0].lat)));
    }
    let ahead = line.windows(2).enumerate().skip(from).take(span);
    ahead
        .map(|(i, w)| (i, seg_dist_m(p, (w[0].lon, w[0].lat), (w[1].lon, w[1].lat))))
        .fold((from, f64::INFINITY), |best, next| if next.1 < best.1 { next } else { best })
}

/// A converted route is its GPX track. The stored line starts and ends where the track does and
/// passes every track point, the header states what a walk of the stored points measures, and the
/// reader's interval walk agrees with the header over any split.
#[test]
fn a_converted_route_is_its_track_and_its_header_is_a_walk_of_its_points() {
    let wild = Shape { max_turn: f64::INFINITY, long_spans: true, gaps: true, repeats: false };
    let shapes = [
        wild,
        Shape { gaps: false, ..wild },
        Shape { long_spans: false, ..wild },
        Shape { repeats: true, gaps: false, ..wild },
        Shape { repeats: true, ..wild },
    ];
    for seed in 1..=10u64 {
        let shape = shapes[seed as usize % shapes.len()];
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let n = rng.range(2.0, 900.0) as usize;
        let mut raw = track(&mut rng, n, shape);
        if seed == 10 {
            raw.iter_mut().for_each(|p| p.2 = None);
        }
        let bytes = convert("Generated", &gpx(&raw));
        let src = SliceSource(&bytes);
        let idx = RouteIndex::read(&src).unwrap_or_else(|e| panic!("seed {seed}: {e:?}"));
        let r = RouteReader::new(&idx, &src);
        let stored = route_points(&bytes);
        let (first, last) = (raw[0], raw[raw.len() - 1]);

        assert_eq!((stored[0].lon, stored[0].lat), (first.0, first.1), "seed {seed}: the start");
        let end = stored[stored.len() - 1];
        assert_eq!((end.lon, end.lat), (last.0, last.1), "seed {seed}: the end");
        assert_eq!(idx.point_count as usize, stored.len(), "seed {seed}");
        // A wrapped 16-bit delta or a dropped corner is kilometres or tens of metres off. These
        // tracks turn sharply and change height at most steps, so few points are dropped; the bound
        // says nothing about a long gentle bend.
        // Track and line run in the same order, so the search never goes back.
        let mut near = 0;
        for &(lon, lat, _) in &raw {
            let (at, off) = nearest_m((lon, lat), &stored, near, 64);
            near = at;
            assert!(off <= 3.0, "seed {seed}: the track point ({lon}, {lat}) is {off} m off the stored line");
        }

        let mut distance = 0.0_f64;
        let mut band = DeadBand::<f64>::new();
        let (mut lo, mut hi) = (i16::MAX, i16::MIN);
        for (i, p) in stored.iter().enumerate() {
            if i > 0 {
                distance += ground_dist_m((stored[i - 1].lon, stored[i - 1].lat), (p.lon, p.lat)) as f64;
            }
            match p.elevation() {
                Some(ele) => {
                    band.push(f64::from(ele));
                    (lo, hi) = (lo.min(ele), hi.max(ele));
                }
                None => band.pause(),
            }
        }
        let measured = raw.iter().any(|p| p.2.is_some());
        assert_eq!(r.total_distance_m, distance as u32, "seed {seed}: the header distance");
        assert_eq!((r.min_ele_m, r.max_ele_m), if measured { (lo, hi) } else { (0, 0) }, "seed {seed}");
        assert_eq!(r.has_elevation(), measured, "seed {seed}");
        // A step of no length adds no climb to the header, so the plain walk above differs there.
        if !shape.repeats {
            assert_eq!(
                (r.total_ascent_m, r.total_descent_m),
                (band.ascent() as u32, band.descent() as u32),
                "seed {seed}: the header climb"
            );
        }

        let total = r.total_distance_m;
        let whole = r.interval_facts(0, total).unwrap();
        assert_eq!(whole.distance_m(), total, "seed {seed}");
        assert_eq!((whole.ascent_m, whole.descent_m), (r.total_ascent_m, r.total_descent_m), "seed {seed}");
        assert_eq!(whole.complete_elevation(), raw.iter().all(|p| p.2.is_some()), "seed {seed}");
        for _ in 0..6 {
            let split = rng.range(0.0, total as f64 + 1.0) as u32;
            let (a, b) = (r.interval_facts(0, split).unwrap(), r.interval_facts(split, total).unwrap());
            assert_eq!(a.distance_m() + b.distance_m(), total, "seed {seed}: split at {split}");
            assert_eq!(a.ascent_m + b.ascent_m, whole.ascent_m, "seed {seed}: split at {split}");
            assert_eq!(a.descent_m + b.descent_m, whole.descent_m, "seed {seed}: split at {split}");

            let at = r.position_at(split).unwrap();
            assert_eq!(at.progress_m, split, "seed {seed}");
            let (_, off) = nearest_m((at.lon, at.lat), &stored, 0, usize::MAX);
            assert!(off <= 1.0, "seed {seed}: the position at {split} m is {off} m off the stored line");
        }
        let finish = r.position_at(total + 1_000).unwrap();
        assert_eq!(finish.progress_m, total, "seed {seed}: a position past the end is the end");
        assert!(seg_dist_m((finish.lon, finish.lat), (end.lon, end.lat), (end.lon, end.lat)) <= 1.0, "seed {seed}");
    }
}

/// A rider on the line is on the route at the place they are, forward, backward and across chunk
/// seams. A rider well beside it is off the route with progress held, and is back at once on return.
#[test]
fn the_matcher_follows_a_rider_along_any_line_and_holds_progress_beside_it() {
    for seed in 1..=3u64 {
        let mut rng = Rng(seed.wrapping_mul(0xD1B5_4A32_D192_ED03));
        // Within 50° of east: a point 80 m north of the line is then at least 51 m from all of it.
        let shape = Shape { max_turn: 50.0_f64.to_radians(), long_spans: false, gaps: false, repeats: false };
        let bytes = convert("Generated", &gpx(&track(&mut rng, 400, shape)));
        let src = SliceSource(&bytes);
        let idx = RouteIndex::read(&src).unwrap();
        let r = RouteReader::new(&idx, &src);
        assert!(r.chunks().len() > 1, "seed {seed}: the line crosses a chunk seam");
        let total = r.total_distance_m;

        let mut matcher = RouteMatch::new();
        let (mut at, mut back_to, mut held) = (0u32, None::<u32>, 0u32);
        while at < total {
            let p = r.position_at(at).unwrap();
            if back_to.is_none() && rng.chance(4.0) {
                let beside = matcher.update(p.lon, p.lat + (80.0 / M_PER_UDEG) as i32, &r);
                assert!(beside.off_route && beside.dist_m > 25, "seed {seed}: beside {at} m: {beside:?}");
                assert_eq!(beside.progress_m, held, "seed {seed}: progress is held beside {at} m");
            }
            let on = matcher.update(p.lon, p.lat, &r);
            // Both sides sum single-precision segment lengths, over 40 km of them.
            assert!(!on.off_route && on.progress_m.abs_diff(at) <= 5, "seed {seed}: on the line at {at} m: {on:?}");
            held = on.progress_m;

            match back_to {
                Some(turn) if at <= turn => back_to = None,
                Some(_) => at = at.saturating_sub(rng.range(3.0, 90.0) as u32),
                None if rng.chance(1.5) => back_to = Some(at.saturating_sub(rng.range(50.0, 600.0) as u32)),
                None => {}
            }
            if back_to.is_none() {
                at += rng.range(3.0, 90.0) as u32;
            }
        }
    }
}

/// The stored line keeps every track point within the converter's 1 m tolerance, on gentle bends
/// where each step alone looks straight as much as on sharp turns and zig-zags. The track is at one
/// height or has none, so only geometry decides which points stay. The slack covers the µdeg
/// rounding of the GPX coordinates and the converter's single-precision metres.
#[test]
fn the_stored_line_holds_every_track_point_within_the_tolerance() {
    let cos_lat = (LAT0 as f64 * 1e-6).to_radians().cos();
    for seed in 1..=40u64 {
        let mut rng = Rng(seed.wrapping_mul(0x94D0_49BB_1331_11EB));
        let step_m = rng.range(1.0, 20.0);
        let ele = (seed % 4 != 0).then_some(400);
        let (mut x, mut y, mut heading) = (0.0_f64, 0.0_f64, rng.range(-3.1, 3.1));
        let mut raw: Vec<Raw> = Vec::new();
        let mut put = |x: f64, y: f64| {
            raw.push((
                (7_800_000.0 + x / (M_PER_UDEG * cos_lat)).round() as i32,
                (LAT0 as f64 + y / M_PER_UDEG).round() as i32,
                ele,
            ))
        };
        put(x, y);
        for _ in 0..rng.range(1.0, 8.0) as usize {
            let length_m = rng.range(50.0, 4_000.0);
            let steps = (length_m / step_m) as usize + 1;
            // A bend turns by `step_m / radius` each step; a straight run by nothing.
            let turn = match rng.next() % 4 {
                0 => 0.0,
                1 | 2 => step_m / rng.range(200.0, 20_000.0) * if rng.chance(50.0) { 1.0 } else { -1.0 },
                _ => {
                    // A zig-zag: alternating sideways offsets of a few metres about a straight axis.
                    let amp = rng.range(0.3, 4.0);
                    for i in 1..=steps {
                        let side = if i % 2 == 0 { amp } else { -amp };
                        let (fx, fy) = (x + i as f64 * step_m * heading.cos(), y + i as f64 * step_m * heading.sin());
                        put(fx - side * heading.sin(), fy + side * heading.cos());
                    }
                    (x, y) = (x + steps as f64 * step_m * heading.cos(), y + steps as f64 * step_m * heading.sin());
                    heading += rng.range(-2.5, 2.5);
                    continue;
                }
            };
            for _ in 0..steps {
                heading += turn;
                (x, y) = (x + step_m * heading.cos(), y + step_m * heading.sin());
                put(x, y);
            }
            heading += if rng.chance(30.0) { rng.range(-2.5, 2.5) } else { 0.0 };
        }

        let stored = route_points(&convert("Generated", &gpx(&raw)));
        for &(lon, lat, _) in &raw {
            let (_, off) = nearest_m((lon, lat), &stored, 0, usize::MAX);
            assert!(
                off <= 1.05,
                "seed {seed}: step {step_m:.1} m: the track point ({lon}, {lat}) is {off:.2} m off the stored line"
            );
        }
    }
}
