//! The ways of a solve as arrays: its variables, vertices and segments.

use super::{Classes, Feature, APPROACH_M, APPROACH_PATH_M, BESIDE_MIN_M, RAMP_M, ROUND_RUN_M, VERTEX_M};
use crate::metres;
use obc_ground_plan::mesh::details::capsule;

/// Two ways out run on in the look when they open at least this far: the cosine of their angle.
const LOOK_COS: f64 = -0.3;
/// A way out runs toward its point this far along it: the first segment of OSM can be a stub.
const LOOK_M: f64 = 8.0;
/// The legs of a hairpin lie closer than this cosine 8 m along. Chosen between a right angle, where an
/// L-bend's legs stand, and the 65 degrees of a road that turns round 4 m.
const FOLD_COS: f64 = 0.25;

/// The ways as arrays. An OSM vertex is an occurrence of a point in a way; ways that share a point
/// share its variable. Between two occurrences a way gets vertices so that no segment is longer
/// than VERTEX_M, and one at the approach distance of a side road. `vertex_*` lists every vertex of
/// every way in order; `a`, `b` are the variables of each segment between two vertices of a way.
pub(crate) struct Network {
    /// Per way: its feature and part.
    pub way_feature: Vec<(usize, usize)>,
    pub rule: Vec<usize>,
    pub free: Vec<bool>,
    /// Per way: whether it lies between decks: a way on the ground without a grade, shorter than two ramps, whose
    /// two ends each meet ends of bridges and nothing else, and that no way meets between them.
    pub between_decks: Vec<bool>,
    pub tunnel: Vec<bool>,
    pub ford: Vec<bool>,
    pub stones: Vec<bool>,
    pub gallery_bed: Vec<Option<(u32, i8)>>,
    pub layer: Vec<i64>,
    pub layered: Vec<bool>,
    pub indoor: Vec<bool>,
    pub half: Vec<f64>,
    pub outer: Vec<f64>,
    pub sidewalks: Vec<[Option<bool>; 2]>,
    pub osm_xy: Vec<[f64; 2]>,
    pub osm_way: Vec<usize>,
    pub osm_first: Vec<usize>,
    pub osm_var: Vec<usize>,
    pub osm_count: usize,
    /// Per OSM variable: whether two occurrences or more share it.
    pub junction: Vec<bool>,
    pub sides: Sides,
    /// The through roads of two ways: (occurrence, step) of each.
    pub pairs: Vec<[(usize, i64); 2]>,
    /// The ways out, (occurrence, step), that no through pair of the look holds.
    pub arms: Vec<(usize, i64)>,
    pub osm_position: Vec<usize>,
    pub vertex_xy: Vec<[f64; 2]>,
    pub vertex_var: Vec<usize>,
    pub vertex_osm: Vec<bool>,
    pub vertex_junction: Vec<bool>,
    pub count: usize,
    pub way_first: Vec<usize>,
    pub way_last: Vec<usize>,
    pub segment_start: Vec<usize>,
    pub a: Vec<usize>,
    pub b: Vec<usize>,
    pub segment_way: Vec<usize>,
    pub length: Vec<f64>,
}

/// A road way out of a junction: its occurrence, step, class, and the direction of its first segment.
type Road = (usize, i64, usize, [f64; 2]);

/// The side directions of the junctions: per side its occurrence, step and approach metres,
/// and the through directions of its junction as (occurrence, step), the second one None where there
/// is one.
#[derive(Default)]
pub(crate) struct Sides {
    pub occurrence: Vec<usize>,
    pub step: Vec<i64>,
    pub distance: Vec<f64>,
    pub fork: Vec<Option<Fork>>,
    pub through: Vec<[Option<(usize, i64)>; 2]>,
}

/// The extended approach's length, cut segment and fraction in walking order, and the inclusive OSM range of its through arm.
#[derive(Clone, Copy)]
pub(crate) struct Fork {
    pub length: f64,
    segment: usize,
    fraction: f64,
    pub arm: (usize, usize),
}

/// The points of a part without a vertex that repeats the one before it: it has no length to solve along.
pub(crate) fn distinct(points: &[[f64; 2]]) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::with_capacity(points.len());
    for &point in points {
        if out.last() != Some(&point) {
            out.push(point);
        }
    }
    out
}

/// Per point, its rank among the distinct points sorted by x, then y; and their count.
pub(crate) fn unique(points: &[[f64; 2]]) -> (Vec<usize>, usize) {
    let mut order: Vec<usize> = (0..points.len()).collect();
    order.sort_by(|&i, &k| points[i].partial_cmp(&points[k]).unwrap());
    let mut rank = vec![0; points.len()];
    let mut count = 0;
    for (n, &i) in order.iter().enumerate() {
        if n > 0 && points[i] != points[order[n - 1]] {
            count += 1;
        }
        rank[i] = count;
    }
    (rank, if points.is_empty() { 0 } else { count + 1 })
}

pub(crate) fn hypot(d: [f64; 2]) -> f64 {
    d[0].hypot(d[1])
}

pub(crate) fn sub(p: [f64; 2], q: [f64; 2]) -> [f64; 2] {
    [p[0] - q[0], p[1] - q[1]]
}

pub(crate) fn dot(p: [f64; 2], q: [f64; 2]) -> f64 {
    p[0] * q[0] + p[1] * q[1]
}

impl Network {
    pub fn new(features: &[&Feature], classes: &Classes) -> Option<Network> {
        let mut way_feature = Vec::new();
        let mut xys = Vec::new();
        for (f, feature) in features.iter().enumerate() {
            for (p, points) in feature.parts.iter().enumerate() {
                let xy = distinct(points);
                if xy.len() >= 2 {
                    way_feature.push((f, p));
                    xys.push(xy);
                }
            }
        }
        if xys.is_empty() {
            return None;
        }
        let of =
            |get: &dyn Fn(&Feature) -> bool| way_feature.iter().map(|&(f, _)| get(features[f])).collect::<Vec<_>>();
        let (free, tunnel, ford, stones) = (of(&|f| f.free), of(&|f| f.tunnel), of(&|f| f.ford), of(&|f| f.stones));
        let gallery_bed = way_feature.iter().map(|&(f, _)| features[f].gallery_bed).collect();
        let (layered, indoor) = (of(&|f| f.layered), of(&|f| f.indoor));
        let rule: Vec<usize> = way_feature.iter().map(|&(f, _)| features[f].rule).collect();
        let layer: Vec<i64> = way_feature.iter().map(|&(f, _)| features[f].layer).collect();
        let half: Vec<f64> = way_feature.iter().map(|&(f, _)| features[f].half).collect();
        let outer: Vec<f64> = way_feature.iter().map(|&(f, _)| features[f].outer).collect();
        let sidewalks = way_feature.iter().map(|&(f, _)| features[f].sidewalks).collect();
        let counts: Vec<usize> = xys.iter().map(Vec::len).collect();
        let osm_xy: Vec<[f64; 2]> = xys.concat();
        let osm_way: Vec<usize> = counts.iter().enumerate().flat_map(|(w, &c)| std::iter::repeat_n(w, c)).collect();
        let mut osm_first = Vec::with_capacity(counts.len());
        let mut total = 0;
        for &c in &counts {
            osm_first.push(total);
            total += c;
        }
        let (osm_var, osm_count) = unique(&osm_xy);
        let mut last = vec![false; osm_xy.len()];
        for (w, &c) in counts.iter().enumerate() {
            last[osm_first[w] + c - 1] = true;
        }
        // OSM segments, from occurrence sa to sa + 1.
        let sa: Vec<usize> = (0..osm_xy.len()).filter(|&i| !last[i]).collect();
        let d: Vec<[f64; 2]> = sa.iter().map(|&s| sub(osm_xy[s + 1], osm_xy[s])).collect();
        let lengths: Vec<f64> =
            sa.iter().zip(&d).map(|(&s, d)| hypot(*d) * metres(osm_xy[s][1] + d[1] / 2.0)).collect();
        let mut segment_of = vec![usize::MAX; osm_xy.len()];
        for (n, &s) in sa.iter().enumerate() {
            segment_of[s] = n;
        }
        let mut occurrences = vec![0usize; osm_count];
        for &v in &osm_var {
            occurrences[v] += 1;
        }
        let junction: Vec<bool> = occurrences.iter().map(|&c| c >= 2).collect();
        let mut at = vec![Vec::new(); osm_count];
        for (i, &v) in osm_var.iter().enumerate() {
            at[v].push(i);
        }
        // Per OSM variable: whether a bridge or a tunnel has it.
        let deck: Vec<bool> = at.iter().map(|o| o.iter().any(|&j| free[osm_way[j]])).collect();
        let between_decks = (0..counts.len())
            .map(|w| {
                let (first, end) = (osm_first[w], osm_first[w] + counts[w] - 1);
                let decked = |i: usize| {
                    let mut others = at[osm_var[i]].iter().filter(|&&j| osm_way[j] != w).peekable();
                    let deck = |j: usize| (j == osm_first[osm_way[j]] || last[j]) && free[osm_way[j]];
                    others.peek().is_some() && others.all(|&j| deck(j) && !tunnel[osm_way[j]])
                };
                !free[w]
                    && !classes.rows[rule[w]].grade.is_finite()
                    && (first..end).map(|i| lengths[segment_of[i]]).sum::<f64>() < 2.0 * RAMP_M
                    && (first + 1..end).all(|i| occurrences[osm_var[i]] == 1)
                    && decked(first)
                    && decked(end)
            })
            .collect();
        let mut net = Network {
            way_feature,
            rule,
            free,
            between_decks,
            tunnel,
            ford,
            stones,
            gallery_bed,
            layer,
            layered,
            indoor,
            half,
            outer,
            sidewalks,
            osm_xy,
            osm_way,
            osm_first,
            osm_var,
            osm_count,
            junction,
            sides: Sides::default(),
            pairs: Vec::new(),
            arms: Vec::new(),
            osm_position: Vec::new(),
            vertex_xy: Vec::new(),
            vertex_var: Vec::new(),
            vertex_osm: Vec::new(),
            vertex_junction: Vec::new(),
            count: 0,
            way_first: Vec::new(),
            way_last: Vec::new(),
            segment_start: Vec::new(),
            a: Vec::new(),
            b: Vec::new(),
            segment_way: Vec::new(),
            length: Vec::new(),
        };
        net.junction_sides(&last, classes);
        // The cuts of each OSM segment: evenly spaced, and at the approach distance of a side road.
        // An approach cut within a metre of the one before it on its segment goes, and so does a
        // regular cut within a metre of an approach cut.
        let mut approach: Vec<(usize, f64)> = Vec::new();
        let mut back: Vec<(usize, i64)> =
            net.sides.occurrence.iter().copied().zip(net.sides.step.iter().copied()).collect();
        back.sort_unstable();
        for i in 0..net.sides.occurrence.len() {
            let (occurrence, step, distance) = (net.sides.occurrence[i], net.sides.step[i], net.sides.distance[i]);
            let first = segment_of[if step == 1 { occurrence } else { occurrence - 1 }];
            let fork = net.fork(i, classes, &segment_of, &lengths, &deck, &back);
            net.sides.fork.push(fork);
            let mut cut = |s: usize, t: f64| approach.push((s, if step == 1 { t } else { 1.0 - t }));
            // The ordinary cut may be the only pin on a short link approached from both ends.
            if lengths[first] > distance + 1.0 && fork.is_none_or(|f| f.length > distance + 1.0) {
                cut(first, distance / lengths[first]);
            }
            if let Some(f) = fork {
                if f.fraction > 0.0 && f.fraction < 1.0 {
                    cut(f.segment, f.fraction);
                }
            }
        }
        approach.sort_by(|p, q| p.partial_cmp(q).unwrap());
        let mut kept: Vec<(usize, f64)> = Vec::with_capacity(approach.len());
        for (n, &(s, t)) in approach.iter().enumerate() {
            if n == 0 || !(approach[n - 1].0 == s && (t - approach[n - 1].1) * lengths[s] < 1.0) {
                kept.push((s, t));
            }
        }
        // Per OSM segment, its cuts in order.
        let mut cuts: Vec<Vec<f64>> = vec![Vec::new(); sa.len()];
        let mut at = 0;
        for (s, cut) in cuts.iter_mut().enumerate() {
            let begin = at;
            while at < kept.len() && kept[at].0 == s {
                at += 1;
            }
            let approaches = &kept[begin..at];
            let regular = (lengths[s] / VERTEX_M).ceil().max(1.0) as usize;
            for k in 1..regular {
                let t = k as f64 / regular as f64;
                if !approaches.iter().any(|&(_, other)| (t - other).abs() * lengths[s] <= 1.0) {
                    cut.push(t);
                }
            }
            cut.extend(approaches.iter().map(|&(_, t)| t));
            cut.sort_by(|p, q| p.partial_cmp(q).unwrap());
        }
        let cut_count: usize = cuts.iter().map(Vec::len).sum();
        let total = net.osm_xy.len() + cut_count;
        net.osm_position = Vec::with_capacity(net.osm_xy.len());
        net.vertex_xy = Vec::with_capacity(total);
        net.vertex_var = Vec::with_capacity(total);
        net.vertex_osm = Vec::with_capacity(total);
        let mut next_var = net.osm_count;
        for (o, &s) in segment_of.iter().enumerate() {
            net.osm_position.push(net.vertex_xy.len());
            net.vertex_xy.push(net.osm_xy[o]);
            net.vertex_var.push(net.osm_var[o]);
            net.vertex_osm.push(true);
            if s != usize::MAX {
                for &t in &cuts[s] {
                    let (p, d) = (net.osm_xy[o], d[s]);
                    net.vertex_xy.push([p[0] + t * d[0], p[1] + t * d[1]]);
                    net.vertex_var.push(next_var);
                    next_var += 1;
                    net.vertex_osm.push(false);
                }
            }
        }
        net.vertex_junction = (0..total).map(|v| net.vertex_osm[v] && net.junction[net.vertex_var[v]]).collect();
        net.count = next_var;
        net.way_first = net.osm_first.iter().map(|&o| net.osm_position[o]).collect();
        net.way_last = (0..counts.len()).map(|w| net.osm_position[net.osm_first[w] + counts[w] - 1]).collect();
        for w in 0..counts.len() {
            for v in net.way_first[w]..net.way_last[w] {
                net.segment_start.push(v);
                net.a.push(net.vertex_var[v]);
                net.b.push(net.vertex_var[v + 1]);
                net.segment_way.push(w);
                let (pa, pb) = (net.vertex_xy[v], net.vertex_xy[v + 1]);
                net.length.push(hypot(sub(pb, pa)) * metres((pa[1] + pb[1]) / 2.0));
            }
        }
        Some(net)
    }

    /// Extend the approach over the side's overlap with a through arm, connected from the junction; of the two arms,
    /// the longer. No angle test: OSM often draws a side's first metres steeply before it runs on beside the road.
    /// The side's cross-section is within `outer` of a through segment where the side's centre line is within `outer`
    /// of the segment widened by the cross-section, a parallelogram: of its edges or its midline, exact while the side
    /// is at most twice as wide as the band. The band ends flat at the junction, so a side straight on from a single
    /// arm keeps its short approach, and a square side extends to the edge of the band. It extends as far over the
    /// ground plan's corner round of the two, where the junction's region ends: a circle of the lesser corner radius
    /// that touches the side's carriageway edge overlaps the arm's carriageway up to the round's foot, within
    /// ROUND_RUN_M. The approach ends before a vertex that a bridge or a tunnel shares, which holds its own height.
    fn fork(
        &self,
        i: usize,
        classes: &Classes,
        segment_of: &[usize],
        lengths: &[f64],
        deck: &[bool],
        back: &[(usize, i64)],
    ) -> Option<Fork> {
        let (start, step) = (self.sides.occurrence[i], self.sides.step[i]);
        let side = self.osm_way[start];
        let ground = |w: usize| !self.free[w] && !self.indoor[w] && !classes.rows[self.rule[w]].rail;
        if !ground(side) {
            return None;
        }
        let unit = metres(self.osm_xy[start][1]);
        let walk = |mut o: usize, step: i64| {
            let mut left = BESIDE_MIN_M;
            std::iter::from_fn(move || {
                let next = (o as i64 + step) as usize;
                if left <= 0.0 || self.osm_way.get(next) != Some(&self.osm_way[o]) {
                    return None;
                }
                let s = segment_of[o.min(next)];
                let edge = (o, next, s);
                left -= lengths[s];
                o = next;
                if self.junction[self.osm_var[o]] {
                    left = 0.0;
                }
                Some(edge)
            })
        };
        // A side whose next shared vertex is a junction that it leaves as a side too holds to the middle at most,
        // where the ground plan's two regions meet: the two holds never cross.
        let (mut run, mut o) = (0.0, start);
        let far = loop {
            let next = (o as i64 + step) as usize;
            if self.osm_way.get(next) != Some(&side) {
                break None;
            }
            run += lengths[segment_of[o.min(next)]];
            o = next;
            if self.junction[self.osm_var[o]] {
                break Some(o);
            }
        };
        let limit = match far {
            Some(v) if back.binary_search(&(v, -step)).is_ok() => BESIDE_MIN_M.min(run / 2.0),
            _ => BESIDE_MIN_M,
        };
        let extend = |a: usize, forward: i64| {
            let through = self.osm_way[a];
            if !ground(through) || self.layer[side] != self.layer[through] {
                return None;
            }
            let outer = self.outer[through];
            // The ground plan's corner round: tangent to both carriageways' facing edges.
            // At a path fork, release at separation so a shallow split can follow the hillside.
            let round = if self.rule[through] >= classes.path {
                0.0
            } else {
                classes.rows[self.rule[side]].corner_radius_m.min(classes.rows[self.rule[through]].corner_radius_m)
            };
            let b = walk(a, forward).last()?.1;
            let arm = (a.min(b), a.max(b));
            let (junction, first) = (self.osm_xy[a], sub(self.osm_xy[(a as i64 + forward) as usize], self.osm_xy[a]));
            let along_arm = [first[0] / hypot(first), first[1] / hypot(first)];
            let mut along = 0.0;
            let mut spans = Vec::new();
            let mut edges = walk(start, step).peekable();
            while let Some((u, v, s)) = edges.next() {
                if deck[self.osm_var[v]] {
                    return (along > self.sides.distance[i]).then_some(Fork {
                        length: along,
                        segment: s,
                        fraction: 0.0,
                        arm,
                    });
                }
                let p = self.osm_xy[u];
                let d = sub(self.osm_xy[v], p);
                let length = hypot(d) * unit;
                let round_run = (ROUND_RUN_M - along) / length;
                let across = self.half[side] / length;
                let h = [-d[1] * across, d[0] * across];
                let off = (self.half[side] + round) / length;
                let centre = [-d[1] * off, d[0] * off];
                let (plus, minus) = (|q: [f64; 2]| [q[0] + h[0], q[1] + h[1]], |q: [f64; 2]| sub(q, h));
                // Where the cross-section reaches past the junction along the arm: linear in s.
                let (c0, c1) = (dot(sub(p, junction), along_arm) + dot(h, along_arm).abs(), dot(d, along_arm));
                let (past_lo, past_hi) = match c1 {
                    c if c > 0.0 => (-c0 / c, 1.0),
                    c if c < 0.0 => (0.0, -c0 / c),
                    _ if c0 >= 0.0 => (0.0, 1.0),
                    _ => (1.0, 0.0),
                };
                spans.clear();
                for k in arm.0..arm.1 {
                    let (a, b) = (self.osm_xy[k], self.osm_xy[k + 1]);
                    let edges =
                        [(a, b), (minus(a), minus(b)), (plus(a), plus(b)), (minus(a), plus(a)), (minus(b), plus(b))];
                    spans.extend(
                        edges
                            .into_iter()
                            .filter_map(|(e, f)| capsule(p, d, e, f, outer / unit))
                            .chain(
                                [sub(p, centre), [p[0] + centre[0], p[1] + centre[1]]]
                                    .into_iter()
                                    .filter_map(|q| capsule(q, d, a, b, (self.half[through] + round) / unit))
                                    .map(|(lo, hi)| (lo, hi.min(round_run))),
                            )
                            .map(|(lo, hi)| (lo.max(past_lo), hi.min(past_hi)))
                            .filter(|(lo, hi)| lo <= hi),
                    );
                }
                spans.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
                let mut end = 0.0_f64;
                for &(lo, hi) in &spans {
                    if lo > end {
                        break;
                    }
                    end = end.max(hi);
                }
                let mut offset = (end * length).min(limit - along);
                if end == 1.0 && along + length < limit && edges.peek().is_some() {
                    along += length;
                    continue;
                }
                // Snap near-coincident cuts once, so the pin and the alignment use the same end.
                if offset < super::curve::LEAST_STEP_M {
                    offset = 0.0;
                } else if length - offset < super::curve::LEAST_STEP_M && along + length <= limit {
                    offset = length;
                }
                along += offset;
                return (along > self.sides.distance[i]).then_some(Fork {
                    length: along,
                    segment: s,
                    fraction: offset / length,
                    arm,
                });
            }
            None
        };
        self.sides.through[i]
            .iter()
            .flatten()
            .filter_map(|&(a, forward)| extend(a, forward))
            .max_by(|x, y| x.length.total_cmp(&y.length))
    }

    /// The side directions of the junctions and the through road of each, and the through roads of
    /// two ways: the grade runs smoothly on across the junction, where OSM splits a way. The through
    /// road is the best class at the junction, and of two ways of that class, the pair that runs most
    /// nearly straight on.
    fn junction_sides(&mut self, last: &[bool], classes: &Classes) {
        // (occurrence, step, direction): first every step forward, then every step back.
        let mut rows: Vec<(usize, i64, [f64; 2])> = Vec::new();
        let at: Vec<usize> = (0..self.osm_xy.len()).filter(|&o| self.junction[self.osm_var[o]]).collect();
        let first: std::collections::HashSet<usize> = self.osm_first.iter().copied().collect();
        for step in [1i64, -1] {
            for &o in &at {
                if (step == 1 && last[o]) || (step == -1 && first.contains(&o)) {
                    continue;
                }
                let d = sub(self.osm_xy[(o as i64 + step) as usize], self.osm_xy[o]);
                let norm = hypot(d).max(1e-300);
                rows.push((o, step, [d[0] / norm, d[1] / norm]));
            }
        }
        let rank: Vec<usize> = rows.iter().map(|r| self.rule[self.osm_way[r.0]]).collect();
        let mut order: Vec<usize> = (0..rows.len()).collect();
        order.sort_by_key(|&i| (self.osm_var[rows[i].0], rank[i]));
        let mut s = 0;
        while s < order.len() {
            let var = self.osm_var[rows[order[s]].0];
            let mut e = s;
            while e < order.len() && self.osm_var[rows[order[e]].0] == var {
                e += 1;
            }
            let group = &order[s..e];
            let best = rank[group[0]];
            let top: Vec<usize> = group.iter().copied().filter(|&i| rank[i] == best).collect();
            let through: Vec<usize> = if top.len() >= 2 {
                let mut pick = (f64::INFINITY, usize::MAX, usize::MAX);
                for (n, &i) in top.iter().enumerate() {
                    for &k in &top[n + 1..] {
                        let candidate = (dot(rows[i].2, rows[k].2), i, k);
                        if candidate.partial_cmp(&pick) == Some(std::cmp::Ordering::Less) {
                            pick = candidate;
                        }
                    }
                }
                vec![pick.1, pick.2]
            } else {
                vec![top[0]]
            };
            let distance = if best >= classes.path { APPROACH_PATH_M } else { APPROACH_M };
            let t1 = (rows[through[0]].0, rows[through[0]].1);
            let t2 = through.get(1).map(|&i| (rows[i].0, rows[i].1));
            if let Some(t2) = t2 {
                if t1.0 != t2.0 {
                    self.pairs.push([t1, t2]);
                }
            }
            for &i in group {
                if !through.contains(&i) {
                    self.sides.occurrence.push(rows[i].0);
                    self.sides.step.push(rows[i].1);
                    self.sides.distance.push(distance);
                    self.sides.through.push([Some(t1), t2]);
                }
            }
            let roads: Vec<Road> = group
                .iter()
                .filter(|&&i| rank[i] < classes.path)
                .map(|&i| (rows[i].0, rows[i].1, rank[i], rows[i].2))
                .collect();
            let (tracks, ways): (Vec<_>, Vec<_>) = roads.iter().copied().partition(|road| classes.rows[road.2].rail);
            if !tracks.is_empty() && ways.len() > 2 {
                self.look_arms(&tracks);
                self.look_arms(&ways);
            } else {
                self.look_arms(&roads);
            }
            s = e;
        }
    }

    /// The direction of a way out of occurrence `o`.
    fn way_out(&self, o: usize, step: i64) -> [f64; 2] {
        let (way, start) = (self.osm_way[o], self.osm_xy[o]);
        let (mut k, mut left, mut end) = (o, LOOK_M, start);
        loop {
            let next = k as i64 + step;
            if next < 0 || next as usize >= self.osm_xy.len() || self.osm_way[next as usize] != way {
                break;
            }
            let (a, b) = (self.osm_xy[k], self.osm_xy[next as usize]);
            let length = hypot(sub(b, a)) * metres(a[1]);
            if length >= left {
                end = [a[0] + (b[0] - a[0]) * left / length, a[1] + (b[1] - a[1]) * left / length];
                break;
            }
            (k, left, end) = (next as usize, left - length, b);
        }
        let d = sub(end, start);
        let norm = hypot(d).max(1e-300);
        [d[0] / norm, d[1] / norm]
    }

    /// The arms of a junction of `roads`. Its through pair in the look holds the best class that has
    /// a pair, then the best class beside that, then runs most nearly straight on. So a road runs on
    /// into a lesser class, and a stem that ends on a straight road leaves it as an arm. The only two
    /// ways of the best class are the pair at a hairpin's apex: they leave it opposite, and 8 m along
    /// they have folded back. Two ways run on, and a junction with no pair has no arms. A level
    /// crossing of three road ways or more has two rounds: the tracks' and the roads', so that the
    /// roads keep a through pair.
    fn look_arms(&mut self, roads: &[Road]) {
        if roads.len() <= 2 {
            return;
        }
        let out: Vec<[f64; 2]> = roads.iter().map(|&(o, step, ..)| self.way_out(o, step)).collect();
        let first = roads.iter().map(|road| road.2).min();
        let top: Vec<usize> = (0..roads.len()).filter(|&n| Some(roads[n].2) == first).collect();
        if let [i, k] = top[..] {
            if dot(roads[i].3, roads[k].3) <= LOOK_COS && dot(out[i], out[k]) >= FOLD_COS {
                let arms = (0..roads.len()).filter(|&n| n != i && n != k);
                self.arms.extend(arms.map(|n| (roads[n].0, roads[n].1)));
                return;
            }
        }
        let mut best: Option<((usize, usize, f64), usize, usize)> = None;
        for i in 0..roads.len() {
            for k in i + 1..roads.len() {
                let (straight, (a, b)) = (dot(out[i], out[k]), (roads[i].2, roads[k].2));
                let rank = (a.min(b), a.max(b), straight);
                if straight <= LOOK_COS && best.is_none_or(|(most, _, _)| rank < most) {
                    best = Some((rank, i, k));
                }
            }
        }
        if let Some((_, i, k)) = best {
            let arms = (0..roads.len()).filter(|&n| n != i && n != k);
            self.arms.extend(arms.map(|n| (roads[n].0, roads[n].1)));
        }
    }
}
