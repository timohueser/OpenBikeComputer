//! The road solver by area: a job solves the ways within a halo of a tile of AREA_ZOOM, and each
//! vertex takes its height from the job of its area.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rayon::prelude::*;
use rstar::primitives::GeomWithData;
use rstar::RTree;
use std::sync::{Condvar, Mutex, PoisonError};

use super::fit::Graph;
use super::network::{distinct, hypot, sub, unique};
use super::rows::{root, union};
use super::{align, solve, Classes, Feature, Metrics, Near, Solved, Surroundings, Way};
use crate::crossings::{Crossing, On};
use crate::geometry::{bounds, Boxes};
use crate::step::{release, resident};
use crate::{metres, Plan, Terrain};

/// An area is a tile of AREA_ZOOM, about 27 km at 47° N. Its job holds the ways within HALO_M of it.
pub const AREA_ZOOM: u32 = 10;
pub const HALO_M: f64 = 500.0;
/// A job takes at most about this many bytes per metre of the ways that it solves: its samples, its rows and
/// the factorization of its system. On the bake of central-switzerland at layer revision 23, one job at a
/// time, the peak of its largest job (8.0 million metres of the ways of its area) was 348 bytes per metre of
/// those ways, and that of each job over 3,500 km 334 to 370. A job solves the ways of its area and more, so
/// per metre that it solves these jobs, which set the peak of the step, took less, and 400 is above them.
const JOB_BYTES_PER_M: f64 = 400.0;
/// The search of the features near an area holds two numbers per point of the region, and the heap of its
/// graph search and its lists the points near the area. On the bake of central-switzerland at layer
/// revision 23 (4.5 million points, 25 areas), a search took 15.7 to 19.4 bytes per point of the region.
const SEARCH_BYTES_PER_POINT: usize = 24;
/// The ways that a deck or a bore crosses join a job from the points every FREE_STEP_M along it.
const FREE_STEP_M: f64 = 50.0;
/// A bridge or a tunnel has almost no length in the graph of the areas: a job holds it whole.
const BARE_M: f64 = 1e-6;

type Area = (i64, i64);

/// The OSM vertices of the ways of the features as one graph: `point` and `area` per vertex;
/// `vertex` and `feature` per occurrence; the OSM segments as edges of their metres, a bridge or a
/// tunnel of almost none.
struct Region {
    feature: Vec<usize>,
    vertex: Vec<usize>,
    point: Vec<[f64; 2]>,
    graph: Graph,
    /// Per area that holds a vertex, the metres of the segments that start in it: the order of the jobs.
    areas: HashMap<Area, f64>,
    /// Points every FREE_STEP_M along each bridge and tunnel, and a vertex of its segment.
    free_point: Vec<[f64; 2]>,
    free_vertex: Vec<usize>,
    /// The vertices by cell of a side `cell`, which is HALO_M or more anywhere in the region.
    cells: HashMap<(i64, i64), Vec<u32>>,
    cell: f64,
}

pub(crate) fn area_of(point: [f64; 2]) -> Area {
    let n = (1u64 << AREA_ZOOM) as f64;
    ((point[0] * n).floor() as i64, (point[1] * n).floor() as i64)
}

impl Region {
    fn new(features: &[&Feature]) -> Region {
        let (mut feature, mut xy, mut free, mut way) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (f, item) in features.iter().enumerate() {
            for points in &item.parts {
                let points = distinct(points);
                if points.len() >= 2 {
                    feature.extend(std::iter::repeat_n(f, points.len()));
                    way.extend(std::iter::repeat_n(free.len(), points.len()));
                    xy.extend(points);
                    free.push(item.free);
                }
            }
        }
        let (vertex, count) = unique(&xy);
        let mut point = vec![[0.0; 2]; count];
        for (o, &v) in vertex.iter().enumerate() {
            point[v] = xy[o];
        }
        let mut edges = Vec::new();
        let mut areas: HashMap<Area, f64> = point.iter().map(|&p| (area_of(p), 0.0)).collect();
        for o in (0..xy.len().saturating_sub(1)).filter(|&o| way[o] == way[o + 1]) {
            let d = sub(xy[o + 1], xy[o]);
            let span = hypot(d) * metres(xy[o][1] + d[1] / 2.0);
            *areas.get_mut(&area_of(point[vertex[o]])).unwrap() += span;
            let length = if free[way[o]] { BARE_M } else { span.max(0.01) };
            let (lo, hi) = (vertex[o].min(vertex[o + 1]), vertex[o].max(vertex[o + 1]));
            edges.push((lo, hi, length));
        }
        // Of two ways along one segment, the shorter edge holds.
        edges.sort_by(|p, q| p.partial_cmp(q).unwrap());
        edges.dedup_by(|later, first| (later.0, later.1) == (first.0, first.1));
        let (mut free_point, mut free_vertex) = (Vec::new(), Vec::new());
        for &(lo, hi, _) in edges.iter().filter(|e| e.2 == BARE_M) {
            let (a, b) = (point[lo], point[hi]);
            let steps = (hypot(sub(b, a)) * metres(a[1]) / FREE_STEP_M).ceil().max(1.0) as usize;
            for j in 0..=steps {
                let t = j as f64 / steps as f64;
                free_point.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
                free_vertex.push(lo);
            }
        }
        let cell = HALO_M / point.iter().map(|p| metres(p[1])).fold(f64::INFINITY, f64::min);
        let mut cells: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
        for (v, p) in point.iter().enumerate() {
            cells.entry(((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64)).or_default().push(v as u32);
        }
        let graph = Graph::symmetric(count, &edges);
        Region { feature, vertex, point, graph, areas, free_point, free_vertex, cells, cell }
    }

    /// The features of the ways within HALO_M of an area: from the nearest point of the area in a
    /// straight line, then along the ways.
    fn near(&self, (x, y): Area) -> Vec<usize> {
        let n = (1u64 << AREA_ZOOM) as f64;
        let (x0, x1, y0, y1) = (x as f64 / n, (x + 1) as f64 / n, y as f64 / n, (y + 1) as f64 / n);
        let mut entry: Vec<f64> = self
            .point
            .iter()
            .map(|&[px, py]| {
                let dx = (x0 - px).max(px - x1).max(0.0);
                let dy = (y0 - py).max(py - y1).max(0.0);
                dx.hypot(dy) * metres(py)
            })
            .collect();
        let scale = metres((y as f64 + 0.5) / n);
        let mut ties = 0;
        loop {
            let starts = (0..entry.len()).filter(|&v| entry[v] <= HALO_M).map(|v| (v, entry[v].max(1e-9)));
            let distance = self.graph.distances(starts, HALO_M);
            // A deck or a bore ties the ways that it crosses without a vertex, however far along it:
            // they enter at the distance of the bridge or the tunnel and their gap to it.
            let reached: Vec<usize> =
                (0..self.free_point.len()).filter(|&i| distance[self.free_vertex[i]].is_finite()).collect();
            if reached.len() == ties {
                let near: BTreeSet<usize> = (0..self.vertex.len())
                    .filter(|&o| distance[self.vertex[o]].is_finite())
                    .map(|o| self.feature[o])
                    .collect();
                return near.into_iter().collect();
            }
            ties = reached.len();
            let scaled = |p: [f64; 2]| [p[0] * scale, p[1] * scale];
            let free: RTree<GeomWithData<[f64; 2], usize>> =
                RTree::bulk_load(reached.iter().map(|&i| GeomWithData::new(scaled(self.free_point[i]), i)).collect());
            // Only a vertex within HALO_M of a free point can get nearer.
            let reach = HALO_M / scale;
            let near: BTreeSet<(i64, i64)> = reached
                .iter()
                .flat_map(|&i| {
                    let [px, py] = self.free_point[i];
                    let cell = |x: f64| (x / self.cell).floor() as i64;
                    (cell(px - reach)..=cell(px + reach))
                        .flat_map(move |cx| (cell(py - reach)..=cell(py + reach)).map(move |cy| (cx, cy)))
                })
                .collect();
            for v in near.iter().filter_map(|c| self.cells.get(c)).flatten().map(|&v| v as usize) {
                let p = scaled(self.point[v]);
                let nearest = free.nearest_neighbor(&p).unwrap();
                let gap = hypot(sub(*nearest.geom(), p));
                if gap < HALO_M {
                    entry[v] = entry[v].min(gap + distance[self.free_vertex[nearest.data]]);
                }
            }
        }
    }
}

/// The features of `beyond` that the solve of `features` needs: each bridge and tunnel of a network of
/// them that holds a bridge or a tunnel of `features`, and each way on the ground with a vertex at an
/// end of such a network. Then the features of a network with an end that meets no way where
/// `inside(xy)` is false: the input cuts that network, so it has no ends to run between.
pub fn context(
    features: &[Feature],
    beyond: &[Feature],
    inside: &dyn Fn([f64; 2]) -> bool,
) -> (Vec<usize>, BTreeSet<usize>) {
    let every: Vec<&Feature> = features.iter().chain(beyond).collect();
    let count = features.len();
    let mut owner = Vec::new();
    let mut xy = Vec::new();
    let mut tips = Vec::new();
    for (f, feature) in every.iter().enumerate() {
        for points in &feature.parts {
            let points = distinct(points);
            if points.len() >= 2 {
                tips.extend([xy.len(), xy.len() + points.len() - 1]);
                owner.extend(std::iter::repeat_n(f, points.len()));
                xy.extend(points);
            }
        }
    }
    if xy.is_empty() {
        return (Vec::new(), BTreeSet::new());
    }
    let (vertex, keys) = unique(&xy);
    let free = |f: usize| every[f].free;
    let mut parent: Vec<usize> = (0..every.len() + keys).collect();
    for o in (0..xy.len()).filter(|&o| free(owner[o])) {
        union(&mut parent, owner[o], every.len() + vertex[o]);
    }
    let network: Vec<usize> = (0..every.len()).map(|f| root(&mut parent, f)).collect();
    let held: BTreeSet<usize> = (0..count).filter(|&f| free(f)).map(|f| network[f]).collect();
    let joined: Vec<bool> = (0..every.len()).map(|f| free(f) && held.contains(&network[f])).collect();
    let mut occurrences = vec![0usize; keys];
    for &v in &vertex {
        occurrences[v] += 1;
    }
    let tips: Vec<usize> = tips.into_iter().filter(|&o| joined[owner[o]]).collect();
    let open: BTreeSet<usize> =
        tips.iter().filter(|&&o| occurrences[vertex[o]] < 2 && !inside(xy[o])).map(|&o| network[owner[o]]).collect();
    let whole: Vec<bool> = (0..every.len()).map(|f| joined[f] && !open.contains(&network[f])).collect();
    let ends: BTreeSet<usize> = tips.iter().filter(|&&o| whole[owner[o]]).map(|&o| vertex[o]).collect();
    let mut landed = vec![false; every.len()];
    for o in (0..xy.len()).filter(|&o| !free(owner[o]) && ends.contains(&vertex[o])) {
        landed[owner[o]] = true;
    }
    let cut = (0..count).filter(|&f| joined[f] && !whole[f]).collect();
    ((count..every.len()).filter(|&f| whole[f] || landed[f]).map(|f| f - count).collect(), cut)
}

/// `solve` by area: a job solves the features within HALO_M of its area, and each OSM vertex of the
/// area takes its height from there, with the vertices that follow it to the next one. The features
/// of `context` join the jobs, but only the areas of `features` have one. The jobs run on a thread
/// per core, the largest first, as many at once as `memory` holds beside what the process holds and the
/// results of the jobs that ended.
pub fn solve_by_area(
    features: &[&Feature],
    context: &[&Feature],
    terrain: &dyn Terrain,
    around: &Surroundings,
    classes: &Classes,
    memory: usize,
) -> Solved {
    let rivers = &around.rivers;
    let culvert_boxes = Boxes::new(&around.culverts.iter().map(|r| bounds(&r.points)).collect::<Vec<_>>());
    let count = features.len();
    let every: Vec<&Feature> = features.iter().chain(context).copied().collect();
    let region = Region::new(&every);
    let boxes = Boxes::new(&rivers.iter().map(|r| bounds(&r.points)).collect::<Vec<_>>());
    let lake_boxes = Boxes::new(&around.lakes.iter().map(|l| bounds(&l.rings.concat())).collect::<Vec<_>>());
    let wanted: BTreeSet<Area> = (0..region.vertex.len())
        .filter(|&o| region.feature[o] < count)
        .map(|o| area_of(region.point[region.vertex[o]]))
        .collect();
    let mut jobs: Vec<Area> = wanted.into_iter().filter(|area| region.areas.contains_key(area)).collect();
    jobs.sort_by(|p, q| region.areas[q].partial_cmp(&region.areas[p]).unwrap().then(p.cmp(q)));
    // Of the graph of the region, a job reads only the features near its area. The graph goes before the jobs
    // start: it takes as much memory as the rows of a large job. The searches run on as many threads as the
    // memory holds.
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    release();
    let search = SEARCH_BYTES_PER_POINT * region.point.len().max(1);
    let threads = (memory.saturating_sub(resident()) / search).clamp(1, cores);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().expect("the threads of the searches");
    let near: Vec<Vec<usize>> = pool.install(|| jobs.par_iter().map(|&area| region.near(area)).collect());
    drop((pool, region));
    let length = |f: &Feature| -> f64 {
        let segments = f.parts.iter().flat_map(|points| points.windows(2));
        segments.map(|s| hypot(sub(s[1], s[0])) * metres((s[0][1] + s[1][1]) / 2.0)).sum()
    };
    let lengths: Vec<f64> = every.iter().map(|f| length(f)).collect();
    // A job that solves a way has a cost, also where its area holds only an end of the way.
    let estimates: Vec<usize> = (near.iter())
        .map(|chosen| ((JOB_BYTES_PER_M * chosen.iter().map(|&f| lengths[f]).sum::<f64>()) as usize).max(1))
        .collect();
    release();
    let held = resident();
    let memory = memory.saturating_sub(held);
    let budget = Budget::new(memory);
    let gb = |bytes: usize| bytes as f64 / 1e9;
    let largest = estimates.first().copied().unwrap_or(0);
    eprintln!(
        "roads: {} areas on {cores} threads; the process holds {:.1} GB, the jobs may take {:.1} GB, the largest job {:.1} GB",
        jobs.len(),
        gb(held),
        gb(memory),
        gb(largest)
    );
    let done = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..cores.min(jobs.len()) {
            scope.spawn(|| {
                while let Some((k, mut held)) = budget.next(&estimates) {
                    let boxes = (&boxes, &lake_boxes, &culvert_boxes);
                    let job = solve_area(&every, terrain, around, boxes, classes, &near[k], jobs[k]);
                    // glibc keeps what a thread frees for that thread: without this, each thread would hold the
                    // memory of the largest job that it ran.
                    release();
                    held.kept = job.bytes();
                    drop(held);
                    done.lock().unwrap().push(job);
                }
            });
        }
    });
    let mut solved =
        Solved { ways: features.iter().map(|f| vec![None; f.parts.len()]).collect(), ..Default::default() };
    let mut pieces: BTreeMap<(usize, usize), Vec<Run>> = BTreeMap::new();
    for job in done.into_inner().unwrap() {
        for (way, runs) in job.found {
            pieces.entry(way).or_default().extend(runs);
        }
        solved.joins.extend(job.joins.into_iter().filter(|join| join.iter().all(|end| end.0 < count)));
        solved.culverts.extend(job.culverts.into_iter().filter(|&f| f < count));
        solved.underpasses.extend(job.underpasses.into_iter().filter(|&f| f < count));
        let inside = |on: On| !matches!(on, On::Way(f) if f >= count);
        solved.crossings.extend(job.crossings.into_iter().filter(|c| inside(c.upper) && inside(c.lower)));
        solved.metrics.add(&job.metrics);
    }
    for ((f, p), mut runs) in pieces.into_iter().filter(|((f, _), _)| *f < count) {
        runs.sort_by_key(|run| run.0);
        let mut way = Way::default();
        for (_, run) in &runs {
            (0..run.points.len()).for_each(|i| way.add(run, i));
        }
        solved.ways[f][p] = Some(way);
    }
    align::measure(&mut solved.ways, &solved.joins);
    solved
}

/// The vertices of a way from one OSM vertex of an area on: (the OSM vertex, the vertices).
type Run = (usize, Way);

struct Job {
    /// Per way (feature, part) that the job solves, the runs of its vertices in the area.
    found: Vec<((usize, usize), Vec<Run>)>,
    joins: Vec<[(usize, usize, bool); 2]>,
    culverts: BTreeSet<usize>,
    underpasses: BTreeSet<usize>,
    crossings: Vec<Crossing>,
    metrics: Metrics,
}

impl Job {
    /// The bytes of the vertices that it found.
    fn bytes(&self) -> usize {
        let vertex = std::mem::size_of::<([f64; 2], f64, Plan, usize, bool, Option<f64>)>();
        self.found.iter().flat_map(|(_, runs)| runs).map(|(_, way)| way.points.len() * vertex).sum()
    }
}

fn solve_area(
    features: &[&Feature],
    terrain: &dyn Terrain,
    around: &Surroundings,
    (boxes, lake_boxes, culvert_boxes): (&Boxes, &Boxes, &Boxes),
    classes: &Classes,
    chosen: &[usize],
    area: Area,
) -> Job {
    let owned = |xy: [f64; 2]| area_of(xy) == area;
    let points: Vec<[f64; 2]> =
        chosen.iter().flat_map(|&f| &features[f].parts).flat_map(|points| distinct(points)).collect();
    let rivers = boxes.overlapping(bounds(&points));
    let culverts = culvert_boxes.overlapping(bounds(&points)).into_iter().map(|i| &around.culverts[i]).collect();
    let subset: Vec<&Feature> = chosen.iter().map(|&f| features[f]).collect();
    let near = Near {
        rivers: rivers.iter().map(|&i| &around.rivers[i]).collect(),
        lakes: lake_boxes.overlapping(bounds(&points)).into_iter().map(|i| &around.lakes[i]).collect(),
        culverts,
        buildings: Some(&around.buildings),
    };
    let solved = solve(&subset, terrain, &near, classes, Some(&owned));
    let mut found = Vec::new();
    for (&f, parts) in chosen.iter().zip(&solved.ways) {
        for (p, part) in parts.iter().enumerate() {
            let Some(way) = part else { continue };
            let mine: Vec<bool> = distinct(&features[f].parts[p]).iter().map(|&xy| owned(xy)).collect();
            let (mut runs, mut last): (Vec<Run>, Option<usize>) = (Vec::new(), None);
            for i in (0..way.points.len()).filter(|&i| mine[way.osm[i]]) {
                if last.is_none_or(|l| l + 1 != i) {
                    runs.push((way.osm[i], Way::default()));
                }
                runs.last_mut().unwrap().1.add(way, i);
                last = Some(i);
            }
            found.push(((f, p), runs));
        }
    }
    let named = |on: On| match on {
        On::Way(f) => On::Way(chosen[f]),
        On::River(r) => On::River(rivers[r]),
    };
    let crossings = solved.crossings.into_iter();
    Job {
        found,
        joins: solved.joins.iter().map(|join| join.map(|(f, p, end)| (chosen[f], p, end))).collect(),
        culverts: solved.culverts.iter().map(|&i| chosen[i]).collect(),
        underpasses: solved.underpasses.iter().map(|&i| chosen[i]).collect(),
        crossings: crossings.map(|c| Crossing { upper: named(c.upper), lower: named(c.lower), ..c }).collect(),
        metrics: solved.metrics,
    }
}

/// The memory of the jobs, how many run, and the next job.
struct Budget {
    state: Mutex<State>,
    freed: Condvar,
}

/// The memory of the jobs, what the running jobs reserve and what the jobs that ended keep: their results.
struct State {
    memory: usize,
    reserved: usize,
    kept: usize,
    running: usize,
    next: usize,
}

impl State {
    fn left(&self) -> usize {
        self.memory.saturating_sub(self.reserved + self.kept)
    }
}

/// Bytes of a [`Budget`] that a job reserves until it ends, also when it panics; then it keeps its results.
struct Held<'a> {
    budget: &'a Budget,
    bytes: usize,
    kept: usize,
}

impl Budget {
    fn new(memory: usize) -> Self {
        Budget { state: Mutex::new(State { memory, reserved: 0, kept: 0, running: 0, next: 0 }), freed: Condvar::new() }
    }

    /// The next job of `estimates`, in their order, once no job runs, or once its bytes fit in what is left
    /// and something is left. None when no job is left.
    fn next(&self, estimates: &[usize]) -> Option<(usize, Held<'_>)> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            let bytes = *estimates.get(state.next)?;
            let left = state.left();
            if state.running == 0 || left > 0 && bytes <= left {
                let job = state.next;
                state.reserved += bytes;
                state.running += 1;
                state.next += 1;
                return Some((job, Held { budget: self, bytes, kept: 0 }));
            }
            state = self.freed.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        let mut state = self.budget.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.reserved -= self.bytes;
        state.kept += self.kept;
        state.running -= 1;
        self.budget.freed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use super::*;

    fn state(budget: &Budget) -> (usize, usize, usize, usize) {
        let state = budget.state.lock().unwrap();
        (state.left(), state.reserved, state.kept, state.next)
    }

    #[test]
    fn with_no_memory_left_one_job_runs_at_a_time_in_order_also_one_of_no_bytes() {
        let budget = Budget::new(0);
        let estimates = [100, 0];
        let (first, held) = budget.next(&estimates).unwrap();
        let running = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let (second, _held) = budget.next(&estimates).unwrap();
                assert_eq!(second, 1);
                running.store(true, Ordering::SeqCst);
            });
            std::thread::sleep(Duration::from_millis(50));
            assert!(!running.load(Ordering::SeqCst), "a second job started beside the first");
            drop(held);
        });
        assert!(running.load(Ordering::SeqCst));
        assert_eq!(first, 0);
        assert!(budget.next(&estimates).is_none());
        assert_eq!(state(&budget), (0, 0, 0, 2));
    }

    #[test]
    fn jobs_that_fit_run_together_the_results_stay_taken_and_a_panic_gives_its_bytes_back() {
        let budget = Budget::new(300);
        let estimates = [200, 100, 50];
        let ((_, mut a), (_, b)) = (budget.next(&estimates).unwrap(), budget.next(&estimates).unwrap());
        assert_eq!(state(&budget), (0, 300, 0, 2));
        // The results of the first job take more than it reserved, while the second still runs.
        a.kept = 250;
        drop(a);
        drop(b);
        assert_eq!(state(&budget), (50, 0, 250, 2));
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let _held = budget.next(&estimates);
                    panic!("a job fails");
                });
            });
        }));
        assert!(panicked.is_err());
        assert_eq!(state(&budget), (50, 0, 250, 3));
    }
}
