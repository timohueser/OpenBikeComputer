//! A shared gallery on each approach to a tunnel. Trace the covered links on whole ways, before tile cuts.
use super::{key, metres, roads, structures, Classes, HashMap, Part, Tags, Terrain};
use crate::parts::distance;
use roads::{Feature, BESIDE_GAP_M, BESIDE_MIN_M, PARALLEL_COS};

/// The top of the projecting slab in the viewer's galleries.ts lies this far below the road.
const SLAB_DROP_M: f64 = 0.15;

type Point = [f64; 2];

#[derive(Clone, Copy)]
pub(super) struct Pair {
    road: usize,
    path: usize,
    link: usize,
    half: f64,
    reach: f64,
}

/// The closest segment, share along it, distance in metres and side (positive right in Mercator).
fn foot(p: Point, line: &[Point]) -> (usize, f64, f64, f64) {
    line.windows(2)
        .enumerate()
        .map(|(i, s)| {
            let ([x, y], [a, b]) = (s[0], s[1]);
            let (dx, dy) = (a - x, b - y);
            let (u, v) = (p[0] - x, p[1] - y);
            let t = (u * dx + v * dy) / (dx * dx + dy * dy).max(1e-300);
            let end = t.clamp(0.0, 1.0);
            (i, t, (u - end * dx).hypot(v - end * dy) * metres(p[1]), dx * v - dy * u)
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .unwrap()
}

fn beside(path: &Feature, road: &Feature, hill: Option<&str>) -> bool {
    if path.layered && path.layer != road.layer {
        return false;
    }
    let reach = path.half + road.half + BESIDE_GAP_M;
    let (a, b) = (&path.parts[0], &road.parts[0]);
    let delta = |p: Point, q: Point| (q[0] - p[0], q[1] - p[1]);
    let (dx, dy) = delta(a[0], a[a.len() - 1]);
    let (u, v) = delta(b[0], b[b.len() - 1]);
    distance(a[0], a[a.len() - 1]) >= BESIDE_MIN_M
        && (dx * u + dy * v).abs() >= PARALLEL_COS * dx.hypot(dy) * u.hypot(v)
        && a.iter().all(|&p| {
            let (_, _, d, side) = foot(p, b);
            d <= reach && hill.is_none_or(|h| side != 0.0 && (side > 0.0) == (h == "left"))
        })
        && b.iter().all(|&p| foot(p, a).2 <= reach)
}

pub(super) fn pair(ways: &mut [Feature], kept: &[usize], classes: &Classes, terrain: &dyn Terrain) -> Vec<Pair> {
    let path = |f: &Feature| f.rule >= classes.path;
    let mut at = HashMap::<_, Vec<_>>::new();
    let mut tunnels = Vec::new();
    for &i in kept {
        let w = &ways[i];
        if !(w.gallery && !w.free || w.tunnel)
            || classes.rows[w.rule].rail
            || w.parts.len() != 1
            || w.parts[0].len() < 2
        {
            continue;
        }
        let points = &w.parts[0];
        let (a, b) = (points[0], points[points.len() - 1]);
        at.entry(key(a)).or_default().push((i, b));
        at.entry(key(b)).or_default().push((i, a));
        if w.tunnel && path(w) {
            tunnels.push((i, a, b));
        }
    }
    let one = |p, accepts: &dyn Fn(&Feature, Point) -> bool| {
        let mut next = at[&key(p)].iter().copied().filter(|&(i, q)| accepts(&ways[i], q));
        let found = next.next()?;
        next.next().is_none().then_some(found)
    };
    // Trace an unambiguous route from a path portal across a short covered link to a road portal.
    // Nearby bores alone say nothing about the level of a path on a cliff.
    let approach = |p| {
        let (walk, a) = one(p, &|w, _| w.gallery && path(w))?;
        let (link, b) = one(a, &|w, q| w.gallery && path(w) && distance(a, q) < BESIDE_MIN_M)?;
        let w = &ways[walk];
        let (road, q) = one(b, &|r, q| r.gallery && !path(r) && distance(p, q) <= w.half + r.half + BESIDE_GAP_M)?;
        let (bore, _) = one(q, &|r, _| r.tunnel && !path(r))?;
        let (r, l) = (&ways[road], &ways[link]);
        let reach = w.half + r.half + BESIDE_GAP_M;
        if l.layered && l.layer != r.layer
            || l.parts[0].windows(2).map(|s| distance(s[0], s[1])).sum::<f64>() > reach
            || !beside(w, r, Some(structures::uphill(&r.parts[0], terrain)))
        {
            return None;
        }
        Some((bore, q, Pair { road, path: walk, link, half: w.half.max(l.half), reach }))
    };
    let mut matches = Vec::new();
    let mut claims = HashMap::new();
    for (i, p, q) in tunnels {
        let Some((j, a, first)) = approach(p) else { continue };
        let Some((k, b, last)) = approach(q) else { continue };
        if j == k && a != b && first.link != last.link && beside(&ways[i], &ways[j], None) {
            for road in [first.road, last.road] {
                *claims.entry(road).or_insert(0) += 1;
            }
            matches.push((i, j, first, last));
        }
    }
    let mut pairs = Vec::new();
    for (i, j, first, last) in matches {
        // A road gallery has only one valley edge. Two paths can reach it by different links.
        if claims[&first.road] != 1 || claims[&last.road] != 1 {
            continue;
        }
        for (f, r) in [(i, j), (first.path, first.road), (last.path, last.road)] {
            ways[r].gallery_bed = Some((r as u32, ways[r].layer.clamp(-8, 7) as i8));
            ways[f].gallery_bed = ways[r].gallery_bed;
        }
        pairs.extend([first, last]);
    }
    pairs
}

pub(super) fn roofs(ways: &mut [(usize, Tags, Vec<Part>)], pairs: &[Pair], terrain: &dyn Terrain) {
    for &Pair { road, path, link, half, reach } in pairs {
        let axis = roads::polyline(&ways[road].2[0]);
        let Some(z) = &axis.z else { continue };
        let left = structures::uphill(&ways[road].2[0].points, terrain) == "left";
        let mut width = 0.0_f64;
        let fits = [path, link].into_iter().all(|id| {
            let line = roads::polyline(&ways[id].2[0]);
            let Some(h) = &line.z else { return false };
            line.points.iter().zip(h).all(|(&p, &height)| {
                let (i, t, d, side) = foot(p, &axis.points);
                // A wider frame still stops at the road's two end caps.
                if i == 0 && t < 0.0 || i + 2 == axis.points.len() && t > 1.0 {
                    return false;
                }
                let t = t.clamp(0.0, 1.0);
                width = width.max(d + half);
                d <= reach
                    && (id == link || side != 0.0 && (side > 0.0) == left)
                    && (height - (z[i] + t * (z[i + 1] - z[i]))).abs() < SLAB_DROP_M
            })
        });
        if fits {
            ways[road].1.insert("valley_m".into(), format!("{:.2}", (width * 100.0).ceil() / 100.0));
            for id in [path, link] {
                ways[id].1.insert("valley_m".into(), "0".into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corridor() -> (Vec<Feature>, Classes) {
        let classes = super::super::tests::options().classes;
        let point = |x: f64, y: f64| [0.5 + x / metres(0.5), 0.5 + y / metres(0.5)];
        let way = |path: bool, tunnel: bool, a, b| Feature {
            gallery: !tunnel,
            tunnel,
            free: tunnel,
            half: if path { 1.5 } else { 4.0 },
            layer: if tunnel && !path { -1 } else { 0 },
            layered: tunnel && !path,
            rule: if path { classes.path } else { classes.rows.iter().position(|c| !c.rail).unwrap() },
            parts: vec![vec![a, b]],
            ..Feature::default()
        };
        let road = |x| point(x, 0.0);
        let path = |x| point(x, 5.5);
        let mut ways = Vec::new();
        for x in [0, 60, 120] {
            let (a, b) = (x as f64, (x + 60) as f64);
            ways.push(way(false, x == 60, road(a), road(b)));
            ways.push(way(true, x == 60, path(b), path(a)));
        }
        for x in [0.0, 180.0] {
            ways.push(way(true, false, road(x), path(x)));
        }
        (ways, classes)
    }

    #[test]
    fn both_covered_links_prove_the_bed_but_the_finished_heights_decide_the_roof() {
        let (mut ways, classes) = corridor();
        let flat = |_: f64, _: f64| 100.0;
        let pairs = pair(&mut ways, &[0, 1, 2, 3, 4, 5, 6, 7], &classes, &flat);
        assert_eq!(pairs.len(), 2);
        assert_eq!((ways[3].gallery_bed, ways[3].layer), (Some((2, -1)), 0));
        let mut drawn: Vec<_> = ways
            .iter()
            .map(|w| {
                let part = Part { points: w.parts[0].clone(), z: Some(vec![100.0; 2]), ..Part::default() };
                (0, Tags::new(), vec![part])
            })
            .collect();
        let mut projected = drawn.clone();
        let past = 0.5 - 3.0 / metres(0.5);
        projected[1].2[0].points[1][0] = past;
        projected[6].2[0].points[1][0] = past;
        roofs(&mut projected, &pairs, &flat);
        for id in [0, 1, 6] {
            assert!(projected[id].1.is_empty());
        }
        for height in [104.0, 99.8] {
            drawn[5].2[0].z = Some(vec![height; 2]);
            roofs(&mut drawn, &pairs, &flat);
            for id in [2, 3, 4, 5, 7] {
                assert!(drawn[id].1.is_empty());
            }
        }
        assert!((drawn[0].1["valley_m"].parse::<f64>().unwrap() - 7.0).abs() < 0.011);
        for id in [1, 6] {
            assert_eq!(drawn[id].1["valley_m"], "0");
        }
    }

    #[test]
    fn two_paths_claiming_one_road_leave_both_beds_and_roofs_separate() {
        let (mut ways, classes) = corridor();
        for i in [1, 3, 5, 6, 7] {
            let mut parallel = ways[i].clone();
            for p in &mut parallel.parts[0] {
                if p[1] > 0.5 {
                    p[1] += 1.5 / metres(0.5);
                }
            }
            ways.push(parallel);
        }
        let flat = |_: f64, _: f64| 100.0;
        let second = [0, 2, 4, 8, 9, 10, 11, 12];
        assert_eq!(pair(&mut ways.clone(), &second, &classes, &flat).len(), 2);
        let kept: Vec<_> = (0..ways.len()).collect();
        assert!(pair(&mut ways, &kept, &classes, &flat).is_empty());
        assert!(ways.iter().all(|w| w.gallery_bed.is_none()));
    }

    #[test]
    fn an_incomplete_or_conflicting_corridor_keeps_its_own_levels() {
        let (ways, classes) = corridor();
        let kept = [0, 1, 2, 3, 4, 5, 6, 7];
        let flat = |_: f64, _: f64| 100.0;
        assert!(pair(&mut ways.clone(), &kept[..7], &classes, &flat).is_empty());
        let mut separate = ways.clone();
        separate[3].layered = true;
        assert!(pair(&mut separate, &kept, &classes, &flat).is_empty());
        let mut split = ways.clone();
        split[1].parts.push(vec![]);
        assert!(pair(&mut split, &kept, &classes, &flat).is_empty());
        let mut rail = ways.clone();
        rail[0].rule = classes.rows.iter().position(|c| c.rail).unwrap();
        assert!(pair(&mut rail, &kept, &classes, &flat).is_empty());
        let mut apart = ways.clone();
        apart[3].parts[0].insert(1, [0.5 + 90.0 / metres(0.5), 0.5 + 15.0 / metres(0.5)]);
        assert!(pair(&mut apart, &kept, &classes, &flat).is_empty());
        assert!(pair(&mut ways.clone(), &kept, &classes, &|_, y| y).is_empty());
    }
}
