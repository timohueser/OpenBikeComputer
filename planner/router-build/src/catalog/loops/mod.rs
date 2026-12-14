//! Day walks composed from marked hiking routes. A candidate earns a place only after
//! the catalogue router reproduces it with the same request as the planner.
mod network;
mod quality;
mod replay;
pub(super) use replay::plan;
#[cfg(test)]
mod tests;

use super::*;
use crate::{
    extract::Extract,
    facts::{
        geometry::{around, meets},
        places::{self, Places},
        shares,
    },
};
use network::{Access, Graph, Start};
use obc_data::pmtiles::Archive;
use sha2::{Digest, Sha256};

#[derive(Default)]
pub(crate) struct Candidates {
    starts: usize,
    measured: usize,
    walks: Vec<Candidate>,
}

struct Candidate {
    id: i64,
    header: Map<String, Value>,
    line: Vec<P>,
    score: f64,
    kind: String,
    objective: String,
    start: Id,
    length: f64,
    gain: f64,
}

fn fingerprint(path: &[i64]) -> [u8; 32] {
    let mut edges: Vec<_> = path.windows(2).map(|p| (p[0].min(p[1]), p[0].max(p[1]))).collect();
    edges.sort_unstable();
    let mut hash = Sha256::new();
    for (a, b) in edges {
        hash.update(a.to_le_bytes());
        hash.update(b.to_le_bytes());
    }
    hash.finalize().into()
}

// Above all allocated origin numbers, inside Number.MAX_SAFE_INTEGER.
fn identity(path: &[i64]) -> i64 {
    let key = u64::from_le_bytes(fingerprint(path)[..8].try_into().unwrap());
    -9_007_000_000_000_000 - (key % 199_254_740_992) as i64
}

pub(crate) fn candidates(
    osm: &Data,
    pbf: &Path,
    canopy: Option<&Archive>,
    mut height: impl FnMut(P) -> Result<Option<f64>, String>,
) -> Result<Candidates, String> {
    let owners = network::markings(osm);
    if owners.is_empty() {
        return Ok(Candidates::default());
    }
    let (extract, places, starts) = network::inputs(pbf, &mut height)?;
    let (graph, starts) = Graph::build(osm, &owners, starts);
    if starts.is_empty() {
        return Ok(Candidates::default());
    }
    let mut paths = BTreeMap::new();
    for (i, start) in starts.iter().enumerate() {
        let root = *start.path.last().unwrap();
        let Some(z) = height(graph.points[&root])? else { continue };
        let cost = start.gap + f64::from(start.access.penalty()) + 0.25 * z;
        graph.circuits(root, |path| {
            let length = path.windows(2).map(|w| graph.edge(w[0], w[1]).metres).sum::<f64>() + 2. * start.gap;
            if !(3600.0..=20000.).contains(&length) {
                return;
            }
            let key = fingerprint(&path);
            if paths.get(&key).is_some_and(|&(best, _, _)| best <= cost) {
                return;
            }
            paths.insert(key, (cost, i, path));
        });
    }
    let forest = if let Some(archive) = canopy {
        let nodes: Vec<_> = graph.edges.keys().copied().collect();
        let points: Vec<_> = nodes.iter().map(|n| graph.points[n]).collect();
        nodes.into_iter().zip(shares::forest(archive, &points)?).filter_map(|(n, f)| f.map(|f| (n, f))).collect()
    } else {
        HashMap::new()
    };
    let survey = quality::Survey {
        graph: &graph,
        places: &places,
        owners: &owners,
        extract: &extract,
        landmarks: quality::landmarks(&extract),
        forest,
    };
    let mut result = Candidates { starts: starts.len(), measured: paths.len(), walks: vec![] };
    for (_, i, path) in paths.into_values() {
        let start = &starts[i];
        let approach = &start.path[..start.path.len() - 1];
        let complete =
            |path: Vec<i64>| approach.iter().copied().chain(path).chain(approach.iter().rev().copied()).collect();
        if let Some(spur) = summit(&graph, &places, &path) {
            result.measured += 1;
            if let Some(c) = survey.measure(start, complete(spur), &mut height)? {
                result.walks.push(c);
            }
        }
        if let Some(c) = survey.measure(start, complete(path), &mut height)? {
            result.walks.push(c);
        }
    }
    Ok(result)
}

/// A short signed branch to a named summit and back to the same junction.
fn summit(graph: &Graph, places: &Places, path: &[i64]) -> Option<Vec<i64>> {
    let in_walk: HashSet<_> = path.iter().copied().collect();
    for (i, &n) in path.iter().enumerate().skip(1).take(path.len() - 2) {
        if graph.edges[&n].len() < 3 {
            continue;
        }
        for e in &graph.edges[&n] {
            let mut branch = vec![n];
            let mut edge = *e;
            let mut d = 0.;
            while !in_walk.contains(&edge.to) && !branch.contains(&edge.to) {
                d += edge.metres;
                if d > 650. {
                    break;
                }
                let at = graph.points[&edge.to];
                let prev = *branch.last().unwrap();
                branch.push(edge.to);
                if places
                    .near(&[at], 24.)
                    .any(|p| p.kind == crate::facts::Kind::Peak && p.name.is_some() && distance(p.at, at) <= 24.)
                {
                    let mut joined = path[..i].to_vec();
                    joined.extend_from_slice(&branch);
                    joined.extend(branch[1..branch.len() - 1].iter().rev());
                    joined.extend_from_slice(&path[i..]);
                    if joined.windows(2).map(|w| graph.edge(w[0], w[1]).metres).sum::<f64>() < 20000. {
                        return Some(joined);
                    }
                }
                let next = &graph.edges[&edge.to];
                if next.len() != 2 {
                    break;
                }
                edge = next[usize::from(next[0].to == prev)];
            }
        }
    }
    None
}

struct Trace {
    line: Vec<P>,
    bounds: [P; 2],
    length: f64,
}

impl Trace {
    fn new(line: Vec<P>) -> Self {
        Self { bounds: around(&line, 30.), length: shape::length(&line), line }
    }
    fn same(&self, other: &Self) -> bool {
        meets(self.bounds, other.bounds)
            && shape::far(&self.line, &shape::Near::new(&other.line)) <= self.length * 0.2
            && shape::far(&other.line, &shape::Near::new(&self.line)) <= other.length * 0.2
    }
}

fn zone([lon, lat]: P) -> (i32, i32) {
    (lon.div_euclid(83000), lat.div_euclid(59000))
}

fn crowded(c: &Candidate, kept: &[Candidate]) -> bool {
    let same_goal = kept.iter().filter(|other| other.objective == c.objective);
    let mut nearby = kept.iter().filter(|other| zone(c.line[0]) == zone(other.line[0]));
    let effort = |walk: &Candidate| ((walk.gain / 500.) as u32, (walk.length / 6500.) as u32);
    same_goal.clone().count() >= 2
        || same_goal.into_iter().any(|a| {
            effort(a) == effort(c)
                || ((a.length - c.length).abs() < 0.3 * a.length.min(c.length) && (a.gain - c.gain).abs() < 300.)
        })
        || nearby.clone().count() >= 5
        || nearby.clone().filter(|a| a.kind == c.kind).count() >= 2
        || nearby.any(|a| a.kind == c.kind && effort(a) == effort(c))
}

pub(super) fn select<H: Host>(
    region: &Region<H>,
    candidates: Candidates,
    records: &mut Vec<Value>,
    report: &mut Report,
) -> Result<(), String> {
    let mut ids: HashSet<_> = records.iter().filter_map(|r| r["id"].as_i64()).collect();
    let mut traces: Vec<_> = records
        .iter()
        .filter(|r| matches!(r["kind"].as_str(), Some("hiking" | "foot")))
        .map(|r| decode(&r["line_udeg"]))
        .filter(|line| line.len() > 1)
        .map(Trace::new)
        .collect();
    let originals = traces.len();
    let original_count = records.len();
    let Candidates { starts, measured, mut walks } = candidates;
    walks.sort_by(|a, b| b.score.total_cmp(&a.score).then(a.id.cmp(&b.id)));
    let mut counts = BTreeMap::<&str, usize>::new();
    counts.insert("starts", starts);
    counts.insert("quality", measured - walks.len());
    counts.insert("candidates", walks.len());
    let mut kept = vec![];
    let mut attempts = HashMap::<Id, usize>::new();
    let mut router = Router::new(region.fork());
    for c in walks {
        if crowded(&c, &kept) {
            *counts.entry("density").or_default() += 1;
            continue;
        }
        let trace = Trace::new(c.line.clone());
        if let Some(i) = traces.iter().position(|t| t.same(&trace)) {
            *counts.entry(if i < originals { "existing" } else { "similar" }).or_default() += 1;
            continue;
        }
        let count = attempts.entry(c.start).or_default();
        if *count >= 12 {
            *counts.entry("budget").or_default() += 1;
            continue;
        }
        *count += 1;
        let mut calls = 0;
        let Ok(route) = planned(&mut router, &c.header, "hiking", &c.line, c.length, true, &mut calls) else {
            *counts.entry("routing").or_default() += 1;
            continue;
        };
        let final_line = Trace::new(decode(&route.record["line_udeg"]));
        if traces.iter().any(|t| t.same(&final_line)) {
            *counts.entry("similar").or_default() += 1;
            continue;
        }
        if !ids.insert(c.id) {
            return Err(format!("Duplicate generated route ID {}", c.id));
        }
        traces.push(final_line);
        report.via.push(route.points - 2);
        report.loops += 1;
        *report.kept.entry("hiking".into()).or_default() += 1;
        records.push(Value::Object(route.record));
        kept.push(c);
    }
    let added = &mut records[original_count..];
    let mut names = HashMap::<String, usize>::new();
    for r in added.iter() {
        *names.entry(r["name"].as_str().unwrap().into()).or_default() += 1;
    }
    for r in added {
        let name = r["name"].as_str().unwrap();
        if names[name] > 1 {
            r["name"] = json!(format!("{name} · {:.1} km", r["length_m"].as_f64().unwrap() / 1000.));
        }
    }
    counts.insert("selected", kept.len());
    report.generated = json!(counts);
    records.sort_by_key(|r| r["id"].as_i64());
    Ok(())
}

/// The usual 30 m corridor alone can miss a skipped spur or a parallel unsigned road.
/// Compare progress along both walks before simplification, in traversal order.
pub(super) fn check(plan: &shape::Plan, line: &[P], record: &mut Map<String, Value>) -> Result<(), Reason> {
    let route = &plan.route;
    let actual = &route.points;
    let expected: Vec<_> = line.iter().map(|&[lon, lat]| Point { lon, lat, elevation: 0. }).collect();
    let a = geometry::cumulative(actual);
    let b = geometry::cumulative(&expected);
    let total = *a.last().unwrap();
    let length = *b.last().unwrap();
    let totals = route.totals();
    if total <= 0.
        || (total - length).abs() > 10.
        || actual[0].distance(actual[actual.len() - 1]) > 1.
        || totals.seconds > trails::TRAIL_HOURS * 3600.
        || totals.ascent_m > 1800
        || totals.distance_m > 20000
        || route.pieces().any(|p| p.closures.as_ref().is_some_and(|c| !c.is_empty()))
        || plan.turnarounds.len() != line.windows(3).filter(|w| w[0] == w[2]).count()
    {
        return Err(Reason::ShapingCheck);
    }
    let steps = (total / 10.).ceil() as usize;
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        if geometry::at(actual, &a, t * total).distance(geometry::at(&expected, &b, t * length)) > 5. {
            return Err(Reason::ShapingCheck);
        }
    }
    let mut graded = 0.;
    let mut from = 0;
    for piece in route.pieces() {
        if matches!(piece.sac_scale, Some(0..=6)) {
            graded += a[piece.end] - a[from];
        }
        from = piece.end;
    }
    record.get_mut("made").unwrap()["graded"] = json!((100. * graded / total).round() as u32);
    Ok(())
}
