//! The top of the ground band over a pit of the terrain (`rims`).

use std::collections::HashMap;

use super::align::joins;
use super::network::Network;
use super::{Classes, HARD_M};

/// Per sample of `samples` (segment, t, the highest terrain across its way), the highest terrain that the ground
/// band of its way reaches to. Each side of the sample sees the samples along its stroke within a descent of HARD_M:
/// a sample counts its height less the descent along the ways to it, each at the grade of its class, the lowest that
/// the ways can lie when they leave that terrain at their grades. Where the stroke ends at other ways, the side sees
/// the lowest of what each way that runs through there lets it see, or each way that leaves there where none runs
/// through; a way without a grade is not passed. The band reaches to the lower of the two sides' highest. So it
/// gives way where the ways cross a pit whose sides rise faster than they can descend, and nowhere else: on a slope,
/// over a crest, at a dead end and on a way without a grade the highest of one side is the terrain at the sample.
pub(crate) fn rims(net: &Network, classes: &Classes, samples: &[(usize, f64, f64)]) -> Vec<f64> {
    let mut on: Vec<Vec<(f64, f64, usize)>> = vec![Vec::new(); net.length.len()];
    for (k, &(s, t, high)) in samples.iter().enumerate() {
        on[s].push((t * net.length[s], high, k));
    }
    let walk = Walk::new(net, classes, on);
    let mut out: Vec<f64> = samples.iter().map(|e| e.2).collect();
    for (s, own) in walk.on.iter().enumerate().filter(|(_, own)| !own.is_empty()) {
        let g = walk.grade(net.segment_way[s]);
        if !g.is_finite() {
            continue;
        }
        let v = net.segment_start[s];
        let (back, ahead) = (walk.beyond(v, -1, 0.0), walk.beyond(v + 1, 1, 0.0));
        let length = net.length[s];
        for &(x, high, k) in own {
            let near = |side: f64| {
                let seen = own.iter().filter(|e| (e.0 - x) * side >= 0.0 && g * (e.0 - x).abs() <= HARD_M);
                seen.fold(high, |m, e| m.max(e.1 - g * (e.0 - x).abs()))
            };
            let behind = near(-1.0).max(sight(&back, HARD_M - g * x) - g * x);
            let before = near(1.0).max(sight(&ahead, HARD_M - g * (length - x)) - g * (length - x));
            out[k] = behind.min(before);
        }
    }
    out
}

/// The highest of a list of `Walk::beyond` within a descent of `budget`.
fn sight(list: &[(f64, f64)], budget: f64) -> f64 {
    match list.partition_point(|e| e.0 <= budget) {
        0 => f64::NEG_INFINITY,
        k => list[k - 1].1,
    }
}

struct Walk<'a> {
    net: &'a Network,
    classes: &'a Classes,
    links: Vec<[Option<(usize, bool)>; 2]>,
    way_of: Vec<usize>,
    /// Per variable where ways meet, their vertices there.
    meeting: HashMap<usize, Vec<usize>>,
    /// Per segment, its samples: metres from its start, height, index.
    on: Vec<Vec<(f64, f64, usize)>>,
}

impl<'a> Walk<'a> {
    fn new(net: &'a Network, classes: &'a Classes, on: Vec<Vec<(f64, f64, usize)>>) -> Self {
        let mut way_of = vec![0; net.vertex_xy.len()];
        for w in 0..net.way_first.len() {
            way_of[net.way_first[w]..=net.way_last[w]].fill(w);
        }
        let mut meeting: HashMap<usize, Vec<usize>> = HashMap::new();
        for v in (0..net.vertex_xy.len()).filter(|&v| net.vertex_junction[v]) {
            meeting.entry(net.vertex_var[v]).or_default().push(v);
        }
        Walk { net, classes, links: joins(net), way_of, meeting, on }
    }

    fn grade(&self, w: usize) -> f64 {
        self.classes.rows[self.net.rule[w]].grade
    }

    /// What lies past vertex v, from it along its way by `step` and on along the stroke, from a descent of `gone`
    /// within one of HARD_M: per descent, the highest height less its descent up to there, sorted by descent. At an
    /// end of the stroke where other ways meet, the lowest of what each way that leaves there gives that sees
    /// anything: of the ways whose stroke runs through the point if there are any, the road that a side leaves.
    fn beyond(&self, mut v: usize, mut step: i64, mut gone: f64) -> Vec<(f64, f64)> {
        let net = self.net;
        let mut out = Vec::new();
        loop {
            let w = self.way_of[v];
            if v == if step > 0 { net.way_last[w] } else { net.way_first[w] } {
                if let Some((next, at_last)) = self.links[w][usize::from(step > 0)] {
                    (v, step) = if at_last { (net.way_last[next], -1) } else { (net.way_first[next], 1) };
                    continue;
                }
                let others: Vec<usize> =
                    self.meeting.get(&net.vertex_var[v]).into_iter().flatten().copied().filter(|&u| u != v).collect();
                let through = |u: usize| {
                    let w = self.way_of[u];
                    let end = [net.way_first[w], net.way_last[w]].iter().position(|&e| e == u);
                    end.is_none_or(|end| self.links[w][end].is_some())
                };
                let any = others.iter().any(|&u| through(u));
                let leaves = others.into_iter().filter(|&u| !any || through(u));
                let arms: Vec<Vec<(f64, f64)>> = (leaves.flat_map(|u| {
                    let (first, last) = (net.way_first[self.way_of[u]], net.way_last[self.way_of[u]]);
                    [(-1, u > first), (1, u < last)].into_iter().filter(|e| e.1).map(move |e| (u, e.0))
                }))
                .map(|(u, step)| self.beyond(u, step, gone))
                .filter(|arm| !arm.is_empty())
                .collect();
                let mut at: Vec<f64> = arms.iter().flatten().map(|e| e.0).collect();
                at.sort_by(f64::total_cmp);
                out.extend(
                    at.into_iter().map(|d| (d, arms.iter().map(|arm| sight(arm, d)).fold(f64::INFINITY, f64::min))),
                );
                break;
            }
            let (u, g) = ((v as i64 + step) as usize, self.grade(w));
            if !g.is_finite() {
                break;
            }
            let s = v.min(u) - w;
            let length = net.length[s];
            let from = |x: f64| gone + g * if step > 0 { x } else { length - x };
            let seen = self.on[s].iter().map(|&(x, high, _)| (from(x), high - from(x)));
            out.extend(seen.filter(|&(d, _)| d <= HARD_M));
            gone += g * length;
            if gone >= HARD_M {
                break;
            }
            v = u;
        }
        out.sort_by(|p, q| p.0.total_cmp(&q.0));
        let rise = |best: &mut f64, (d, h): (f64, f64)| {
            *best = best.max(h);
            Some((d, *best))
        };
        out.into_iter().scan(f64::NEG_INFINITY, rise).collect()
    }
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
        // A valley with sides of 30 %: a primary road (12 %) sees from its bottom the terrain within a descent of
        // HARD_M, 66.7 m up each side, less its grade over that run.
        let valley = |e: f64, _: f64| 500.0 + 0.3 * e.abs();
        let (high, rim) = at(&rims_of(&road("primary"), valley), 0.0, 0.0);
        assert!((rim - (high + (0.3 - 0.12) * HARD_M / 0.12)).abs() < 0.3, "{high} {rim}");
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
        // The same ways on a slope of 30 % east, with the side road climbing 30 % north: the through road runs on
        // along its stroke at the junction, so the side road that climbs from it is no rim of the through road.
        let slope = |e: f64, n: f64| 500.0 + 0.3 * e + 0.3 * n.max(0.0);
        let through = rims_of(&ways[..3], slope).into_iter().filter(|r| r.0 .1.abs() < 0.01);
        assert!(through.into_iter().all(|r| r.2 == r.1));
    }
}
