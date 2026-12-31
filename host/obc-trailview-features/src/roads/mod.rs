//! The road solver: a height on each vertex of the roads, paths, railways, tunnels and galleries,
//! from the master terrain, by the rules per class of `data/trailview/roads.json`.
//!
//! A way is sampled every SAMPLE_M metres. Its heights minimise Σ wᵢ(zᵢ − hᵢ)² + λ·Σ Δgrade² / s,
//! with Huber weights wᵢ, so that a spike or a gully of the terrain does not move the road, and
//! λ = smooth_m⁴ of its class. A way on the ground lies within GROUND_M of the terrain across its width, up to the
//! rims of a pit whose sides rise faster than its grade (`pits::rims`), and no other segment is steeper than the
//! grade of its class. Ways that share a vertex share its height, and a side road leaves a junction on the surface
//! of the through road. A bridge or a tunnel ignores the terrain under it and runs between its ends, and so does a
//! short path between two decks on a cliff (`Network::between_decks`, CLIFF), from the terrain at its ends. A tunnel
//! keeps to a straight line that breaks where it must sink under a way. A bridge never sags under the straight line
//! between its ends, and rises where it would pass too low over the river, the lake, the road, the path or the track
//! that it crosses. Near the ends of a bridge a way runs on from farther back (BLUR_M). A tunnel sinks under a road,
//! a path or a track that crosses over it, which does not move. Of two bridges that cross, the one of the higher layer
//! passes over the other, at one layer the better class, and of one class the later one. A path's ford,
//! and a ford over water wider than a culvert's, lies FORD_M below the water it crosses, and a road, a
//! track or a railway on the ground lies over the cover of a culvert part or of narrow water that it
//! crosses, tagged as a ford or not. Ways side by side lie on one bed (`rows::beds`): there a way has the
//! height of the way beside it that comes first in the table, and nothing else of its own.
//! Each solve ends with the alignment of its ways (`align`): a fitted plan, and the vertices that hold it.

mod align;
#[cfg(test)]
mod align_tests;
mod area;
mod at_grade;
mod beside;
mod curve;
mod fit;
mod network;
mod pits;
mod rows;
mod run_on;
mod sidewalks;
#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashMap, HashSet};

use rstar::primitives::Rectangle;
use rstar::RTree;

pub use align::polyline;
pub(crate) use align::turned;
#[cfg(test)]
pub(crate) use align::CHORD_M;
pub use area::{context, solve_by_area};
pub use at_grade::{join, Joined};
use fit::{fit, settle, Block, Graph, Limits, Rows, Term};
use network::{hypot, sub, Network};
pub(crate) use rows::crossing;
use rows::union;
pub use run_on::run_on;
use sidewalks::Town;
pub use sidewalks::Walks;

use crate::crossings::{Crossing, Rule, SHORT_M};
use crate::geometry::{abreast, key, percentile};
use crate::structures::{BORE_M, BORE_PATH_M, BORE_RAIL_M};
use crate::{degrees, metres, Plan, Terrain};

const SAMPLE_M: f64 = 2.0;
/// While it solves, a way has a vertex at least every VERTEX_M.
const VERTEX_M: f64 = 10.0;
/// A side road lies on the surface of the through road for this far from their junction; a path
/// that meets a path, for APPROACH_PATH_M.
const APPROACH_M: f64 = 4.0;
const APPROACH_PATH_M: f64 = 1.5;
/// The ground plan fits a junction's corner round within the first `extent_m` of `plan.json` of each arm; past it the
/// round shrinks. A side holds the through road's surface for its round at most this far.
const ROUND_RUN_M: f64 = 20.0;
/// A way without a grade limit leaves a road with one as a ramp: for RAMP_M from the junction its
/// grade differs from the terrain's under it by at most RAMP_GRADE, the owner's choice for a path.
/// The ramps are solved last, with all else fixed, so a ramp never moves a road. Where the terrain
/// is unknown, a way has no ramp.
const RAMP_M: f64 = 15.0;
const RAMP_GRADE: f64 = 0.25;
/// The grade of a tunnel of a class without one (a path, a funicular): 1:1, which stops a step and no slope that
/// a way climbs; the terrain's rise between its portals raises it where that is steeper.
const TUNNEL_GRADE: f64 = 1.0;
const HUBER_M: f64 = 1.0;
/// The grid of the terrain rounds off the edge of the gap under a bridge: within about a cell of the grid from the end
/// of a bridge, a way on the ground takes the terrain with the weight BLURRED, and runs on from farther back. It
/// needs firm ground for that: a vertex twice as far from every bridge and tunnel, at most four times as far along.
const BLUR_M: f64 = 8.0;
const BLURRED: f64 = 1e-1;
/// A way on the ground lies within GROUND_M of the terrain across its width: half the census gate of the bake
/// (`gate::GATE_M`), which leaves room for the curve between the samples.
const GROUND_M: f64 = 5.0;
/// Terrain that falls across a way more steeply than 1:1 is a cliff: no path lies on it, but on a ledge or a
/// structure.
const CLIFF: f64 = 1.0;
pub const FORD_M: f64 = 0.2;
/// A bridge shorter than CULVERT_M that lies no higher than CULVERT_RISE_M over the terrain is a
/// road over a culvert.
const CULVERT_M: f64 = 8.0;
const CULVERT_RISE_M: f64 = 1.0;
/// The least height of a deck's road over the water, the road, the path and the track that it
/// crosses: the clearance under the deck and the deck's depth (DECK_M for a road, DECK_PATH_M for a path).
/// Over water it is the least that the ground plan draws as an opening.
pub const CLEAR_WATER_M: f64 = 0.5;
pub const CLEAR_ROAD_M: f64 = 4.5;
pub const CLEAR_PATH_M: f64 = 2.5;
pub const CLEAR_RAIL_M: f64 = 6.0;
pub const DECK_M: f64 = 1.0;
pub const DECK_PATH_M: f64 = 0.4;
/// A road or a path over a tunnel lies at least this far over its bore.
pub const COVER_M: f64 = 1.0;
/// The bed rule (`rows::beds`). A way lies beside another within PARALLEL_COS of its direction: a track
/// within PARALLEL_M of a track, a path beside a road or a farm track where their edges lie at most
/// BESIDE_GAP_M apart, and two other ways of one group where their carriageways overlap. BESIDE_GAP_M is
/// the owner's choice from the census of box B: at 3 m, lakeside paths that lie lower rise to the road.
const PARALLEL_M: f64 = 6.0;
pub(crate) const PARALLEL_COS: f64 = 0.9;
pub(crate) const BESIDE_GAP_M: f64 = 2.0;
/// A stretch shorter than BESIDE_MIN_M is no bed: such stretches are forks for the most part.
pub(crate) const BESIDE_MIN_M: f64 = 30.0;
/// The most that the terrain under a follower may climb per metre against that under its leader on a bed,
/// BESIDE_TREND_GROUP for two ways of one group: the owner's choice from the census of box B.
const BESIDE_TREND: f64 = 0.05;
const BESIDE_TREND_GROUP: f64 = 0.03;
/// Two tracks lie at two levels where the terrain difference leaves the median of their run by more than
/// BESIDE_RISE_M, under half the 7 m of a track over a track; two roads or two paths, where it is more
/// than PARALLEL_RISE_M: the terrain cannot tell a steady offset of two levels from a slope otherwise.
const BESIDE_RISE_M: f64 = 3.0;
const PARALLEL_RISE_M: f64 = 0.5;
/// A follower on a bed lies within APART_M of the height of its leader at its foot (`Metrics::beds_apart`).
const APART_M: f64 = 0.05;
/// Weights against one metre of terrain samples: the terrain under a bridge or tunnel that meets no
/// road, a row that pins a junction approach, a ford or a slope limit, and per metre of a bridge or
/// tunnel the preference for level.
const FREE: f64 = 1e-4;
const PIN: f64 = 1e8;
/// The weight of a row that holds a tunnel on the straight line between the ends of its chain. It is a value
/// from a window, not from a rule: a lighter line lets a side tunnel lift the line out of the mountain, and a
/// heavier one is a lever that carries a slope at one portal to the other.
const BORE: f64 = 1e3;
const LEVEL: f64 = 1e-3;
/// The same for a bridge: enough that a short steep path at one end does not lever a long deck up.
const LEVEL_DECK: f64 = 1e-1;
/// The cost of a limit per square metre past its band: GROUND for the ground of a sample, LIMIT for a
/// grade, a deck, a cover and a pass, and HARD for a sample HARD_M off the terrain. So the ground gives way
/// to the other limits, and past HARD_M only to a pin, which costs as much: HARD_M is the census gate
/// (`gate::GATE_M`) less room for the curve between the samples. A factor of 100 between the tiers lets each
/// win over the one below.
const GROUND: f64 = 1e4;
const LIMIT: f64 = 1e6;
const HARD: f64 = 1e8;
const HARD_M: f64 = 8.0;
/// The Newton rounds run with the costs times each scale in turn: soft costs find the limits that act in a
/// few rounds, and each next scale starts from there.
const SCALES: [f64; 2] = [1e-2, 1.0];
/// GMRES refines each solve to REFINE_M, in at most REFINE_STEPS steps.
const REFINE_M: f64 = 1e-6;
const REFINE_STEPS: usize = 30;
/// The Newton rounds of a scale end after a round on the whole network whose model moves no vertex by SETTLE_M,
/// or after ROUNDS (`Metrics::capped`), FINAL_ROUNDS at the last scale, whose heights are the result. The rounds
/// between solve only the network within REGION_M of the limits that changed side, and the bridges and tunnels
/// that it meets: the terrain anchors the rest. They follow the limits to PRECISION_M: a stiff limit that
/// changes side by a millimetre moves a deck that only weak rows hold by metres. FINAL_ROUNDS is about twice the
/// most rounds that a job of test box B, with GLO-30 terrain only, takes at the last scale. An earlier scale need
/// not settle: with fixed bands the cost is convex, so the last one ends at the same minimum from any start.
const ROUNDS: usize = 40;
const FINAL_ROUNDS: usize = 150;
const SETTLE_M: f64 = 1e-2;
const PRECISION_M: f64 = 1e-4;
/// A limit that changes side by more than ROUNDING_M holds the scale open: far over the round-off of a height of
/// thousands of metres, far under a change that moves a deck.
const ROUNDING_M: f64 = 1e-9;
const REGION_M: f64 = 300.0;
/// Halvings of the step in the line search, and the share of its slope by which a full step must cut the
/// cost to be taken whole (the usual Armijo value).
const BISECTIONS: usize = 40;
const ARMIJO: f64 = 1e-4;
/// The cell of the grid of the crossings in world units, about 100 m.
const GRID_UNITS: f64 = 2.5e-6;

/// A class of the table: its grade limit (infinite for none), its smoothing length, whether it is a
/// track, and its alignment: the tolerance of the plan, the design speed, the most banking, the most
/// widening, and how far the curve of its kept vertices may leave the fit.
#[derive(Clone, Debug)]
pub struct Class {
    pub grade: f64,
    pub smooth_m: f64,
    pub rail: bool,
    pub plan_tol_m: f64,
    pub design_kmh: f64,
    pub bank: f64,
    pub widen_m: f64,
    pub keep_m: f64,
    /// The width of a sidewalk, 0 where the class has none, and the room that a bend leaves inside the
    /// sidewalk.
    pub sidewalk_m: f64,
    pub sidewalk_margin_m: f64,
    /// An end within this of another way's carriageway meets it (`join`), as the ground plan's snap.
    pub snap_m: f64,
    /// The radius of the ground plan's round where two classes meet: the lesser of the two.
    pub corner_radius_m: f64,
}

impl Class {
    /// The length in which the class leaves the terrain by HARD_M at its grade, at least VERTEX_M.
    pub(crate) fn ramp_m(&self) -> f64 {
        (HARD_M / self.grade).max(VERTEX_M)
    }

    /// How far from its ends the straight line of a tunnel of the class may break: the length in which the class
    /// leaves the terrain by HARD_M at its grade. None for a class that climbs as steeply as a ramp.
    fn break_m(&self) -> Option<f64> {
        (self.grade < RAMP_GRADE).then_some(HARD_M / self.grade)
    }
}

/// The classes from the most important down, as the junctions rank them; a class from `path` on is
/// a path's.
#[derive(Clone, Debug)]
pub struct Classes {
    pub rows: Vec<Class>,
    pub path: usize,
}

/// A way of the solver, with the facts of its tags.
#[derive(Clone, Debug, Default)]
pub struct Feature {
    /// A bridge or a tunnel: it ignores the terrain under it.
    pub free: bool,
    pub tunnel: bool,
    pub ford: bool,
    /// A path over stepping stones: no ford, it keeps its height.
    pub stones: bool,
    /// A road under a roof that is open at one side: the terrain there is the roof, or the slope over it.
    pub gallery: bool,
    /// Shared road feature id and layer, used only for the bed and its openings.
    pub gallery_bed: Option<(u32, i8)>,
    /// Its OSM `layer`, 0 without one, and whether it has one.
    pub layer: i64,
    pub layered: bool,
    /// A way on the ground of a negative `layer` without a `tunnel` tag lies under something that the
    /// solver does not model, such as a station hall: no way on the ground passes over or under it.
    pub indoor: bool,
    /// The carriageway's half-width, and the outer half-width of its outermost band.
    pub half: f64,
    pub outer: f64,
    /// Per side, left and right of its direction, whether OSM tags a sidewalk there; None where the
    /// bake decides. A way that can have none has `Some(false)` on both.
    pub sidewalks: [Option<bool>; 2],
    /// Its row of the class table.
    pub rule: usize,
    pub parts: Vec<Vec<[f64; 2]>>,
}

/// A solved waterway: its points and their levels, NaN where unknown, its half-width, the cover of a
/// road or a track over it at a culvert with the most that the cover may lift that way, and whether it
/// is narrow enough that a way on the ground crosses it on a culvert without a tag.
#[derive(Clone, Debug)]
pub struct River {
    pub points: Vec<[f64; 2]>,
    pub levels: Vec<f64>,
    pub half: f64,
    pub cover: f64,
    pub lift: f64,
    pub untagged_culvert: bool,
}

/// The rings of a lake and its level.
#[derive(Clone, Debug)]
pub struct Lake {
    pub rings: Vec<Vec<[f64; 2]>>,
    pub level: f64,
}

/// What the ways of a region meet besides the terrain: the solved waterways, the lakes, the culvert
/// parts with the levels of their water, and the box of each building.
#[derive(Default)]
pub struct Surroundings {
    pub rivers: Vec<River>,
    pub lakes: Vec<Lake>,
    pub culverts: Vec<River>,
    pub buildings: RTree<Rectangle<[f64; 2]>>,
}

/// What the ways of one solve meet: the solved waterways, the lakes and the culvert parts near them, and
/// the boxes of the buildings.
#[derive(Default)]
pub struct Near<'a> {
    pub rivers: Vec<&'a River>,
    pub lakes: Vec<&'a Lake>,
    pub culverts: Vec<&'a River>,
    pub buildings: Option<&'a RTree<Rectangle<[f64; 2]>>>,
}

/// A way after the solve: its kept vertices on the fitted curve, their heights (NaN where unknown) and
/// alignment, the index of the OSM vertex that each follows, which names the job that owns it, whether
/// each lies on a bed, where its leader holds it, and the top of the terrain that the ground band of the solve
/// reaches to there, None where the solve bounds it with none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Way {
    pub points: Vec<[f64; 2]>,
    pub z: Vec<f64>,
    pub plan: Vec<Plan>,
    pub osm: Vec<usize>,
    pub bed: Vec<bool>,
    pub rim: Vec<Option<f64>>,
}

impl Way {
    fn add(&mut self, other: &Way, i: usize) {
        self.points.push(other.points[i]);
        self.z.push(other.z[i]);
        self.plan.push(other.plan[i]);
        self.osm.push(other.osm[i]);
        self.bed.push(other.bed[i]);
        self.rim.push(other.rim[i]);
    }
}

/// Per feature, per part: its way, or None for a part that the solver leaves alone.
pub type Ways = Vec<Vec<Option<Way>>>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Metrics {
    pub ways: usize,
    pub variables: usize,
    pub known: usize,
    pub approaches: usize,
    pub fords: usize,
    pub culverts: usize,
    pub rounds: usize,
    /// Per scale of SCALES, the jobs whose Newton rounds ended at their cap, not at their stop rule, and the
    /// largest move of the model of their last round, which may solve only a region.
    pub capped: [usize; SCALES.len()],
    pub capped_step_m: [f64; SCALES.len()],
    pub held: usize,
    /// The rows of the decks and of the ways that pass over each other, and those that miss by more than 1 cm.
    pub clearances: usize,
    pub clearances_low_over_1cm: usize,
    pub passes: usize,
    pub passes_low_over_1cm: usize,
    pub grade_excess_m: f64,
    /// Where the grade excess is largest: latitude, longitude.
    pub grade_excess_at: [f64; 2],
    pub grade_excess_over_1cm: usize,
    /// The samples that the ground holds GROUND_M off the terrain.
    pub grounded: usize,
    /// The metres of the ways on a bed, and the vertices on a bed more than APART_M off their leader.
    pub bed_m: f64,
    pub beds_apart: usize,
    /// The pairs of segments on beds beside each other (`obc_ground_plan::beside`) more than APART_M apart: they lose
    /// their bits.
    pub beside_apart: usize,
    pub residual_p99_m: f64,
    pub refinements_unconverged: usize,
    pub covers: usize,
    pub covers_lifted: usize,
    /// The cover rows of untagged culverts, and those that lift their way.
    pub covers_untagged: usize,
    pub covers_untagged_lifted: usize,
    /// Tagged cover rows whose lift would pass the most of their water: the way keeps its height.
    pub covers_capped: usize,
    /// The same for the cover rows of untagged culverts.
    pub covers_untagged_capped: usize,
    /// The largest lift of a lifted cover row over the first solve.
    pub cover_lift_top_m: f64,
    pub sidewalks: Walks,
}

impl Metrics {
    /// The metrics of two jobs: the counts add up; `rounds`, `capped_step_m`, `residual_p99_m` and
    /// `cover_lift_top_m` are the largest, and so is the grade excess, with its place.
    pub fn add(&mut self, other: &Metrics) {
        let sums = [
            (&mut self.ways, other.ways),
            (&mut self.variables, other.variables),
            (&mut self.known, other.known),
            (&mut self.approaches, other.approaches),
            (&mut self.fords, other.fords),
            (&mut self.culverts, other.culverts),
            (&mut self.held, other.held),
            (&mut self.clearances, other.clearances),
            (&mut self.clearances_low_over_1cm, other.clearances_low_over_1cm),
            (&mut self.passes, other.passes),
            (&mut self.passes_low_over_1cm, other.passes_low_over_1cm),
            (&mut self.grade_excess_over_1cm, other.grade_excess_over_1cm),
            (&mut self.grounded, other.grounded),
            (&mut self.beds_apart, other.beds_apart),
            (&mut self.beside_apart, other.beside_apart),
            (&mut self.refinements_unconverged, other.refinements_unconverged),
            (&mut self.covers, other.covers),
            (&mut self.covers_lifted, other.covers_lifted),
            (&mut self.covers_untagged, other.covers_untagged),
            (&mut self.covers_untagged_lifted, other.covers_untagged_lifted),
            (&mut self.covers_capped, other.covers_capped),
            (&mut self.covers_untagged_capped, other.covers_untagged_capped),
        ];
        for (sum, value) in sums {
            *sum += value;
        }
        self.sidewalks.add(&other.sidewalks);
        self.bed_m += other.bed_m;
        self.rounds = self.rounds.max(other.rounds);
        for k in 0..SCALES.len() {
            self.capped[k] += other.capped[k];
            self.capped_step_m[k] = self.capped_step_m[k].max(other.capped_step_m[k]);
        }
        self.residual_p99_m = self.residual_p99_m.max(other.residual_p99_m);
        self.cover_lift_top_m = self.cover_lift_top_m.max(other.cover_lift_top_m);
        if (other.grade_excess_m, other.grade_excess_at) > (self.grade_excess_m, self.grade_excess_at) {
            (self.grade_excess_m, self.grade_excess_at) = (other.grade_excess_m, other.grade_excess_at);
        }
    }
}

/// The ways of a solve; the ways that run on from each other as (feature, part, at its last vertex);
/// the features that are culverts; the tunnels that pass under a road or a path; the crossings; and the metrics.
#[derive(Debug, Default)]
pub struct Solved {
    pub ways: Ways,
    pub joins: Vec<[(usize, usize, bool); 2]>,
    pub culverts: BTreeSet<usize>,
    pub underpasses: BTreeSet<usize>,
    pub crossings: Vec<Crossing>,
    pub metrics: Metrics,
}

/// The heights, the alignment and the sidewalks of the features. `near` holds the solved waterways, for
/// the fords, the decks and the beds beside a sidewalk, and the buildings, for the sidewalks.
/// `owned(xy)` marks the OSM vertices of the area of a job of `solve_by_area`: the culverts, the tunnels
/// and the metrics count only the ways that start on one of them, and the vertices from one of them to
/// the next vertex of OSM.
pub fn solve(
    features: &[&Feature],
    terrain: &dyn Terrain,
    near: &Near,
    classes: &Classes,
    owned: Option<&dyn Fn([f64; 2]) -> bool>,
) -> Solved {
    let rivers = &near.rivers;
    let mut solved =
        Solved { ways: features.iter().map(|f| vec![None; f.parts.len()]).collect(), ..Default::default() };
    let Some(net) = Network::new(features, classes) else { return solved };
    let (n, a, b, length) = (net.count, &net.a, &net.b, &net.length);
    let total = net.vertex_xy.len();
    let mine: Vec<bool> = match owned {
        None => vec![true; total],
        Some(owned) => {
            let mut osm = 0;
            (0..total)
                .map(|v| {
                    if net.vertex_osm[v] {
                        osm = v;
                    }
                    owned(net.vertex_xy[osm])
                })
                .collect()
        }
    };
    let mut var_mine = vec![false; n];
    for v in 0..total {
        var_mine[net.vertex_var[v]] = mine[v];
    }
    let segment_mine: Vec<bool> = net.segment_start.iter().map(|&v| mine[v]).collect();
    // A way between decks on a cliff under most of it lies on a ledge or a structure that the decks continue, not
    // on that terrain: it sees the terrain only at its ends, as a bridge that stands on it there.
    let ledge: Vec<bool> = (0..net.way_first.len())
        .map(|w| {
            if !net.between_decks[w] {
                return false;
            }
            let mut probes = Vec::new();
            let segments = net.way_first[w] - w..net.way_last[w] - w;
            for (&start, &len) in net.segment_start[segments.clone()].iter().zip(&length[segments]) {
                let (p, q) = (net.vertex_xy[start], net.vertex_xy[start + 1]);
                let d = sub(q, p);
                let across = [-d[1] / hypot(d).max(1e-300), d[0] / hypot(d).max(1e-300)];
                let k = (len / SAMPLE_M).ceil().max(1.0) as usize;
                for j in 0..k {
                    let t = (j as f64 + 0.5) / k as f64;
                    let (c, m) = ([p[0] + t * d[0], p[1] + t * d[1]], 1.0 / metres(p[1] + t * d[1]));
                    probes.extend([
                        [c[0] + m * across[0], c[1] + m * across[1]],
                        [c[0] - m * across[0], c[1] - m * across[1]],
                    ]);
                }
            }
            let h = terrain.heights(&probes);
            let steep = h.chunks(2).filter(|h| (h[0] - h[1]).abs() / 2.0 > CLIFF).count();
            2 * steep > probes.len() / 2
        })
        .collect();
    let free: Vec<bool> = net.segment_way.iter().map(|&w| net.free[w] || ledge[w]).collect();

    // Samples: k per segment from its start, and the last vertex of each way. Ordered by terrain tile,
    // so that each tile decodes about once.
    let k: Vec<usize> = length.iter().map(|l| (l / SAMPLE_M).ceil().max(1.0) as usize).collect();
    let tile = |s: usize| {
        let p = net.vertex_xy[net.segment_start[s]];
        ((p[1] * 8192.0).floor() * 8192.0 + (p[0] * 8192.0).floor()) as i64
    };
    let mut order: Vec<usize> = (0..a.len()).collect();
    order.sort_by_key(|&s| tile(s));
    let (mut seg, mut t) = (Vec::new(), Vec::new());
    for &s in &order {
        for j in 0..k[s] {
            seg.push(s);
            t.push(j as f64 / k[s] as f64);
        }
    }
    let mut end = 0;
    for w in 0..net.way_first.len() {
        end += net.way_last[w] - net.way_first[w];
        seg.push(end - 1);
        t.push(1.0);
    }
    // A bridge or a tunnel sees no terrain, unless nothing that it meets does. A bridge's end that stands
    // on the terrain (`rows::standing`) sees it: else the smoothness carries any rise of its deck on up.
    let mut loose = rows::standing(&net);
    for w in (0..ledge.len()).filter(|&w| ledge[w]) {
        for v in [net.way_first[w], net.way_last[w]] {
            loose[net.vertex_var[v]] = true;
        }
    }
    let ground: Vec<(usize, usize, f64)> =
        (0..a.len()).filter(|&s| !free[s]).map(|s| (a[s], b[s], length[s])).collect();
    let ground = Graph::new(n, &ground);
    let from = |structures: &dyn Fn(usize) -> bool, limit: f64| {
        let ends = (0..a.len()).filter(|&s| free[s] && structures(net.segment_way[s]));
        ground.distances(ends.flat_map(|s| [(a[s], 0.0), (b[s], 0.0)]), limit)
    };
    let (from_deck, from_any) = (from(&|w| !net.tunnel[w], BLUR_M), from(&|_| true, 2.0 * BLUR_M));
    let firm = (0..n).filter(|&v| from_any[v].is_infinite()).map(|v| (v, 0.0));
    let to_firm = ground.distances(firm, 4.0 * BLUR_M);
    let blurred = |s: usize, t: f64| {
        !free[s]
            && to_firm[a[s]].min(to_firm[b[s]]).is_finite()
            && (from_deck[a[s]] + t * length[s]).min(from_deck[b[s]] + (1.0 - t) * length[s]) < BLUR_M
    };
    let at_end = |i: usize| if t[i] == 0.0 { a[seg[i]] } else { b[seg[i]] };
    let mut weight: Vec<f64> = (0..seg.len())
        .map(|i| {
            let s = seg[i];
            let seen = !free[s] || loose[at_end(i)] && (t[i] == 0.0 || t[i] == 1.0);
            let sees = if blurred(s, t[i]) { BLURRED } else { f64::from(u8::from(seen)) };
            length[s] / k[s] as f64 * sees
        })
        .collect();
    let point = |i: usize| {
        let v = net.segment_start[seg[i]];
        let (pa, pb) = (net.vertex_xy[v], net.vertex_xy[v + 1]);
        [pa[0] + t[i] * (pb[0] - pa[0]), pa[1] + t[i] * (pb[1] - pa[1])]
    };
    let mut h = Vec::with_capacity(seg.len());
    for chunk in (0..seg.len()).collect::<Vec<_>>().chunks(1 << 21) {
        let points: Vec<[f64; 2]> = chunk.iter().map(|&i| point(i)).collect();
        h.extend(terrain.heights(&points));
    }
    let finite: Vec<bool> = h.iter().map(|h| h.is_finite()).collect();
    for i in 0..seg.len() {
        if !finite[i] {
            weight[i] = 0.0;
        }
    }
    let touched = |w: &[f64]| {
        let mut out = vec![0.0; n];
        for i in 0..seg.len() {
            out[a[seg[i]]] += w[i] * (1.0 - t[i]);
            out[b[seg[i]]] += w[i] * t[i];
        }
        out
    };
    let mut on_free = vec![false; n];
    for s in (0..a.len()).filter(|&s| free[s]) {
        on_free[a[s]] = true;
        on_free[b[s]] = true;
    }
    // A bridge or a tunnel takes its height from the terrain that it meets, not through a road in
    // unknown terrain: the networks join only vertices with terrain samples or on a bridge or tunnel.
    let support = touched(&weight);
    let linked: Vec<bool> = (0..n).map(|v| support[v] > 0.0 || on_free[v]).collect();
    let mut component: Vec<usize> = (0..n).collect();
    for s in (0..a.len()).filter(|&s| linked[a[s]] && linked[b[s]]) {
        union(&mut component, a[s], b[s]);
    }
    let component: Vec<usize> = (0..n).map(|v| rows::root(&mut component, v)).collect();
    let supported = |support: &[f64]| {
        let mut out = vec![false; n];
        for v in (0..n).filter(|&v| support[v] > 0.0) {
            out[component[v]] = true;
        }
        out
    };
    let seen = supported(&support);
    for i in 0..seg.len() {
        if free[seg[i]] && !seen[component[a[seg[i]]]] && finite[i] {
            weight[i] = length[seg[i]] / k[seg[i]] as f64 * FREE;
        }
    }
    for value in h.iter_mut().filter(|h| !h.is_finite()) {
        *value = 0.0;
    }
    // A vertex has a height where terrain samples act on it, or where it lies on a bridge or tunnel of
    // a network that has some.
    let support = touched(&weight);
    let held_network = supported(&support);
    let known: Vec<bool> = (0..n).map(|v| support[v] > 0.0 || on_free[v] && held_network[component[v]]).collect();
    let all_known = |variables: &[usize]| variables.iter().all(|&v| known[v]);
    // Per variable, whether a way on the ground lies in a pit there: the rims (`pits::rims`) of the terrain under
    // its line rise more than GROUND_M over it, past what its band alone lets it reach.
    let centre: Vec<usize> = (0..seg.len()).filter(|&i| !free[seg[i]] && finite[i]).collect();
    let rims = pits::rims(&net, classes, &centre.iter().map(|&i| (seg[i], t[i], h[i])).collect::<Vec<_>>());
    let mut pit = vec![false; n];
    for (&i, &rim) in centre.iter().zip(&rims).filter(|(&i, _)| t[i] == 0.0 || t[i] == 1.0) {
        pit[at_end(i)] |= rim > h[i] + GROUND_M;
    }
    // A follower on a bed has the height of its leader and nothing of its own: no row of its own whose variables
    // all lie on a bed, and no row that pins a variable on a bed to water. A row that holds it apart from what it
    // crosses acts through its pins on the leader, but on a segment that leaves a bed it would lever the other end.
    let beds = rows::beds(&net, classes, terrain, &pit);
    let on_bed = |variables: &[usize]| variables.iter().all(|&v| beds.held[v]);
    let touches = |variables: &[usize]| variables.iter().any(|&v| beds.held[v]);
    let bedded = |s: usize| beds.held[a[s]] && beds.held[b[s]];
    // Why the solve drops a row that holds two ways, or a way and water, apart: the variables are the ends of segments.
    let dropped = |ends: &[usize]| -> Option<Rule> {
        let leaves = ends.chunks(2).any(|s| beds.held[s[0]] != beds.held[s[1]]);
        match () {
            _ if !all_known(ends) => Some(Rule::Unknown),
            _ if leaves => Some(Rule::BedEnd),
            _ => None,
        }
    };
    for i in (0..seg.len()).filter(|&i| bedded(seg[i])) {
        weight[i] = 0.0;
    }

    // Rows that pin a combination of variables to a value: the approaches of side roads, the fords,
    // the bores, the beds.
    let (approach, approached, mut ramp) = rows::approaches(&net, classes);
    for (ramp, &leaves) in ramp.iter_mut().zip(&beds.ramp) {
        *ramp |= leaves;
    }
    let fords = rows::fords(&net, rivers, classes, terrain);
    let untagged = rows::untagged_crossings(&net, rivers, classes, terrain);
    // A way on the ground meets a tunnel where it comes out of the ground: at a portal, which ends its chain.
    let mut grounded = vec![false; n];
    for s in (0..a.len()).filter(|&s| !free[s]) {
        grounded[a[s]] = true;
        grounded[b[s]] = true;
    }
    // A chain stops at a portal and at each variable that a bed holds.
    let stops: Vec<bool> = (0..n).map(|v| grounded[v] || beds.held[v]).collect();
    let (bores, tunnels) = rows::chains(&net, &net.tunnel, &stops);
    let bridge: Vec<bool> = (0..net.free.len()).map(|w| net.free[w] && !net.tunnel[w]).collect();
    // The decks over what they cross and the bridges that do not sag: each ≥ its value.
    let (above, deck_ways, deck_crossings) = rows::clearances(&net, (rivers, &near.lakes), classes, terrain, &beds);
    let (sags, _) = rows::chains(&net, &bridge, &beds.held);
    // The covers over the culverts, tagged and untagged: each ≥ its value where its way lies on the ground.
    let (cover, cover_ways, cover_untagged) = rows::covers(&net, (&near.culverts, rivers), &untagged, classes, terrain);
    let (mut k_rows, mut k_least, mut k_way, mut k_first) = (Rows::default(), Vec::new(), Vec::new(), Vec::new());
    let mut k_untagged = Vec::new();
    for i in (0..cover.values.len()).filter(|&i| all_known(&cover.variables[i]) && !touches(&cover.variables[i])) {
        k_rows.push(cover.variables[i].into_iter().zip(cover.coefficients[i]));
        k_least.push(cover.values[i]);
        k_way.push(cover_ways[i]);
        k_first.push(cover.variables[i][0]);
        k_untagged.push(cover_untagged[i]);
    }
    let mut c_rows = Rows::default();
    let (mut least, mut deck_first) = (Vec::new(), Vec::new());
    let deck_drop: Vec<Option<Rule>> = above.variables.iter().map(|v| dropped(v)).collect();
    for i in (0..deck_drop.len()).filter(|&i| deck_drop[i].is_none()) {
        c_rows.push(above.variables[i].into_iter().zip(above.coefficients[i]));
        least.push(above.values[i]);
        deck_first.push(above.variables[i][0]);
    }
    let clearances = least.len();
    for i in 0..sags.values.len() {
        if all_known(&sags.variables[i]) {
            c_rows.push(sags.variables[i].into_iter().zip(sags.coefficients[i]));
            least.push(sags.values[i]);
            deck_first.push(sags.variables[i][0]);
        }
    }
    // The rows of the pins, and how many of each kind this solve owns.
    let pinned_rows = |bores: &rows::Pins<3>| {
        let (mut rows, mut values, mut weights, mut counted) = (Rows::default(), Vec::new(), Vec::new(), [0; 4]);
        for (k, pins) in [&approach, &fords, bores, &beds.pins].into_iter().enumerate() {
            for i in 0..pins.values.len() {
                let v = &pins.variables[i];
                let follower = match k {
                    0 => beds.held[v[0]],
                    1 => touches(v),
                    _ => false,
                };
                if all_known(v) && !follower {
                    rows.push(pins.variables[i].into_iter().zip(pins.coefficients[i]));
                    values.push(pins.values[i]);
                    weights.push(if k == 2 { BORE } else { PIN });
                    counted[k] += usize::from(var_mine[pins.variables[i][0]]);
                }
            }
        }
        ((rows, weights, values), counted)
    };
    let (held_rows, counted) = pinned_rows(&bores);

    // Smoothness: per vertex inside a way, the change of grade over the mean of its two segments. A
    // lower class never moves a higher one: no row ties a side to the vertex of its junction.
    let mut mouth = vec![false; total];
    for (i, &o) in net.sides.occurrence.iter().enumerate() {
        let j = net.osm_position[o];
        mouth[j] = true;
        mouth[(j as i64 + net.sides.step[i]) as usize] = true;
    }
    let smooth = |rule: usize| classes.rows[rule].smooth_m.powi(4);
    let mut d2 = Rows::default();
    let mut lam = Vec::new();
    // Per variable, whether a bend holds the grade across it.
    let mut stiff = vec![false; n];
    let mut add_bend = |triple: [usize; 3], la: f64, lb: f64, smooth: f64| {
        stiff[triple[1]] = true;
        d2.push(triple.into_iter().zip([1.0 / la, -1.0 / la - 1.0 / lb, 1.0 / lb]));
        lam.push(smooth / ((la + lb) / 2.0));
    };
    for i in 0..a.len().saturating_sub(1) {
        if net.segment_way[i] == net.segment_way[i + 1]
            && known[a[i]]
            && known[b[i]]
            && known[b[i + 1]]
            && !mouth[net.segment_start[i] + 1]
            && !on_bed(&[a[i], b[i], b[i + 1]])
        {
            add_bend([a[i], b[i], b[i + 1]], length[i], length[i + 1], smooth(net.rule[net.segment_way[i]]));
        }
    }
    // Across a junction the through road runs on from one way into the other: the vertex next to the
    // junction on each, and the junction.
    let span = |p: usize, q: usize| hypot(sub(net.vertex_xy[p], net.vertex_xy[q])) * metres(net.vertex_xy[q][1]);
    for &[(o1, s1), (o2, s2)] in &net.pairs {
        let j = net.osm_position[o1];
        let (p, q) = ((j as i64 + s1) as usize, (net.osm_position[o2] as i64 + s2) as usize);
        let across = [net.vertex_var[p], net.vertex_var[j], net.vertex_var[q]];
        if all_known(&across) && !on_bed(&across) {
            add_bend(across, span(p, j), span(q, j), smooth(net.rule[net.osm_way[o1]]));
        }
    }
    // Grades: per segment of a class with a limit, z_b − z_a within ± grade × length. A tunnel between two
    // portals has the grade of its class too, TUNNEL_GRADE where its class has none, so a pass near a portal does
    // not dig a step into it; but at least the terrain's rise from portal to portal over its length, so the grade
    // never pulls a portal off the terrain. A side tunnel or a shaft that ends on another tunnel has the grade that
    // its ends give it, so it never lifts that tunnel. The pieces run portal to portal along the
    // straightest line of a chain, so a tunnel that branches inside the mountain grades only that line: its
    // branch has no grade, as a side tunnel. Nor has the approach of a side road, or a segment between two
    // approaches: the through roads give them their heights. A ramp rises at most RAMP_GRADE off the grade of the
    // terrain.
    let portal = |v: usize| grounded[net.vertex_var[v]] || loose[net.vertex_var[v]];
    let segment_of: HashMap<(usize, usize), usize> =
        (0..a.len()).flat_map(|s| [((a[s], b[s]), s), ((b[s], a[s]), s)]).collect();
    let pieces: Vec<&Vec<usize>> =
        tunnels.iter().filter(|piece| portal(piece[0]) && portal(piece[piece.len() - 1])).collect();
    let portals: Vec<[f64; 2]> =
        pieces.iter().flat_map(|piece| [piece[0], piece[piece.len() - 1]].map(|v| net.vertex_xy[v])).collect();
    let portals = terrain.heights(&portals);
    // Per segment of a graded piece, the terrain's mean grade between the piece's portals.
    let mut graded: Vec<Option<f64>> = vec![None; a.len()];
    let mut can_dip = vec![false; a.len()];
    for (k, piece) in pieces.iter().enumerate() {
        let segments: Vec<usize> = (piece.windows(2))
            .filter_map(|pair| segment_of.get(&(net.vertex_var[pair[0]], net.vertex_var[pair[1]])).copied())
            .collect();
        let along: f64 = segments.iter().map(|&s| length[s]).sum();
        let rise = (portals[2 * k + 1] - portals[2 * k]).abs() / along.max(0.01);
        // Only a graded tunnel can dip under another one, away from both portals. A pass in
        // the straight approach would drag the portal and its roads down with the tunnel.
        let mut at = 0.0;
        for s in segments {
            let keep = classes.rows[net.rule[net.segment_way[s]]].break_m();
            can_dip[s] = keep.is_some_and(|m| at >= m && along - at - length[s] >= m);
            at += length[s];
            graded[s] = Some(if rise.is_finite() { rise } else { 0.0 });
        }
    }
    let under = rows::passes(&net, classes, &can_dip);
    let pass_drop: Vec<Option<Rule>> =
        (0..under.margin.len()).map(|i| dropped(&[under.upper[i].0, under.lower[i].0].concat())).collect();
    let (mut u_rows, mut l_rows, mut apart) = (Rows::default(), Rows::default(), Rows::default());
    let (mut need, mut moves) = (Vec::new(), Vec::new());
    let mut pass_first = Vec::new();
    for i in (0..pass_drop.len()).filter(|&i| pass_drop[i].is_none()) {
        let (upper, lower) = (under.upper[i], under.lower[i]);
        u_rows.push(upper.0.into_iter().zip(upper.1));
        l_rows.push(lower.0.into_iter().zip(lower.1));
        let lifted = upper.0.into_iter().zip(upper.1).filter(|_| under.moves[i]);
        apart.push(lifted.chain(lower.0.into_iter().zip(lower.1.map(|c| -c))));
        need.push(under.margin[i]);
        moves.push(under.moves[i]);
        pass_first.push(upper.0[0]);
    }
    let mut pinned = vec![false; n];
    for variables in &approach.variables {
        pinned[variables[0]] = true;
    }
    let grade = |s: usize| classes.rows[net.rule[net.segment_way[s]]].grade;
    // The terrain's rise under each ramp, which its limit centres on; a ramp without one has no limit.
    let ramps: Vec<usize> = (0..a.len()).filter(|&s| ramp[s]).collect();
    let ends: Vec<[f64; 2]> =
        ramps.iter().flat_map(|&s| [0, 1].map(|k| net.vertex_xy[net.segment_start[s] + k])).collect();
    let ground = terrain.heights(&ends);
    let mut rise = vec![f64::NAN; a.len()];
    for (k, &s) in ramps.iter().enumerate() {
        rise[s] = ground[2 * k + 1] - ground[2 * k];
    }
    let tunnel = |s: usize| graded[s].is_some();
    let limited: Vec<usize> = (0..a.len())
        .filter(|&s| {
            (grade(s).is_finite() && !approached[s] && !net.tunnel[net.segment_way[s]]
                || rise[s].is_finite() && !free[s]
                || tunnel(s))
                && known[a[s]]
                && known[b[s]]
                && !(pinned[a[s]] && pinned[b[s]])
                && !bedded(s)
        })
        .collect();
    // The ground: a way on the ground lies within GROUND_M of the terrain across it at each of its samples, and
    // the end of a bridge that meets no way at its own; but not where a bridge runs through an end of
    // its segment: steps or a ramp that meet a deck there take its height.
    let mut decked = vec![0u8; n];
    for s in (0..a.len()).filter(|&s| free[s] && !net.tunnel[net.segment_way[s]]) {
        decked[a[s]] += 1;
        decked[b[s]] += 1;
    }
    let on_ground = |i: usize| {
        let s = seg[i];
        let ends = t[i] == 0.0 || t[i] == 1.0;
        finite[i]
            && known[a[s]]
            && known[b[s]]
            && !bedded(s)
            && if free[s] { loose[at_end(i)] && ends } else { decked[a[s]] < 2 && decked[b[s]] < 2 }
    };
    let ground_samples: Vec<usize> = (0..seg.len()).filter(|&i| on_ground(i)).collect();
    // The terrain across the way at each ground sample, at its centre and at ± its half-width square to its
    // segment: on a slope the terrain under the line of OSM is not the bed of the road, and the ground holds
    // the road near the terrain range of its whole width. Over a pit that its grade cannot follow, the range
    // reaches up to the pit's rims.
    let edges = |i: usize| {
        let v = net.segment_start[seg[i]];
        abreast(point(i), [net.vertex_xy[v], net.vertex_xy[v + 1]], net.half[net.segment_way[seg[i]]])
    };
    let width = across(&ground_samples, &h, edges, terrain);
    let highs: Vec<(usize, f64, f64)> = ground_samples.iter().zip(&width).map(|(&i, w)| (seg[i], t[i], w[1])).collect();
    let tops = pits::rims(&net, classes, &highs);
    // The top of the band at a vertex is the highest of the ways' there and, at the end of a side's approach or on
    // a bed, the leading road's at its foot, along each chain of such pins; between two vertices it is at least the
    // line between theirs. So no way's band holds a vertex lower than the band of a way that it meets or follows
    // lets it lie. The census of the bake reads it.
    let mut rim = vec![f64::NAN; n];
    for (&i, &top) in ground_samples.iter().zip(&tops).filter(|(&i, _)| t[i] == 0.0 || t[i] == 1.0) {
        rim[at_end(i)] = rim[at_end(i)].max(top);
    }
    // A weight of 0 takes nothing from a variable, also one without a top.
    let part = |f: f64, top: f64| if f == 0.0 { 0.0 } else { f * top };
    let held = approach.variables.iter().zip(&approach.coefficients);
    let pins: Vec<_> = held.chain(beds.pins.variables.iter().zip(&beds.pins.coefficients)).collect();
    for _ in 0..pins.len() {
        let mut moved = false;
        for &(v, c) in &pins {
            let top = part(-c[1], rim[v[1]]) + part(-c[2], rim[v[2]]);
            if top > rim[v[0]] || rim[v[0]].is_nan() && top.is_finite() {
                (rim[v[0]], moved) = (top, true);
            }
        }
        if !moved {
            break;
        }
    }
    let tops: Vec<f64> = (ground_samples.iter().zip(&tops))
        .map(|(&i, &top)| top.max(part(1.0 - t[i], rim[a[seg[i]]]) + part(t[i], rim[b[seg[i]]])))
        .collect();
    // The limits: rows A·z with a band from lo to hi, each with a cost per square metre past its band, so a
    // limit only pushes, and only where the heights pass it. First the grades of the segments; then the
    // ground of the vertices; then the rows of one side, A·z ≥ lo, that the first solve chooses: the decks
    // over what they cross and the bridges that do not sag, the covers over the culverts, and the ways
    // that pass over each other.
    let mut limits = Rows::default();
    let mut band: Vec<[f64; 2]> = Vec::new();
    for &s in &limited {
        let (bound, centre) = match grade(s) {
            g if tunnel(s) => (g.min(TUNNEL_GRADE).max(graded[s].unwrap_or(0.0)) * length[s], 0.0),
            g if g.is_finite() => (g * length[s], 0.0),
            _ => (RAMP_GRADE * length[s], rise[s]),
        };
        limits.push([(a[s], -1.0), (b[s], 1.0)]);
        band.push([centre - bound, centre + bound]);
    }
    for off in [GROUND_M, HARD_M] {
        for ((&i, &[low, _]), &top) in ground_samples.iter().zip(&width).zip(&tops) {
            limits.push([(a[seg[i]], 1.0 - t[i]), (b[seg[i]], t[i])]);
            band.push([low - off, top + off]);
        }
    }
    let mut starts = [0; 3];
    for (k, (rows, least)) in [(&c_rows, &least), (&k_rows, &k_least), (&apart, &need)].into_iter().enumerate() {
        starts[k] = band.len();
        for (i, &least) in least.iter().enumerate() {
            limits.push(rows.row(i));
            band.push([least, f64::INFINITY]);
        }
    }
    let (lo, hi): (Vec<f64>, Vec<f64>) = band.into_iter().map(|[lo, hi]| (lo, hi)).unzip();
    let [decks, covers, passes] = starts;
    let hard = limited.len() + ground_samples.len();
    let is_ramp: Vec<bool> =
        (0..lo.len()).map(|i| i < limited.len() && !tunnel(limited[i]) && !grade(limited[i]).is_finite()).collect();
    // Under a ground way or another tunnel, only the lower tunnel moves to give the margin.
    let lows = |z: &[f64]| -> Vec<f64> {
        let mut out = lo.clone();
        for (i, uz) in u_rows.times(z).into_iter().enumerate().filter(|&(i, _)| !moves[i]) {
            out[passes + i] = need[i] - uz;
        }
        out
    };
    let (mut level_rows, mut level_w) = (Rows::default(), Vec::new());
    for s in (0..a.len()).filter(|&s| free[s] && known[a[s]] && known[b[s]] && !bedded(s)) {
        level_rows.push([(a[s], -1.0), (b[s], 1.0)]);
        let level = if net.tunnel[net.segment_way[s]] { LEVEL } else { LEVEL_DECK };
        level_w.push(level / length[s].max(0.01));
    }
    let mut unknown = Rows::default();
    for v in (0..n).filter(|&v| !known[v]) {
        unknown.push([(v, 1.0)]);
    }
    let zeros = vec![0.0; unknown.len()];
    // The rows (A, w, c) of the least squares Σ w·(A·z − c)² that every solve holds.
    let mut fixed = [level(d2, lam), level(level_rows, level_w), held_rows, held_at(unknown, 1.0, zeros)];
    let samples = Block::Samples { seg: &seg, t: &t, a, b };
    // The first solve, without limits, gives the Huber weights, the culverts and the covers.
    let (mut z, converged) = fit(&terms(&fixed, samples, (&weight, &h)), n, None);
    let mut unconverged = usize::from(!converged);
    // The straight line of a tunnel breaks where it leaves too little room under a way: one line from end to end is
    // a lever, and a pass near one portal would push the other one off its place. A break keeps `break_m` from both
    // ends: over that length the line takes the floor and the portal down together. Without the grade of its class a
    // tunnel would dive from a pass at its portal to the break, so a path or a lane has none, and its underpass is
    // level under all of the ways over it. A vertex that no bend holds would be a hinge, and a dead end would follow
    // a break down: there the line goes on.
    let dead = |v: usize| !net.vertex_junction[v] && !stops[net.vertex_var[v]];
    // Per piece, the variables along it and their places; per variable, its piece and its place on it.
    let mut lines: Vec<Vec<(f64, usize)>> = Vec::new();
    let mut place: HashMap<usize, (usize, f64)> = HashMap::new();
    for piece in tunnels.iter().filter(|piece| !dead(piece[0]) && !dead(piece[piece.len() - 1])) {
        let mut at = 0.0;
        let mut line = vec![(at, net.vertex_var[piece[0]])];
        for pair in piece.windows(2) {
            at += span(pair[0], pair[1]);
            line.push((at, net.vertex_var[pair[1]]));
        }
        place.extend(line.iter().map(|&(at, v)| (v, (lines.len(), at))));
        lines.push(line);
    }
    let mut breaks = stops.clone();
    for i in (0..pass_drop.len()).filter(|&i| pass_drop[i].is_none() && net.tunnel[under.lower_way[i]]) {
        let height = |(v, c): ([usize; 2], [f64; 2])| z[v[0]] * c[0] + z[v[1]] * c[1];
        let (v, c) = under.lower[i];
        if height(under.upper[i]) - height(under.lower[i]) >= under.margin[i] {
            continue;
        }
        let Some(&(line, at)) = place.get(&v[usize::from(c[1] > c[0])]) else { continue };
        let Some(keep) = classes.rows[net.rule[under.lower_way[i]]].break_m() else { continue };
        let free = keep..=lines[line][lines[line].len() - 1].0 - keep;
        let inside = lines[line].iter().filter(|(m, v)| free.contains(m) && stiff[*v]);
        if let Some(&(_, v)) = inside.min_by(|x, y| (x.0 - at).abs().total_cmp(&(y.0 - at).abs())) {
            breaks[v] = true;
        }
    }
    (fixed[2], _) = pinned_rows(&rows::chains(&net, &net.tunnel, &breaks).0);
    let w: Vec<f64> = (0..seg.len())
        .map(|i| {
            let residual = (z[a[seg[i]]] * (1.0 - t[i]) + z[b[seg[i]]] * t[i] - h[i]).abs();
            weight[i] * (HUBER_M / residual.max(1e-9)).min(1.0)
        })
        .collect();
    // A short bridge that lies on the terrain is a culvert, but not over a way that it must clear: a row that the
    // solve drops lifts nothing, and there the bridge lies on that way.
    let clears: HashSet<usize> = deck_crossings
        .iter()
        .filter_map(rows::Found::way_row)
        .filter(|&i| deck_drop[i].is_none())
        .map(|i| deck_ways[i])
        .collect();
    let mut culvert = culverts(&net, &z, &seg, &t, &h, &finite);
    clears.iter().for_each(|&w| culvert[w] = false);
    // Per cover row, its lift over the first solve, and whether its way holds the cover: lifted by no more than its
    // most.
    let kz = k_rows.times(&z);
    let k_lift: Vec<f64> = (0..k_least.len()).map(|i| k_least[i] - kz[i]).collect();
    let holds: Vec<bool> = (0..k_least.len()).map(|i| k_lift[i] <= k_way[i].1).collect();
    // The cost of each limit: a cover acts only where it lifts its way by no more than its most. The ramps act once
    // the rest is solved: then they bend only their sides.
    let cost: Vec<f64> = (0..lo.len())
        .map(|i| match i {
            _ if i < limited.len() || i >= passes => LIMIT,
            _ if i < hard => GROUND,
            _ if i < decks => HARD,
            _ if i < covers => LIMIT,
            _ => LIMIT * f64::from(u8::from(holds[i - covers])),
        })
        .collect();
    let rest: Vec<f64> = (0..lo.len()).map(|i| if is_ramp[i] { 0.0 } else { cost[i] }).collect();
    let terms = terms(&fixed, samples, (&w, &h));
    let all: Vec<usize> = (0..n).collect();
    let limit = |cost| Limits { rows: &limits, lo: &lows, hi: &hi, cost };
    // Nothing anchors a bridge or a tunnel but its ends: a region takes it whole. A follower on a bed moves
    // with its leader.
    let mut edges: Vec<(usize, usize, f64)> =
        (0..a.len()).map(|s| (a[s], b[s], if free[s] { 1e-6 } else { length[s].max(0.01) })).collect();
    edges.extend(beds.pins.variables.iter().flat_map(|&[v, a, b]| [(v, a, 1e-6), (v, b, 1e-6)]));
    let graph = (&Graph::new(n, &edges), REGION_M);
    let solved_rest = settle(&terms, &limit(&rest), &mut z, &all, graph, &SCALES);
    let (mut rounds, mut at_cap) = (solved_rest.rounds, solved_rest.capped);
    unconverged += solved_rest.unconverged;
    // The ramps, with every vertex fixed but those of the ramps' sides past their approach and before any
    // junction: a ramp bends its side and never moves the road it leaves.
    let mut ramp_region: Vec<usize> = (0..limited.len())
        .filter(|&i| is_ramp[i])
        .flat_map(|i| limits.row(i).map(|(v, _)| v))
        .filter(|&v| !net.junction.get(v).copied().unwrap_or(false) && !pinned[v] && !beds.held[v])
        .collect();
    ramp_region.sort_unstable();
    ramp_region.dedup();
    if !ramp_region.is_empty() {
        let ramps = settle(&terms, &limit(&cost), &mut z, &ramp_region, graph, &[1.0]);
        (rounds, unconverged) = (rounds + ramps.rounds, unconverged + ramps.unconverged);
        // The ramps run at the last scale.
        if let Some(step) = ramps.capped[0] {
            at_cap[SCALES.len() - 1] = Some(at_cap[SCALES.len() - 1].unwrap_or(0.0).max(step));
        }
    }
    // Per limit, whether it acts at the end: past its band.
    let (gz, low) = (limits.times(&z), lows(&z));
    let held: Vec<bool> = (0..lo.len()).map(|i| cost[i] > 0.0 && (gz[i] > hi[i] || gz[i] < low[i])).collect();
    let lifted: Vec<bool> = (0..k_least.len()).map(|i| held[covers + i]).collect();

    // A clearance and a ford hold on the curve only where their vertices stay in the tiles.
    let mut stay = vec![false; n];
    let crossed = above.variables.iter().flatten().chain(under.upper.iter().chain(&under.lower).flat_map(|row| &row.0));
    fords.variables.iter().flatten().chain(crossed).for_each(|&v| stay[v] = true);
    let covered = cover.variables.iter().filter(|row| all_known(&row[..])).zip(&lifted);
    covered.filter(|(_, &up)| up).flat_map(|(row, _)| row).for_each(|&v| stay[v] = true);
    let shores: HashSet<[u64; 2]> = rivers.iter().flat_map(|river| &river.points).map(|&p| key(p)).collect();
    let mut water = vec![false; n];
    for (o, &xy) in net.osm_xy.iter().enumerate() {
        water[net.osm_var[o]] = shores.contains(&key(xy));
    }
    let ground: Vec<bool> = (0..culvert.len()).map(|w| !net.free[w] || culvert[w]).collect();
    // A pipe runs under the sidewalks only where its row holds the cover.
    let piped: Vec<rows::UntaggedCrossing> =
        (0..k_least.len()).filter(|&i| holds[i]).filter_map(|i| Some(untagged[k_untagged[i]?])).collect();
    let town = Town::new(&net, (rivers, &near.culverts), (&piped, classes), near.buildings);
    // Per vertex of the network (one way's own, not a junction's variable): whether it lies at grade with the way
    // beside it (`Plan::level`). Two neighbouring vertices of a follower's run whose pins hold within APART_M are
    // level, and so are their leader's vertices from the one foot to the other, where both lie on one leader way.
    let on_leader = |i: usize| {
        let (v, c) = (&beds.pins.variables[i], &beds.pins.coefficients[i]);
        all_known(v) && (0..3).map(|j| c[j] * z[v[j]]).sum::<f64>().abs() <= APART_M
    };
    let mut level = vec![false; net.vertex_xy.len()];
    for pair in beds.runs.iter().flat_map(|run| run.windows(2)) {
        let [(v, k, p), (w, l, q)] = [pair[0], pair[1]];
        if !(on_leader(p) && on_leader(q)) {
            continue;
        }
        (level[v], level[w]) = (true, true);
        if net.segment_way[k] == net.segment_way[l] {
            let (lo, hi) =
                (net.segment_start[k].min(net.segment_start[l]), net.segment_start[k].max(net.segment_start[l]));
            level[lo..=hi + 1].iter_mut().for_each(|x| *x = true);
        }
    }
    let unlevelled = beside::unlevel(&net, &z, &mut level);
    let beds_of = align::Beds { held: &beds.held, level: &level };
    let (ways, joins, walks) =
        align::align(&net, (&z, &rim), &known, beds_of, &stay, &water, &ground, classes, &mine, &town);
    for (way, &(f, p)) in ways.into_iter().zip(&net.way_feature) {
        solved.ways[f][p] = Some(way);
    }
    let named = |(w, end): (usize, bool)| (net.way_feature[w].0, net.way_feature[w].1, end);
    solved.joins = joins.into_iter().map(|join| join.map(named)).collect();
    let way_mine: Vec<bool> = net.way_first.iter().map(|&v| mine[v]).collect();
    solved.culverts = (0..culvert.len()).filter(|&w| culvert[w] && way_mine[w]).map(|w| net.way_feature[w].0).collect();
    let cz = c_rows.times(&z);
    let deck_mine: Vec<bool> = (0..least.len()).map(|i| i < clearances && var_mine[deck_first[i]]).collect();
    let (uz, lz) = (u_rows.times(&z), l_rows.times(&z));
    let pass_mine: Vec<bool> = pass_first.iter().map(|&v| var_mine[v]).collect();
    let gz = limits.times(&z);
    let excess: Vec<(f64, usize)> = (0..limited.len())
        .filter(|&i| segment_mine[limited[i]] && !is_ramp[i] && !free[limited[i]])
        .map(|i| ((gz[i] - hi[i]).max(lo[i] - gz[i]), limited[i]))
        .collect();
    let worst = excess.iter().fold(None, |best: Option<(f64, usize)>, &(e, s)| match best {
        Some((b, _)) if b >= e => best,
        _ => Some((e, s)),
    });
    let mut residual: Vec<f64> = (0..seg.len())
        .filter(|&i| !free[seg[i]] && weight[i] > 0.0 && segment_mine[seg[i]])
        .map(|i| (z[a[seg[i]]] * (1.0 - t[i]) + z[b[seg[i]]] * t[i] - h[i]).abs())
        .collect();
    let count = |mask: &mut dyn Iterator<Item = bool>| mask.filter(|&m| m).count();
    solved.metrics = Metrics {
        ways: count(&mut way_mine.iter().copied()),
        variables: count(&mut var_mine.iter().copied()),
        known: count(&mut (0..n).map(|v| known[v] && var_mine[v])),
        approaches: counted[0],
        fords: counted[1],
        culverts: solved.culverts.len(),
        rounds,
        capped: std::array::from_fn(|k| usize::from(at_cap[k].is_some())),
        capped_step_m: std::array::from_fn(|k| at_cap[k].unwrap_or(0.0)),
        held: count(&mut (0..limited.len()).map(|i| held[i] && segment_mine[limited[i]] && !free[limited[i]])),
        grounded: count(
            &mut (limited.len()..hard).map(|i| held[i] && segment_mine[seg[ground_samples[i - limited.len()]]]),
        ),
        clearances: count(&mut deck_mine.iter().copied()),
        clearances_low_over_1cm: count(&mut (0..least.len()).map(|i| cz[i] < least[i] - SHORT_M && deck_mine[i])),
        passes: count(&mut pass_mine.iter().copied()),
        passes_low_over_1cm: count(&mut (0..need.len()).map(|i| uz[i] - lz[i] < need[i] - SHORT_M && pass_mine[i])),
        grade_excess_m: worst.map_or(0.0, |(e, _)| e.max(0.0)),
        grade_excess_at: worst.map_or([0.0, 0.0], |(_, s)| degrees(net.vertex_xy[net.segment_start[s]])),
        grade_excess_over_1cm: excess.iter().filter(|e| e.0 > 0.01).count(),
        residual_p99_m: percentile(&mut residual, 99.0).unwrap_or(0.0),
        bed_m: (0..a.len()).filter(|&s| bedded(s) && segment_mine[s]).map(|s| length[s]).sum(),
        beds_apart: count(&mut (0..beds.pins.values.len()).map(|i| {
            let (v, c) = (beds.pins.variables[i], beds.pins.coefficients[i]);
            all_known(&v) && var_mine[v[0]] && (0..3).map(|j| c[j] * z[v[j]]).sum::<f64>().abs() > APART_M
        })),
        beside_apart: count(&mut unlevelled.iter().map(|&v| mine[v])),
        refinements_unconverged: unconverged,
        covers: count(&mut (0..k_least.len()).map(|i| holds[i] && var_mine[k_first[i]])),
        covers_lifted: count(&mut (0..k_least.len()).map(|i| lifted[i] && var_mine[k_first[i]])),
        covers_untagged: count(
            &mut (0..k_least.len()).map(|i| holds[i] && k_untagged[i].is_some() && var_mine[k_first[i]]),
        ),
        covers_untagged_lifted: count(
            &mut (0..k_least.len()).map(|i| lifted[i] && k_untagged[i].is_some() && var_mine[k_first[i]]),
        ),
        covers_capped: count(
            &mut (0..k_least.len()).map(|i| !holds[i] && k_untagged[i].is_none() && var_mine[k_first[i]]),
        ),
        covers_untagged_capped: count(
            &mut (0..k_least.len()).map(|i| !holds[i] && k_untagged[i].is_some() && var_mine[k_first[i]]),
        ),
        cover_lift_top_m: (0..k_least.len())
            .filter(|&i| lifted[i] && var_mine[k_first[i]])
            .map(|i| k_lift[i])
            .fold(0.0, f64::max),
        sidewalks: walks,
    };
    solved.underpasses = (0..pass_drop.len())
        .filter(|&i| pass_drop[i].is_none() && under.underpass[i] && way_mine[under.lower_way[i]])
        .map(|i| net.way_feature[under.lower_way[i]].0)
        .collect();
    let height = |v: usize| if known[v] { z[v] } else { f64::NAN };
    let decks = deck_crossings.into_iter().filter(|c| mine[c.vertex]).map(|c| c.solved(&height, &|i| deck_drop[i]));
    let passes = under.found.into_iter().filter(|c| mine[c.vertex]).map(|c| c.solved(&height, &|i| pass_drop[i]));
    solved.crossings = decks.chain(passes).collect();
    solved
}

/// The terms of the least squares that every solve holds: the fixed rows and the terrain samples of weights w.
fn terms<'a>(
    fixed: &'a [(Rows, Vec<f64>, Vec<f64>)],
    samples: Block<'a>,
    (w, h): (&'a [f64], &'a [f64]),
) -> Vec<Term<'a>> {
    let mut terms: Vec<Term> = fixed.iter().map(|(rows, w, c)| Term { block: Block::Rows(rows), w, c }).collect();
    terms.push(Term { block: samples, w, c: h });
    terms
}

/// Per sample of `samples`, the lowest and the highest terrain across its way: its height `h` and the known
/// terrain at its two `edges`.
fn across(
    samples: &[usize],
    h: &[f64],
    edges: impl Fn(usize) -> [[f64; 2]; 2],
    terrain: &dyn Terrain,
) -> Vec<[f64; 2]> {
    let mut out = Vec::with_capacity(samples.len());
    for chunk in samples.chunks(1 << 16) {
        let points: Vec<[f64; 2]> = chunk.iter().flat_map(|&i| edges(i)).collect();
        let heights = terrain.heights(&points);
        out.extend(chunk.iter().zip(heights.chunks(2)).map(|(&i, pair)| {
            pair.iter().filter(|z| z.is_finite()).fold([h[i], h[i]], |[lo, hi], &z| [lo.min(z), hi.max(z)])
        }));
    }
    out
}

/// Rows of their weights against 0.
fn level(rows: Rows, w: Vec<f64>) -> (Rows, Vec<f64>, Vec<f64>) {
    let c = vec![0.0; rows.len()];
    (rows, w, c)
}

/// Rows of one weight against their values.
fn held_at(rows: Rows, w: f64, c: Vec<f64>) -> (Rows, Vec<f64>, Vec<f64>) {
    (rows, vec![w; c.len()], c)
}

/// Per way, whether it is a culvert: a bridge shorter than CULVERT_M, with the deck no more than
/// CULVERT_RISE_M above the terrain under it.
fn culverts(net: &Network, z: &[f64], seg: &[usize], t: &[f64], h: &[f64], finite: &[bool]) -> Vec<bool> {
    let ways = net.free.len();
    let mut way_length = vec![0.0; ways];
    for (s, &w) in net.segment_way.iter().enumerate() {
        way_length[w] += net.length[s];
    }
    let short: Vec<bool> = (0..ways).map(|w| net.free[w] && !net.tunnel[w] && way_length[w] < CULVERT_M).collect();
    let mut rise = vec![f64::NEG_INFINITY; ways];
    for i in 0..seg.len() {
        let w = net.segment_way[seg[i]];
        if short[w] && finite[i] {
            let deck = z[net.a[seg[i]]] * (1.0 - t[i]) + z[net.b[seg[i]]] * t[i];
            rise[w] = rise[w].max(deck - h[i]);
        }
    }
    (0..ways).map(|w| short[w] && rise[w] > f64::NEG_INFINITY && rise[w] <= CULVERT_RISE_M).collect()
}
