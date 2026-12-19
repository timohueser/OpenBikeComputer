//! The rows that tie the heights of a solve to each other: the approaches of side roads, the fords,
//! the chains of tunnels and bridges, the beds of ways side by side, the decks over what they cross,
//! and the ways that pass over each other.

use std::collections::{BTreeSet, HashMap, HashSet};

use rstar::primitives::GeomWithData;
use rstar::{RTree, AABB};

use super::align::{joins, JOIN_COS};
use super::network::{dot, hypot, sub, Network};
use super::*;
use crate::crossings::{Crossing, On, Rule};
use crate::geometry::{bounds, contains, key, percentile, Boxes};
use crate::{metres, Terrain};
use obc_ground_plan::frame::GlobalPoint;
use obc_ground_plan::graph::end_on_chord;
use obc_ground_plan::sections::{Sections, GRAZE_DEG};

/// Rows of up to four variables: Σ coefficient × z_variable, against a value.
#[derive(Default)]
pub(crate) struct Pins<const K: usize> {
    pub variables: Vec<[usize; K]>,
    pub coefficients: Vec<[f64; K]>,
    pub values: Vec<f64>,
}

impl<const K: usize> Pins<K> {
    fn push(&mut self, variables: [usize; K], coefficients: [f64; K], value: f64) {
        self.variables.push(variables);
        self.coefficients.push(coefficients);
        self.values.push(value);
    }
}

/// Per side direction of a junction, the rows that put its vertices within its approach distance on
/// the surface of the through road: z_P − (1 − τ)·z_J − τ·z_Q = 0, with Q the next vertex of the
/// through direction that the side leans along most and τ ≥ 0 the place of P along J-Q. For a fork
/// J-Q is the segment under the foot of P, which can move along the through arm. A side pins
/// only the vertices at least a metre nearer to its junction than to the next junction along its
/// way, so that the two ends of a short link do not pin one vertex. Also, per segment, whether it
/// lies within the approach distance of a junction where its way is a side, and the through roads
/// give it its grade: a pin holds its far end, or its way is a side at both of its junctions (past
/// any junction where it runs through). A
/// tunnel that leaves a junction as a side runs straight (`chains`) and has no approach. Last, per
/// segment, whether it is a ramp: a segment within RAMP_M of a junction that no pin holds, of a side
/// without a grade limit that leaves a through road with one.
pub(crate) fn approaches(net: &Network, classes: &Classes) -> (Pins<3>, Vec<bool>, Vec<bool>) {
    let mut approached = vec![false; net.segment_start.len()];
    let mut ramp = vec![false; net.segment_start.len()];
    let limited = |o: usize| classes.rows[net.rule[net.osm_way[o]]].grade.is_finite();
    let mut segment = vec![usize::MAX; net.vertex_xy.len()];
    for (s, &v) in net.segment_start.iter().enumerate() {
        segment[v] = s;
    }
    // (side, vertex, metres along) in the order of the steps of the walk.
    let mut found: Vec<Vec<(usize, usize, f64)>> = Vec::new();
    let mut sides = Vec::new();
    let side_at: HashSet<(usize, i64)> = (0..net.sides.occurrence.len())
        .map(|i| (net.osm_position[net.sides.occurrence[i]], net.sides.step[i]))
        .collect();
    for i in 0..net.sides.occurrence.len() {
        let occurrence = net.sides.occurrence[i];
        if net.tunnel[net.osm_way[occurrence]] {
            continue;
        }
        let step = net.sides.step[i];
        let j = net.osm_position[occurrence];
        let way = net.osm_way[occurrence];
        let side = sub(net.osm_xy[(occurrence as i64 + step) as usize], net.osm_xy[occurrence]);
        let (mut lean, mut q) = (f64::NEG_INFINITY, 0usize);
        for (o, st) in net.sides.through[i].iter().flatten() {
            let d = sub(net.osm_xy[(*o as i64 + st) as usize], net.osm_xy[*o]);
            let along = dot(side, d) / hypot(d).max(1e-300);
            if along > lean {
                (lean, q) = (along, (net.osm_position[*o] as i64 + st) as usize);
            }
        }
        // Walk the side to the next junction, or as far as it can decide a pin.
        let unit = metres(net.vertex_xy[j][1]);
        let fork = net.sides.fork[i];
        let short = net.sides.distance[i] + 1.01;
        let reach = fork.map_or(short, |f| f.length + PRECISION_M);
        let ramp_end = RAMP_M + fork.map_or(0.0, |f| f.length);
        let (mut p, mut along, mut run) = (j, 0.0, f64::INFINITY);
        let (mut walking, mut inside, mut steps, mut link) = (true, true, 0, false);
        // (segment, metres along at its far end) within the approach distance, and the walked segments.
        let (mut near, mut walked) = (Vec::new(), Vec::new());
        let ramps = !limited(occurrence) && net.sides.through[i].iter().flatten().any(|&(o, _)| limited(o));
        while walking {
            let ahead = p as i64 + step;
            walking &= ahead >= net.way_first[way] as i64 && ahead <= net.way_last[way] as i64;
            let ahead = if walking { ahead as usize } else { p };
            along += hypot(sub(net.vertex_xy[ahead], net.vertex_xy[p])) * unit;
            if inside && walking && along <= reach {
                near.push((segment[p.min(ahead)], along));
            }
            if ramps && walking && along - hypot(sub(net.vertex_xy[ahead], net.vertex_xy[p])) * unit < ramp_end {
                walked.push(segment[p.min(ahead)]);
            }
            p = ahead;
            let meets = walking && net.vertex_junction[p];
            // A side junction ends the walk; past a junction where the way runs through, it goes on.
            let back = meets && side_at.contains(&(p, -step));
            let ends = back || meets && side_at.contains(&(p, step));
            if meets && run.is_infinite() {
                run = along;
            }
            link |= back && along <= 2.0 * short + 1.0;
            inside &= walking && !meets && along <= reach;
            if found.len() <= steps {
                found.push(Vec::new());
            }
            if inside {
                found[steps].push((sides.len(), p, along));
            }
            steps += 1;
            walking &= !ends && along <= (2.0 * reach + 1.0).max(ramp_end);
        }
        let held: Vec<usize> = near.iter().filter(|&&(_, along)| 2.0 * along + 1.0 <= run).map(|&(s, _)| s).collect();
        for &(s, _) in &near {
            approached[s] |= link || held.contains(&s);
        }
        for s in walked {
            ramp[s] |= !held.contains(&s);
        }
        sides.push((j, q, run, fork.map(|f| f.arm)));
    }
    let mut pins = Pins::default();
    for (i, p, along) in found.into_iter().flatten() {
        let (j, q, run, fork) = sides[i];
        if 2.0 * along + 1.0 > run {
            continue;
        }
        let foot = |a, b| {
            let axis = sub(net.vertex_xy[b], net.vertex_xy[a]);
            let delta = sub(net.vertex_xy[p], net.vertex_xy[a]);
            (dot(delta, axis) / dot(axis, axis).max(1e-300)).max(0.0)
        };
        let (j, q, tau) = if let Some((first, last)) = fork {
            let (_, a, t) = (net.osm_position[first]..net.osm_position[last])
                .map(|a| {
                    let t = foot(a, a + 1).min(1.0);
                    let d = sub(net.vertex_xy[a + 1], net.vertex_xy[a]);
                    let delta = sub(net.vertex_xy[p], net.vertex_xy[a]);
                    let offset = sub(delta, [t * d[0], t * d[1]]);
                    (dot(offset, offset), a, t)
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .unwrap();
            (a, a + 1, t)
        } else {
            (j, q, foot(j, q))
        };
        pins.push([net.vertex_var[p], net.vertex_var[j], net.vertex_var[q]], [1.0, -(1.0 - tau), -tau], 0.0);
    }
    (pins, approached, ramp)
}

/// Rows z_v − (1 − τ)·z_A − τ·z_B per vertex inside a chain of the ways that `members` marks, with A
/// and B the chain's ends and τ the vertex's share of its length: = 0 holds a tunnel straight, ≥ 0
/// keeps a bridge from sagging. Where the ends of member ways meet, a chain runs on through the two
/// that continue most nearly straight, and the others are side tunnels. So a side tunnel or a shaft
/// follows the tunnel that it joins and never lifts it: nothing but its ends gives a long tunnel its
/// heights. A chain of tunnels with one end that meets no way runs level from its other end: a row holds that
/// end at the height of the other one, as firmly as the line, since nothing else holds an end in the mountain
/// and a way that crosses the chain near its other end would tilt it. (The free end of a bridge stands on the
/// terrain.) A chain ends at each variable that `stops` marks. The rows, and the vertices of each piece of a chain
/// between two of its ends or stops.
pub(crate) fn chains(net: &Network, members: &[bool], stops: &[bool]) -> (Pins<3>, Vec<Vec<usize>>) {
    let chained: Vec<usize> = (0..members.len()).filter(|&w| members[w]).collect();
    let mut meetings: Vec<Vec<(usize, usize, [f64; 2])>> = Vec::new();
    let mut slot: HashMap<usize, usize> = HashMap::new();
    for &w in &chained {
        for (end, v, u) in [(0, net.way_first[w], net.way_first[w] + 1), (1, net.way_last[w], net.way_last[w] - 1)] {
            let d = sub(net.vertex_xy[u], net.vertex_xy[v]);
            let norm = hypot(d).max(1e-300);
            let at = *slot.entry(net.vertex_var[v]).or_insert_with(|| {
                meetings.push(Vec::new());
                meetings.len() - 1
            });
            meetings[at].push((w, end, [d[0] / norm, d[1] / norm]));
        }
    }
    // At each meeting of ends, pair the ends that run most nearly straight on, the straightest first.
    let mut partner: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
    for meeting in &meetings {
        let mut pairs = Vec::new();
        for (i, p) in meeting.iter().enumerate() {
            for (k, q) in meeting.iter().enumerate().skip(i + 1) {
                if p.0 != q.0 {
                    pairs.push((dot(p.2, q.2), i, k));
                }
            }
        }
        pairs.sort_by(|x, y| x.partial_cmp(y).unwrap());
        for (_, i, k) in pairs {
            let (p, q) = ((meeting[i].0, meeting[i].1), (meeting[k].0, meeting[k].1));
            if !partner.contains_key(&p) && !partner.contains_key(&q) {
                partner.insert(p, q);
                partner.insert(q, p);
            }
        }
    }
    let mut seen = HashSet::new();
    let (mut pins, mut pieces) = (Pins::default(), Vec::new());
    for &start in &chained {
        if seen.contains(&start) {
            continue;
        }
        // Back to the first way of the chain, then along it.
        let (mut w, mut end, mut steps) = (start, 0, 0);
        while let Some(&(other, other_end)) = partner.get(&(w, end)) {
            if other == start || steps >= chained.len() {
                break;
            }
            (w, end) = (other, 1 - other_end);
            steps += 1;
        }
        let (mut chain, mut flipped): (Vec<usize>, bool) = (Vec::new(), end == 1);
        while seen.insert(w) {
            let span: Vec<usize> = if flipped {
                (net.way_first[w]..=net.way_last[w]).rev().collect()
            } else {
                (net.way_first[w]..=net.way_last[w]).collect()
            };
            let skip = usize::from(!chain.is_empty());
            chain.extend_from_slice(&span[skip..]);
            let Some(&(next, next_end)) = partner.get(&(w, if flipped { 0 } else { 1 })) else { break };
            (w, flipped) = (next, next_end == 1);
        }
        let cut = |i: usize| i + 1 < chain.len() && stops.get(net.vertex_var[chain[i]]).copied().unwrap_or(false);
        let alone = |i: usize| net.tunnel[start] && !net.junction[net.vertex_var[chain[i]]];
        let mut first = 0;
        for last in (1..chain.len()).filter(|&i| i + 1 == chain.len() || cut(i)) {
            let open = (first == 0 && alone(0), last + 1 == chain.len() && alone(last));
            straight(net, &chain[first..=last], open, &mut pins);
            pieces.push(chain[first..=last].to_vec());
            first = last;
        }
    }
    (pins, pieces)
}

/// The rows of `chains` for one chain of vertices, whose first or last end may meet no way.
fn straight(net: &Network, chain: &[usize], (open_a, open_b): (bool, bool), pins: &mut Pins<3>) {
    let (a, b) = (net.vertex_var[chain[0]], net.vertex_var[chain[chain.len() - 1]]);
    if open_a != open_b && a != b {
        pins.push([a, b, b], [1.0, -1.0, 0.0], 0.0);
    }
    if chain.len() < 3 || a == b {
        return;
    }
    let mut along = vec![0.0];
    for pair in chain.windows(2) {
        let (p, q) = (net.vertex_xy[pair[0]], net.vertex_xy[pair[1]]);
        along.push(along[along.len() - 1] + hypot(sub(q, p)) * metres((p[1] + q[1]) / 2.0));
    }
    let total = along[along.len() - 1];
    for (n, &v) in chain.iter().enumerate().take(chain.len() - 1).skip(1) {
        let tau = along[n] / total;
        pins.push([net.vertex_var[v], a, b], [1.0, -(1.0 - tau), -tau], 0.0);
    }
}

/// The groups of the bed rule: tracks, roads with the farm tracks, and paths.
const TRACKS: usize = 0;
const ROADS: usize = 1;
const PATHS: usize = 2;

fn group(net: &Network, classes: &Classes, w: usize) -> usize {
    if classes.rows[net.rule[w]].rail {
        TRACKS
    } else if net.rule[w] >= classes.path {
        PATHS
    } else {
        ROADS
    }
}

/// What the beds give a solve.
pub(crate) struct Beds {
    /// Per vertex of a follower on a bed, z_v − (1 − τ)·z_a − τ·z_b = 0: a-b is the segment of its leader at
    /// its foot, and τ the place of the foot on it.
    pub pins: Pins<3>,
    /// Per variable, whether a bed holds it.
    pub held: Vec<bool>,
    /// Per run of a follower on a bed, per vertex of it in order: the vertex, its leader's segment at its foot and its
    /// pin.
    pub runs: Vec<Vec<(usize, usize, usize)>>,
    /// Per segment, whether it lies within RAMP_M past the end of a bed, along its way and the ways that run
    /// on from it: there the follower leaves as a ramp.
    pub ramp: Vec<bool>,
}

impl Beds {
    /// Both ends of the path segment lie on this road bed. Their feet can straddle a split of the road.
    fn beside(&self, net: &Network, path: usize, road: [usize; 2]) -> bool {
        let i = self.runs.partition_point(|run| run.last().unwrap().0 < path);
        let Some(run) = self.runs.get(i) else { return false };
        let Some(j) = path.checked_sub(run[0].0) else { return false };
        j + 1 < run.len()
            && run[j..=j + 1].iter().all(|&(_, s, _)| road.contains(&net.a[s]) || road.contains(&net.b[s]))
    }
}

/// Ways side by side lie on one bed. A vertex has the way beside it as its leader (`leaders`). On a run of
/// vertices with a leader along one way, the terrain is the witness: d is the terrain under the follower
/// less the terrain under the foot, every SAMPLE_M on the ground, and d30 is the median of d over
/// BESIDE_MIN_M around a vertex. A vertex of two tracks whose d30 lies more than BESIDE_RISE_M from the median
/// of d over its run, and one of two roads or two paths whose d30 lies more than PARALLEL_RISE_M from 0, has
/// no leader: these lie at two levels. A run whose d climbs by more than BESIDE_TREND per metre, or
/// BESIDE_TREND_GROUP where most of it lies beside a way of its own group, along half of BESIDE_MIN_M of the
/// ground or more, has none: the legs of a zigzag climb against each other, and a ramp leaves at its own
/// grade. The runs that meet where a way runs on into the next (`align::joins`), through an opening too, make
/// a stretch; a stretch of BESIDE_MIN_M or more with a run on the ground is a bed. So a bed in a tunnel or on
/// a bridge continues a bed on the ground, where the terrain can witness it.
pub(crate) fn beds(net: &Network, classes: &Classes, terrain: &dyn Terrain, pit: &[bool]) -> Beds {
    let total = net.vertex_xy.len();
    let links = joins(net);
    let mut leader = leaders(net, classes, &links, pit);
    let mut along = vec![0.0; total];
    for (s, &v) in net.segment_start.iter().enumerate() {
        along[v + 1] = along[v] + net.length[s];
    }
    // The samples of the runs on the ground, in the middle of each step: metres along and d; per vertex, the
    // samples of its segment on.
    let (mut s, mut steps, mut points) = (Vec::new(), vec![0..0; total], Vec::new());
    let foot = |v: usize| {
        let (k, tau) = leader[v].unwrap();
        lerp(net.vertex_xy[net.segment_start[k]], net.vertex_xy[net.segment_start[k] + 1], tau)
    };
    for (w, first, last) in runs(net, &leader).into_iter().filter(|&(w, ..)| !net.free[w]) {
        for v in first..last {
            let length = net.length[v - w];
            let k = (length / SAMPLE_M).ceil().max(1.0) as usize;
            let start = s.len();
            for j in 0..k {
                let t = (j as f64 + 0.5) / k as f64;
                points.extend([lerp(net.vertex_xy[v], net.vertex_xy[v + 1], t), lerp(foot(v), foot(v + 1), t)]);
                s.push(along[v] + t * length);
            }
            steps[v] = start..s.len();
        }
    }
    let d: Vec<f64> = terrain.heights(&points).chunks(2).map(|h| h[0] - h[1]).collect();
    let samples = |first: usize, last: usize| -> Vec<usize> {
        let range = if last > first { steps[first].start..steps[last - 1].end } else { 0..0 };
        range.filter(|&i| d[i].is_finite()).collect()
    };
    let median = |mut values: Vec<f64>| percentile(&mut values, 50.0);
    let leading =
        |leader: &[Option<(usize, f64)>], v: usize| group(net, classes, net.segment_way[leader[v].unwrap().0]);
    for (w, first, last) in runs(net, &leader).into_iter().filter(|&(w, ..)| !net.free[w]) {
        let run = samples(first, last);
        let middle = median(run.iter().map(|&i| d[i]).collect());
        for v in first..=last {
            let near = run.iter().filter(|&&i| (s[i] - along[v]).abs() <= BESIDE_MIN_M / 2.0).map(|&i| d[i]);
            let (Some(d30), Some(middle)) = (median(near.collect()), middle) else { continue };
            let apart = match (group(net, classes, w), leading(&leader, v)) {
                (TRACKS, TRACKS) => (d30 - middle).abs() > BESIDE_RISE_M,
                (mine, theirs) => mine == theirs && d30.abs() > PARALLEL_RISE_M,
            };
            if apart {
                leader[v] = None;
            }
        }
    }
    // The runs that the trend keeps, each with whether it has a sample on the ground.
    let mut kept = Vec::new();
    for (w, first, last) in runs(net, &leader) {
        let run = samples(first, last);
        let own =
            (first..=last).filter(|&v| leading(&leader, v) == group(net, classes, w)).count() * 2 > last - first + 1;
        let span = run.last().map_or(0.0, |&i| s[i] - s[run[0]]);
        // The slope beside a shared gallery measures the cliff, not the approach.
        let covered = net.gallery_bed[w].is_some()
            && group(net, classes, w) == PATHS
            && (first..=last).all(|v| {
                let other = net.segment_way[leader[v].unwrap().0];
                net.gallery_bed[other] == net.gallery_bed[w] && group(net, classes, other) == ROADS
            });
        if !covered
            && span >= BESIDE_MIN_M / 2.0
            && trend(&run, &s, &d).abs() > if own { BESIDE_TREND_GROUP } else { BESIDE_TREND }
        {
            leader[first..=last].fill(None);
            continue;
        }
        kept.push((w, first, last, !run.is_empty()));
    }
    let mut parent: Vec<usize> = (0..kept.len()).collect();
    let mut ends: HashMap<(usize, bool), usize> = HashMap::new();
    for (i, &(w, first, last, _)) in kept.iter().enumerate() {
        for (at_last, at) in [(false, net.way_first[w]), (true, net.way_last[w])] {
            if at == if at_last { last } else { first } {
                ends.insert((w, at_last), i);
            }
        }
    }
    for (&(w, at_last), &i) in &ends {
        if let Some(&k) = links[w][usize::from(at_last)].and_then(|end| ends.get(&end)) {
            union(&mut parent, i, k);
        }
    }
    let (mut length, mut witness) = (vec![0.0; kept.len()], vec![false; kept.len()]);
    for (i, &(_, first, last, ground)) in kept.iter().enumerate() {
        let r = root(&mut parent, i);
        length[r] += along[last] - along[first];
        witness[r] |= ground;
    }
    let mut out = Beds {
        pins: Pins::default(),
        held: vec![false; net.count],
        runs: Vec::new(),
        ramp: vec![false; net.length.len()],
    };
    let mut bed = Vec::new();
    for (i, &(w, first, last, _)) in kept.iter().enumerate() {
        let r = root(&mut parent, i);
        if length[r] < BESIDE_MIN_M || !witness[r] {
            continue;
        }
        let mut run = Vec::new();
        for (v, l) in leader.iter().enumerate().take(last + 1).skip(first) {
            let (k, tau) = l.unwrap();
            run.push((v, k, out.pins.values.len()));
            out.pins.push([net.vertex_var[v], net.a[k], net.b[k]], [1.0, -(1.0 - tau), -tau], 0.0);
            out.held[net.vertex_var[v]] = true;
        }
        out.runs.push(run);
        bed.push((w, first, last));
    }
    for (w, first, last) in bed {
        for start in [(w, last, 1), (w, first, -1)] {
            walk(net, &links, start, RAMP_M, |s, u, _| {
                let free = !out.held[net.vertex_var[u]];
                out.ramp[s] |= free;
                free
            });
        }
    }
    out
}

/// Walks from vertex v of way w by `step` (1 or −1) along its stroke, on through the ends that run on
/// (`align::joins`), while it has gone less than `metres`: per segment, visit(segment, its far vertex,
/// metres to it) until visit returns false.
fn walk(
    net: &Network,
    links: &[[Option<(usize, bool)>; 2]],
    (mut w, mut v, mut step): (usize, usize, i64),
    metres: f64,
    mut visit: impl FnMut(usize, usize, f64) -> bool,
) {
    let mut gone = 0.0;
    while gone < metres {
        if v == if step > 0 { net.way_last[w] } else { net.way_first[w] } {
            let Some((next, at_last)) = links[w][usize::from(step > 0)] else { return };
            (w, v, step) =
                (next, if at_last { net.way_last[next] } else { net.way_first[next] }, if at_last { -1 } else { 1 });
        }
        let u = (v as i64 + step) as usize;
        gone += net.length[v.min(u) - w];
        if !visit(v.min(u) - w, u, gone) {
            return;
        }
        v = u;
    }
}

/// Per vertex, its leader: the segment of the way that it lies beside, and the place of its foot on it. That
/// way is the nearest of another stroke (the ways that run on from each other, `align::joins`) that runs
/// within PARALLEL_COS of its way and does not meet the vertex, with the foot not past an end of that stroke;
/// before its way, by the class of the table, then by the order of the ways; with no way of the two groups
/// nearer on that side; and near: a path beside a road or a farm track where their edges lie at most
/// BESIDE_GAP_M apart, two tracks within PARALLEL_M, and two other ways of one group where their carriageways
/// overlap. An opening is an end of a way where a way in another state (on the ground, in a tunnel, on a
/// bridge) runs on within JOIN_COS of straight on, or at any angle where no way in its own state runs on: a
/// portal or the end of a bridge, not a tunnel or a bridge that leaves a way to the side. On the ground its
/// reach runs from it along the stroke while the ground lasts, for the ramp length of the leader, whichever of the
/// two has the opening: the length that its class needs to leave the terrain by HARD_M at its grade, at least
/// VERTEX_M; it stops at the first vertex that lies in a pit of a way on the ground (`pit`, per variable), though
/// not within VERTEX_M. On a bridge or in a tunnel, which leave the terrain anyway, it reaches VERTEX_M. The two
/// strokes share each opening that reaches either of them: the other has one between the same two states on the
/// same layers beside it, at most VERTEX_M farther apart than the two ways. So two ways part before an opening of
/// one alone, where that one climbs or digs to it. The two lie in one state and on one layer, or each within
/// VERTEX_M of their shared opening between the two.
fn leaders(
    net: &Network,
    classes: &Classes,
    links: &[[Option<(usize, bool)>; 2]],
    pit: &[bool],
) -> Vec<Option<(usize, f64)>> {
    let total = net.vertex_xy.len();
    // The state of a way (on the ground, on a bridge, in a tunnel) and its layer, as a bit.
    let state = |w: usize| {
        let layer = net.gallery_bed[w].map_or(net.layer[w], |(_, layer)| i64::from(layer));
        1u64 << (16 * (u64::from(net.free[w]) + u64::from(net.tunnel[w])) + (layer.clamp(-8, 7) + 8) as u64)
    };
    let mut stroke: Vec<usize> = (0..links.len()).collect();
    for (w, ends) in links.iter().enumerate() {
        for &(next, _) in ends.iter().flatten() {
            union(&mut stroke, w, next);
        }
    }
    let stroke: Vec<usize> = (0..links.len()).map(|w| root(&mut stroke, w)).collect();
    let reach_of = |w: usize| classes.rows[net.rule[w]].ramp_m();
    let longest = (0..links.len()).map(reach_of).fold(VERTEX_M, f64::max);
    // The openings, each as its two states with their layers and its place, and per stroke its openings; per
    // vertex, the openings within the longest reach, each with the metres to it.
    let kind = |w: usize| (net.free[w], net.tunnel[w]);
    // Per variable at a way's end, the ways through it with their vertex there; and per shared variable, the
    // strokes through it.
    let mut through: HashMap<usize, Vec<(usize, usize)>> = (0..links.len())
        .flat_map(|w| [net.way_first[w], net.way_last[w]])
        .map(|v| (net.vertex_var[v], vec![]))
        .collect();
    let mut strokes_at: HashMap<usize, Vec<usize>> = HashMap::new();
    for (w, &s) in stroke.iter().enumerate() {
        for v in net.way_first[w]..=net.way_last[w] {
            if let Some(ways) = through.get_mut(&net.vertex_var[v]) {
                ways.push((w, v));
            }
            if net.junction.get(net.vertex_var[v]).is_some_and(|&j| j) {
                strokes_at.entry(net.vertex_var[v]).or_default().push(s);
            }
        }
    }
    let toward = |v: usize, u: usize| {
        let o = sub(net.vertex_xy[u], net.vertex_xy[v]);
        [o[0] / hypot(o).max(1e-300), o[1] / hypot(o).max(1e-300)]
    };
    let (mut openings, mut of_stroke, mut opened) =
        (Vec::new(), vec![Vec::new(); links.len()], vec![Vec::new(); total]);
    for w in 0..links.len() {
        for (at, step) in [(net.way_first[w], 1), (net.way_last[w], -1)] {
            // The end opens into a way in another state that runs on from it within JOIN_COS of straight on,
            // paired by the strokes or not; and into each one at any angle where no way in its own state runs on.
            let inward = toward(at, (at as i64 + step) as usize);
            let runs_on = |&(u, x): &(usize, usize)| {
                [x.wrapping_sub(1), x + 1]
                    .into_iter()
                    .filter(|&y| y >= net.way_first[u] && y <= net.way_last[u])
                    .any(|y| dot(inward, toward(x, y)) <= JOIN_COS)
            };
            let here = &through[&net.vertex_var[at]];
            let ends = !here.iter().any(|e| e.0 != w && kind(e.0) == kind(w) && runs_on(e));
            let mut states: Vec<u64> = here
                .iter()
                .filter(|&&(u, _)| kind(u) != kind(w))
                .filter(|&&e| ends || runs_on(&e))
                .map(|&(u, _)| state(w) | state(u))
                .collect();
            states.sort_unstable();
            states.dedup();
            for two in states {
                let o = openings.len();
                openings.push((two, net.vertex_xy[at]));
                of_stroke[stroke[w]].push(o);
                opened[at].push((o, 0.0));
                let ground = kind(w) == (false, false);
                let reach = if ground { longest } else { VERTEX_M };
                // At a vertex in a pit the pit's rims hold the stroke, not a ramp to the opening: the reach stops
                // there, though not within VERTEX_M, where two states join.
                let mut held = f64::INFINITY;
                walk(net, links, (w, at, step), reach, |s, u, gone| {
                    let on = kind(net.segment_way[s]) == kind(w) && gone <= held;
                    if on {
                        opened[u].push((o, gone));
                    }
                    if ground && pit[net.vertex_var[u]] {
                        held = held.min(gone.max(VERTEX_M));
                    }
                    on
                });
            }
        }
    }
    let pa: Vec<[f64; 2]> = net.segment_start.iter().map(|&v| net.vertex_xy[v]).collect();
    let d: Vec<[f64; 2]> = net.segment_start.iter().zip(&pa).map(|(&v, &a)| sub(net.vertex_xy[v + 1], a)).collect();
    let unit: Vec<f64> = pa.iter().map(|p| metres(p[1])).collect();
    let widest = net.half.iter().copied().fold(0.0, f64::max);
    let reach = (PARALLEL_M.max(2.0 * widest + BESIDE_GAP_M) + VERTEX_M / 2.0)
        / unit.iter().copied().fold(f64::INFINITY, f64::min);
    let tree: RTree<GeomWithData<[f64; 2], usize>> = RTree::bulk_load(
        (0..pa.len()).map(|k| GeomWithData::new([pa[k][0] + d[k][0] / 2.0, pa[k][1] + d[k][1] / 2.0], k)).collect(),
    );
    let mut out = vec![None; total];
    for w in 0..net.way_first.len() {
        let mine = group(net, classes, w);
        for (v, leader) in out.iter_mut().enumerate().take(net.way_last[w] + 1).skip(net.way_first[w]) {
            let p = net.vertex_xy[v];
            let o = sub(net.vertex_xy[if v < net.way_last[w] { v + 1 } else { v - 1 }], p);
            let own = [o[0] / hypot(o).max(1e-300), o[1] / hypot(o).max(1e-300)];
            let mut near: Vec<usize> = tree
                .locate_in_envelope(&AABB::from_corners([p[0] - reach, p[1] - reach], [p[0] + reach, p[1] + reach]))
                .map(|g| g.data)
                .collect();
            near.sort_unstable();
            // Per way beside v in its state: (metres, segment, foot, way, side); and per group and side the nearest.
            let (mut found, mut nearest) = (Vec::new(), [[f64::INFINITY; 2]; 3]);
            for k in near {
                let other = net.segment_way[k];
                // A way whose stroke meets v leaves it there: it lies neither beside v nor between.
                let meets = strokes_at.get(&net.vertex_var[v]).is_some_and(|at| at.contains(&stroke[other]));
                let parallel = (dot(own, d[k]) / hypot(d[k]).max(1e-300)).abs() >= PARALLEL_COS;
                if stroke[other] == stroke[w] || meets || !parallel {
                    continue;
                }
                // A foot past an end of the other stroke is a way that continues this one, not a way beside it.
                let t = dot(sub(p, pa[k]), d[k]) / dot(d[k], d[k]).max(1e-300);
                let first = net.segment_start[k] == net.way_first[other] && links[other][0].is_none();
                let last = net.segment_start[k] + 1 == net.way_last[other] && links[other][1].is_none();
                if t < 0.0 && first || t > 1.0 && last {
                    continue;
                }
                let t = t.clamp(0.0, 1.0);
                let off = sub(lerp(pa[k], net.vertex_xy[net.segment_start[k] + 1], t), p);
                let (gap, side) = (hypot(off) * unit[k], usize::from(own[0] * off[1] - own[1] * off[0] > 0.0));
                // The two share each opening within the reach of the leader: one of the same two states lies
                // beside it, at most VERTEX_M farther than the gap. They lie in two states only at such an
                // opening between the two, within VERTEX_M of each.
                let within = |v: usize| opened[v].iter().filter(move |e| e.1 <= reach_of(other));
                let (at_v, at_foot) = (within(v), within(net.segment_start[k]).chain(within(net.segment_start[k] + 1)));
                let shares = |o: usize, s: usize| {
                    of_stroke[s].iter().any(|&p: &usize| {
                        openings[p].0 == openings[o].0
                            && hypot(sub(openings[o].1, openings[p].1)) * unit[k] <= gap + VERTEX_M
                    })
                };
                let shared = at_v.clone().all(|&(o, _)| shares(o, stroke[other]))
                    && at_foot.clone().all(|&(p, _)| shares(p, stroke[w]));
                let join = |e: &(usize, f64)| e.1 <= VERTEX_M && openings[e.0].0 == state(w) | state(other);
                if !shared || state(other) != state(w) && !(at_v.clone().any(join) && at_foot.clone().any(join)) {
                    continue;
                }
                let theirs = group(net, classes, other);
                nearest[theirs][side] = nearest[theirs][side].min(gap);
                found.push((gap, k, t, other, side));
            }
            let close = |other: usize, gap: f64| match (mine, group(net, classes, other)) {
                (TRACKS, TRACKS) => gap <= PARALLEL_M,
                (PATHS, ROADS) => gap - net.half[w] - net.half[other] <= BESIDE_GAP_M,
                (mine, theirs) => mine == theirs && gap <= net.half[w] + net.half[other],
            };
            let candidates = found.into_iter().filter(|&(gap, _, _, other, side)| {
                let between = nearest[mine][side].min(nearest[group(net, classes, other)][side]);
                (net.rule[other], other) < (net.rule[w], w) && close(other, gap) && gap <= between + 0.01
            });
            *leader = candidates.min_by(|x, y| x.0.total_cmp(&y.0)).map(|(_, k, t, ..)| (k, t));
        }
    }
    out
}

/// The runs of vertices with a leader along each way: (way, first vertex, last vertex).
fn runs(net: &Network, leader: &[Option<(usize, f64)>]) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    for w in 0..net.way_first.len() {
        let mut start = None;
        for (v, l) in leader.iter().enumerate().take(net.way_last[w] + 1).skip(net.way_first[w]) {
            match (l.is_some(), start) {
                (true, None) => start = Some(v),
                (false, Some(first)) => {
                    out.push((w, first, v - 1));
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(first) = start {
            out.push((w, first, net.way_last[w]));
        }
    }
    out
}

/// The slope of the line of least squares through the samples `run` of d along s.
fn trend(run: &[usize], s: &[f64], d: &[f64]) -> f64 {
    let n = run.len() as f64;
    let (ms, md) = (run.iter().map(|&i| s[i]).sum::<f64>() / n, run.iter().map(|&i| d[i]).sum::<f64>() / n);
    let (mut sd, mut ss) = (0.0, 0.0);
    for &i in run {
        sd += (s[i] - ms) * (d[i] - md);
        ss += (s[i] - ms) * (s[i] - ms);
    }
    sd / ss.max(1e-300)
}

fn lerp(p: [f64; 2], q: [f64; 2], t: f64) -> [f64; 2] {
    [p[0] + t * (q[0] - p[0]), p[1] + t * (q[1] - p[1])]
}

/// The arms at a point: per OSM variable, of the ways of roads and paths and of the railways; per
/// point, of the open water. An end of a part is one arm, a vertex inside it two.
struct Arms {
    ways: [Vec<u32>; 2],
    water: HashMap<[u64; 2], u32>,
}

impl Arms {
    fn new(net: &Network, rivers: &[&River], classes: &Classes) -> Self {
        let mut ways = [vec![0u32; net.osm_count], vec![0u32; net.osm_count]];
        let ends = |o: usize| {
            let w = net.osm_way[o];
            net.osm_first[w] == o || net.osm_first.get(w + 1).map_or(net.osm_xy.len(), |&f| f) == o + 1
        };
        for o in 0..net.osm_xy.len() {
            let group = usize::from(classes.rows[net.rule[net.osm_way[o]]].rail);
            ways[group][net.osm_var[o]] += if ends(o) { 1 } else { 2 };
        }
        let mut water: HashMap<[u64; 2], u32> = HashMap::new();
        for river in rivers {
            let last = river.points.len().saturating_sub(1);
            for (k, point) in river.points.iter().enumerate() {
                *water.entry(key(*point)).or_default() += if k == 0 || k == last { 1 } else { 2 };
            }
        }
        Arms { ways, water }
    }

    /// The arms of the group of way `w` at its vertex `v`: two at a vertex that OSM does not have.
    fn way(&self, net: &Network, classes: &Classes, w: usize, v: usize) -> u32 {
        if !net.vertex_osm[v] {
            return 2;
        }
        self.ways[usize::from(classes.rows[net.rule[w]].rail)][net.vertex_var[v]]
    }
}

/// The OSM vertices that a ford pins, with the level of their water: a vertex of a road or a path on the
/// ground that water shares, where each passes through it or meets another part of its own there.
/// A railway takes the untagged rule there, a road or a track too where the water is a culvert's
/// (`River::untagged_culvert`), and stepping stones keep their path's height. Only `fordable` water has a ford.
fn shared_fords(
    net: &Network,
    rivers: &[&River],
    arms: &Arms,
    classes: &Classes,
    terrain: &dyn Terrain,
) -> Vec<(usize, f64)> {
    let mut levels: HashMap<[u64; 2], f64> = HashMap::new();
    let mut wide = HashSet::new();
    for river in rivers {
        for (point, &level) in river.points.iter().zip(&river.levels) {
            if level.is_finite() {
                levels.entry(key(*point)).or_insert(level);
            }
            if !river.untagged_culvert {
                wide.insert(key(*point));
            }
        }
    }
    let wet = |o: usize| arms.water.get(&key(net.osm_xy[o])).is_some_and(|&n| n >= 2);
    let fords: Vec<(usize, f64)> = (0..net.osm_xy.len())
        .filter(|&o| {
            let w = net.osm_way[o];
            !net.free[w] && !net.stones[w] && !classes.rows[net.rule[w]].rail && arms.ways[0][net.osm_var[o]] >= 2
        })
        .filter(|&o| net.rule[net.osm_way[o]] >= classes.path || wide.contains(&key(net.osm_xy[o])))
        .filter(|&o| wet(o))
        .filter_map(|o| Some((o, *levels.get(&key(net.osm_xy[o]))?)))
        .collect();
    let fordable = fordable(fords.iter().map(|&(o, level)| (net.osm_xy[o], level)), terrain);
    fords.into_iter().zip(fordable).filter_map(|(ford, fordable)| fordable.then_some(ford)).collect()
}

/// Whether a way on the ground fords each water of (point, level): water no more than `underground_max_m` under
/// the terrain there and no more than HARD_M over it. Deeper water is underground: the ground plan draws none
/// there. Higher water, such as a lake whose bed the terrain shows dry, would pin the way past the ground's hard
/// bound, which costs as much: the way keeps its ground.
fn fordable(water: impl Iterator<Item = ([f64; 2], f64)>, terrain: &dyn Terrain) -> Vec<bool> {
    let (points, levels): (Vec<[f64; 2]>, Vec<f64>) = water.unzip();
    let underground = Sections::embedded().underground_max_m();
    let ground = terrain.heights(&points);
    ground
        .into_iter()
        .zip(levels)
        .map(|(ground, level)| ground.is_nan() || (-underground..=HARD_M).contains(&(level - ground)))
        .collect()
}

/// The rows of the fords: a shared vertex of `shared_fords`, and the point where a way tagged as a ford
/// crosses `fordable` water, lie FORD_M below the water there; a road or a track tagged as a ford takes the
/// untagged rule over a culvert's water. A bridge or a tunnel has no ford.
pub(crate) fn fords(net: &Network, rivers: &[&River], classes: &Classes, terrain: &dyn Terrain) -> Pins<3> {
    let mut pins = Pins::default();
    if rivers.is_empty() {
        return pins;
    }
    let mut segments = Vec::new();
    for river in rivers {
        for k in 1..river.points.len() {
            let (zp, zq) = (river.levels[k - 1], river.levels[k]);
            if !zp.is_nan() && !zq.is_nan() {
                segments.push((river.points[k - 1], river.points[k], zp, zq, river.untagged_culvert));
            }
        }
    }
    let arms = Arms::new(net, rivers, classes);
    for (o, level) in shared_fords(net, rivers, &arms, classes, terrain) {
        pins.push([net.osm_var[o]; 3], [1.0, 0.0, 0.0], level - FORD_M);
    }
    let fords: Vec<usize> = (0..net.ford.len()).filter(|&w| net.ford[w] && !net.free[w]).collect();
    if fords.is_empty() {
        return pins;
    }
    let grid = Grid::new(segments.iter().map(|s| (s.0, s.1)));
    let mut crossings = Vec::new();
    for w in fords {
        for v in net.way_first[w]..net.way_last[w] {
            let (p, q) = (net.vertex_xy[v], net.vertex_xy[v + 1]);
            for number in grid.near(p, q) {
                let (r0, r1, z0, z1, narrow) = segments[number];
                if narrow && net.rule[w] < classes.path {
                    continue;
                }
                if let Some((u, tr)) = crossing(p, q, r0, r1) {
                    let variables = [net.vertex_var[v], net.vertex_var[v + 1], net.vertex_var[v]];
                    crossings.push((variables, u, lerp(p, q, u), z0 + (z1 - z0) * tr));
                }
            }
        }
    }
    let fordable = fordable(crossings.iter().map(|c| (c.2, c.3)), terrain);
    for ((variables, u, _, level), _) in crossings.into_iter().zip(fordable).filter(|c| c.1) {
        pins.push(variables, [1.0 - u, u, 0.0], level - FORD_M);
    }
    pins
}

/// A crossing of a way on the ground with open water that the way crosses on a culvert without a tag:
/// segment `segment` (vertices `segment`, `segment + 1`) of way `way` at `u`, segment `k` (points `k`,
/// `k + 1`) of `rivers[river]` at `tr`, their point, and the sine of their angle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct UntaggedCrossing {
    pub way: usize,
    pub segment: usize,
    pub u: f64,
    pub river: usize,
    pub k: usize,
    pub tr: f64,
    pub point: [f64; 2],
    pub sin: f64,
}

/// The crossings of a road, a track or a railway on the ground, tagged as a ford or not, with open water no
/// wider than `culvert_width_m` with known levels, at GRAZE_DEG or more. A crossing as near a ford of its
/// way, along it, as the grade of its class lets the way climb from FORD_M under the water to its cover
/// is none. Where one ends on the other there is no crossing, and a point of both gives one, the first.
/// In the order of the ways, their segments and the water's segments.
pub(crate) fn untagged_crossings(
    net: &Network,
    rivers: &[&River],
    classes: &Classes,
    terrain: &dyn Terrain,
) -> Vec<UntaggedCrossing> {
    let mut out = Vec::new();
    let mut water: Vec<(usize, usize)> = Vec::new();
    for (r, river) in rivers.iter().enumerate().filter(|(_, r)| r.untagged_culvert) {
        let known = |k: usize| !river.levels[k].is_nan() && !river.levels[k + 1].is_nan();
        water.extend((0..river.points.len().saturating_sub(1)).filter(|&k| known(k)).map(|k| (r, k)));
    }
    if water.is_empty() {
        return out;
    }
    let grid = Grid::new(water.iter().map(|&(r, k)| (rivers[r].points[k], rivers[r].points[k + 1])));
    let arms = Arms::new(net, rivers, classes);
    // Metres along its way at each vertex.
    let mut along = vec![0.0; net.vertex_xy.len()];
    for (s, &v) in net.segment_start.iter().enumerate() {
        along[v + 1] = along[v] + net.length[s];
    }
    let mut ford_at: Vec<Vec<f64>> = vec![Vec::new(); net.free.len()];
    for (o, _) in shared_fords(net, rivers, &arms, classes, terrain) {
        ford_at[net.osm_way[o]].push(along[net.osm_position[o]]);
    }
    let graze = GRAZE_DEG.to_radians().sin();
    let mut seen = HashSet::new();
    for w in (0..net.free.len()).filter(|&w| !net.free[w] && !net.tunnel[w] && !net.indoor[w]) {
        if net.rule[w] >= classes.path {
            continue;
        }
        let grade = classes.rows[net.rule[w]].grade;
        for v in net.way_first[w]..net.way_last[w] {
            let (p, q) = (net.vertex_xy[v], net.vertex_xy[v + 1]);
            for number in grid.near(p, q) {
                let (r, k) = water[number];
                let river = rivers[r];
                let (r0, r1) = (river.points[k], river.points[k + 1]);
                let last = k + 2 == river.points.len();
                // A point of both lies at the ends of both segments: by its key, as the parameters of
                // `crossing` there can miss the ends by a rounding.
                let shared = [(p, 0.0), (q, 1.0)]
                    .into_iter()
                    .flat_map(|(x, u)| [(r0, 0.0), (r1, 1.0)].map(|(y, tr)| (key(x) == key(y)).then_some((u, tr))))
                    .flatten()
                    .next();
                let crossed = shared
                    .or_else(|| crossing(p, q, r0, r1))
                    .filter(|&(u, tr)| (u < 1.0 || v + 1 == net.way_last[w]) && (tr < 1.0 || last));
                let Some((u, tr)) = crossed else { continue };
                let (d, e) = (sub(q, p), sub(r1, r0));
                let sin = (d[0] * e[1] - d[1] * e[0]).abs() / (hypot(d) * hypot(e)).max(1e-300);
                if sin < graze {
                    continue;
                }
                let at = along[v] + u * (along[v + 1] - along[v]);
                let reach = if grade.is_finite() { (river.cover + FORD_M) / grade } else { 0.0 };
                if ford_at[w].iter().any(|&f| (at - f).abs() <= reach) {
                    continue;
                }
                let point = [p[0] + u * d[0], p[1] + u * d[1]];
                // Where they meet at a point of both, or an end of one lies on the other's vertex chord
                // (GP2's exact test, on the tiles' whole units), each needs 2 arms there, and the point
                // gives one crossing.
                let water_arms = |at: [f64; 2]| arms.water.get(&key(at)).copied().unwrap_or(0);
                let meet = if let Some((u, tr)) = shared {
                    let at = if u == 0.0 { v } else { v + 1 };
                    Some((
                        arms.way(net, classes, w, at),
                        water_arms(if tr == 0.0 { r0 } else { r1 }),
                        net.vertex_xy[at],
                    ))
                } else {
                    let (a, b) = chord(net, v);
                    let way_end = [net.way_first[w], net.way_last[w]]
                        .into_iter()
                        .filter(|&e| e == v || e == v + 1)
                        .find(|&e| end_on_chord(grid_point(net.vertex_xy[e]), grid_point(r0), grid_point(r1)))
                        .map(|e| (arms.way(net, classes, w, e), 2, net.vertex_xy[e]));
                    let water_end = [(0, r0), (river.points.len() - 1, r1)]
                        .into_iter()
                        .filter(|&(i, _)| i == k || i == k + 1)
                        .map(|(_, at)| at)
                        .find(|&at| end_on_chord(grid_point(at), grid_point(a), grid_point(b)))
                        .map(|at| (2, water_arms(at), at));
                    way_end.or(water_end)
                };
                if let Some((way_arms, water_arms, at)) = meet {
                    if way_arms < 2 || water_arms < 2 || !seen.insert(key(at)) {
                        continue;
                    }
                }
                out.push(UntaggedCrossing { way: w, segment: v, u, river: r, k, tr, point, sin });
            }
        }
    }
    out
}

/// A world point at the whole units of the zoom-13 tiles, where a waterway's vertex lies, in the
/// ground plan's frame.
fn grid_point([x, y]: [f64; 2]) -> GlobalPoint {
    let units = |v: f64| ((v * (1u64 << 27) as f64).round_ties_even() as i64) << 7;
    GlobalPoint { x: units(x), y: units(y) }
}

/// The vertex chord of the network segment from vertex v: the OSM vertices before and after it.
fn chord(net: &Network, v: usize) -> ([f64; 2], [f64; 2]) {
    let a = (0..=v).rev().find(|&i| net.vertex_osm[i]).unwrap_or(v);
    let b = (v + 1..net.vertex_xy.len()).find(|&i| net.vertex_osm[i]).unwrap_or(v + 1);
    (net.vertex_xy[a], net.vertex_xy[b])
}

/// The rows of the cover over a culvert, and per row its way: where a road or a track on the ground
/// crosses a culvert part, where a bridge of one crosses a waterway, and at each `untagged` crossing,
/// z ≥ the water there + the cover of the waterway. The solve holds the rows of a bridge only where it
/// is a culvert. A path, a tunnel, a culvert part without a level and a crossing whose water lies over
/// the terrain have none: the levels there are not those of the pipe, which runs under the ground. Per
/// row, its way and the most that the cover may lift it, and its untagged crossing, None for a tagged row.
pub(crate) fn covers(
    net: &Network,
    (culverts, rivers): (&[&River], &[&River]),
    untagged: &[UntaggedCrossing],
    classes: &Classes,
    terrain: &dyn Terrain,
) -> (Pins<3>, Vec<(usize, f64)>, Vec<Option<usize>>) {
    // A crossing at a shared vertex counts on the segment that it ends.
    let water = |list: &[&River]| -> Vec<Water> {
        let pairs = list.iter().flat_map(|r| (1..r.points.len()).map(move |k| (r, k)));
        let known = pairs.filter(|(r, k)| !r.levels[k - 1].is_nan() && !r.levels[*k].is_nan());
        let segment = |(r, k): (&&River, usize)| {
            (r.points[k - 1], r.points[k], (r.levels[k - 1], r.levels[k], r.cover, r.lift, k + 1 == r.points.len()))
        };
        known.map(segment).collect()
    };
    let (under, over) = (water(culverts), water(rivers));
    let grids = [&under, &over].map(|segments| Grid::new(segments.iter().map(|s| (s.0, s.1))));
    let mut pins = Pins::default();
    let mut ways = Vec::new();
    for w in (0..net.free.len()).filter(|&w| !net.tunnel[w] && net.rule[w] < classes.path) {
        let (segments, grid) = if net.free[w] { (&over, &grids[1]) } else { (&under, &grids[0]) };
        for v in net.way_first[w]..net.way_last[w] {
            let (p, q) = (net.vertex_xy[v], net.vertex_xy[v + 1]);
            for number in grid.near(p, q) {
                let (r0, r1, (z0, z1, cover, lift, last)) = segments[number];
                let crossed = crossing(p, q, r0, r1)
                    .filter(|&(u, tr)| (u < 1.0 || v + 1 == net.way_last[w]) && (tr < 1.0 || last));
                let Some((u, tr)) = crossed else { continue };
                let water = z0 + (z1 - z0) * tr;
                if water <= terrain.height([p[0] + u * (q[0] - p[0]), p[1] + u * (q[1] - p[1])]) {
                    let variables = [net.vertex_var[v], net.vertex_var[v + 1], net.vertex_var[v]];
                    pins.push(variables, [1.0 - u, u, 0.0], water + cover);
                    ways.push((w, lift));
                }
            }
        }
    }
    let mut crossing_of = vec![None; ways.len()];
    for (n, c) in untagged.iter().enumerate() {
        let river = rivers[c.river];
        let (z0, z1) = (river.levels[c.k], river.levels[c.k + 1]);
        let water = z0 + (z1 - z0) * c.tr;
        if water <= terrain.height(c.point) {
            let variables = [net.vertex_var[c.segment], net.vertex_var[c.segment + 1], net.vertex_var[c.segment]];
            pins.push(variables, [1.0 - c.u, c.u, 0.0], water + river.cover);
            ways.push((c.way, river.lift));
            crossing_of.push(Some(n));
        }
    }
    (pins, ways, crossing_of)
}

/// The rows of the decks over what they cross, and per row its bridge: where a bridge segment
/// crosses a waterway, z ≥ water + CLEAR_WATER_M + its deck; over a lake, from shore to shore,
/// z ≥ lake + CLEAR_LAKE_M + its deck; where it crosses a road, a path or a
/// track on the ground that it does not meet, z − z_below ≥ CLEAR_ROAD_M, CLEAR_PATH_M or
/// CLEAR_RAIL_M + its deck; but a bridge whose end lies on that road, within its outer half-width, meets it
/// there and has no row. Where a bridge lands at a height that it cannot move (`landings`), its deck
/// climbs no steeper than it runs: a crossing that asks more lies where the bridge lands and has no row.
/// The room over a way holds over its edges too (`edges`), but for an edge that asks a deck steeper than it runs
/// from an end of the bridge: there the bridge comes down beside the way.
/// Last every crossing, with its row or the rule that gives it none.
pub(crate) fn clearances(
    net: &Network,
    (rivers, lakes): (&[&River], &[&Lake]),
    classes: &Classes,
    terrain: &dyn Terrain,
    beds: &Beds,
) -> (Pins<4>, Vec<usize>, Vec<Found>) {
    let bridge: Vec<bool> = (0..net.free.len()).map(|w| net.free[w] && !net.tunnel[w]).collect();
    let bridges: Vec<usize> = (0..bridge.len()).filter(|&w| bridge[w]).collect();
    // The waterway segments with the levels of their ends, and the segments on the ground in the cells of the bridges.
    enum Below {
        Water(usize, f64, f64),
        Road(usize, usize),
    }
    let mut below: Vec<Segment<Below>> = Vec::new();
    for (r, river) in rivers.iter().enumerate() {
        for k in 1..river.points.len() {
            let water = Below::Water(r, river.levels[k - 1], river.levels[k]);
            below.push((river.points[k - 1], river.points[k], water));
        }
    }
    let ground: Vec<bool> = net.free.iter().map(|&f| !f).collect();
    below.extend(near(net, &bridges, &ground).into_iter().map(|(p, q, (w, k))| (p, q, Below::Road(w, k))));
    let grid = Grid::new(below.iter().map(|b| (b.0, b.1)));
    let lake_boxes = Boxes::new(&lakes.iter().map(|l| bounds(&l.rings.concat())).collect::<Vec<_>>());
    let landed = landings(net);
    let mut continued = vec![0usize; net.osm_count];
    for o in 0..net.osm_xy.len() {
        if bridge[net.osm_way[o]] {
            continued[net.osm_var[o]] += 1;
        }
    }
    let (mut pins, mut ways, mut found) = (Pins::default(), Vec::new(), Vec::new());
    for w in bridges {
        let deck = deck(classes, net.rule[w]);
        let (first, last) = (net.way_first[w], net.way_last[w]);
        let mut along = vec![0.0];
        for length in &net.length[first - w..last - w] {
            along.push(along[along.len() - 1] + length);
        }
        let mut tips = Vec::new();
        let mut paths = Vec::new();
        let feet: Vec<(f64, f64)> = [first, last]
            .iter()
            .filter(|&&v| continued[net.vertex_var[v]] < 2)
            .map(|&v| (along[v - first], terrain.height(net.vertex_xy[v])))
            .collect();
        let ends: Vec<(f64, f64)> = [first, last]
            .iter()
            .filter(|&&v| landed.contains(&net.vertex_var[v]))
            .map(|&v| (along[v - first], terrain.height(net.vertex_xy[v])))
            .collect();
        let mut add = |variables: [usize; 4], coefficients: [f64; 4], value: f64, top: f64, at: f64| {
            if !ends.iter().all(|&(place, ground)| top - ground <= (at - place).abs()) {
                return Err(Rule::Landed);
            }
            pins.push(variables, coefficients, value);
            ways.push(w);
            Ok(ways.len() - 1)
        };
        // The water crossings by their metres along the bridge: one at a vertex of either line has several rows.
        let mut wet: Vec<f64> = Vec::new();
        for v in first..last {
            let (p, q) = (net.vertex_xy[v], net.vertex_xy[v + 1]);
            let (va, vb) = (net.vertex_var[v], net.vertex_var[v + 1]);
            for number in grid.near(p, q) {
                let (r0, r1, ref crossed) = below[number];
                let Some((u, tr)) = crossing(p, q, r0, r1) else { continue };
                let at = along[v - first] + u * (along[v - first + 1] - along[v - first]);
                let (other, k) = match *crossed {
                    Below::Water(river, z0, z1) => {
                        let (variables, coefficients) = ([va, vb, va, va], [1.0 - u, u, 0.0, 0.0]);
                        let level = z0 + (z1 - z0) * tr;
                        let value = level + CLEAR_WATER_M + deck;
                        let row = if level.is_nan() {
                            Err(Rule::WaterLevel)
                        } else {
                            add(variables, coefficients, value, value, at)
                        };
                        if !wet.iter().any(|other| (at - other).abs() < SAME_M) {
                            wet.push(at);
                            let ask = ("bridge", CLEAR_WATER_M, deck);
                            let sum = (variables, coefficients, level);
                            found.push(Found::new(net, (w, v, u), On::River(river), ask, sum, row));
                        }
                        continue;
                    }
                    Below::Road(other, k) => (other, k),
                };
                let (vk, vl) = (net.vertex_var[k], net.vertex_var[k + 1]);
                if va == vk || va == vl || vb == vk || vb == vl {
                    continue;
                }
                if !((0.0..1.0).contains(&tr) && (0.0..1.0).contains(&u)) {
                    continue;
                }
                let (variables, coefficients) = ([va, vb, vk, vl], [1.0 - u, u, -(1.0 - tr), -tr]);
                let clear = clearance(classes, net.rule[other]);
                let tip = [first, last]
                    .into_iter()
                    .find(|&v| continued[net.vertex_var[v]] < 2 && (at - along[v - first]).abs() <= net.outer[other]);
                let row = if let Some(end) = tip {
                    if group(net, classes, other) == ROADS
                        && !net.vertex_junction[end]
                        && (at - along[end - first]).abs() > net.half[other]
                    {
                        tips.push((found.len(), [vk, vl]));
                    }
                    Err(Rule::Tip)
                } else {
                    let top = terrain.height([p[0] + u * (q[0] - p[0]), p[1] + u * (q[1] - p[1])]) + (clear + deck);
                    let row = add(variables, coefficients, clear + deck, top, at);
                    if row.is_ok() {
                        if group(net, classes, other) == PATHS && beds.held[vk] && beds.held[vl] {
                            paths.push(k);
                        }
                        for (i, y) in edges(net, (w, v, u), (other, k, tr)) {
                            let at = along[i - first] + y * net.length[i - w];
                            if feet.iter().all(|&(foot, ground)| top - ground <= (at - foot).abs()) {
                                let variables = [net.vertex_var[i], net.vertex_var[i + 1], variables[2], variables[3]];
                                let coefficients = [1.0 - y, y, coefficients[2], coefficients[3]];
                                let _ = add(variables, coefficients, clear + deck, top, at);
                            }
                        }
                    }
                    row
                };
                let lower = On::Way(net.way_feature[other].0);
                found.push(Found::new(
                    net,
                    (w, v, u),
                    lower,
                    ("bridge", clear, deck),
                    (variables, coefficients, 0.0),
                    row,
                ));
            }
            for lake in lake_boxes.overlapping(bounds(&[p, q])).into_iter().map(|i| lakes[i]) {
                let rings: Vec<&[[f64; 2]]> = lake.rings.iter().map(Vec::as_slice).collect();
                let edges = rings.iter().flat_map(|r| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])));
                let shores = edges.filter_map(|(a, b)| Some(crossing(p, q, a, b)?.0));
                let inside = [(0.0, p), (1.0, q)].into_iter().filter(|end| contains(&rings, end.1)).map(|end| end.0);
                for u in shores.chain(inside) {
                    let (value, at) = (lake.level + CLEAR_LAKE_M + deck, along[v - first] + u * net.length[v - w]);
                    let _ = add([va, vb, va, va], [1.0 - u, u, 0.0, 0.0], value, value, at);
                }
            }
        }
        // A free tip beyond the carriageway cannot land on the road while spanning its sidewalk.
        for (index, road) in tips {
            if paths.iter().any(|&k| beds.beside(net, k, road)) {
                let c = &mut found[index];
                c.row = Ok(ways.len());
                pins.push(c.sum.0, c.sum.1, c.crossing.asked);
                ways.push(w);
            }
        }
    }
    (pins, ways, found)
}

/// A place on a way: the first vertex of its segment and the fraction along it.
type Place = (usize, f64);

/// The places on an upper way at the two edges of the way under it, each way (way, first vertex, fraction) where the
/// middle lines cross: the half-width under it over the sine of their angle, at most OVERLAP_M and to the end of the
/// upper way. An edge on a segment that meets the lower way has no room to hold.
fn edges(
    net: &Network,
    upper: (usize, usize, f64),
    (lower, k, _): (usize, usize, f64),
) -> impl Iterator<Item = Place> + '_ {
    let way = |v: usize| sub(net.vertex_xy[v + 1], net.vertex_xy[v]);
    let (d, e) = (way(upper.1), way(k));
    let sin = (d[0] * e[1] - d[1] * e[0]).abs() / (hypot(d) * hypot(e)).max(1e-300);
    let reach = (net.half[lower] / sin.max(1e-9)).min(OVERLAP_M);
    let ends = |v: usize| [net.vertex_var[v], net.vertex_var[v + 1]];
    let apart = move |place: &Place| ends(place.0).iter().all(|v| !ends(k).contains(v));
    [-reach, reach].map(|run| on_from(net, upper, run)).into_iter().filter(apart)
}

/// The place `run` metres along a way from a place on it, at most to the end of the way.
fn on_from(net: &Network, (w, mut v, u): (usize, usize, f64), run: f64) -> Place {
    let mut at = u * net.length[v - w] + run;
    while at < 0.0 && v > net.way_first[w] {
        v -= 1;
        at += net.length[v - w];
    }
    while at > net.length[v - w] && v + 1 < net.way_last[w] {
        at -= net.length[v - w];
        v += 1;
    }
    (v, (at / net.length[v - w]).clamp(0.0, 1.0))
}

/// A crossing as the rows find it: the first vertex of the upper way's segment, the sum of heights that is the upper
/// height over the lower one, Σ coefficient × z_variable − level, and its row or the rule that gives it none.
pub(crate) struct Found {
    pub vertex: usize,
    crossing: Crossing,
    sum: ([usize; 4], [f64; 4], f64),
    row: Result<usize, Rule>,
}

impl Found {
    /// The crossing of the segment from vertex v of way w, at u, over `lower`; the rule asks `clear` and `deck`.
    fn new(
        net: &Network,
        (w, v, u): (usize, usize, f64),
        lower: On,
        (by, clear, deck): (&'static str, f64, f64),
        sum: ([usize; 4], [f64; 4], f64),
        row: Result<usize, Rule>,
    ) -> Found {
        let (upper, place) = (On::Way(net.way_feature[w].0), lerp(net.vertex_xy[v], net.vertex_xy[v + 1], u));
        let (asked, solved) = (clear + deck, f64::NAN);
        let crossing = Crossing { place, upper, lower, by, asked, deck, rule: Rule::Unknown, solved };
        Found { vertex: v, crossing, sum, row }
    }

    /// Its row where it crosses a way, not water.
    pub(crate) fn way_row(&self) -> Option<usize> {
        self.row.ok().filter(|_| matches!(self.crossing.lower, On::Way(_)))
    }

    /// The crossing after the solve, with the `height` per variable; `idle` gives the rule of a row that does not act.
    pub(crate) fn solved(self, height: &dyn Fn(usize) -> f64, idle: &dyn Fn(usize) -> Option<Rule>) -> Crossing {
        let (variables, coefficients, level) = self.sum;
        let solved = variables.iter().zip(coefficients).map(|(&v, c)| c * height(v)).sum::<f64>() - level;
        let held = if solved < self.crossing.asked - SHORT_M { Rule::Short } else { Rule::Met };
        let rule = self.row.map_or_else(|rule| rule, |row| idle(row).unwrap_or(held));
        Crossing { rule, solved, ..self.crossing }
    }
}

/// The room over a way of this class, and the depth of the deck of one.
pub(super) fn clearance(classes: &Classes, rule: usize) -> f64 {
    if classes.rows[rule].rail {
        CLEAR_RAIL_M
    } else if rule >= classes.path {
        CLEAR_PATH_M
    } else {
        CLEAR_ROAD_M
    }
}

pub(super) fn deck(classes: &Classes, rule: usize) -> f64 {
    if rule >= classes.path {
        DECK_PATH_M
    } else {
        DECK_M
    }
}

/// Per variable, whether a bridge ends there on the terrain: an end that meets no other way, or one that meets
/// a tunnel. A portal stands on the terrain: a tunnel is a long lever, which would carry a slope or a pass at
/// its other end to a deck that nothing else holds.
pub(crate) fn standing(net: &Network) -> Vec<bool> {
    let mut tunnel = vec![false; net.count];
    for s in (0..net.a.len()).filter(|&s| net.tunnel[net.segment_way[s]]) {
        tunnel[net.a[s]] = true;
        tunnel[net.b[s]] = true;
    }
    let mut out = vec![false; net.count];
    for w in (0..net.free.len()).filter(|&w| net.free[w] && !net.tunnel[w]) {
        for v in [net.vertex_var[net.way_first[w]], net.vertex_var[net.way_last[w]]] {
            out[v] = !net.junction[v] || tunnel[v];
        }
    }
    out
}

/// The variables where a bridge lands at a height that it cannot move: an end that stands on the terrain
/// (`standing`), and one that leaves a junction as a side lies on its through road.
pub(crate) fn landings(net: &Network) -> HashSet<usize> {
    let mut ends = HashSet::new();
    for w in (0..net.free.len()).filter(|&w| net.free[w] && !net.tunnel[w]) {
        let last = net.osm_first.get(w + 1).copied().unwrap_or(net.osm_var.len()) - 1;
        ends.insert(net.osm_first[w]);
        ends.insert(last);
    }
    let standing = standing(net);
    let loose = ends.iter().filter(|&&o| standing[net.osm_var[o]]);
    let sides = net.sides.occurrence.iter().filter(|o| ends.contains(o));
    loose.chain(sides).map(|&o| net.osm_var[o]).collect()
}

/// The ways that cross without meeting, one over the other: a tunnel under the way that it crosses,
/// by its bore and COVER_M; of two bridges that no bridge joins or that both tag different layers,
/// and of two ways on the ground of different layers that are not `indoor`, the one of the higher
/// layer, at an equal layer of the better class, and of one class the later one, over the other, by
/// the clearance of the lower and the deck of the upper. A road on the ground over a tunnel keeps its
/// height, and the tunnel keeps the margin under its centreline and both edges. Between independent
/// tunnels on distinct tagged layers, only the lower tunnel dips at the crossing. Other pairs move
/// apart, the stiffer less. (1 − u)·z_a + u·z_b ≷ (1 − r)·z_c + r·z_d ± the margin.
#[derive(Default)]
pub(crate) struct Passes {
    pub upper: Vec<([usize; 2], [f64; 2])>,
    pub lower: Vec<([usize; 2], [f64; 2])>,
    pub margin: Vec<f64>,
    pub lower_way: Vec<usize>,
    /// Whether the upper way moves too.
    pub moves: Vec<bool>,
    /// Whether the lower way is a tunnel under a road on the ground.
    pub underpass: Vec<bool>,
    /// Every crossing, with the row of its point or the rule that gives it none.
    pub found: Vec<Found>,
}

pub(crate) fn passes(net: &Network, classes: &Classes, can_dip: &[bool]) -> Passes {
    let mut out = Passes::default();
    let mut grounded = vec![false; net.count];
    for s in 0..net.a.len() {
        if !net.free[net.segment_way[s]] {
            grounded[net.a[s]] = true;
            grounded[net.b[s]] = true;
        }
    }
    // `none`, the rule that gives the crossing no row.
    let mut add = |(upper, v): (usize, usize),
                   (lower, k): (usize, usize),
                   (by, clear, deck): (&'static str, f64, f64),
                   none: Option<Rule>| {
        let (p, q) = (net.vertex_xy[v], net.vertex_xy[v + 1]);
        let Some((u, r)) = crossing(p, q, net.vertex_xy[k], net.vertex_xy[k + 1]) else { return };
        let (va, vb) = (net.vertex_var[v], net.vertex_var[v + 1]);
        let under = [net.vertex_var[k], net.vertex_var[k + 1]];
        if under.contains(&va) || under.contains(&vb) || !((0.0..1.0).contains(&u) && (0.0..1.0).contains(&r)) {
            return;
        }
        let (ask, on) = ((by, clear, deck), On::Way(net.way_feature[lower].0));
        let sum = ([va, vb, under[0], under[1]], [1.0 - u, u, -(1.0 - r), -r], 0.0);
        let row = none.map_or(Ok(out.margin.len()), Err);
        out.found.push(Found::new(net, (upper, v, u), on, ask, sum, row));
        if none.is_some() {
            return;
        }
        let mut places = vec![((v, u), (k, r))];
        let tunnel_under_road = net.tunnel[lower] && !net.free[upper];
        if tunnel_under_road {
            // Where the tunnel's line meets each edge of the road, on the segment of the tunnel nearest to it.
            let e = sub(q, p);
            let (norm, half, unit) = (hypot(e), net.half[upper], metres(p[1]));
            let side = [-e[1] / norm * half / unit, e[0] / norm * half / unit];
            let (start, end) = (net.vertex_xy[k], net.vertex_xy[k + 1]);
            for offset in [side, [-side[0], -side[1]]] {
                let Some((edge, _)) = lines(start, end, [p[0] + offset[0], p[1] + offset[1]], e) else { continue };
                let at = [start[0] + edge * (end[0] - start[0]), start[1] + edge * (end[1] - start[1])];
                let foot = |j: usize| {
                    let (a, d) = (net.vertex_xy[j], sub(net.vertex_xy[j + 1], net.vertex_xy[j]));
                    dot(sub(at, a), d) / dot(d, d).max(1e-300)
                };
                let gap = |j: usize| {
                    let (a, d, x) =
                        (net.vertex_xy[j], sub(net.vertex_xy[j + 1], net.vertex_xy[j]), foot(j).clamp(0.0, 1.0));
                    hypot(sub(at, [a[0] + x * d[0], a[1] + x * d[1]]))
                };
                let Some(j) = (net.way_first[lower]..net.way_last[lower]).min_by(|&i, &j| gap(i).total_cmp(&gap(j)))
                else {
                    continue;
                };
                let x = foot(j).clamp(0.0, 1.0);
                // An edge past a portal would pin the portal, and with it the way on the ground that leaves it.
                if x != foot(j) && grounded[net.vertex_var[j + x as usize]] {
                    continue;
                }
                places.push(((v, u), (j, x)));
            }
        } else if net.free[upper] && !net.tunnel[upper] {
            places.extend(edges(net, (upper, v, u), (lower, k, r)).map(|place| (place, (k, r))));
        }
        for ((i, y), (j, x)) in places {
            out.upper.push(([net.vertex_var[i], net.vertex_var[i + 1]], [1.0 - y, y]));
            out.lower.push(([net.vertex_var[j], net.vertex_var[j + 1]], [1.0 - x, x]));
            out.margin.push(clear + deck);
            out.lower_way.push(lower);
            out.moves.push(!tunnel_under_road && !net.tunnel[upper]);
            out.underpass.push(tunnel_under_road);
        }
    };
    let bore = |w: usize| {
        if classes.rows[net.rule[w]].rail {
            BORE_RAIL_M
        } else if net.rule[w] >= classes.path {
            BORE_PATH_M
        } else {
            BORE_M
        }
    };
    let ways = |mask: &dyn Fn(usize) -> bool| (0..net.free.len()).filter(|&w| mask(w)).collect::<Vec<_>>();
    let not_tunnel: Vec<bool> = net.tunnel.iter().map(|&t| !t).collect();
    let tunnels = ways(&|w| net.tunnel[w]);
    for (w, v, other, k) in crossed(net, &tunnels, &not_tunnel) {
        add((other, k), (w, v), ("tunnel", bore(w) + COVER_M, 0.0), None);
    }
    let rank = |i: usize| (net.layer[i], -(net.rule[i] as i64), i);
    let by = |upper: usize, lower: usize| match (rank(upper), rank(lower)) {
        (a, b) if a.0 != b.0 => "layer",
        (a, b) if a.1 != b.1 => "class",
        _ => "order",
    };
    let layers = |w: usize, other: usize| net.layered[w] && net.layered[other] && net.layer[w] != net.layer[other];
    // Branches of one interchange share heights at their junctions. Forcing their tagged
    // order at a crossing can tilt the whole system, including the upper line.
    let system = structures(net, &net.tunnel);
    for (w, v, other, k) in crossed(net, &tunnels, &net.tunnel) {
        if rank(w) > rank(other) {
            let separate = layers(w, other) && system[w] != system[other] && can_dip[k - other];
            add((w, v), (other, k), (by(w, other), bore(other) + COVER_M, 0.0), (!separate).then_some(Rule::Tunnels));
        }
    }
    let bridge: Vec<bool> = (0..net.free.len()).map(|w| net.free[w] && !net.tunnel[w]).collect();
    // The bridges that bridge ways join are one structure, such as a spiral stair: its ways set their
    // heights, but where both tag different layers, as the ramps of an interchange. Of two of one layer
    // and class, the later one passes over.
    let structure = structures(net, &bridge);
    let ask = |upper: usize, lower: usize| {
        (by(upper, lower), clearance(classes, net.rule[lower]), deck(classes, net.rule[upper]))
    };
    for (w, v, other, k) in crossed(net, &ways(&|w| bridge[w]), &bridge) {
        if rank(w) > rank(other) {
            let one = structure[w] == structure[other] && !layers(w, other);
            add((w, v), (other, k), ask(w, other), one.then_some(Rule::Structure));
        }
    }
    // A pair of ways on the ground of different layers has one of layer 0 at most; the other one finds it. The at-grade
    // pass has the pairs of one layer, but those of an `indoor` way.
    let ground: Vec<bool> = net.free.iter().map(|&free| !free).collect();
    for (w, v, other, k) in crossed(net, &ways(&|w| ground[w] && net.layer[w] != 0), &ground) {
        let indoor = (net.indoor[w] || net.indoor[other]).then_some(Rule::Indoor);
        if net.layer[w] > net.layer[other]
            || indoor.is_some() && net.layer[w] == net.layer[other] && rank(w) > rank(other)
        {
            add((w, v), (other, k), ask(w, other), indoor);
        } else if net.layer[w] < net.layer[other] && net.layer[other] == 0 {
            add((other, k), (w, v), ask(other, w), indoor);
        }
    }
    out
}

/// Connected components of the member ways through shared vertices. Each nonmember stands alone.
fn structures(net: &Network, members: &[bool]) -> Vec<usize> {
    let ways = net.free.len();
    let mut parent: Vec<usize> = (0..ways + net.osm_count).collect();
    for o in 0..net.osm_xy.len() {
        if members[net.osm_way[o]] {
            union(&mut parent, net.osm_way[o], ways + net.osm_var[o]);
        }
    }
    (0..ways).map(|w| root(&mut parent, w)).collect()
}

pub(crate) fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

pub(crate) fn union(parent: &mut [usize], a: usize, b: usize) {
    let (a, b) = (root(parent, a), root(parent, b));
    parent[a] = b;
}

/// Per segment of `ways` and segment of a way that `among` marks in its cells: (way, its first
/// vertex, other way, its first vertex).
fn crossed(net: &Network, ways: &[usize], among: &[bool]) -> Vec<(usize, usize, usize, usize)> {
    let segments = near(net, ways, among);
    let grid = Grid::new(segments.iter().map(|s| (s.0, s.1)));
    let mut out = Vec::new();
    for &w in ways {
        for v in net.way_first[w]..net.way_last[w] {
            for number in grid.near(net.vertex_xy[v], net.vertex_xy[v + 1]) {
                let (other, k) = segments[number].2;
                out.push((w, v, other, k));
            }
        }
    }
    out
}

/// The segments of the ways that `among` marks in the grid cells of `ways`: (start, end, (way, its
/// first vertex)).
fn near(net: &Network, ways: &[usize], among: &[bool]) -> Vec<Segment<(usize, usize)>> {
    let mut cells_of_ways = HashSet::new();
    for &w in ways {
        for v in net.way_first[w]..net.way_last[w] {
            cells_of_ways.extend(cells(net.vertex_xy[v], net.vertex_xy[v + 1]));
        }
    }
    let mut out = Vec::new();
    if cells_of_ways.is_empty() {
        return out;
    }
    for s in 0..net.segment_way.len() {
        if !among[net.segment_way[s]] {
            continue;
        }
        let v = net.segment_start[s];
        let (p, q) = (net.vertex_xy[v], net.vertex_xy[v + 1]);
        let cell = |x: f64| (x / GRID_UNITS).floor() as i64;
        let (lo, hi) = ([cell(p[0].min(q[0])), cell(p[1].min(q[1]))], [cell(p[0].max(q[0])), cell(p[1].max(q[1]))]);
        // A segment is shorter than a cell: its corner cells hold it.
        if [(lo[0], lo[1]), (hi[0], lo[1]), (lo[0], hi[1]), (hi[0], hi[1])].iter().any(|c| cells_of_ways.contains(c)) {
            out.push((p, q, (net.segment_way[s], v)));
        }
    }
    out
}

/// An edge of the way below lies at most this far along the upper way, as far as the crossing check of the ground
/// plan reads.
const OVERLAP_M: f64 = 16.0;

/// Two crossings of a bridge with water nearer than this along it are one.
const SAME_M: f64 = 0.01;

/// A segment of a waterway with its levels, its cover, the most that the cover lifts, and whether it is the last.
type Water = Segment<(f64, f64, f64, f64, bool)>;

/// A segment (start, end) and what it is.
type Segment<T> = ([f64; 2], [f64; 2], T);

/// Per cell of the grid, the numbers of the segments whose boxes meet it.
struct Grid(HashMap<(i64, i64), Vec<usize>>);

impl Grid {
    fn new(segments: impl Iterator<Item = ([f64; 2], [f64; 2])>) -> Self {
        let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
        for (number, (p, q)) in segments.enumerate() {
            for cell in cells(p, q) {
                grid.entry(cell).or_default().push(number);
            }
        }
        Grid(grid)
    }

    /// The numbers of the segments in the cells of segment p-q, in order.
    fn near(&self, p: [f64; 2], q: [f64; 2]) -> Vec<usize> {
        let found: BTreeSet<usize> = cells(p, q).iter().filter_map(|c| self.0.get(c)).flatten().copied().collect();
        found.into_iter().collect()
    }
}

/// The cells of the grid that the box of segment p-q meets.
fn cells(p: [f64; 2], q: [f64; 2]) -> Vec<(i64, i64)> {
    let cell = |x: f64| (x / GRID_UNITS).floor() as i64;
    let (x0, x1) = (cell(p[0].min(q[0])), cell(p[0].max(q[0])));
    let (y0, y1) = (cell(p[1].min(q[1])), cell(p[1].max(q[1])));
    (x0..=x1).flat_map(|cx| (y0..=y1).map(move |cy| (cx, cy))).collect()
}

/// The parameters (along p-q, along e from r) where the lines through p-q and along e from r meet.
fn lines(p: [f64; 2], q: [f64; 2], r: [f64; 2], e: [f64; 2]) -> Option<(f64, f64)> {
    let d = sub(q, p);
    let denominator = d[0] * e[1] - d[1] * e[0];
    if denominator == 0.0 {
        return None;
    }
    let f = sub(r, p);
    Some(((f[0] * e[1] - f[1] * e[0]) / denominator, (f[0] * d[1] - f[1] * d[0]) / denominator))
}

/// The parameters (along p-q, along r-s) where two segments cross.
pub(crate) fn crossing(p: [f64; 2], q: [f64; 2], r: [f64; 2], s: [f64; 2]) -> Option<(f64, f64)> {
    lines(p, q, r, sub(s, r)).filter(|&(u, t)| (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&t))
}
