//! The bridges that OSM ends over the way that they cross. Before the solve such an end moves on along the line that
//! goes on from it, until the deck is clear of that way (specs/trailview-features.md, Ends of bridges): the solver, the
//! tiles and every reader of them then see one deck over the whole way. A bridge that lands on the way has no line that
//! goes on past it, and keeps its end.

use std::collections::HashMap;

use obc_ground_plan::faces::Rules;

use super::align::JOIN_COS;
use super::network::{dot, hypot, sub};
use super::{crossing, Feature};
use crate::geometry::{abreast, bounds, key, Boxes};
use crate::metres;
use crate::parts::{distance, segment_m};

/// An end moves on at most this far.
const RUN_ON_M: f64 = 30.0;
/// The steps of the search for the place where the deck is clear.
const STEP_M: f64 = 0.25;

/// A way at one of its ends: (way, part, whether it is the last vertex).
type Way = (usize, usize, bool);

/// The end of a bridge, and the ways on the ground that go on from it, first the one that carries its line.
struct End {
    bridge: Way,
    arms: Vec<Way>,
}

/// Moves the ends of the bridges of `ways` and `beyond`; the new ends.
pub fn run_on(ways: &mut [Feature], beyond: &mut [Feature]) -> Vec<[f64; 2]> {
    let mut all: Vec<&mut Feature> = ways.iter_mut().chain(beyond).collect();
    let ends = ends(&all);
    let moves: Vec<Option<f64>> =
        ends.iter().zip(near(&all, &ends)).map(|(end, near)| reach(&all, end, &near)).collect();
    let mut places = Vec::new();
    for (End { bridge, arms }, m) in ends.iter().zip(moves).filter_map(|(end, m)| Some((end, m?))) {
        let line = from_end(&all, arms[0]);
        let (passed, to) = cut(&line, m);
        let mut lines =
            vec![(*bridge, [line[1..passed].iter().rev().copied().collect(), from_end(&all, *bridge)].concat())];
        lines.extend(arms.iter().map(|&arm| {
            let line = from_end(&all, arm);
            (arm, line[cut(&line, m).0..].to_vec())
        }));
        for ((f, part, at_last), mut points) in lines {
            points.insert(0, to);
            if at_last {
                points.reverse();
            }
            all[f].parts[part] = points;
        }
        places.push(to);
    }
    places
}

fn ground(f: &Feature) -> bool {
    !f.free && !f.indoor
}

/// The line of a way from its end on.
fn from_end(all: &[&mut Feature], (f, part, at_last): Way) -> Vec<[f64; 2]> {
    let mut line = all[f].parts[part].clone();
    if at_last {
        line.reverse();
    }
    line
}

fn length(line: &[[f64; 2]]) -> f64 {
    line.windows(2).map(|s| distance(s[0], s[1])).sum()
}

/// The point m metres along a line, and how many of its vertices lie before it; the last vertex past its end.
fn cut(line: &[[f64; 2]], m: f64) -> (usize, [f64; 2]) {
    let mut along = 0.0;
    for (i, s) in line.windows(2).enumerate() {
        let length = distance(s[0], s[1]);
        if along + length > m {
            let t = (m - along) / length;
            return (i + 1, [s[0][0] + t * (s[1][0] - s[0][0]), s[0][1] + t * (s[1][1] - s[0][1])]);
        }
        along += length;
    }
    (line.len() - 1, line[line.len() - 1])
}

/// The ends of one bridge where every other way that holds the point is on the ground, ends there and goes on within
/// `JOIN_COS` of straight on. The arm of the first class, then the straightest, carries the line: it is of the bridge's
/// own class, as the deck takes its place.
fn ends(all: &[&mut Feature]) -> Vec<End> {
    let parts = || (0..all.len()).flat_map(|f| (0..all[f].parts.len()).map(move |part| (f, part)));
    let bridge = |f: usize| all[f].free && !all[f].tunnel;
    let mut at: HashMap<[u64; 2], Vec<(Way, bool)>> = HashMap::new();
    for (f, part) in parts().filter(|&(f, _)| bridge(f)) {
        let points = &all[f].parts[part];
        for p in [points[0], points[points.len() - 1]] {
            at.entry(key(p)).or_default();
        }
    }
    for (f, part) in parts() {
        let points = &all[f].parts[part];
        for (i, &p) in points.iter().enumerate() {
            if let Some(ways) = at.get_mut(&key(p)) {
                ways.push(((f, part, i > 0), i == 0 || i + 1 == points.len()));
            }
        }
    }
    let direction = |way: Way| {
        let line = from_end(all, way);
        let d = sub(line[1], line[0]);
        [d[0] / hypot(d).max(1e-300), d[1] / hypot(d).max(1e-300)]
    };
    let end = |ways: Vec<(Way, bool)>| {
        let (bridges, arms): (Vec<_>, Vec<_>) = ways.into_iter().partition(|(w, _)| bridge(w.0));
        let [(b, true)] = bridges[..] else { return None };
        let into = direction(b);
        let mut arms: Vec<(f64, Way)> = (arms.into_iter())
            .map(|(w, ends)| {
                let straight = if ends && ground(all[w.0]) { dot(into, direction(w)) } else { f64::INFINITY };
                (straight, w)
            })
            .collect();
        arms.sort_by(|a, b| (all[a.1 .0].rule, a.0, a.1).partial_cmp(&(all[b.1 .0].rule, b.0, b.1)).unwrap());
        let on = arms.first().is_some_and(|a| all[a.1 .0].rule == all[b.0].rule);
        (on && arms.iter().all(|a| a.0 <= JOIN_COS))
            .then(|| End { bridge: b, arms: arms.into_iter().map(|a| a.1).collect() })
    };
    let mut out: Vec<End> = at.into_values().filter_map(end).collect();
    out.sort_by_key(|e| e.bridge);
    out
}

/// Per end, the nearby segments of every kind: (way, part, first vertex).
fn near(all: &[&mut Feature], ends: &[End]) -> Vec<Vec<(usize, usize, usize)>> {
    let widest = all.iter().map(|f| f.outer).fold(0.0, f64::max);
    let around = |e: &End| {
        let p = from_end(all, e.bridge)[0];
        let r = (RUN_ON_M + 2.0 * widest) / metres(p[1]);
        [p[0] - r, p[1] - r, p[0] + r, p[1] + r]
    };
    let boxes = Boxes::new(&ends.iter().map(around).collect::<Vec<_>>());
    let mut out = vec![Vec::new(); ends.len()];
    for (f, feature) in all.iter().enumerate() {
        for (part, points) in feature.parts.iter().enumerate() {
            for (i, s) in points.windows(2).enumerate() {
                for e in boxes.overlapping(bounds(s)) {
                    out[e].push((f, part, i));
                }
            }
        }
    }
    out
}

/// How far an end moves on along its line, metres: until the deck with the bands beside it is clear of the outermost
/// band of each way that it passes over, then on over the half-width that the ground plan draws a deck back from its arm
/// (`graph::levels`), as far as the line lets it. None where the end is clear of each way that the bridge crosses, or
/// where the line does not get clear: it ends before, or another way meets it.
fn reach(all: &[&mut Feature], end: &End, near: &[(usize, usize, usize)]) -> Option<f64> {
    let (deck, line) = (from_end(all, end.bridge), from_end(all, end.arms[0]));
    let chord = |&(f, part, i): &(usize, usize, usize)| [all[f].parts[part][i], all[f].parts[part][i + 1]];
    let mut others: Vec<usize> =
        near.iter().map(|s| s.0).filter(|&f| ground(all[f]) && end.arms.iter().all(|a| a.0 != f)).collect();
    others.dedup();
    let meets =
        |line: &[[f64; 2]], f: usize| all[f].parts.iter().flatten().any(|&p| line.iter().any(|&q| key(p) == key(q)));
    // The ways that a line passes over or under: they cross it and share no vertex with it.
    let passes = |line: &[[f64; 2]], f: usize| {
        let mut chords = near.iter().filter(|s| s.0 == f).map(chord);
        chords.any(|[c, d]| line.windows(2).any(|s| crossing(s[0], s[1], c, d).is_some())) && !meets(line, f)
    };
    let half = all[end.bridge.0].half + Rules::embedded().structures.edge_band_m;
    let clear = |m: f64, ways: &[usize]| {
        let (i, p) = cut(&line, m);
        let [a, b] = abreast(p, [line[i - 1], line[i]], half);
        near.iter().filter(|s| ways.contains(&s.0)).all(|s| {
            let [c, d] = chord(s);
            let apart = [segment_m(a, c, d), segment_m(b, c, d), segment_m(c, a, b), segment_m(d, a, b)];
            crossing(a, b, c, d).is_none() && apart.into_iter().all(|m| m >= all[s.0].outer)
        })
    };
    let under: Vec<usize> = others.iter().copied().filter(|&f| passes(&deck, f)).collect();
    if clear(0.0, &under) {
        return None;
    }
    let over: Vec<usize> = others.iter().copied().filter(|&f| under.contains(&f) || passes(&line, f)).collect();
    // Every arm is trimmed. Keep its first junction and leave the far half for another bridge.
    let mut most = RUN_ON_M;
    for &arm in &end.arms {
        let points = from_end(all, arm);
        most = most.min(length(&points) / 2.0);
        let mut at = 0.0;
        for pair in points.windows(2) {
            at += distance(pair[0], pair[1]);
            if at > most {
                break;
            }
            if near.iter().any(|s| (s.0, s.1) != (arm.0, arm.1) && chord(s).contains(&pair[1])) {
                most = at - STEP_M;
                break;
            }
        }
    }
    let mut places = (1..).map(|k| f64::from(k) * STEP_M).take_while(|&m| m <= most);
    let first = places.find(|&m| clear(m, &over))?;
    let back = first + all[end.arms[0].0].half;
    Some(places.take_while(|&m| m <= back && clear(m, &over)).last().unwrap_or(first))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{way, Place};
    use super::*;

    /// The (east, north) corners of a line.
    type Corners<'a> = &'a [(f64, f64)];

    /// The metres east of a bridge's end after `run_on`, and whether the footways that go on start there. The bridge runs
    /// 40 m east from the origin over the ways `below`; `on` are the lines that go on from its end.
    fn end(place: &Place, on: &[Corners], below: &[Corners]) -> (f64, bool) {
        let line = |corners: Corners| place.line(corners, None);
        let footway = |points| way("footway", points, |f| (f.half, f.outer) = (1.0, 1.0));
        let mut deck = footway(line(&[(0.0, 0.0), (40.0, 0.0)]));
        deck.free = true;
        let mut ways = vec![deck];
        ways.extend(on.iter().map(|corners| footway(line(&[&[(40.0, 0.0)], *corners].concat()))));
        let mut roads: Vec<Feature> =
            below.iter().map(|c| way("residential", line(c), |f| (f.half, f.outer) = (2.5, 3.0))).collect();
        run_on(&mut ways, &mut roads);
        let to = *ways[0].parts[0].last().unwrap();
        (place.east_north(to).0, ways[1..].iter().all(|w| w.parts[0][0] == to))
    }

    #[test]
    fn a_bridge_that_ends_over_a_road_runs_on_past_it_with_every_way_that_goes_on_from_it() {
        let place = super::super::tests::engelberg();
        let road: Corners = &[(39.0, -50.0), (39.0, 50.0)];
        let near = |(e, joined): (f64, bool), want: f64| joined && (e - want).abs() < 2.0 * STEP_M;
        // Clear of the road at 42 m, and 1 m more for its abutment.
        assert!(near(end(&place, &[&[(90.0, 0.0)]], &[road]), 43.0));
        assert!(near(end(&place, &[&[(90.0, 0.0)], &[(60.0, 6.0)]], &[road]), 43.0));
        // A second road close behind the first one lies under the deck too.
        assert!(near(end(&place, &[&[(90.0, 0.0)]], &[road, &[(45.0, -50.0), (45.0, 50.0)]]), 49.0));
        // The line has only 5 m: the half of it clears the road.
        assert!(near(end(&place, &[&[(45.0, 0.0)]], &[road]), 42.5));
    }

    #[test]
    fn a_junction_on_any_arm_stops_the_deck_even_where_a_tunnel_starts() {
        let place = super::super::tests::engelberg();
        let road: Corners = &[(39.0, -50.0), (39.0, 50.0)];
        let arms: &[Corners] = &[&[(41.0, 0.0), (90.0, 0.0)], &[(41.0, 0.5), (70.0, 15.0)]];
        let side: Corners = &[(41.0, 0.5), (41.0, 30.0)];
        let (east, joined) = end(&place, arms, &[road, side]);
        assert!(joined && (east - 40.0).abs() < 1e-3);

        let line = |points: Corners| place.line(points, None);
        let mut ways = [
            way("footway", line(&[(0.0, 0.0), (40.0, 0.0)]), |f| f.free = true),
            way("footway", line(&[(40.0, 0.0), (41.0, 0.0), (90.0, 0.0)]), |_| {}),
            way("residential", line(road), |_| {}),
            way("footway", line(&[(41.0, 0.0), (41.0, 30.0)]), |f| (f.free, f.tunnel) = (true, true)),
        ];
        assert!(run_on(&mut ways, &mut []).is_empty());
    }

    #[test]
    fn a_bridge_that_lands_keeps_its_end() {
        let place = super::super::tests::engelberg();
        let road: Corners = &[(39.0, -50.0), (39.0, 50.0)];
        // Nothing goes on; the way turns onto the road; a side way leaves there; the way meets the road past its end; the
        // road lies clear of the end.
        let kept: [(&[Corners], Corners); 5] = [
            (&[], road),
            (&[&[(40.0, 40.0)]], road),
            (&[&[(90.0, 0.0)], &[(40.0, 40.0)]], road),
            (&[&[(41.0, 0.0), (90.0, 0.0)]], &[(39.0, -50.0), (39.0, 10.0), (41.0, 0.0)]),
            (&[&[(90.0, 0.0)]], &[(30.0, -50.0), (30.0, 50.0)]),
        ];
        for (n, (on, below)) in kept.into_iter().enumerate() {
            let (east, joined) = end(&place, on, &[below]);
            assert!(joined && (east - 40.0).abs() < 1e-3, "case {n}: {east}");
        }
    }
}
