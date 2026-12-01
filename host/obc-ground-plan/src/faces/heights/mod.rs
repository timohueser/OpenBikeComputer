//! The heights of the one road model: one point function over a cell's records, for the near mesh's
//! vertices and the far stamp's texels (the viewer's `terrain/heights.wgsl`, a port line for line).
//!
//! Per point, each line near it gives its own surface (its curve's height on the mitre-quad frame plus
//! bank times the metres across), its distance past its core and a presence that falls from 1 at the
//! core's edge to 0 at its feather. The paved field is a normalized painter of these surfaces in which
//! each pair of records blends as far as they agree: inside the core of the first record present it is
//! that record's surface exactly; a compatible lesser record ramps to it; an incompatible one keeps its
//! own surface and meets it in a step on the greater record's core edge. Slopes start from the face
//! plan's paved outline, at the paved field's height there (the records' outline edges): per host line
//! a fill and a cut over its edges, released at the reach, and a smooth `min(cut, max(T, fill))`, where
//! a line's cut rises to the bank of the other lines' fills (`slope`), so one wall stands at the lower
//! line's edge. The ground (the terrain and the slopes) stays under every deck's ceiling (`ceiling`).

pub mod check;
pub(crate) mod kerb;
#[cfg(test)]
mod tests;

use super::deck::WALL_M;
use super::records::{
    blend_edge, edge_ends, edge_line, junction, label as label_words, skip_item, BAND, BINS, BIN_UNITS, CAND, CEILING,
    DECK, DISC, EDGE, FILL, GRADE_STEPS, HEAD, HEADER, JR, JR_ARM, LABEL, LEG_SHIFT, LEVEL, LINE, MARGIN_M, RAIL,
    SAMPLE, STOREY, TURN_STEPS, WALL, WATER,
};
use super::Surface;
use crate::frame::{metres_per_unit_at, CELL_UNITS};

/// Whether the storey under the ground is built (the feature `bores`).
const BORES: bool = crate::graph::BORES;

/// What kind of rule gave a height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Terrain,
    Slope,
    Paved,
}

/// The rule of a step between the two sides of a face edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    None,
    /// A slope side whose cone found no room: the wall of its shift at the paved outline.
    NoRoom,
    /// A slope side that another line's cone holds, against a paved side: the bank of a higher line
    /// at the edge of a lower one (the bank budget), or a cut.
    Held,
    /// Two paved sides whose hosts do not agree: by their records' heights, or of the two kinds (water and a way).
    Unrelated,
    /// The end line of a line at a level change to a tunnel or a gallery.
    StructureEnd,
    /// Line water's end at a culvert's zone (`faces::culverts`), which takes no cone from it: the mouth.
    Mouth,
    /// Line water's end at a water area, which takes no cone from it (`faces::in_areas`): the step to the area's
    /// ground, the terrain.
    Area,
    /// The end face of a deck end: a step on the end line of a line's `DECK` end, or one whose lower side a
    /// deck's ceiling holds.
    EndFace,
    /// A step that another line's cone holds (as `Held`) higher than the paved side's wall cap: a fault
    /// (`check::held_over_cap`).
    HeldOverCap,
    /// A sidewalk's kerb: the sidewalk stands higher than a carriageway, a shoulder or a rail bed beside it (its size is
    /// the check's, `check::kerb_steps`), or higher than the ground by at most the kerb's rise: a kerb's end.
    Kerb,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Height {
    pub h: f64,
    pub kind: Kind,
    /// The host line of a paved point, the line whose cone holds a slope point, else `u32::MAX`.
    pub owner: u32,
    /// The rule of the step at a face edge (`height_at_sides`), when the step has that rule's size.
    pub step: Step,
}

/// The rule values of heights: the block `heights` of `plan.json`. A cell's records carry them
/// (`RULES` words after the head), so the crate and the viewer read the same values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeightRules {
    /// The least feather of a line: its presence falls from 1 at its core's edge to 0 a feather on.
    pub feather_min_m: f64,
    /// Two lines blend up to half of `dz_wall` and step from it: the lesser line's return grade times
    /// the greater line's feather over this.
    pub blend_steep: f64,
    /// A line's surface weighs its healthy quads by their metres across past the least, to 0 at this.
    pub leg_reach_m: f64,
    /// Frame health: none within the margin of the mitre crossing, full the width farther. The frame's
    /// least radius is the half-width plus both, so the whole carriageway has full health.
    pub health_margin_m: f64,
    pub health_width_m: f64,
    /// The frame's mitres turn toward the least radius by at most this angle from either chord
    /// (degrees): a mitre off its chords twists the road across by the grade times its tangent.
    pub frame_tilt_deg: f64,
    /// The slope's foot at the outline is rounded over this.
    pub round_m: f64,
    /// A cone lets go over this share of its reach, and halfway through it has moved `fade_gap_m`.
    pub fade_share: f64,
    pub fade_gap_m: f64,
    /// The toe and crest round: its width in height grows at `toe_per_m` from the outline up to
    /// `toe_max_m`, and spans about `toe_span_m` whatever the grade gap (at least `toe_gap_min`).
    pub toe_per_m: f64,
    pub toe_max_m: f64,
    pub toe_span_m: f64,
    pub toe_gap_min: f64,
    /// A fan's relation of its arms, and a third line's relation of two lines that meet it, fade over
    /// this before the feather.
    pub via_fade_m: f64,
    /// Within this of the slope band's outer edge the slope fades into the terrain.
    pub band_fade_m: f64,
    /// The greatest half-width of the band about a mitre line over which neighbour quads blend.
    pub mitre_band_m: f64,
    /// The width (metres of height) of the smooth maximum of the fills (the bank budget and the fill
    /// envelope) and of the cut's rise to the budget, which grows to it from 0 at the outline as the
    /// toe round: two cones of two lines meet in a round, not a crease.
    pub budget_round_m: f64,
    /// The highest wall of a wall class at its edge: where a higher line's bank asks for more, the cut
    /// rises past the wall's top at its steepest.
    pub wall_max_m: f64,
    /// The steepest slope (rise per metre) that a cone takes by its class or its budget; only a need
    /// past the highest wall steepens a face more, as far as it asks.
    pub face_max: f64,
    /// A step over this between the two sides of a face edge needs a rule.
    pub step_m: f64,
    /// A blend face fades to the faces beyond its edges over this (at most `MARGIN_M`, up to
    /// which the records give the distance to its edges).
    pub region_fade_m: f64,
    /// The ground under a deck stays this far under its underside (`ceiling`).
    pub ceiling_gap_m: f64,
    /// A deck's ceiling lets go over the cones' `fade_share` of this, past its stroke, and is gone from it.
    pub ceiling_release_m: f64,
    pub legs: Legs,
}

/// Two legs of one way at different heights: one line surface over both, blended in a ramp of
/// `leg_reach_m`, or the nearer leg alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Legs {
    Ramp,
    Wall,
}

/// The number fields of `HeightRules` in the order of the block's words; then `legs` (0 ramp, 1 wall).
pub const RULE_FIELDS: [&str; 23] = [
    "feather_min_m",
    "blend_steep",
    "leg_reach_m",
    "health_margin_m",
    "health_width_m",
    "frame_tilt_deg",
    "round_m",
    "fade_share",
    "fade_gap_m",
    "toe_per_m",
    "toe_max_m",
    "toe_span_m",
    "toe_gap_min",
    "via_fade_m",
    "band_fade_m",
    "mitre_band_m",
    "budget_round_m",
    "wall_max_m",
    "face_max",
    "step_m",
    "region_fade_m",
    "ceiling_gap_m",
    "ceiling_release_m",
];
pub const RULES: usize = RULE_FIELDS.len() + 1;

impl HeightRules {
    pub fn new(v: [f64; RULE_FIELDS.len()], legs: Legs) -> Self {
        let [feather_min_m, blend_steep, leg_reach_m, health_margin_m, health_width_m, frame_tilt_deg, round_m, fade_share, fade_gap_m, toe_per_m, toe_max_m, toe_span_m, toe_gap_min, via_fade_m, band_fade_m, mitre_band_m, budget_round_m, wall_max_m, face_max, step_m, region_fade_m, ceiling_gap_m, ceiling_release_m] =
            v;
        HeightRules {
            feather_min_m,
            blend_steep,
            leg_reach_m,
            health_margin_m,
            health_width_m,
            frame_tilt_deg,
            round_m,
            fade_share,
            fade_gap_m,
            toe_per_m,
            toe_max_m,
            toe_span_m,
            toe_gap_min,
            via_fade_m,
            band_fade_m,
            mitre_band_m,
            budget_round_m,
            wall_max_m,
            face_max,
            step_m,
            region_fade_m,
            ceiling_gap_m,
            ceiling_release_m,
            legs,
        }
    }

    fn values(&self) -> [f64; RULE_FIELDS.len()] {
        [
            self.feather_min_m,
            self.blend_steep,
            self.leg_reach_m,
            self.health_margin_m,
            self.health_width_m,
            self.frame_tilt_deg,
            self.round_m,
            self.fade_share,
            self.fade_gap_m,
            self.toe_per_m,
            self.toe_max_m,
            self.toe_span_m,
            self.toe_gap_min,
            self.via_fade_m,
            self.band_fade_m,
            self.mitre_band_m,
            self.budget_round_m,
            self.wall_max_m,
            self.face_max,
            self.step_m,
            self.region_fade_m,
            self.ceiling_gap_m,
            self.ceiling_release_m,
        ]
    }

    /// The block's words of the rules: f32 values, then the legs rule.
    pub fn words(&self) -> [u32; RULES] {
        let mut w = [0; RULES];
        for (k, v) in self.values().into_iter().enumerate() {
            w[k] = (v as f32).to_bits();
        }
        w[RULES - 1] = u32::from(self.legs == Legs::Wall);
        w
    }

    /// The rules that a block carries.
    pub(crate) fn of(words: &[u32]) -> Self {
        let w = &words[HEAD..][..RULES];
        HeightRules::new(std::array::from_fn(|k| f32w(w[k])), if w[RULES - 1] == 1 { Legs::Wall } else { Legs::Ramp })
    }
}

/// The most lines that heights keeps at one point, and the most quads of one line; the GPU port
/// holds the same. The fixture check `slots_full` shows that no point passes them.
pub const SLOTS: usize = 10;
pub const QUADS: usize = 4;

fn smoothstep(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// 1 at 0, 0 at 1 and past it, with zero slope at both ends.
fn phi(x: f64) -> f64 {
    1.0 - smoothstep(x)
}

/// The width of the toe's smooth min/max at d metres past the outline: slope `toe_per_m` at 0, level
/// at `most` (`toe_max_m` or less) from twice the distance where the slope would reach it, with no kink
/// (a kink of the width is a crease of the ground along the whole slope).
fn toe_width(d: f64, most: f64, p: &HeightRules) -> f64 {
    let most = most.min(p.toe_max_m);
    let x = (p.toe_per_m * d / (2.0 * most)).min(1.0);
    most * (1.0 - (1.0 - x) * (1.0 - x))
}

/// The lesser of two widths with no kink where they cross: (a⁻⁴ + b⁻⁴)^(-1/4), between 0.84 and 1
/// times the hard min; the hard min where either is 0 or less.
fn soft_min(a: f64, b: f64) -> f64 {
    let (lo, hi) = (a.min(b), a.max(b));
    if lo <= 0.0 {
        return lo;
    }
    let r = lo / hi;
    lo / (1.0 + r * r * r * r).sqrt().sqrt()
}

fn smin(a: f64, b: f64, k: f64) -> f64 {
    if k <= 0.0 {
        return a.min(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.min(b) - h * h * k / 4.0
}

fn smax(a: f64, b: f64, k: f64) -> f64 {
    -smin(-a, -b, k)
}

/// The soft greatest of the fills `at[j].0` over `js`, and the greatest one's index: the mean of the two
/// greatest, the second weighted by (1 − gap / k)² where positive, with k growing from 0 at the
/// greatest one's outline (as the toe round). It never rises above the greatest (a smooth maximum lifts
/// a tie by k / 4) and is exact at the greatest one's edge, so the ground starts there. It sinks the
/// greatest by at most 0.106 k, at a gap of 0.4 k. Where the two change places they tie, and a tie's
/// mean is its value whatever k, so the envelope has no jump; with a third fill it would have one.
fn soft_top(
    at: &[(f64, f64, f64, f64)],
    js: impl Iterator<Item = usize> + Clone,
    p: &HeightRules,
) -> (f64, Option<usize>) {
    let Some(top) = js.clone().max_by(|&a, &c| at[a].0.total_cmp(&at[c].0).then(c.cmp(&a))) else {
        return (f64::NEG_INFINITY, None);
    };
    let second = js.filter(|&j| j != top).map(|j| at[j].0).fold(f64::NEG_INFINITY, f64::max);
    let (v, k) = (at[top].0, toe_width(at[top].3, p.budget_round_m, p));
    if k <= 0.0 || !second.is_finite() || !v.is_finite() {
        return (v, Some(top));
    }
    let x = (1.0 - (v - second) / k).max(0.0);
    ((v + x * x * second) / (1.0 + x * x), Some(top))
}

fn f32w(w: u32) -> f64 {
    f64::from(f32::from_bits(w))
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn norm(a: [f64; 2]) -> f64 {
    dot(a, a).sqrt()
}

/// The distance from q to the point at share f of segment a, a + ab: q − a first, which is exact, so
/// two cells give the same bits.
fn off_foot(q: [f64; 2], a: [f64; 2], ab: [f64; 2], f: f64) -> f64 {
    norm([q[0] - a[0] - f * ab[0], q[1] - a[1] - f * ab[1]])
}

/// The frame's units across at q in the quad of segment a, a + ab with the mitres ta and tb, at its
/// share t (signed, + left): from the chord's line along q's line of equal t, which is normal to the
/// mitres' mean at t. So on a mitre line it is the distance along it, the same in both quads.
fn across(q: [f64; 2], a: [f64; 2], ab: [f64; 2], ta: [f64; 2], tb: [f64; 2], t: f64) -> f64 {
    let m = unit([ta[0] + t * (tb[0] - ta[0]), ta[1] + t * (tb[1] - ta[1])]);
    let v = sub(q, a);
    let along = dot(ab, m);
    let f = if along != 0.0 { dot(v, m) / along } else { 0.0 };
    -cross(m, [v[0] - f * ab[0], v[1] - f * ab[1]])
}

/// The distance from q to the segment a, c: q − a first, so two cells give the same bits.
fn to_segment(q: [f64; 2], a: [f64; 2], c: [f64; 2]) -> f64 {
    let ab = sub(c, a);
    let l2 = dot(ab, ab);
    let f = if l2 > 0.0 { (dot(sub(q, a), ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
    off_foot(q, a, ab, f)
}

fn unit(a: [f64; 2]) -> [f64; 2] {
    let n = norm(a);
    if n > 0.0 {
        [a[0] / n, a[1] / n]
    } else {
        [1.0, 0.0]
    }
}

/// The block's words as heights reads them, at one point.
struct Block<'a> {
    w: &'a [u32],
    /// Metres per frame unit at the point: two cells that share it read the same scale.
    mpu: f64,
}

impl<'a> Block<'a> {
    fn at(w: &'a [u32], q: [f64; 2]) -> Self {
        Block { w, mpu: metres_per_unit_at(f64::from(w[10]) * CELL_UNITS as f64 + q[1]) }
    }
}

#[derive(Clone, Copy, Debug)]
struct Line {
    first: usize,
    count: usize,
    cut: f64,
    fill: f64,
    reach: f64,
    class: u32,
    /// Shoulder plus verge, metres.
    side: f64,
    ret: f64,
    /// The class's steepest fill and cut of the no-room rule (rise per metre).
    fill_max: f64,
    cut_max: f64,
    rail: bool,
    /// A class with a wall at its edge where a higher line's bank needs one (`leg_wall`).
    wall: bool,
    /// Line water: its records and a way's never meet in one painter.
    water: bool,
    /// Its fill cone starts this far over its edge and this far past it (metres): water's dyke.
    rise: f64,
    crest: f64,
    /// Whether the start and the end are a level change to a tunnel or a gallery, and to a deck.
    level: [bool; 2],
    deck: [bool; 2],
    /// A deck's ceiling line (`CEILING`): its `ret` holds its drop, and `flat` the unit normal of its stroke's
    /// flat end at its start and at its end, into the line (`pack2x16snorm`).
    ceiling: bool,
    flat: [u32; 2],
    /// The storey of a line over the ground (`STOREY`), else 0.
    storey: i8,
}

impl Line {
    /// The highest wall at this line's edge: `wall_max_m` for a wall class, none for another.
    fn wall_max(&self, p: &HeightRules) -> f64 {
        if self.wall {
            p.wall_max_m
        } else {
            0.0
        }
    }

    /// The slope of the highest cut toward a bank budget: the class's steepest cut, at most a rock face.
    fn steepest_cut(&self, p: &HeightRules) -> f64 {
        self.cut_max.max(self.cut).min(p.face_max)
    }
}

#[derive(Clone, Copy, Debug)]
struct Sample {
    p: [f64; 2],
    /// Half-width, metres.
    h: f64,
    z: f64,
    bank: f64,
    grade: f64,
}

impl Block<'_> {
    fn line(&self, l: usize) -> Line {
        let w = &self.w[self.w[6] as usize + LINE * l..][..LINE];
        Line {
            first: w[2] as usize,
            count: w[3] as usize,
            cut: f32w(w[4]),
            fill: f32w(w[5]),
            reach: f32w(w[6]),
            class: w[7],
            side: f32w(w[8]) + f32w(w[9]),
            ret: f32w(w[10]),
            fill_max: f32w(w[14]),
            cut_max: f32w(w[15]),
            rail: w[1] & RAIL != 0,
            wall: w[1] & WALL != 0,
            water: w[1] & WATER != 0,
            rise: f32w(w[16]),
            crest: f32w(w[17]),
            level: [w[12] == LEVEL, w[13] == LEVEL],
            deck: [w[12] == DECK, w[13] == DECK],
            ceiling: w[1] & CEILING != 0,
            flat: [w[4], w[5]],
            storey: if w[1] & STOREY != 0 { (w[1] >> LEG_SHIFT) as i8 } else { 0 },
        }
    }

    /// The way of line l.
    fn way(&self, l: u32) -> u32 {
        self.w[self.w[6] as usize + LINE * l as usize]
    }

    /// Whether line l is water; false for none (`u32::MAX`).
    fn water(&self, l: u32) -> bool {
        l != u32::MAX && self.w[self.w[6] as usize + LINE * l as usize + 1] & WATER != 0
    }

    /// Metres of q past end e (0 the start, 1 the end) of the line along its mitre there: negative before it.
    fn past_end(&self, ln: &Line, e: usize, q: [f64; 2]) -> f64 {
        let i = if e == 0 { 0 } else { ln.count - 1 };
        let along = dot(sub(q, self.position(ln, i)), self.mitre(ln, i)) * self.mpu;
        if e == 0 {
            -along
        } else {
            along
        }
    }

    fn sample(&self, ln: &Line, i: usize) -> Sample {
        let w = &self.w[self.w[7] as usize + SAMPLE * (ln.first + i)..][..SAMPLE];
        Sample {
            p: [f64::from(w[0] as i32), f64::from(w[1] as i32)],
            h: f32w(w[2]) * self.mpu,
            z: f32w(w[5]),
            bank: f32w(w[6]),
            grade: f32w(w[7]),
        }
    }

    /// The metres along the way of sample i.
    fn along(&self, ln: &Line, i: usize) -> f64 {
        f32w(self.w[self.w[7] as usize + SAMPLE * (ln.first + i) + 3])
    }

    fn position(&self, ln: &Line, i: usize) -> [f64; 2] {
        let at = self.w[7] as usize + SAMPLE * (ln.first + i);
        [f64::from(self.w[at] as i32), f64::from(self.w[at + 1] as i32)]
    }

    /// The glob order of sample i.
    fn glob(&self, ln: &Line, i: usize) -> u32 {
        self.w[self.w[7] as usize + SAMPLE * (ln.first + i) + 4]
    }

    /// Half-width at sample i, metres.
    fn half(&self, ln: &Line, i: usize) -> f64 {
        f32w(self.w[self.w[7] as usize + SAMPLE * (ln.first + i) + 2]) * self.mpu
    }

    /// The mitre direction at sample i (unit): the bisector of its two chords.
    fn mitre(&self, ln: &Line, i: usize) -> [f64; 2] {
        let w = &self.w[self.w[7] as usize + SAMPLE * (ln.first + i) + 8..][..2];
        [f32w(w[0]), f32w(w[1])]
    }

    /// The health radius on a side (+1 left, −1 right) at sample i, frame units.
    fn rho(&self, ln: &Line, i: usize, side: f64) -> f64 {
        f32w(self.w[self.w[7] as usize + SAMPLE * (ln.first + i) + if side > 0.0 { 10 } else { 11 }])
    }
}

fn hermite(z0: f64, z1: f64, m0: f64, m1: f64, t: f64) -> f64 {
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * z0 + (t3 - 2.0 * t2 + t) * m0 + (-2.0 * t3 + 3.0 * t2) * z1 + (t3 - t2) * m1
}

/// A line's surface at a point, from one of its segments.
#[derive(Clone, Copy, Debug)]
struct Frame {
    /// Its own height there (metres).
    z: f64,
    /// Metres across (signed, + left).
    delta: f64,
    /// Frame health in [0, 1].
    nu: f64,
}

/// The frame's health toward one side's health radius `r`, at `seg` metres across toward that side
/// (negative on the other side): 0 within the margin of the crossing, 1 from the width farther. The
/// product of both sides' health is continuous across the centre line.
fn health(r: f64, seg: f64, p: &HeightRules) -> f64 {
    smoothstep((r - seg - p.health_margin_m) / p.health_width_m)
}

/// Segment i of a line at q, with its two samples read: in its mitre quad, or past the line's first or
/// last sample along the end chord with the end grade. None where the quad does not hold q.
#[allow(clippy::too_many_arguments)]
fn segment_of(b: &Block, ln: &Line, i: usize, sa: &Sample, sb: &Sample, q: [f64; 2], p: &HeightRules) -> Option<Frame> {
    let (ta, tb) = (b.mitre(ln, i), b.mitre(ln, i + 1));
    let da = dot(sub(q, sa.p), ta);
    let db = dot(sub(sb.p, q), tb);
    let (first, last) = (i == 0, i + 2 == ln.count);
    let ab = sub(sb.p, sa.p);
    let len = norm(ab);
    if len <= 0.0 {
        return None;
    }
    let u = [ab[0] / len, ab[1] / len];
    // Positive on the left of the direction: the frame's y points south.
    let lateral = -cross(u, sub(q, sa.p)) * b.mpu;
    let len_m = len * b.mpu;
    let (t, z, delta, nu);
    if da >= 0.0 && db >= 0.0 {
        t = if da + db > 0.0 { da / (da + db) } else { 0.5 };
        z = hermite(sa.z, sb.z, sa.grade * len_m, sb.grade * len_m, t);
        // The frame's metres across: both quads give them on their mitre line.
        delta = across(q, sa.p, ab, ta, tb, t) * b.mpu;
        // Interpolated as a curvature, so a straight neighbour (no crossing) does not swamp it.
        let r = |side: f64| b.mpu / ((1.0 - t) / b.rho(ln, i, side) + t / b.rho(ln, i + 1, side));
        nu = health(r(1.0), delta, p) * health(r(-1.0), -delta, p);
    } else if first && da < 0.0 && db >= 0.0 {
        let past = -dot(sub(q, sa.p), u) * b.mpu;
        t = 0.0;
        z = sa.z - sa.grade * past;
        delta = lateral;
        // The end vertex's health, as the first quad has it on the end's mitre line.
        nu = health(b.rho(ln, i, 1.0) * b.mpu, delta, p) * health(b.rho(ln, i, -1.0) * b.mpu, -delta, p);
    } else if last && db < 0.0 && da >= 0.0 {
        let past = dot(sub(q, sb.p), u) * b.mpu;
        t = 1.0;
        z = sb.z + sb.grade * past;
        delta = lateral;
        nu = health(b.rho(ln, i + 1, 1.0) * b.mpu, delta, p) * health(b.rho(ln, i + 1, -1.0) * b.mpu, -delta, p);
    } else {
        return None;
    }
    let bank = sa.bank + t * (sb.bank - sa.bank);
    // The bank tilts about the frame's metres across, which agree on the mitre line with the
    // neighbour's and go on smoothly past the quad (past an end, the end chord's distance).
    let mut z = z + bank * delta;
    if da >= 0.0 && db >= 0.0 {
        // Neighbour quads agree in value on their mitre line, not in slope: each blends with the
        // neighbour's surface carried on past that line, over a band (`mitre_band`).
        let own = (da + db) * b.mpu;
        for (x, has, j) in [(da * b.mpu, i > 0, i.wrapping_sub(1)), (db * b.mpu, i + 2 < ln.count, i + 1)] {
            if has && x < p.mitre_band_m.min(own / 2.0) {
                if let Some((zn, other)) = surface(b, ln, j, q) {
                    z = mitre_band(z, zn, x, own, other, p);
                }
            }
        }
    }
    Some(Frame { z, delta, nu })
}

/// A quad's own surface `z` at x metres from its mitre line, blended with the neighbour's surface `zn`
/// carried on past it: half each on the line, its own alone from the band's edge, with a C1 weight.
/// The two agree on the line, so the blend is C1 across it whatever the band's width on each side.
/// The band is narrower than half of either quad's length through q (`own`, `other`: da + db, metres),
/// so a quad's two bands never meet and the neighbour's surface is carried on past its line by less
/// than half its length.
fn mitre_band(z: f64, zn: f64, x: f64, own: f64, other: f64, p: &HeightRules) -> f64 {
    if other <= 0.0 {
        return z;
    }
    let w = 1.0 / (1.0 / p.mitre_band_m + 2.0 / own + 2.0 / other);
    let s = smoothstep((x / w + 1.0) / 2.0);
    s * z + (1.0 - s) * zn
}

/// Segment j's surface at q carried past its mitre quad (the quad's formula with t outside [0, 1]),
/// and its length through q (da + db, metres; None when not positive).
fn surface(b: &Block, ln: &Line, j: usize, q: [f64; 2]) -> Option<(f64, f64)> {
    let (sa, sb) = (b.sample(ln, j), b.sample(ln, j + 1));
    let da = dot(sub(q, sa.p), b.mitre(ln, j));
    let db = dot(sub(sb.p, q), b.mitre(ln, j + 1));
    let ab = sub(sb.p, sa.p);
    let len = norm(ab);
    if da + db <= 0.0 || len <= 0.0 {
        return None;
    }
    let t = da / (da + db);
    let len_m = len * b.mpu;
    let z = hermite(sa.z, sb.z, sa.grade * len_m, sb.grade * len_m, t);
    let n = across(q, sa.p, ab, b.mitre(ln, j), b.mitre(ln, j + 1), t) * b.mpu;
    Some((z + (sa.bank + t * (sb.bank - sa.bank)) * n, (da + db) * b.mpu))
}

/// The lines present at a point, and whether a cap of `SLOTS` lines or `QUADS` quads left some out.
struct Present {
    recs: Vec<Rec>,
    full: bool,
}

/// One line present at a point.
#[derive(Clone, Copy, Debug)]
struct Rec {
    line: u32,
    class: u32,
    /// The glob order of its first sample: the painter's order among equal classes. Two cells give two
    /// lines the same order, and it holds along the line.
    glob: u32,
    z: f64,
    /// Metres past its core, 0 inside.
    d: f64,
    feather: f64,
    ret: f64,
    rail: bool,
    water: bool,
    /// Per other record (by its index after sorting), how much a fan relates the two at q.
    rel: [f64; SLOTS],
}

/// The bin of q (closed cell square, as `find`): its header's word, or None outside the cell or for
/// an empty bin.
fn bin_head(w: &[u32], q: [f64; 2]) -> Option<usize> {
    let cell = CELL_UNITS as f64;
    if !(0.0..=cell).contains(&q[0]) || !(0.0..=cell).contains(&q[1]) {
        return None;
    }
    let bin = |v: f64| ((v / f64::from(BIN_UNITS)).floor() as i32).min(BINS - 1);
    let head = w[9] as usize + HEADER * (bin(q[1]) * BINS + bin(q[0])) as usize;
    (w[head] != 0).then_some(head)
}

/// The items that the paved field reads about a point: its height segments (`line | sample << 16`),
/// its discs (`candidate | disc << 16`) and its blend edges (by index). A bin's lists at a point of the
/// cell; the build's window bins at an outline end past it, which list the same items.
pub(crate) struct Items<'a> {
    pub segs: &'a [u32],
    pub discs: &'a [u32],
    pub blend: &'a [u32],
}

/// No items: a point outside the cell or in an empty bin.
const NO_ITEMS: Items<'static> = Items { segs: &[], discs: &[], blend: &[] };

/// The first word of the height segments of the bin at `head`.
fn heights_start(w: &[u32], head: usize) -> usize {
    w[head] as usize + (w[head + 3] >> 16) as usize + (w[head + 1] & 0xffff) as usize
}

/// The items of q's bin.
fn bin_items<'a>(b: &Block<'a>, q: [f64; 2]) -> Option<Items<'a>> {
    let w = b.w;
    let head = bin_head(w, q)?;
    let at = heights_start(w, head);
    let (n_h, n_d, n_b) =
        ((w[head + 2] >> 16) as usize, (w[head + 2] & 0xffff) as usize, (w[head + 3] & 0xffff) as usize);
    Some(Items { segs: &w[at..at + n_h], discs: &w[at + n_h..at + n_h + n_d], blend: &w[at + n_h + n_d..][..n_b] })
}

/// The outline edges that q's bin lists, by host line: half words after their count, the first low. A
/// block with no outline edges (the far level) lists none.
fn outline_items<'a>(b: &Block<'a>, q: [f64; 2]) -> impl Iterator<Item = u32> + 'a {
    let w = b.w;
    let (at, n) = match bin_head(w, q).filter(|_| w[14] < w[9]) {
        Some(head) => {
            let at = heights_start(w, head) + (w[head + 2] >> 16) as usize + (w[head + 2] & 0xffff) as usize;
            let at = at + (w[head + 3] & 0xffff) as usize;
            (at, (w[at] & 0xffff) as usize)
        }
        None => (0, 0),
    };
    (1..=n).map(move |k| w[at + k / 2] >> (16 * (k % 2)) & 0xffff)
}

/// Metres from q to the outer edge of the slope band (the band layer with surface slope), from the
/// edges of q's bin (those that meet the bin grown by `MARGIN_M`): exact within it, else at least it.
fn slope_edge(b: &Block, q: [f64; 2]) -> f64 {
    let w = b.w;
    let Some(head) = bin_head(w, q) else { return f64::INFINITY };
    let mut at = w[head] as usize;
    let mut best = f64::INFINITY;
    for _ in 0..(w[head + 1] >> 16) {
        let next = skip_item(w, at);
        let cand = &w[w[4] as usize + CAND * (w[at] & 0xffff) as usize..][..CAND];
        let slope = cand[0] == BAND
            && cand[3] != u32::MAX
            && w[w[5] as usize + LABEL * cand[3] as usize] & 0xff == Surface::Slope as u32;
        if slope {
            let mut run = at + 2;
            for _ in 0..w[at + 1] {
                let n = w[run] as usize;
                let v = |k: usize| [f64::from(w[run + 1 + 2 * k] as i32), f64::from(w[run + 2 + 2 * k] as i32)];
                for k in 0..n.saturating_sub(1) {
                    best = best.min(to_segment(q, v(k), v(k + 1)));
                }
                run += 1 + 2 * n;
            }
        }
        at = next;
    }
    best * b.mpu
}

/// The lines present at q (from `items`): per line, its surface from the quads that hold q with some
/// health, kept while its core lies within its feather or its reach. `keep`: the material lines of the
/// labels asked for, never skipped as absent: a face's host is its material line wherever the face lies.
/// The lines are those of the first kept line's storey: storey 0's come first and end at the first ceiling
/// line; a storey over the ground reads only its own, which come last.
fn present(b: &Block, q: [f64; 2], p: &HeightRules, keep: [u32; 2], items: &Items) -> Present {
    let storey = if keep[0] == u32::MAX { 0 } else { b.line(keep[0] as usize).storey };
    let (hs, ds) = (items.segs, items.discs);
    let (nh, nd) = (hs.len(), ds.len());
    let mut out: Vec<Rec> = Vec::with_capacity(SLOTS);
    let mut full = false;
    let mut k = 0;
    while k < nh {
        let l = (hs[k] & 0xffff) as usize;
        let ln = b.line(l);
        // The ceiling lines and the storeys over the ground come last: no line of storey 0 follows.
        if storey == 0 && (ln.ceiling || ln.storey != 0) {
            break;
        }
        if ln.storey != storey {
            k += 1;
            continue;
        }
        // A line whose core lies a feather or more from q is not present: skip it before its frames.
        // Every listed segment by its nearest point: the least metres to the core and to the centre.
        let feather = ln.reach.max(p.feather_min_m);
        let kept = keep.contains(&(l as u32));
        let mut end = k;
        let (mut near, mut least) = (f64::INFINITY, f64::INFINITY);
        while end < nh && (hs[end] & 0xffff) as usize == l {
            let i = (hs[end] >> 16) as usize;
            end += 1;
            let (pa, pb) = (b.position(&ln, i), b.position(&ln, i + 1));
            let ab = sub(pb, pa);
            let l2 = dot(ab, ab);
            let f = if l2 > 0.0 { (dot(sub(q, pa), ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let (ha, hb) = (b.half(&ln, i), b.half(&ln, i + 1));
            let dist = off_foot(q, pa, ab, f) * b.mpu;
            near = near.min(dist - (ha + f * (hb - ha)) - ln.side);
            least = least.min(dist);
        }
        // A forecourt's line (rank 0) ends square on its start, feather included: behind that line only a face that it
        // hosts reads it, whatever its width. The cones of its paved outline still rise from its front into the hill
        // behind, as at any way's end (`groups`).
        let behind = ln.class == 0 && b.past_end(&ln, 0, q) > 0.0;
        if (near >= feather || behind) && !kept {
            k = end;
            continue;
        }
        let mut quads = [(0.0, 0.0); QUADS];
        let mut deltas = [0.0; QUADS];
        let mut nq = 0;
        // The least frame metres across of the line's healthy quads so far.
        let mut across = f64::INFINITY;
        // The fallback surface where no healthy quad is near: a soft nearest of the segments'
        // surfaces at their nearest points.
        let (mut fb_w, mut fb_z) = (0.0, 0.0);
        while k < end {
            let i = (hs[k] >> 16) as usize;
            k += 1;
            let (sa, sb) = (b.sample(&ln, i), b.sample(&ln, i + 1));
            // The quads that can weigh, in the order of the line's samples: the same in every cell.
            let f = segment_of(b, &ln, i, &sa, &sb, q, p);
            // The legs' reach counts from the nearest quad that holds q, healthy or not.
            across = f.map_or(across, |f| across.min(f.delta.abs()));
            if let Some(f) = f.filter(|f| f.nu > 0.0) {
                if f.delta.abs() - across < p.leg_reach_m {
                    if nq == QUADS {
                        // The quads that a nearer one put past the leg's reach weigh 0: they go.
                        let mut kept = 0;
                        for j in 0..nq {
                            if deltas[j] - across < p.leg_reach_m {
                                (quads[kept], deltas[kept]) = (quads[j], deltas[j]);
                                kept += 1;
                            }
                        }
                        nq = kept;
                    }
                    if nq == QUADS {
                        full = true;
                        crate::probe::hit(crate::probe::Cap::Quads);
                    } else {
                        quads[nq] = (f.z, f.nu);
                        deltas[nq] = f.delta.abs();
                        nq += 1;
                    }
                }
            }
            let ab = sub(sb.p, sa.p);
            let l2 = dot(ab, ab);
            let f = if l2 > 0.0 { (dot(sub(q, sa.p), ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
            let dist = off_foot(q, sa.p, ab, f) * b.mpu;
            // Support within the segment's own band (its half-width, side and reach): every bin
            // that q can lie in lists it.
            let support = (sa.h + f * (sb.h - sa.h)) + ln.side + ln.reach;
            let psi = phi((dist - least) / p.leg_reach_m) * phi(dist / support);
            if psi <= 0.0 {
                continue;
            }
            let len_m = l2.sqrt() * b.mpu;
            let side = if cross(ab, sub(q, sa.p)) <= 0.0 { 1.0 } else { -1.0 };
            let z = hermite(sa.z, sb.z, sa.grade * len_m, sb.grade * len_m, f)
                + (sa.bank + f * (sb.bank - sa.bank)) * side * dist;
            fb_w += psi;
            fb_z += psi * z;
        }
        // The distance past the core is the plain one to the nearest segment: 0 exactly inside.
        let core_d = near.max(0.0);
        if (core_d >= feather.max(ln.reach) && !kept) || (nq == 0 && fb_w <= 0.0) {
            continue;
        }
        // The line's surface: each healthy quad weighs its health times φ of its metres across past
        // the least over `leg_reach_m`, so a far leg weighs nothing (or, by `legs`, the nearest quad
        // alone); the fallback takes the rest of 1.
        let (mut sa_w, mut z) = (0.0, 0.0);
        let jn = (0..nq).min_by(|&a, &c| deltas[a].total_cmp(&deltas[c])).unwrap_or(0);
        for j in 0..nq {
            let a = match p.legs {
                Legs::Ramp => quads[j].1 * phi((deltas[j] - across) / p.leg_reach_m),
                Legs::Wall if j == jn => quads[j].1,
                Legs::Wall => 0.0,
            };
            sa_w += a;
            z += a * quads[j].0;
        }
        let fb = (1.0 - sa_w).max(0.0);
        let zf = if fb_w > 0.0 { fb_z / fb_w } else { 0.0 };
        out.push(Rec {
            line: l as u32,
            class: ln.class,
            glob: b.glob(&ln, 0),
            z: (z + fb * zf) / (sa_w + fb),
            d: core_d,
            feather,
            ret: ln.ret,
            rail: ln.rail,
            water: ln.water,
            rel: [0.0; SLOTS],
        });
    }
    // The order of the painter: class rank (rails first), then the global key. Past `SLOTS` records
    // the last by it go, but never the labels' material lines.
    out.sort_by_key(|r| (r.class, r.glob, r.line));
    if out.len() > SLOTS {
        full = true;
        crate::probe::hit(crate::probe::Cap::Slots);
    }
    while out.len() > SLOTS {
        let Some(k) = out.iter().rposition(|r| !keep.contains(&r.line)) else { break };
        out.remove(k);
    }
    // A point's fan relates its two arms' ways near it, past its pair's corner round; a round of the paved
    // outline does not, as no graph point joins its ways, and two legs of one way relate by their heights only.
    let mut pairs: Vec<(u32, u32, f64)> = Vec::new();
    let extras = b.w[8] as usize;
    for &item in &ds[..nd] {
        let cand = &b.w[b.w[4] as usize + CAND * (item & 0xffff) as usize..][..CAND];
        let e = &b.w[extras + cand[5] as usize + DISC * (item >> 16) as usize..][..DISC];
        let c = [f64::from(e[5] as i32), f64::from(e[6] as i32)];
        let (l0, l1) = (e[3], e[4]);
        let past = norm(sub(q, c)) * b.mpu - f32w(e[7]) * b.mpu;
        if cand[0] != FILL && l0 != u32::MAX && l1 != u32::MAX && b.way(l0) != b.way(l1) {
            pairs.push((l0, l1, past));
        }
    }
    // A fan relates its two arms out to the greater feather past its circle. Two lines that each meet
    // a third at a corner near q are related through it as far as that third line's own feather
    // reaches past both corners: the arms of two junctions on a short link meet. Both fade over
    // `via_fade_m` before the feather.
    let n = out.len();
    let mut past = [[f64::INFINITY; SLOTS]; SLOTS];
    for &(l0, l1, d) in &pairs {
        let (Some(i), Some(j)) = (out.iter().position(|r| r.line == l0), out.iter().position(|r| r.line == l1)) else {
            continue;
        };
        past[i][j] = past[i][j].min(d);
        past[j][i] = past[i][j];
    }
    for i in 0..n {
        for j in 0..n {
            if i == j {
                continue;
            }
            let fade = |past: f64, feather: f64| phi((past - feather + p.via_fade_m) / p.via_fade_m);
            let mut w = fade(past[i][j], out[i].feather.max(out[j].feather));
            // Through a third line only as far as it is present: it leaves the records a feather
            // from its core, so the relation goes with its presence.
            for (k, via) in out.iter().enumerate() {
                if k != i && k != j {
                    w = w.max(fade(past[i][k].max(past[k][j]), via.feather) * fade(via.d, via.feather));
                }
            }
            out[i].rel[j] = w;
        }
    }
    Present { recs: out, full }
}

/// The paved field for host o (an index into `recs`).
fn paved(recs: &[Rec], o: usize, p: &HeightRules) -> f64 {
    paved_as(recs, o, 0, recs[o].water, p)
}

/// The rise from which two lines step instead of blending: the one that the lesser line's return
/// grade `ret` climbs over the greater line's feather (metres) at the steepness `blend_steep`.
pub fn step_limit(ret: f64, feather: f64, p: &HeightRules) -> f64 {
    ret * feather / p.blend_steep
}

/// The agreement of records i and j: a fan relates them, the face relates them as arms (a bit per
/// record in `arms`), or the rise between them is one that the lesser one's return grade climbs over
/// the greater one's feather. A return grade of 0 (water's) climbs no rise.
fn agree(recs: &[Rec], i: usize, j: usize, arms: u32, p: &HeightRules) -> f64 {
    let (upper, lower) = if i < j { (&recs[i], &recs[j]) } else { (&recs[j], &recs[i]) };
    let wall = step_limit(lower.ret, upper.feather, p);
    let ok = wall / 2.0;
    let dz = (recs[i].z - recs[j].z).abs();
    let face = f64::from(u8::from((arms >> i) & (arms >> j) & 1 != 0));
    let rise = if wall > 0.0 { phi((dz - ok) / (wall - ok)) } else { 0.0 };
    rise.max(recs[i].rel[j]).max(face)
}

/// The paved field for host o (`usize::MAX` for none: a blend face). Each other record weighs as far
/// as it agrees with the host, so a face takes no part of a way it disagrees with and two disagreeing
/// ways meet in a step where the host changes: on a face edge. `arms`: a bit per record that the face
/// relates to every other such record (a junction's arms in its region). The painter reads only the
/// records of its kind (`water`, the host's), as if no other were present: water meets a way only in
/// the slopes.
fn paved_as(recs: &[Rec], o: usize, arms: u32, water: bool, p: &HeightRules) -> f64 {
    let n = recs.len();
    let mut beta = [0.0; SLOTS];
    for (b, r) in beta.iter_mut().zip(recs) {
        *b = phi(r.d / r.feather);
    }
    let agree = |i: usize, j: usize| agree(recs, i, j, arms, p);
    // Among them, a greater record i rules a lesser j as far as it is present: fully inside its core,
    // so a host's core is exact, and by (1 − β) toward it, so the weight goes to 0 at that core's edge
    // with no step. The host is ruled only as far as they agree and keeps its share (1 − c) there:
    // disagreeing ways meet in a step where the host changes, on a face edge. A lesser record keeps a
    // greater one off its ground as far as they disagree, but the host is never kept off. A blend face's
    // arms are its hosts, and another record weighs as far as it agrees with an arm present: no line that the
    // face does not relate (another leg of an arm's way, a way beside it at another level) gives it its height, and
    // where two disagreeing lines' cores overlap the face keeps a height of its own.
    let (mut sw, mut swz) = (0.0, 0.0);
    let kind = |k: usize| recs[k].water == water;
    let arm = |k: usize| o >= n && arms >> k & 1 != 0;
    let related = |j: usize| (0..n).filter(|&k| arm(k)).map(|k| beta[k] * agree(k, j)).fold(0.0, f64::max);
    for j in (0..n).filter(|&j| kind(j)) {
        let host = j == o || arm(j);
        let mut w = match (host, o < n) {
            (false, true) => beta[j] * agree(o, j),
            (false, false) if arms != 0 => beta[j] * related(j),
            _ => beta[j],
        };
        for (i, &bi) in beta[..n].iter().enumerate().filter(|&(i, _)| kind(i)) {
            if i < j {
                w *= if host { 1.0 - bi * agree(i, j) } else { 1.0 - bi };
            } else if i > j && !host {
                // The host is never kept off, so its face always has a height of its own.
                w *= 1.0 - bi * (1.0 - agree(i, j));
            }
        }
        sw += w;
        swz += w * recs[j].z;
    }
    if sw > 0.0 {
        swz / sw
    } else if o < n {
        recs[o].z
    } else {
        // No host and every record ruled out: the nearest arm's own surface, else the nearest record's.
        let nearest = |of: &dyn Fn(usize) -> bool| {
            (0..n).filter(|&k| kind(k) && of(k)).min_by(|&a, &c| recs[a].d.total_cmp(&recs[c].d))
        };
        nearest(&arm).or_else(|| nearest(&|_| true)).map_or(f64::NAN, |k| recs[k].z)
    }
}

/// A cone's rise over metres d past the outline at slope s: rounded over the first `round_m`, so the
/// slope meets the paved field with no crease and a boundary a few centimetres off the true arc meets
/// it with no step.
fn cone(s: f64, d: f64, p: &HeightRules) -> f64 {
    let a = p.round_m;
    if d < a {
        s * d * d / (2.0 * a)
    } else {
        s * (d - a / 2.0)
    }
}

/// The metres past the outline where a cone of slope s rises by `rise` (the inverse of `cone`): where
/// a bank's cut reaches its rise on level ground, the bank top.
pub(crate) fn cone_reach(s: f64, rise: f64, p: &HeightRules) -> f64 {
    let a = p.round_m;
    if rise <= 0.0 {
        0.0
    } else if rise < s * a / 2.0 {
        (2.0 * a * rise / s).sqrt()
    } else {
        rise / s + a / 2.0
    }
}

/// The no-room rule of a cone of slope s from a point of the outline that stands `need` above (a fill) or
/// below (a cut) the plain terrain where the cone should meet it (NaN unknown): a cone that at its own
/// slope does not meet the terrain where it starts to let go steepens up to the greatest slope `max`; the
/// rest is a wall, up to `wall` high. Past that the face steepens on, as steep as the need asks: with no
/// cap, it meets a cliff inside the run and the release has nothing left to take. A cone that starts
/// `crest` metres past its edge has that much less run. The slope and the wall, both continuous in the
/// need, so a need that runs on continuously along the outline gives a slope and a wall top with no step.
fn fit(s: f64, max: f64, need: f64, wall: f64, p: &HeightRules, reach: f64, crest: f64) -> (f64, f64) {
    let run = (run(reach, p) - crest).max(1e-3);
    let (s, max) = (s.min(p.face_max), max.min(p.face_max));
    if need.is_nan() {
        return (s, 0.0);
    }
    let mut s = if need <= s * run { s } else { (need / run).min(max.max(s)) };
    if need - s * run > wall {
        s = (need - wall) / run;
    }
    (s, (need - s * run).clamp(0.0, wall))
}

/// A value of an outline edge's ends at share f of it: linear between them, so two edges that share an end
/// give it alike there; an unknown end (NaN) takes the other end's.
fn at_share(v: [f64; 2], f: f64) -> f64 {
    let [a, b] = match (v[0].is_nan(), v[1].is_nan()) {
        (true, false) => [v[1]; 2],
        (false, true) => [v[0]; 2],
        _ => v,
    };
    (1.0 - f) * a + f * b
}

/// The fill's need at share f of an outline edge: the paved height less the terrain where its cones let go.
fn need_at(e: &Edge, f: f64) -> f64 {
    at_share([e.h[0] - e.t[0], e.h[1] - e.t[1]], f)
}

/// The metres over which a cone from its round foot should meet the terrain: up to where it lets go.
fn run(reach: f64, p: &HeightRules) -> f64 {
    (reach * (1.0 - p.fade_share) - p.round_m / 2.0).max(1e-3)
}

/// The toe and crest round's width in height for a cone pair of slopes sf (fill) and sc (cut) over
/// terrain rising `grade` per metre outward: the smooth min/max is about 2 k / (grade gap) metres
/// wide, so k = gap × `toe_span_m` / 2 rounds it over `toe_span_m` whatever the gap.
fn span_k(sf: f64, sc: f64, grade: f64, p: &HeightRules) -> f64 {
    if grade.is_nan() {
        return f64::INFINITY;
    }
    let gap = (grade + sf).abs().min((sc - grade).abs()).max(p.toe_gap_min);
    0.5 * p.toe_span_m * gap
}

/// What gave a side its height: for a slope, the line whose cone or bank (in another line's budget)
/// holds it, whether two parts of that line hold each other there, and whether it stands on that wall
/// class's own wall, which a bank asks for and `wall_max_m` caps; for a paved side, its host line; for
/// a region, its arms (a bit per record).
#[derive(Clone, Copy, Debug)]
struct Cause {
    by: Option<u32>,
    arms: u32,
    parts: bool,
    wall: bool,
    /// A deck's ceiling holds the side (`ceiling`), or a bore's floor lifts it (`floor`).
    ceiling: bool,
    floor: bool,
}

const NO_CAUSE: Cause = Cause { by: None, arms: 0, parts: false, wall: false, ceiling: false, floor: false };

impl Cause {
    /// The records that host a paved side: its host, or a region's arms, which all host it.
    fn hosts<'a>(&'a self, recs: &'a [Rec]) -> impl Iterator<Item = usize> + 'a {
        (0..recs.len())
            .filter(move |&k| if self.arms != 0 { self.arms >> k & 1 != 0 } else { self.by == Some(recs[k].line) })
    }
}

/// How far a cone has let go at d metres from its edge, and by how much it has moved. Near the reach a
/// cone lets go: the fill sinks and the cut rises without bound, so at the reach the ground is the
/// terrain and a fading cut never digs into another way's fill.
fn release(d: f64, reach: f64, p: &HeightRules) -> (f64, f64) {
    let w = reach * p.fade_share;
    let fade = smoothstep((d - (reach - w)) / w);
    (fade, p.fade_gap_m * fade / (1.0 - fade).max(1e-6))
}

/// An edge of the paved outline (`records`): its ends with the paved face on the left, its host line,
/// the paved height at each end, the plain terrain where the cones from each end start to let go and the
/// terrain's grade outward there (NaN unknown), and the outline's turn at each end to the edge that goes on
/// from it (radians, positive toward the paved face; NaN where none goes on).
#[derive(Clone, Copy, Debug)]
struct Edge {
    a: [f64; 2],
    b: [f64; 2],
    line: u32,
    h: [f64; 2],
    t: [f64; 2],
    grade: [f64; 2],
    turn: [f64; 2],
}

impl Block<'_> {
    fn edge(&self, k: u32) -> Edge {
        let w = &self.w[self.w[14] as usize + EDGE * k as usize..][..EDGE];
        let (a, b) = edge_ends(w);
        let half = |g: u32, steps: f64| match g as u16 as i16 {
            i16::MIN => f64::NAN,
            g => f64::from(g) / steps,
        };
        let (grade, turn) = (|g: u32| half(g, GRADE_STEPS), |t: u32| half(t, TURN_STEPS) * std::f64::consts::PI);
        Edge {
            a: [f64::from(a[0]), f64::from(a[1])],
            b: [f64::from(b[0]), f64::from(b[1])],
            line: edge_line(w),
            h: [f32w(w[4]), f32w(w[5])],
            t: [f32w(w[6]), f32w(w[7])],
            grade: [grade(w[3] >> 16), grade(w[8])],
            turn: [turn(w[9]), turn(w[8] >> 16)],
        }
    }
}

/// Where q lies past an end of an outline edge, within the cone of that end: the end (0 a, 1 b) and the metres
/// to it. q lies `along` metres along the edge and `out` metres out from its line (negative into its paved
/// face); the edge is `len` metres long and turns by `turn` at its ends (`Edge::turn`). Past an end the outline
/// turns toward the paved face by t > 0 there, the end's cone covers the fan between the two edges' normals,
/// which the next edge's own cone covers too; where it turns the other way or goes on straight, the next edge
/// holds the ground; where no edge goes on, the cone covers all past the end.
fn fan(along: f64, out: f64, len: f64, turn: [f64; 2]) -> Option<(usize, f64)> {
    let (x, end) = if along > len {
        (along - len, 1)
    } else if along < 0.0 {
        (along, 0)
    } else {
        return None;
    };
    let t = turn[end];
    if t.is_nan() {
        return Some((end, libm::hypot(x, out)));
    }
    if t <= 0.0 {
        return None;
    }
    // The next edge's direction at the end, as (along, out): its normal bounds the fan.
    let (c, s) = (libm::cos(t), libm::sin(t));
    let before = if end == 1 { x * c - out * s <= 0.0 } else { x * c + out * s >= 0.0 };
    before.then(|| (end, libm::hypot(x, out)))
}

/// The cone of an outline edge at q (sign 1 a fill, −1 a cut) whose top runs linearly from `top[0]` to
/// `top[1]`: across its strip the top falls at s, the line goes on past the ends' normals falling by `steep`
/// (a rock face) more than the edge climbs per metre, so it never holds the next edge's ground; within an
/// end's fan (`fan`) the end's own cone at s. So a rim cut or bent anywhere gives the ground of the uncut rim,
/// and the ground is continuous. q lies `along` metres along the edge and `out` metres out from its line. With
/// a crest b the cone falls from b metres out: the cone of the outline grown by b, level within b of it.
#[allow(clippy::too_many_arguments)]
fn edge_cone(
    along: f64,
    out: f64,
    len: f64,
    top: [f64; 2],
    s: f64,
    sign: f64,
    turn: [f64; 2],
    steep: f64,
    crest: f64,
) -> f64 {
    let g = if len > 0.0 { (top[1] - top[0]) / len } else { 0.0 };
    let past = (-along).max(along - len).max(0.0);
    let line = top[0] + g * along - sign * (s * (out.abs() - crest).max(0.0) + (steep + g.abs()) * past);
    match fan(along, out, len, turn) {
        Some((end, r)) if sign > 0.0 => line.max(top[end] - s * (r - crest).max(0.0)),
        Some((end, r)) => line.min(top[end] + s * (r - crest).max(0.0)),
        None => line,
    }
}

/// How much the round of a cone of slope s at its foot (`cone`) holds it back at d metres from its
/// outline. A line's envelope takes it once, at its nearest edge: a round in each edge's cone would let
/// a neighbour edge up or down the outline's grade pass the foot's own height there.
fn round_back(s: f64, d: f64, p: &HeightRules) -> f64 {
    s * d - cone(s, d, p)
}

/// An outline edge's cone reaches this many frame units past its line into its paved face before it
/// falls on as a rock face.
const SIDE_UNITS: f64 = 32.0;

/// One host line's outline near q: its released fill and cut, the cut it may rise to toward its budget
/// (`steep`: a wall class's wall up to `wall_max_m`, then any class's steepest cut), the metres to its
/// nearest edge, the least toe width of its edges, whether it is a wall class, and how far it has let
/// go. `plain`: its fill without a rise and a crest, which bounds its own cut (a way's is its fill).
#[derive(Clone, Copy, Debug)]
struct Group {
    line: u32,
    class: u32,
    glob: u32,
    rail: bool,
    wall: bool,
    water: bool,
    /// The highest wall at its edge (`Line::wall_max`).
    cap: f64,
    fill: f64,
    plain: f64,
    cut: f64,
    steep: f64,
    d: f64,
    toe: f64,
    fade: f64,
}

/// The host lines of the outline edges near q (q's bin), at most `SLOTS` in the painter's order, and
/// whether that cap left some out. Per edge within its host's reach: its fill and its cut, each the
/// extreme over the edge's points, by the no-room rule of the need at q's foot on it and released by its
/// own distance. `cover`: q is a corner of the cover, which reads a point on a portal line as behind it (`ended`).
fn groups(b: &Block, q: [f64; 2], p: &HeightRules, cover: bool) -> (Vec<Group>, bool) {
    let mut out: Vec<Group> = Vec::new();
    // The portal lines near q: each end of a bore's floor line in q's bin, its point and its flat end's normal into the
    // bore. A ground way ends on a portal line where its end point is that point.
    let portals: Vec<([f64; 2], [f64; 2])> = if BORES {
        let items = bin_items(b, q).unwrap_or(NO_ITEMS);
        let ends = ceiling_segs(b, items.segs).filter_map(|(ln, i, _)| {
            let e = match i {
                _ if ln.ret >= 0.0 => return None,
                0 => 0,
                _ if i + 2 == ln.count => 1,
                _ => return None,
            };
            Some((b.position(&ln, if e == 0 { 0 } else { ln.count - 1 }), snorm2(ln.flat[e])))
        });
        ends.collect()
    } else {
        Vec::new()
    };
    // The cut and the bank of a way that enters a bore end square on the portal line: no edge of that way holds q behind
    // it, within the way's reach and half-width of its end point. The ground is not continuous on the line: a point on
    // it (`ON_LINE_UNITS`) is behind it for the cover, and in front of it for every other face.
    let on_line = if cover { -ON_LINE_UNITS } else { ON_LINE_UNITS };
    let ended = |ln: &Line| {
        [0, ln.count - 1].iter().any(|&i| {
            let at = b.position(ln, i);
            let near = norm(sub(q, at)) * b.mpu < ln.reach + b.half(ln, i) + ln.side;
            near && portals.iter().any(|(p, n)| *p == at && dot(sub(q, at), *n) > on_line)
        })
    };
    let mut at: Option<(Line, Group)> = None;
    let mut skip = false;
    // A line's group ends where the bin's next edge has another host.
    let close = |at: Option<(Line, Group)>, out: &mut Vec<Group>| {
        let Some((ln, mut g)) = at.filter(|(_, g)| g.d.is_finite()) else { return };
        g.fade = release(g.d, ln.reach, p).0;
        g.plain += round_back(ln.fill, g.d, p);
        g.fill += round_back(ln.fill, (g.d - ln.crest).max(0.0), p);
        g.cut -= round_back(ln.cut, g.d, p);
        g.steep -= round_back(ln.steepest_cut(p), g.d, p);
        out.push(g);
    };
    for k in outline_items(b, q) {
        let e = b.edge(k);
        if at.as_ref().is_none_or(|(_, g)| g.line != e.line) {
            close(at.take(), &mut out);
            let ln = b.line(e.line as usize);
            let (class, glob, rail, wall, water, cap) =
                (ln.class, b.glob(&ln, 0), ln.rail, ln.wall, ln.water, ln.wall_max(p));
            let (fill, cut, steep, d, toe) =
                (f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY, f64::INFINITY, f64::INFINITY);
            let g = Group {
                line: e.line,
                class,
                glob,
                rail,
                wall,
                water,
                cap,
                fill,
                plain: fill,
                cut,
                steep,
                d,
                toe,
                fade: 1.0,
            };
            skip = !portals.is_empty() && ended(&ln);
            at = Some((ln, g));
        }
        let Some((ln, g)) = at.as_mut() else { continue };
        if skip {
            continue;
        }
        // Metres along and off the edge from q − a, which two cells give alike.
        let (ab, v) = (sub(e.b, e.a), sub(q, e.a));
        let len = norm(ab);
        let u = if len > 0.0 { [ab[0] / len, ab[1] / len] } else { [1.0, 0.0] };
        let out = -cross(u, v);
        let (along, off, len) = (dot(v, u) * b.mpu, out.abs() * b.mpu, len * b.mpu);
        let foot = along.clamp(0.0, len) - along;
        let d = (foot * foot + off * off).sqrt();
        if d >= ln.reach {
            continue;
        }
        let (fade, relax) = release(d, ln.reach, p);
        // The slope and the wall at q's foot on the edge, from the need there. The fill starts `rise` over
        // the edge and `crest` past it.
        let share = if len > 0.0 { (along / len).clamp(0.0, 1.0) } else { 0.0 };
        let need = need_at(&e, share);
        let (sf, wf) = fit(ln.fill, ln.fill_max, need + ln.rise, ln.wall_max(p), p, ln.reach, ln.crest);
        let (sc, wc) = fit(ln.cut, ln.cut_max, -need, ln.wall_max(p), p, ln.reach, 0.0);
        g.d = g.d.min(d);
        // An edge's toe width lets go with its cone, so an edge that leaves at the reach leaves no step
        // in the least width; past an end's normal outside the end's fan it widens at a rock face's slope, as
        // its cone falls on (`edge_cone`).
        let past =
            if fan(along, out * b.mpu, len, e.turn).is_some() { 0.0 } else { (-along).max(along - len).max(0.0) };
        let w = toe_width(d, span_k(sf, sc, at_share(e.grade, share), p), p) + p.face_max * past;
        g.toe = g.toe.min(w + fade * (p.toe_max_m - w));
        // An edge's cone stands on its outward side, the side of its slope face. Past its line into its
        // paved face (from `SIDE_UNITS` on, where a face's own whole-unit rim and a point read beside it
        // lie) it falls on at a rock face's slope: a cone from the far side of a face never holds the
        // near edge's slope at its own fit, and the ground stays continuous where an edge's line passes.
        let inside = if len > 0.0 { (-out - SIDE_UNITS).max(0.0) * b.mpu * p.face_max } else { 0.0 };
        // The cone from the paved height moved by `rise` (a wall's top), sign 1 a fill, −1 a cut.
        let cone = |rise: f64, s: f64, sign: f64, crest: f64| {
            let top = [e.h[0] + rise, e.h[1] + rise];
            edge_cone(along, out * b.mpu, len, top, s, sign, e.turn, p.face_max, crest)
        };
        let (fill, cut) = (cone(ln.rise - wf, sf, 1.0, ln.crest), cone(wc, sc, -1.0, 0.0));
        let plain = if ln.rise > 0.0 || ln.crest > 0.0 {
            let (sp, wp) = fit(ln.fill, ln.fill_max, need, ln.wall_max(p), p, ln.reach, 0.0);
            cone(-wp, sp, 1.0, 0.0)
        } else {
            fill
        };
        g.fill = g.fill.max(fill - relax - inside);
        g.plain = g.plain.max(plain - relax - inside);
        g.cut = g.cut.min(cut + relax + inside);
        // The highest cut toward the budget: a wall class's wall up to `wall_max_m` at its edge, then for
        // every class a face at its steepest cut from the wall's top (from the edge where it has none).
        let (steep, rise) = (ln.steepest_cut(p), ln.wall_max(p));
        let (ss, _) = fit(steep, steep, -need - rise, 0.0, p, ln.reach, 0.0);
        let cut = cone(rise, ss, -1.0, 0.0);
        g.steep = g.steep.min(cut + relax + inside);
    }
    close(at, &mut out);
    out.sort_by_key(|g| (g.class, g.glob, g.line));
    let full = out.len() > SLOTS;
    if full {
        crate::probe::hit(crate::probe::Cap::Slots);
    }
    out.truncate(SLOTS);
    (out, full)
}

/// Whether line j's fill counts in the soft bank budget of line k: another line's, and a road's, not a
/// rail's or water's. A budget comes from road surfaces, so a stream's dyke lifts no road's cut; a rail's
/// fill counts only past its wall cap (`slope`).
fn counts(groups: &[Group], j: usize, k: usize) -> bool {
    j != k && !groups[j].rail && !groups[j].water
}

/// The slope field: per host line of the outline edges near q, its fill and cut from the paved outline;
/// then `min(cut, max(T, fill))`, smooth at the toe and crest by a width that grows from 0 at the
/// nearest outline. With the line that holds the ground.
///
/// The bank budget B of a line: the soft greatest fill (`soft_top`) of the lines that count for it.
/// The fill envelope: the soft greatest of all fills. A soft greatest never rises above the greatest
/// fill, so where two fills nearly tie (two arms at a corner, two close roads, two legs of one line) it
/// lifts nothing, and at the greatest fill's own edge it is that fill: no step stands at an upper
/// road's edge.
///
/// A line's cut rises toward B up to `steep`. A wall class's rises to B up to `wall_max_m` at its edge:
/// the higher line's bank reaches down to the lower line's edge, and the step there is the one wall of
/// the pair. Past the wall's top the cut rises at its steepest (`cut_max`, at most `face_max`), with no
/// step. Another class steepens its cut from its edge, so its own edge never walls.
fn slope(b: &Block, q: [f64; 2], t: f64, p: &HeightRules, cover: bool) -> (f64, Cause) {
    let (groups, _) = groups(b, q, p, cover);
    if groups.is_empty() {
        return (t, NO_CAUSE);
    }
    let (mut hi, mut toe) = (f64::INFINITY, p.toe_max_m);
    let mut hi_by = NO_CAUSE;
    let mut at = [(f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY, 0.0); SLOTS];
    for (k, g) in groups.iter().enumerate() {
        // The toe's width grows from 0 at this line's outline, never past the gap between its cut and
        // fill: the smooth min and max move the ground by up to a quarter of the width, so a wider
        // round would lift a slope off its paved edge. A hard min would crease the slope where the
        // two widths cross. A line that lets go leaves it alone.
        // A fill that its rise lifts over the cut (a waterline) gives a gap under 0: a hard crease.
        let kq = soft_min(g.toe, g.cut - g.fill);
        toe = toe.min(kq + g.fade * (p.toe_max_m - kq));
        at[k] = (g.fill, g.cut, g.steep, g.d);
    }
    // A line holds the ground with two of its parts where its own plain fill passes its cut.
    let by = |k: Option<usize>| Cause {
        by: k.map(|k| groups[k].line),
        arms: 0,
        parts: k.is_some_and(|k| groups[k].plain > at[k].1),
        wall: false,
        ceiling: false,
        floor: false,
    };
    let (lo, top) = soft_top(&at, 0..groups.len(), p);
    let lo_by = by(top);
    // The least of the cuts before their rise, and the bank that lifts it if one does.
    let (mut own, mut own_bank) = (f64::INFINITY, None);
    for k in 0..groups.len() {
        let (_, cut, steep, d) = at[k];
        let counted = || (0..groups.len()).filter(|&j| counts(&groups, j, k));
        let (budget, held) = soft_top(&at, counted(), p);
        // Another line's rail bed counts with its fill less its wall cap: up to a wall high it gives the line no
        // wall, a higher one lifts its cut by the rest, on which the line stands as on its own wall. The rail
        // bed's own step stays the step of the line's cut.
        let rails = (0..groups.len()).filter(|&j| j != k && groups[j].rail);
        let rail = rails.map(|j| at[j].0 - groups[j].cap).fold(f64::NEG_INFINITY, f64::max);
        let (budget, lifter) = if rail > budget {
            (rail, Cause { wall: true, ..by(Some(k)) })
        } else {
            (budget, by(Some(held.unwrap_or(k))))
        };
        // The round of the cut's rise to B grows from 0 at k's outline and at the outline of every line
        // that counts in B, as the toe round: a wall's foot, a bank that ends at the edge and the upper
        // line's own edge stay exact. The least distance over them is continuous where the line that
        // gives B changes.
        let w = toe_width(counted().map(|j| at[j].3).fold(d, f64::min), p.budget_round_m, p);
        // The cut rises to min(budget, steep) in the same round: where the bank begins, the cut and the
        // bank meet in a round. With the line that gives it. Two parts of one line that no leg cut parts
        // (a switchback) hold each other as two lines do, by the hard maximum with the line's own fill:
        // only where that fill passes the line's cut, so it changes nothing where the line agrees
        // with itself.
        let lift = smin(budget, steep, w);
        let v = smax(cut, lift, w).max(groups[k].plain.min(steep));
        if cut < own {
            let lifted = lift > cut && budget <= steep;
            (own, own_bank) = (cut, lifted.then_some(lifter));
        }
        // Where the budget passes `steep`, a wall class stands on its own wall and the face past it.
        let side = match (lift > cut, budget <= steep) {
            (true, true) => (v, lifter),
            (true, false) if groups[k].wall => (v, Cause { wall: true, ..by(Some(k)) }),
            _ => (v, by(Some(k))),
        };
        if side.0 < hi {
            (hi, hi_by) = side;
        }
    }
    // The round lifts the ground by up to a quarter of its width, so it narrows to 0 at the band's
    // outer edge, over all of `MARGIN_M` (past which `slope_edge` is a bound, not a distance): a
    // round that narrows over less drops its lift in a crease, and one that stays wide leaves a lip
    // for the band fade.
    let edge = slope_edge(b, q);
    let toe = toe * smoothstep(edge / MARGIN_M);
    let g = smin(hi, smax(t, lo, toe), toe);
    // The slope band's outer edge is the terrain's: the ground meets it there whatever the band's
    // shape (corner rings, square ends at a structure).
    let g = t + smoothstep(edge / p.band_fade_m) * (g - t);
    // The line that holds the ground is the bound that min(hi, max(t, lo)) takes before the rounds: a
    // round moves the ground toward the terrain by a few centimetres where the bounds nearly meet, and
    // must not move the cause with it. Ground that stands above the least cut stands on that cut's bank.
    let by = if let Some(bank) = own_bank.filter(|_| t.max(lo).min(hi) > own) {
        bank
    } else if hi < t.max(lo) {
        hi_by
    } else if lo > t {
        lo_by
    } else {
        NO_CAUSE
    };
    (g, by)
}

/// The no-room walls of line l's outline at q, as the tops of the fill's and the cut's wall (the top
/// equals the edge's height where a cone has no wall), and how far the line's steepest cone climbs
/// between them and q: of its edge nearest q in q's bin, at q's foot on it. None where q's bin lists no
/// edge of l.
fn walls(b: &Block, q: [f64; 2], l: u32, p: &HeightRules) -> Option<([(f64, f64); 2], f64)> {
    let ln = b.line(l as usize);
    let mut best: Option<(f64, f64, f64, f64)> = None;
    for k in outline_items(b, q) {
        let e = b.edge(k);
        if e.line != l {
            continue;
        }
        let ab = sub(e.b, e.a);
        let l2 = dot(ab, ab);
        let f = if l2 > 0.0 { (dot(sub(q, e.a), ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let d = off_foot(q, e.a, ab, f);
        if best.is_some_and(|w| w.0 <= d) {
            continue;
        }
        let need = need_at(&e, f);
        let (_, wf) = fit(ln.fill, ln.fill_max, need + ln.rise, ln.wall_max(p), p, ln.reach, ln.crest);
        let (_, wc) = fit(ln.cut, ln.cut_max, -need, ln.wall_max(p), p, ln.reach, 0.0);
        best = Some((d, wf, wc, e.h[0] + f * (e.h[1] - e.h[0])));
    }
    // The fill's wall stands under its top, which the rise lifts.
    best.map(|(d, wf, wc, h)| ([(wf, h + ln.rise - wf), (wc, h + wc)], p.face_max * d * b.mpu))
}

/// A unit vector from `pack2x16snorm` words.
fn snorm2(w: u32) -> [f64; 2] {
    unit([f64::from(w as u16 as i16) / 32767.0, f64::from((w >> 16) as u16 as i16) / 32767.0])
}

/// The ceiling line segments of a bin's height segments (`segs`), each with its line and its line's index: they come
/// after storey 0's own and before the storeys' over the ground.
fn ceiling_segs<'a>(b: &'a Block, segs: &'a [u32]) -> impl Iterator<Item = (Line, usize, u32)> + 'a {
    let lines = segs.iter().rev().map(move |&item| (item & 0xffff, (item >> 16) as usize));
    let lines = lines.map(move |(l, i)| (b.line(l as usize), i, l));
    lines.skip_while(|(ln, ..)| ln.storey != 0).map_while(|(ln, i, l)| ln.ceiling.then_some((ln, i, l)))
}

/// Per ceiling line segment of q's height segments (`segs`), of the bores' floor lines (`floors`) or of the decks: the
/// metres of q outside the deck's stroke, the deck's surface at q's foot (banked as the line's surface is across its
/// stroke, level past it) less its drop, which is the bound inside the stroke, the drop, the line's `rise`, the line,
/// and the metres of q past the nearer flat end (negative between them, minus infinity where no end is near). A bore's
/// floor line has a negative drop: its bound is a floor (`floor`), and its rise is the most that it lifts the terrain.
/// The stroke ends flat at each end of the line, on the line through the end sample along its `flat` normal: a segment
/// whose start lies within its half-width and `ceiling_release_m` of an end, along the line, holds q past that end line
/// as past its own end. The end segments reach on along their chord to the flat ends.
fn decks<'a>(
    b: &'a Block,
    q: [f64; 2],
    segs: &'a [u32],
    p: &'a HeightRules,
    floors: bool,
) -> impl Iterator<Item = (f64, f64, f64, f64, u32, f64)> + 'a {
    let kept = move |ln: &Line| if floors { ln.ret < 0.0 } else { !BORES || ln.ret > 0.0 };
    ceiling_segs(b, segs).filter(move |(ln, ..)| kept(ln)).filter_map(move |(ln, i, l)| {
        let (sa, sb) = (b.sample(&ln, i), b.sample(&ln, i + 1));
        let ab = sub(sb.p, sa.p);
        let len = norm(ab);
        if len <= 0.0 {
            return None;
        }
        let u = [ab[0] / len, ab[1] / len];
        let v = sub(q, sa.p);
        let (t, lateral) = (dot(v, u), -cross(u, v) * b.mpu);
        let (f, across) = if (i == 0 && t < 0.0) || (i + 2 == ln.count && t > len) {
            (if t < 0.0 { 0.0 } else { 1.0 }, lateral.abs())
        } else {
            let f = (t / len).clamp(0.0, 1.0);
            (f, off_foot(q, sa.p, ab, f) * b.mpu)
        };
        let half = sa.h + f * (sb.h - sa.h);
        // Metres behind each flat end that this segment reaches.
        let last = ln.count - 1;
        let behind = |e: usize, near: bool| {
            let at = b.position(&ln, if e == 0 { 0 } else { last });
            if near {
                -dot(sub(q, at), snorm2(ln.flat[e])) * b.mpu
            } else {
                f64::NEG_INFINITY
            }
        };
        // A bore's part can run against its way: its metres along between two samples have no sign.
        let along = |m: f64| if BORES && ln.ret < 0.0 { m.abs() } else { m };
        let near = [
            along(b.along(&ln, i) - b.along(&ln, 0)) <= sa.h + p.ceiling_release_m,
            along(b.along(&ln, last) - b.along(&ln, i + 1)) <= sb.h + p.ceiling_release_m,
        ];
        let past = behind(0, near[0]).max(behind(1, near[1]));
        let out = libm::hypot((across - half).max(0.0), past.max(0.0));
        let len_m = len * b.mpu;
        let bank = sa.bank + f * (sb.bank - sa.bank);
        let z = hermite(sa.z, sb.z, sa.grade * len_m, sb.grade * len_m, f) + bank * lateral.clamp(-half, half);
        Some((out, z - ln.ret, ln.ret, ln.rise, l, past))
    })
}

/// The ceiling at q: the least over the decks near q of their bound inside their stroke (`decks`), past it
/// rising at `face_max` per metre and letting go as a cone does over `ceiling_release_m`, so the ground that it
/// bounds has no step; infinite where no deck is near.
fn ceiling(b: &Block, q: [f64; 2], segs: &[u32], p: &HeightRules) -> f64 {
    decks(b, q, segs, p, false)
        .filter(|&(out, ..)| out < p.ceiling_release_m)
        .map(|(out, base, ..)| base + p.face_max * out + release(out, p.ceiling_release_m, p).1)
        .fold(f64::INFINITY, f64::min)
}

/// A bore's bound at q from one of its segments (`decks`): its floor plus its least room inside its stroke, past it
/// falling at `face_max` per metre and letting go as a cone does over `ceiling_release_m`.
fn bore_bound(p: &HeightRules, (out, base, ..): (f64, f64, f64, f64, u32, f64)) -> f64 {
    base - p.face_max * out - release(out, p.ceiling_release_m, p).1
}

/// The ground's bound over the bores near q, the cover's own rule: the most over them of their floor bound
/// (`bore_bound`, at most its lift over the plain terrain t) and of the plain terrain over the cover (the floor and the
/// bore's wall), which falls at `face_max` per metre past it; minus infinity where no bore is near. The ground beside
/// the cover reads only the bores whose flat ends q lies behind (a point on one is in front, `groups`). The cover reads
/// every bore near it: its stroke can reach past its floor line's flat end, where its bore's room still holds it.
fn floor(b: &Block, q: [f64; 2], segs: &[u32], t: f64, p: &HeightRules, cover: bool) -> f64 {
    let on_line = if cover { f64::INFINITY } else { -ON_LINE_UNITS * b.mpu };
    decks(b, q, segs, p, true)
        .filter(|&(out, .., past)| out < p.ceiling_release_m && past <= on_line)
        .map(|d| bore_bound(p, d).min(t + d.3).max(t - p.face_max * (d.0 - WALL_M).max(0.0)))
        .fold(f64::NEG_INFINITY, f64::max)
}

/// The floor of bore way `way` at q: the most over its line's segments near q of their bound less its least room. A
/// floor is the floor bound's own surface, so the floor bound is the floor plus the least room wherever no lift
/// bounds it.
fn floor_at(b: &Block, q: [f64; 2], segs: &[u32], way: u32, p: &HeightRules) -> Option<f64> {
    decks(b, q, segs, p, true)
        .filter(|&(out, _, _, _, l, _)| out < p.ceiling_release_m && b.way(l) == way)
        .map(|d| bore_bound(p, d) + d.2)
        .reduce(f64::max)
}

/// The least bound of the decks whose stroke holds q; infinite outside every stroke.
fn under_decks(b: &Block, q: [f64; 2], segs: &[u32], p: &HeightRules) -> f64 {
    let inside = decks(b, q, segs, p, false).filter(|&(out, ..)| out <= 0.0);
    inside.map(|d| d.1).fold(f64::INFINITY, f64::min)
}

/// The least bound of the decks whose stroke holds q (their underside less `ceiling_gap_m`) and that deck's
/// drop; none outside every stroke.
pub(crate) fn under_deck(words: &[u32], q: [f64; 2]) -> Option<(f64, f64)> {
    let b = Block::at(words, q);
    let p = HeightRules::of(words);
    let items = bin_items(&b, q)?;
    let inside = decks(&b, q, items.segs, &p, false).filter(|&(out, ..)| out <= 0.0);
    inside.map(|(_, base, drop, ..)| (base, drop)).reduce(|a, c| if c.0 < a.0 { c } else { a })
}

/// The height rule of a label (0 for none).
fn rule_of(words: &[u32], label: Option<u32>) -> u32 {
    label.map_or(0, |id| words[words[5] as usize + LABEL * id as usize] >> 24)
}

/// The height at q (frame units from the cell's origin), with the label there (`records::find`) and
/// the plain terrain t there.
pub fn height_at(words: &[u32], q: [f64; 2], label: Option<u32>, t: f64) -> Height {
    let rule = rule_of(words, label);
    let b = Block::at(words, q);
    let p = HeightRules::of(words);
    let Some(items) = bin_items(&b, q) else { return by_label(&b, q, &[], &NO_ITEMS, label, t, &p).0 };
    let recs = if rule >= 2 { present(&b, q, &p, [material(words, label), u32::MAX], &items).recs } else { Vec::new() };
    by_label(&b, q, &recs, &items, label, t, &p).0
}

/// The heights at q of the two sides of an edge, with their labels, and the rule of the step between
/// them: the records present at q are found once.
pub fn height_at_sides(words: &[u32], q: [f64; 2], labels: [Option<u32>; 2], t: f64) -> [Height; 2] {
    let b = Block::at(words, q);
    let p = HeightRules::of(words);
    let items = bin_items(&b, q).unwrap_or(NO_ITEMS);
    let paved = labels.iter().any(|&l| rule_of(words, l) >= 2) && !items.segs.is_empty();
    let recs = if paved { present(&b, q, &p, labels.map(|l| material(words, l)), &items).recs } else { Vec::new() };
    let sides = labels.map(|l| by_label(&b, q, &recs, &items, l, t, &p));
    let surface = |l: Option<u32>| l.map(|id| label_words(words, id)[0] & 0xff);
    let ends = labels.map(surface);
    let [water, zone, slope] = [Surface::Water, Surface::Zone, Surface::Slope].map(|s| Some(s as u32));
    let end_at =
        |other| (ends == [water, other] || ends == [other, water]) && (sides[0].0.h - sides[1].0.h).abs() > p.step_m;
    // Water's end in a water area casts no cone (`records`): no outline edge lies there.
    let rim = || {
        let at = |e: &[u32]| {
            let (a, b) = super::records::edge_ends(e);
            to_segment(q, a.map(f64::from), b.map(f64::from))
        };
        super::records::outline_words(words).chunks(EDGE).any(|e| at(e) <= 2.0)
    };
    let (mouth, area) = (end_at(zone), end_at(slope) && !rim());
    // A kerb against the carriageways and shoulders beside a slab; against the ground only at the kerb's end, where
    // the slab and the paved outline meet the ground at one corner: within the kerb's top of the outline.
    let walk = Some(Surface::Sidewalk as u32);
    let below = [Surface::Carriageway, Surface::Crossing, Surface::Shoulder].map(|s| Some(s as u32));
    let kerb = (0..2).any(|k| {
        let rise = sides[k].0.h - sides[1 - k].0.h;
        let end = || {
            let top = kerb::class(words, sides[k].0.owner)[2];
            sides[1 - k].0.kind == Kind::Slope
                && rise <= kerb::rise(&b, q, sides[k].0.owner) + p.step_m
                && super::records::paved_outline_units(words, q) * b.mpu <= top
        };
        ends[k] == walk && rise > p.step_m && (below.contains(&ends[1 - k]) || end())
    });
    let step = if mouth {
        Step::Mouth
    } else if area {
        Step::Area
    } else if kerb {
        Step::Kerb
    } else {
        step(&b, q, &recs, &sides, &p)
    };
    sides.map(|(h, _)| Height { step, ..h })
}

/// The paved height at q by paved label `id` from the items about q, with the host line as `owner`: the
/// one read of the paved field for the outline's ends (`records` reads them through its window's bins,
/// which list a bin's items). None where the face has no height of its own there: a host face whose
/// host the records lack, a region with no record of its kind present (`check::Scan::host_missing`).
/// Only those read the terrain.
pub(crate) fn paved_end(words: &[u32], q: [f64; 2], id: u32, items: &Items) -> Option<Height> {
    let b = Block::at(words, q);
    let p = HeightRules::of(words);
    let recs = present(&b, q, &p, [material(words, Some(id)), u32::MAX], items).recs;
    let h = by_label(&b, q, &recs, items, Some(id), f64::NAN, &p).0;
    let own = if rule_of(words, Some(id)) == 3 {
        recs.iter().any(|r| r.water == b.water(material(words, Some(id))))
    } else {
        h.owner != u32::MAX
    };
    own.then_some(h)
}

/// Record line l's frame at q from the segments of `items` (`paved_end`'s): the unit direction from the line
/// toward q and the unit direction along the line. In the mitre quad that holds q (the one nearest across
/// where quads overlap) these are across and along the frame's mitre at q's share, so they turn
/// continuously from quad to quad; past the line's first or last sample, the direction from that sample,
/// which turns continuously round a free end. None where no listed segment of l holds q.
pub(crate) fn frame(words: &[u32], q: [f64; 2], l: u32, items: &Items) -> Option<([f64; 2], [f64; 2])> {
    let b = Block::at(words, q);
    let ln = b.line(l as usize);
    let mut best: Option<(f64, [f64; 2], [f64; 2])> = None;
    for i in items.segs.iter().filter(|&&s| s & 0xffff == l).map(|&s| (s >> 16) as usize) {
        let (pa, pb, ta, tb) = (b.position(&ln, i), b.position(&ln, i + 1), b.mitre(&ln, i), b.mitre(&ln, i + 1));
        let (v, ab) = (sub(q, pa), sub(pb, pa));
        let (da, db) = (dot(v, ta), dot(sub(pb, q), tb));
        let (out, along) = if da >= 0.0 && db >= 0.0 {
            let t = if da + db > 0.0 { da / (da + db) } else { 0.5 };
            let m = unit([ta[0] + t * (tb[0] - ta[0]), ta[1] + t * (tb[1] - ta[1])]);
            let along = dot(ab, m);
            let f = if along != 0.0 { dot(v, m) / along } else { 0.0 };
            ([v[0] - f * ab[0], v[1] - f * ab[1]], m)
        } else if i == 0 && da < 0.0 && db >= 0.0 {
            (v, unit(ab))
        } else if i + 2 == ln.count && db < 0.0 && da >= 0.0 {
            (sub(q, pb), unit(ab))
        } else {
            continue;
        };
        let d = norm(out);
        if d > 0.0 && best.is_none_or(|(least, ..)| d < least) {
            best = Some((d, [out[0] / d, out[1] / d], along));
        }
    }
    best.map(|(_, out, along)| (out, along))
}

/// Within this many frame units of a line's end line, a point lies on it: the stroke's corners are
/// whole units.
const END_UNITS: f64 = 2.0;

/// Within this many frame units of a portal line a corner of storey 0 lies on it: a corner on the line is rounded to
/// whole units, and each of the five overlays on the way to the face map (the cover's union, its lids, the union of
/// the covers, its end's slope band, the slice) snaps it by up to one unit. Only the cover meets the line from behind
/// where the ground differs on its two sides (its end spans the way that enters, `faces::bore_cover`), so a corner on
/// the line reads its face's side: the cover's behind, every other face's in front. A corner farther off reads its own.
const ON_LINE_UNITS: f64 = 6.0;

/// The rule of the step between two sides at q, if the step lies within that rule's size (up to
/// `step_m` more): a no-room wall up to its top or up to the terrain, the disagreement of two hosts.
fn step(b: &Block, q: [f64; 2], recs: &[Rec], sides: &[(Height, Cause); 2], p: &HeightRules) -> Step {
    if (sides[0].0.h - sides[1].0.h).abs() <= p.step_m {
        return Step::None;
    }
    // An end face: beside a paved side on the deck end line of a line present (one of several ways that end
    // there need not host the face), whatever the lower side; or where the ceiling holds the lower side, or a bore's
    // floor the higher.
    let (lower, higher) = if sides[0].0.h < sides[1].0.h { (&sides[0], &sides[1]) } else { (&sides[1], &sides[0]) };
    let on_deck_end = |r: &Rec| {
        let ln = b.line(r.line as usize);
        (0..2).any(|e| {
            let i = if e == 0 { 0 } else { ln.count - 1 };
            let across = cross(b.mitre(&ln, i), sub(q, b.position(&ln, i))).abs() * b.mpu;
            ln.deck[e] && b.past_end(&ln, e, q).abs() <= END_UNITS * b.mpu && across <= b.half(&ln, i) + ln.side
        })
    };
    if lower.1.ceiling
        || (BORES && higher.1.floor)
        || (sides.iter().any(|(h, _)| h.kind == Kind::Paved) && recs.iter().any(on_deck_end))
    {
        return Step::EndFace;
    }
    let within = |rise: f64, size: f64| rise * size > 0.0 && rise.abs() <= size.abs() + p.step_m;
    for (a, o) in [(&sides[0], &sides[1]), (&sides[1], &sides[0])] {
        let (Kind::Slope, Kind::Paved) = (a.0.kind, o.0.kind) else { continue };
        let rise = a.0.h - o.0.h;
        for h in o.1.hosts(recs) {
            // A host's no-room walls at its outline: the slope side stands on one, up to the wall's
            // top or up to the terrain.
            let Some((tops, climb)) = walls(b, q, recs[h].line, p) else { continue };
            let on = |top: f64| rise * (top - o.0.h) > 0.0 && rise.abs() <= (top - o.0.h).abs() + climb + p.step_m;
            if tops.iter().any(|&(wall, top)| wall > 0.0 && on(top)) {
                return Step::NoRoom;
            }
        }
        // Another line's cone or bank holds the slope side: the bank of a higher line at a lower line's
        // edge (an arm's at its region's edge), or a cut at a higher line's edge; or another part of
        // the host line, as two lines. A step at a line's own edge held by its own fill is no wall: the
        // design puts none at an upper edge.
        if let (Some(c), Some(_)) = (a.1.by, o.1.hosts(recs).next()) {
            // A side on its own line's wall stands up to `wall_max_m` above the edge, as a no-room wall.
            let walled = || rise > 0.0 && walls(b, q, c, p).is_some_and(|w| rise <= p.wall_max_m + w.1 + p.step_m);
            if a.1.wall && walled() {
                return Step::Held;
            }
            if a.1.parts || o.1.hosts(recs).all(|h| recs[h].line != c) {
                // Up to the paved side's wall cap: past it a fault, which the steep face past a wall's top would
                // have taken where the two outlines leave room for it.
                let capped = |h: usize| {
                    let ln = b.line(recs[h].line as usize);
                    let climb = walls(b, q, recs[h].line, p).map_or(0.0, |w| w.1);
                    rise.abs() <= ln.wall_max(p) + climb + p.step_m
                };
                return if o.1.hosts(recs).any(capped) { Step::Held } else { Step::HeldOverCap };
            }
        }
    }
    // Two paved sides of the two kinds (water and a way): no painter relates them, so any step.
    let [(ha, ca), (hb, cb)] = sides;
    if let (Kind::Paved, Kind::Paved) = (ha.kind, hb.kind) {
        for (i, j) in ca.hosts(recs).flat_map(|i| cb.hosts(recs).map(move |j| (i, j))) {
            let apart = recs[i].water != recs[j].water;
            if i != j && agree(recs, i, j, 0, p) < 1.0 && (apart || within(ha.h - hb.h, recs[i].z - recs[j].z)) {
                return Step::Unrelated;
            }
        }
    }
    // A paved side at the end of a host at a level change, where the slope band ends square and fades
    // into the terrain over `band_fade_m`.
    for (h, c) in sides {
        for i in c.hosts(recs).filter(|_| h.kind == Kind::Paved) {
            let ln = b.line(recs[i].line as usize);
            let near = |e: usize| ln.level[e] && (-p.band_fade_m..=END_UNITS * b.mpu).contains(&b.past_end(&ln, e, q));
            if near(0) || near(1) {
                return Step::StructureEnd;
            }
        }
    }
    Step::None
}

/// At most this many regions beyond a region's edges weigh at a point (the nearest); the GPU port holds
/// the same, and the fixture check `slots_full` shows that no point has more.
pub const REGIONS: usize = 3;

/// A fading face at q: a blend face (a junction's region or shoulder band, a joint's face, a platform) or a slab (the
/// kerb rule), with its own surface `own` (the painter that relates its arms; a slab's host's field), and near each of
/// its edges toward another paved face a fade to that face. Every face of one field (`field`: a junction's faces) reads
/// the edges of all of them and skips the edges between two of them, so they meet with no step on their shared edges
/// and at the seam corners. A host's face beyond gives its host's painter,
/// which is that face's height. Another fading face gives the painter that relates both faces' arms, the same from both
/// sides.
/// Toward a slope or the terrain the face keeps its own surface: the slope starts at its outline from it. Per group of
/// edges, D its least distance, s = smoothstep(D / `region_fade_m`) and ω = σ (1 − s) / s; the height is
/// (own + Σ ω V) / (1 + Σ ω). So it is V on the edge, with V's slope there, and `own` from `region_fade_m` on. σ is a
/// host's presence times the face's agreement with it (a line that disagrees with every arm keeps its step on the
/// edge), else 1. The distances are read up to `region_fade_m`
/// only, where two cells give the same bits (the records' border check holds it). `water`: the face's kind, its
/// material line's.
fn region(
    b: &Block,
    q: [f64; 2],
    recs: &[Rec],
    (label, arms, own): (u32, u32, f64),
    blend: &[u32],
    water: bool,
    p: &HeightRules,
) -> f64 {
    let n = recs.len();
    let beta = |k: usize| phi(recs[k].d / recs[k].feather);
    let arm = |k: usize| arms >> k & 1 != 0;
    // The least metres to the edges of each host beyond, at its record's index; the regions beyond
    // apart, the nearest `REGIONS`.
    let mut dist = [f64::INFINITY; SLOTS];
    let mut beyond = [(u32::MAX, f64::INFINITY); REGIONS];
    for e in blend.iter().map(|&k| blend_edge(b.w, k)).filter(|e| field(b.w, e.region) == field(b.w, label)) {
        let v = |p: [i32; 2]| [f64::from(p[0]), f64::from(p[1])];
        let d = to_segment(q, v(e.a), v(e.b)) * b.mpu;
        if d >= p.region_fade_m {
            continue;
        }
        let Some(other) = e.other.filter(|&o| field(b.w, o) != field(b.w, label)) else { continue };
        let rule = label_words(b.w, other)[0] >> 24;
        if rule == 3 || rule == 4 {
            // The faces of one field beyond are one group.
            let one = |g: &(u32, f64)| g.0 != u32::MAX && field(b.w, g.0) == field(b.w, other);
            let k = beyond.iter().position(one).unwrap_or(REGIONS - 1);
            if !one(&beyond[k]) && beyond[k].0 != u32::MAX {
                crate::probe::hit(crate::probe::Cap::Regions);
            }
            if d < beyond[k].1 {
                beyond[k] = (other, d);
                beyond.sort_by(|a, c| a.1.total_cmp(&c.1));
            }
            continue;
        }
        // A host's face beyond: its material line. A face with none takes its host by position, which can change
        // inside the fade: it takes no part.
        let material = label_words(b.w, other)[2];
        if let Some(g) = (rule == 2).then(|| recs.iter().position(|r| r.line == material)).flatten() {
            dist[g] = dist[g].min(d);
        }
    }
    // Each group's distance, σ and target, in the painter's order: the hosts, then the regions.
    let mut groups: Vec<(f64, f64, f64)> = Vec::with_capacity(n + REGIONS);
    for g in (0..n).filter(|&g| dist[g] < p.region_fade_m) {
        let agreed = (0..n).filter(|&k| arm(k)).map(|k| beta(k) * agree(recs, k, g, arms, p)).fold(0.0, f64::max);
        groups.push((dist[g], beta(g) * agreed, paved(recs, g, p)));
    }
    let mut regions: Vec<(f64, f64, f64)> = (beyond.iter().filter(|g| g.0 != u32::MAX))
        .map(|&(other, d)| (d, 1.0, paved_as(recs, usize::MAX, arms | arms_of(b.w, recs, other), water, p)))
        .collect();
    regions.sort_by(|a, c| a.0.total_cmp(&c.0).then(a.2.total_cmp(&c.2)));
    groups.extend(regions);
    let (mut sw, mut sv) = (1.0, 0.0);
    for (d, sigma, v) in groups.into_iter().filter(|g| g.1 > 0.0) {
        let s = smoothstep(d / p.region_fade_m);
        if s <= 0.0 {
            return v;
        }
        let w = sigma * (1.0 - s) / s;
        (sw, sv) = (sw + w, sv + w * (v - own));
    }
    own + sv / sw
}

/// The field of a fading face: the blend faces of one owner and material line share theirs (a junction's region and
/// bands, a joint's face on one leg, a platform), a slab is its own (no kind and its label).
fn field(words: &[u32], id: u32) -> (u32, u32, u32) {
    let l = label_words(words, id);
    if l[0] >> 24 == 3 {
        ((l[0] >> 8) & 0xff, l[1], l[2])
    } else {
        (u32::MAX, id, u32::MAX)
    }
}

/// Whether more than `REGIONS` regions lie beyond the edges of the field of `label` within `region_fade_m`
/// of q: then the farthest are left out.
fn regions_full(w: &[u32], q: [f64; 2], label: u32, p: &HeightRules) -> bool {
    let mpu = Block::at(w, q).mpu;
    let mut seen: Vec<(u32, u32, u32)> = Vec::new();
    for e in super::records::blend_edges(w, q).filter(|e| field(w, e.region) == field(w, label)) {
        let v = |p: [i32; 2]| [f64::from(p[0]), f64::from(p[1])];
        let other = e.other.filter(|&o| field(w, o) != field(w, label)).unwrap_or(u32::MAX);
        let near = to_segment(q, v(e.a), v(e.b)) * mpu < p.region_fade_m;
        if near && other != u32::MAX && matches!(label_words(w, other)[0] >> 24, 3 | 4) {
            let f = field(w, other);
            if !seen.contains(&f) {
                seen.push(f);
            }
        }
    }
    seen.len() > REGIONS
}

/// The records that a blend face relates as its arms (its material line and its junction's arms, or a way's host and
/// other lines: a joint's two arms), a bit each.
fn arms_of(words: &[u32], recs: &[Rec], id: u32) -> u32 {
    let l = label_words(words, id);
    let jr = junction(words, id);
    let named = |line: u32| {
        line == l[2] || jr.map_or(l[4..12].contains(&line), |jr| jr[JR..].chunks(JR_ARM).any(|a| a[0] & 0xffff == line))
    };
    recs.iter().enumerate().filter(|(_, r)| named(r.line)).fold(0, |m, (i, _)| m | 1 << i)
}

/// The material line of a paved label (owner, blend or kerb rule), u32::MAX for none.
fn material(words: &[u32], label: Option<u32>) -> u32 {
    let Some(id) = label else { return u32::MAX };
    let a = words[5] as usize + LABEL * id as usize;
    if words[a] >> 24 >= 2 {
        words[a + 2]
    } else {
        u32::MAX
    }
}

/// The host: the label's material line, so it is the same over the whole face; None where the records
/// lack it. A face with no material line (a way's band face, until it gets one) takes the first way
/// record whose core holds q, else the nearest way record.
fn host(recs: &[Rec], material: u32) -> Option<usize> {
    if material != u32::MAX {
        return recs.iter().position(|r| r.line == material);
    }
    let ways = || (0..recs.len()).filter(|&k| !recs[k].water);
    ways().find(|&k| recs[k].d <= 0.0).or_else(|| ways().min_by(|&a, &c| recs[a].d.total_cmp(&recs[c].d)))
}

/// The height at q by the label's height rule, from the records present there and the items about q (a
/// region's blend edges, the ceilings' segments), and its cause. The ground (the terrain and the slope rules)
/// stays over the floor of a bore and under the ceiling.
fn by_label(
    b: &Block,
    q: [f64; 2],
    recs: &[Rec],
    items: &Items,
    label: Option<u32>,
    t: f64,
    p: &HeightRules,
) -> (Height, Cause) {
    let words = b.w;
    let lw = |k: usize| label.map_or(u32::MAX, |id| words[words[5] as usize + LABEL * id as usize + k]);
    let rule = if label.is_some() { lw(0) >> 24 } else { 0 };
    let height =
        |h: f64, kind: Kind, by: Option<u32>| Height { h, kind, owner: by.unwrap_or(u32::MAX), step: Step::None };
    if rule <= 1 {
        let cover = BORES && label.is_some() && lw(0) & 0xff == Surface::Cover as u32;
        let ((h, cause), kind) =
            if rule == 0 { ((t, NO_CAUSE), Kind::Terrain) } else { (slope(b, q, t, p, cover), Kind::Slope) };
        let c = ceiling(b, q, items.segs, p);
        // Behind a portal line every face of storey 0's ground (the cover, the terrain and the slopes) reads one rule:
        // its own over the floor bound (`floor`), with no cut of the way that enters; in front of it the way keeps its
        // cut. So the cover and the ground beside it meet with no step. It yields to a deck only under the deck's own
        // stroke: past it the deck's ceiling shapes the free ground, and the cover's own corners carry the step.
        // Comparisons, not `max`: an unknown terrain (NaN) stays unknown.
        let ground = BORES && (lw(2) == u32::MAX || b.line(lw(2) as usize).storey == 0);
        let f = if ground { floor(b, q, items.segs, t, p, cover) } else { f64::NEG_INFINITY };
        let c = if f > c { under_decks(b, q, items.segs, p) } else { c };
        let (h, cause) = if f > h { (f, Cause { floor: true, ..NO_CAUSE }) } else { (h, cause) };
        if c < h {
            return (height(c, kind, None), Cause { ceiling: true, ..NO_CAUSE });
        }
        return (height(h, kind, cause.by), cause);
    }
    // A bore's floor stands on its bore's own line as the floor bound reads it (`floor_at`): no other bore blends into
    // it, and the cover over it holds the least room.
    if BORES && rule == 2 && lw(2) != u32::MAX && b.line(lw(2) as usize).storey < 0 {
        if let Some(z) = floor_at(b, q, items.segs, b.way(lw(2)), p) {
            return (height(z, Kind::Paved, Some(lw(2))), Cause { by: Some(lw(2)), ..NO_CAUSE });
        }
    }
    let host = host(recs, lw(2));
    let water = b.water(lw(2));
    if rule == 3 && recs.iter().any(|r| r.water == water) {
        // A blend face (a junction's region or shoulder band, a joint's face, a platform) has no host: every record of
        // its kind present takes part by the painter's priorities, and the face relates its arms, so they meet in it
        // whichever lies nearest. With no record of its kind it is a host missing: the plain terrain.
        let id = label.unwrap_or(u32::MAX);
        let arms = arms_of(words, recs, id);
        let h = region(b, q, recs, (id, arms, paved_as(recs, usize::MAX, arms, water, p)), items.blend, water, p);
        return (height(h, Kind::Paved, host.map(|o| recs[o].line)), Cause { arms, ..NO_CAUSE });
    }
    match host {
        Some(o) => {
            let line = recs[o].line;
            let h = if rule == 4 {
                // A slab: its host's field, faded to the paved faces beside it as theirs is, and the kerb's rise.
                let id = label.unwrap_or(u32::MAX);
                let own = (id, arms_of(words, recs, id), paved(recs, o, p));
                region(b, q, recs, own, items.blend, water, p) + kerb::rise(b, q, line)
            } else {
                paved(recs, o, p)
            };
            (height(h, Kind::Paved, Some(line)), Cause { by: Some(line), ..NO_CAUSE })
        }
        // A host missing from the records: a fault (`check::Scan::host_missing`).
        None => (height(t, Kind::Paved, None), NO_CAUSE),
    }
}
