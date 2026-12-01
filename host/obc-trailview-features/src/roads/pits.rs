//! The top of the ground band over a pit of the terrain (`rims`).

use std::collections::HashMap;

use super::align::joins;
use super::network::Network;
use super::Classes;

/// Per sample of `samples` (segment, t, the highest terrain across its way), the highest terrain that the ground
/// band of its way reaches to. Each side of the sample sees the terrain of the samples within the ramp length of
/// its class along its stroke, and from an end of the stroke where it meets other ways, along each of them; a
/// sample d metres away counts its height less the grade of the class × d, the lowest that the way can lie when it
/// leaves that terrain at its grade. The band reaches to the lower of the two sides' highest. So it gives way where
/// the way crosses a pit whose sides rise faster than its grade, and nowhere else: on a slope, over a crest, at a
/// dead end and on a way without a grade the highest of one side is the terrain at the sample.
pub(crate) fn rims(net: &Network, classes: &Classes, samples: &[(usize, f64, f64)]) -> Vec<f64> {
    let links = joins(net);
    let mut way_of = vec![0; net.vertex_xy.len()];
    for w in 0..net.way_first.len() {
        way_of[net.way_first[w]..=net.way_last[w]].fill(w);
    }
    let mut meeting: HashMap<usize, Vec<usize>> = HashMap::new();
    for v in (0..net.vertex_xy.len()).filter(|&v| net.vertex_junction[v]) {
        meeting.entry(net.vertex_var[v]).or_default().push(v);
    }
    // Per segment, its samples: metres from its start, height, index.
    let mut on: Vec<Vec<(f64, f64, usize)>> = vec![Vec::new(); net.length.len()];
    for (k, &(s, t, high)) in samples.iter().enumerate() {
        on[s].push((t * net.length[s], high, k));
    }
    // The samples past vertex v, from it along its way by `step` and on, within `budget` metres: (metres, height),
    // sorted by metres.
    let beyond = |v: usize, step: i64, budget: f64| -> Vec<(f64, f64)> {
        let (mut out, mut stack, mut seen) = (Vec::new(), vec![(v, step, 0.0)], HashMap::new());
        while let Some((v, step, gone)) = stack.pop() {
            let w = way_of[v];
            if v == if step > 0 { net.way_last[w] } else { net.way_first[w] } {
                match links[w][usize::from(step > 0)] {
                    Some((next, at_last)) => {
                        let (u, step) = if at_last { (net.way_last[next], -1) } else { (net.way_first[next], 1) };
                        stack.push((u, step, gone));
                    }
                    None => {
                        for &u in meeting.get(&net.vertex_var[v]).into_iter().flatten().filter(|&&u| u != v) {
                            let (first, last) = (net.way_first[way_of[u]], net.way_last[way_of[u]]);
                            stack.extend(
                                [(-1, u > first), (1, u < last)].into_iter().filter(|e| e.1).map(|e| (u, e.0, gone)),
                            );
                        }
                    }
                }
                continue;
            }
            let u = (v as i64 + step) as usize;
            let s = v.min(u) - w;
            if seen.get(&(s, step)).is_some_and(|&g| g <= gone) {
                continue;
            }
            seen.insert((s, step), gone);
            let length = net.length[s];
            let from = |x: f64| gone + if step > 0 { x } else { length - x };
            out.extend(on[s].iter().map(|&(x, high, _)| (from(x), high)).filter(|&(d, _)| d <= budget));
            if gone + length < budget {
                stack.push((u, step, gone + length));
            }
        }
        out.sort_by(|p, q| p.0.total_cmp(&q.0));
        out
    };
    let mut out: Vec<f64> = samples.iter().map(|e| e.2).collect();
    for (s, own) in on.iter().enumerate().filter(|(_, own)| !own.is_empty()) {
        let class = &classes.rows[net.rule[net.segment_way[s]]];
        let (reach, grade) = (class.ramp_m(), class.grade);
        if !grade.is_finite() {
            continue;
        }
        // The highest of a list within `metres` of its start, less the grade from there.
        let sight = |list: &[(f64, f64)], metres: f64| {
            list.iter().take_while(|e| e.0 <= metres).fold(f64::NEG_INFINITY, |m, e| m.max(e.1 - grade * e.0))
        };
        let v = net.segment_start[s];
        let (back, ahead) = (beyond(v, -1, reach), beyond(v + 1, 1, reach));
        let length = net.length[s];
        for &(x, high, k) in own {
            let near = |side: f64| {
                let seen = own.iter().filter(|e| (e.0 - x) * side >= 0.0 && (e.0 - x).abs() <= reach);
                seen.fold(high, |m, e| m.max(e.1 - grade * (e.0 - x).abs()))
            };
            let behind = near(-1.0).max(sight(&back, reach - x) - grade * x);
            let before = near(1.0).max(sight(&ahead, reach - (length - x)) - grade * (length - x));
            out[k] = behind.min(before);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::tests::{engelberg, plain, table, way};
    use super::super::Feature;
    use super::*;

    /// Per sample every 2 m along the ways of `features`, at most one per point: (east, north), the terrain
    /// `high` there and its rim, with the reach and the grade of each way's class.
    fn rims_of(features: &[Feature], high: impl Fn(f64, f64) -> f64) -> Vec<((f64, f64), f64, f64)> {
        let (place, classes) = (engelberg(), table().1);
        let net = Network::new(&features.iter().collect::<Vec<_>>(), &classes).unwrap();
        let (mut samples, mut at) = (Vec::new(), Vec::new());
        for s in 0..net.length.len() {
            let (p, q) = (net.vertex_xy[net.segment_start[s]], net.vertex_xy[net.segment_start[s] + 1]);
            let k = (net.length[s] / 2.0).ceil() as usize;
            let last = net.segment_start[s] + 1 == net.way_last[net.segment_way[s]];
            for j in 0..k + usize::from(last) {
                let t = j as f64 / k as f64;
                let (e, n) = place.east_north([p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]);
                samples.push((s, t, high(e, n)));
                at.push((e, n));
            }
        }
        let rims = rims(&net, &classes, &samples);
        let mut out: Vec<_> = at.into_iter().zip(samples).zip(rims).map(|((at, s), rim)| (at, s.2, rim)).collect();
        out.dedup_by(|a, b| (a.0 .0 - b.0 .0).hypot(a.0 .1 - b.0 .1) < 0.01);
        out
    }

    fn at(rims: &[((f64, f64), f64, f64)], e: f64, n: f64) -> (f64, f64) {
        let near = rims.iter().min_by(|a, b| (a.0 .0 - e).hypot(a.0 .1 - n).total_cmp(&(b.0 .0 - e).hypot(b.0 .1 - n)));
        near.map(|r| (r.1, r.2)).unwrap()
    }

    #[test]
    fn the_band_reaches_to_the_rims_of_a_pit_whose_sides_rise_faster_than_the_grade_and_nowhere_else() {
        let place = engelberg();
        let road = |class: &str| [way(class, place.line(&[(-300.0, 0.0), (300.0, 0.0)], Some(10.0)), plain)];
        // A valley with sides of 30 %: a primary road (12 %, a ramp of 8 m / 0.12) sees from its bottom the
        // terrain 66.7 m up each side less its grade over that run.
        let valley = |e: f64, _: f64| 500.0 + 0.3 * e.abs();
        let (high, rim) = at(&rims_of(&road("primary"), valley), 0.0, 0.0);
        assert!((rim - (high + (0.3 - 0.12) * 8.0 / 0.12)).abs() < 0.3, "{high} {rim}");
        // Sides gentler than the grade, a slope steeper than it, and a path, which has no grade: no rim.
        let gentle = |e: f64, _: f64| 500.0 + 0.1 * e.abs();
        let slope = |e: f64, _: f64| 500.0 + 0.3 * e;
        for (class, terrain) in
            [("primary", &gentle as &dyn Fn(f64, f64) -> f64), ("primary", &slope), ("path", &valley)]
        {
            assert!(rims_of(&road(class), terrain).iter().all(|r| r.2 == r.1), "{class}");
        }
    }

    #[test]
    fn a_way_that_ends_in_a_pit_sees_its_rims_along_the_ways_that_it_meets_and_a_dead_end_sees_none() {
        // A gully 15 m deep across the through road, which OSM splits at a junction at its bottom; a side road
        // leaves it there, and a dead end ends at the bottom of another gully.
        let place = engelberg();
        let gully = |e: f64, n: f64, c: f64| 15.0 * (-((e - c) / 15.0).powi(2) - (n / 15.0).powi(2)).exp();
        let high = move |e: f64, n: f64| 500.0 - gully(e, n, 0.0) - gully(e, n, 200.0) + 0.3 * n.max(0.0);
        let line = |corners: &[(f64, f64)]| place.line(corners, Some(10.0));
        let ways = [
            way("primary", line(&[(-150.0, 0.0), (0.0, 0.0)]), plain),
            way("primary", line(&[(0.0, 0.0), (150.0, 0.0)]), plain),
            way("tertiary", line(&[(0.0, 0.0), (0.0, 100.0)]), plain),
            way("tertiary", line(&[(200.0, 100.0), (200.0, 0.0)]), plain),
        ];
        let rims = rims_of(&ways, high);
        let (side, end) = (at(&rims, 0.0, 6.0), at(&rims, 200.0, 0.0));
        assert!(side.1 > side.0 + 5.0, "{side:?}");
        assert_eq!(end.1, end.0);
    }
}
