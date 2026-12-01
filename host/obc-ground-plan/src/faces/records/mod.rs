//! The records of a cell: its candidates with the data that `decide` reads, listed per bin, so that
//! a reader gives any point the overlay's label by the overlay's own decision, near and far.
//!
//! A block is little-endian words; coordinates are frame units from the cell's origin. A change of
//! the layout changes `MAGIC`.
//!
//! | Words | Holds |
//! | --- | --- |
//! | head | `HEAD` words: `MAGIC`; the counts of candidates, labels and lines; the offsets of the candidates, labels, lines, samples, extras and bin headers; the cell's row of zoom 16; the offset of the blend edges; the offset of the junction table and the count of its records; the offset of the outline edges; the offset of the sidewalks' table |
//! | rules | `heights::RULES` words: the rule values of the heights (`HeightRules::words`) |
//! | candidates | `CAND` words each: kind, key, glob order, label, line, then offset and count of its discs, beyond cuts and parts in the extras |
//! | labels | `LABEL` words each: surface, owner kind, rank, height rule; owner id (a junction's: the index of its junction record); material line; rail line of a crossing; 4 host lines (a forecourt's: its lanes'); 4 other lines (none for a junction: its record holds its arms) |
//! | lines | `LINE` words each, one per leg of a way (`legs`), a way's legs in order, the water after the ways: way, finish code (0 for water) with flags, material and the leg (`LEG_SHIFT`), first sample, sample count, cut, fill, reach (m), the painter's rank (0 for a forecourt, the approach of a clear opening, else the class rank + 1), shoulder, verge (m), return grade, half-width (m), the kind of each end, the steepest fill and cut, the fill's rise and crest (m); then the ceiling lines (`CEILING`), whose cut and fill words hold their flat ends and whose return grade holds their drop |
//! | samples | `SAMPLE` words each: x, y, half-width (units), metres along, glob order, height, bank, grade, mitre direction x, y, health radius left and right (units) |
//! | extras | discs (`DISC` words), beyond cuts (a cut and a label), parts (a way and two cuts, each with a flag) |
//! | junctions | the table, a word per junction record: its offset; then the records (`junction`) |
//! | sidewalks | the ramps' `end_slope` and `end_round_m`, the count of record lines R; per record line `WALK_LINE` words: its first rule (bits 0-19) and its count of rules, its class's sidewalk width in cm (low half), kerb rise in mm (bits 16-23) and kerb top's width in cm; then the rules, `WALK_RULE` words each: the tip x, y (units), its unit direction (`pack2x16snorm`), the width there in cm (low half), whether its slab lies on the direction's left (bit 16) and how far across it reaches in cm (bits 17-31) (`walk::End`) |
//! | blend edges | `BLEND` words each: the ends a (x, y) and b (x, y) as i32 bits, the label of the blend face, the label of the face beyond (u32::MAX for terrain) |
//! | outline edges | `EDGE` words each (`edge_ends`, `edge_line`): the end a (x, y) as i32 bits with the paved face on the left; b − a as two i16 (x low); the host line, low half, and the terrain's grade outward at a in 1/`GRADE_STEPS` (i16, `i16::MIN` unknown), high half; the paved height at a and at b; the plain terrain where the cones from a and from b start to let go (NaN unknown); the grade at b, low half, and the turn at b in 1/`TURN_STEPS` of π (i16, `i16::MIN` none), high half; the turn at a, low half |
//! | bins | `BINS`² headers of `HEADER` words (the first word of the bin's items; the counts of items and segments; of height segments and height discs; the words of the items and the count of blend edges), then per bin its candidate items, segments, height segments, height discs, blend edges, and in half words (the first low) the count of its outline edges followed by them |
//!
//! Floats are f32 bits. A side is right or left of the line's direction in frame axes (y south).
//! A candidate item is its index with its winding number at the bin's reference point (its middle
//! plus half a unit) + 128 << 16, its run count, then per run a vertex count and the vertices (x, y)
//! of a ring's consecutive edges that meet the bin grown by `MARGIN_M`. The vertices are the rings'
//! own, so two cells hold the same edges. A segment item `line | sample << 16` is the centre line
//! from that sample to the next. A blend edge is an edge of the overlay's faces between a blend face
//! (a junction's region or band, a joint's face, a platform) and a face of another label, with the blend face on its left (the side
//! where cross(b − a, q − a) > 0); a bin lists by index every one within `MARGIN_M` of its square. A
//! bin lists by index every outline edge within its host's reach of its square, by host line.
//! Two cells give a point the same distance to the blend edges, bit for bit below
//! `heights.region_fade_m` and within `check::BLEND_TOL` up to `MARGIN_M`: past that, an edge may end
//! elsewhere. Snap rounding does not guarantee the bits; the border check holds them.

pub mod check;
pub mod far;
mod storeys;

pub use far::far_block;
pub use storeys::storeys;

use std::collections::BTreeMap;
use std::f64::consts::PI;

use super::geom::P;
use super::heights::{self, Height, Items};
use super::legs::{self, Legs};
use super::points::Circle;
use super::stroke::union;
use super::walk::Ends;
use super::{
    band, candidates, near_only, sample_at, snap, Cand, FacePlan, Glob, HeightRule, Label, Mouth, Owner, PlanRules,
    Rules, Sliced, Surface, WayLine, LAYERS, OUTSIDE, SLOPE,
};
use crate::frame::{metres_per_unit, CellKey, GlobalPoint, CELL_UNITS};
use crate::graph::{Level, WayGraph};
use crate::sections::{Finish, Material, WaySection};
use crate::CellInput;

/// "OBR" and the layout's version.
pub const MAGIC: u32 = 0x4f42_5218;

/// Whether a junction's guest `g` stops at its best host `h`: a way with round corners whose pair's
/// mouth in `plan.json` is `stop`, and whose look (finish and material) is not the host's or whose
/// finish keeps its tread (`tread_finishes`). The paint gives the face beside such an arm its own
/// look up to the route's edge. A `reach` pair keeps the junction's look.
fn stops(plan: &PlanRules, h: &WaySection, g: &WaySection) -> bool {
    let tread = g.material == Material::Finish && g.finish.is_some_and(|f| plan.keeps_tread(f));
    (tread || (g.finish, g.material) != (h.finish, h.material))
        && g.corner_radius_m.max(g.corner_radius_walk_m) > 0.0
        && plan.pair(h.group, g.group).mouth == Mouth::Stop
}
/// Bins per side of the cell square: 4,096 frame units, about 6.5 m.
pub const BINS: i32 = 64;
pub const BIN_UNITS: i32 = CELL_UNITS as i32 / BINS;
/// A bin lists every candidate edge within this of its square: the reach of the anti-aliasing and
/// of the edge lines.
pub const MARGIN_M: f64 = 3.0;
/// A bin lists every centre-line segment within this past the way's half-width: the paint reads
/// the metres across and along of the label's way.
pub const LINE_PAD_M: f64 = 3.0;
/// The heights read a line's segments and the discs within its slope reach and this past a bin.
pub const HEIGHT_PAD_M: f64 = 1.0;
pub const HEAD: usize = 16;
pub const CAND: usize = 11;
pub const LABEL: usize = 12;
pub const LINE: usize = 18;
pub const SAMPLE: usize = 12;
/// Centre, radius, the line at each foot, the centre and radius of its pair's corner round.
pub const DISC: usize = 8;
pub const BEYOND: usize = 5;
pub const PART: usize = 11;
pub const BLEND: usize = 6;
pub const EDGE: usize = 10;
pub const WALK_LINE: usize = 2;
pub const WALK_RULE: usize = 4;
/// An outline edge's turn at an end in these steps per π radians (`i16`; `i16::MIN`: no edge goes on there).
pub const TURN_STEPS: f64 = 32767.0;
/// A junction record: node x, y; the arm count (bits 0-7) and the graph junction (bits 16-31); then
/// `JR_ARM` words per arm in the graph's order: its record line (bits 0-15) with `ARM_HOST` and
/// `ARM_STOP`; its node sample (bits 0-15) and its last sample (bits 16-31), the first past its seam,
/// both of the record line; its unit direction at the node (`pack2x16snorm`).
pub const JR: usize = 3;
pub const JR_ARM: usize = 3;
pub const ARM_HOST: u32 = 1 << 16;
/// A guest of another look than the host that stops at it (`stops`).
pub const ARM_STOP: u32 = 1 << 17;
/// Offset, candidate items << 16 | segment items, height segment items << 16 | height disc items,
/// blend edge items.
pub const HEADER: usize = 4;

/// Candidate kinds.
pub const WAY: u32 = 0;
pub const POINT: u32 = 1;
pub const REGION: u32 = 2;
pub const BAND: u32 = 3;
pub const FILL: u32 = 4;
/// The paved outline: the union of the paving candidates, for the distance to the road's edge. It
/// takes no part in the decision.
pub const OUTLINE: u32 = 5;

/// Owner kinds.
pub const TERRAIN: u32 = 0;
pub const WAY_OWNER: u32 = 1;
pub const JUNCTION: u32 = 2;
pub const PLATFORM: u32 = 3;

/// Line flags above the finish code's byte: a rail line, a way that wears lines, one that looks as a
/// motorway, a wall class, line water, a path (`WaySection::path`); and from `MATERIAL_SHIFT` its top's
/// `sections::Material` (4 bits).
pub const RAIL: u32 = 1 << 8;
pub const MARKED: u32 = 1 << 9;
pub const MOTORWAY: u32 = 1 << 10;
/// A class with a wall at its edge where a higher line's bank needs one (`leg_wall`).
pub const WALL: u32 = 1 << 11;
/// A deck way over storey 0, after every line of storey 0: the ground stays under its underside
/// (`heights::ceiling`). Its word 10 holds the drop from its surface to that bound, the deck's depth and
/// `ceiling_gap_m`; its words 4 and 5 the unit normal into it of its stroke's flat end at its start and at its
/// end (`pack2x16snorm`): the end line of the ground way that ends there, or the mitre with another deck that
/// ends there, whichever lies nearest the deck's chord and within `FLAT_TURN_DEG` of it, else square to the
/// deck's own chord. Its samples' half-width is its stroke's: its paved layers' and `edge_band_m`. No reader of
/// storey 0 takes it as a way.
pub const CEILING: u32 = 1 << 12;
/// Line water: a painter reads only the records of its host's kind, water or not.
pub const WATER: u32 = 1 << 13;
pub const PATH: u32 = 1 << 14;
/// A line of a storey over the ground (`storeys`), after the ceiling lines: one leg, whose leg bits (from
/// `LEG_SHIFT`) hold its storey. Only a reader of that storey's labels takes it as a way.
pub const STOREY: u32 = 1 << 15;
/// A deck's stroke ends flat on an end line within this turn of its chord: past it the two ways meet side by
/// side, and the stroke ends square to its own chord.
pub const FLAT_TURN_DEG: f64 = 45.0;

/// The farthest from a ceiling line's end segment that its term in `heights::decks` holds the ground, for its
/// stroke's half-width `half` and the release `release` (one unit for both). The end segment goes on along its
/// chord until q lies `release` past the flat end, whose normal turns up to `FLAT_TURN_DEG` (θ) from the chord,
/// and holds q within `half + release` across the chord: so q lies at most `(release + (half + release)·sin θ) /
/// cos θ` along the chord behind the end sample. Every other segment holds q within `half + release` of itself.
pub(crate) fn ceiling_end_reach(half: f64, release: f64) -> f64 {
    let theta = FLAT_TURN_DEG.to_radians();
    libm::hypot((release + (half + release) * libm::sin(theta)) / libm::cos(theta), half + release)
}
pub const MATERIAL_SHIFT: u32 = 16;
/// A line of a bridge's ground stretch (an open part of a bridge way, `graph::level_tags::split`): a wall at its edge
/// is the bridge's, of concrete.
pub const BRIDGE_GROUND: u32 = 1 << 20;
/// A storey's line: what its deck is made of (`deck::Build`, 2 bits from here) and whether its top is of planks.
pub const BUILD_SHIFT: u32 = 21;
pub const PLANKS: u32 = 1 << 23;
/// The leg of a line's way, from 0 in the way's direction, in the bits from this one of its finish word.
pub const LEG_SHIFT: u32 = 24;
// The fields of a line's finish word: the finish code, each flag, the material and the leg. No two
// overlap; a new flag joins this list.
const _: () = {
    let fields = [
        0xff,
        RAIL,
        MARKED,
        MOTORWAY,
        WALL,
        CEILING,
        WATER,
        PATH,
        STOREY,
        0xf << MATERIAL_SHIFT,
        BRIDGE_GROUND,
        3 << BUILD_SHIFT,
        PLANKS,
        u32::MAX << LEG_SHIFT,
    ];
    let (mut seen, mut i) = (0u32, 0);
    while i < fields.len() {
        assert!(seen & fields[i] == 0, "two fields of a line's finish word overlap");
        seen |= fields[i];
        i += 1;
    }
};

/// End kinds of a line: a free (round) end, an arm of a junction or joint or the cut where the next
/// or the previous leg of its way goes on (`legs`), a level change to a tunnel or a gallery, and one to a
/// deck, where the paved layers end square on the end line and the slope runs round it.
pub const FREE: u32 = 0;
pub const MEETS: u32 = 1;
pub const LEVEL: u32 = 2;
pub const DECK: u32 = 3;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecordStats {
    pub cands: u32,
    pub labels: u32,
    pub lines: u32,
    pub samples: u32,
    pub bins_used: u32,
    pub bin_items: u32,
    pub bin_edges: u32,
    /// The most words of one bin.
    pub max_bin_words: u32,
}

pub struct Records {
    pub cell: CellKey,
    pub words: Vec<u32>,
    pub stats: RecordStats,
}

/// A cell's faces, its records near and far, and its far block, from one pass of candidates and one
/// slice.
pub struct Built {
    pub faces: FacePlan,
    pub near: Records,
    /// For points where a pixel spans more than the band layers' detail: the near candidates without
    /// the band layers. A point that the near records give no band layer's label has the same label.
    /// It has no slope faces, so it carries no outline edges.
    pub far_records: Records,
    /// The far block (`far`) of the near records' lines.
    pub far_block: Result<Vec<u32>, String>,
}

/// The faces and records of one cell and level. `slopes = false` leaves out the slope layer.
pub fn build(graph: &WayGraph, input: &CellInput, rules: &Rules, cell: CellKey, level: i8, slopes: bool) -> Built {
    let (faces, near, far_records, far_block, _) = pass(graph, input, rules, cell, level, slopes, true);
    Built { faces, near, far_records: far_records.expect("asked for"), far_block }
}

/// The faces, near records and far block of `build`, without the far records, which a viewer's cell
/// does not read. An error of the far block leaves the near records.
pub fn near(
    graph: &WayGraph,
    input: &CellInput,
    rules: &Rules,
    cell: CellKey,
    level: i8,
    slopes: bool,
) -> (FacePlan, Records, Result<Vec<u32>, String>) {
    let (faces, near, _, far_block, _) = pass(graph, input, rules, cell, level, slopes, false);
    (faces, near, far_block)
}

/// The storey under the ground in a cell, from the slice that it shares with storey 0 (the one map): its faces, its
/// records (a block of its own, which `storeys` merges), and the floors in front of the portal lines (faces of
/// storey-0 labels under a way on top).
pub struct Under {
    pub faces: FacePlan,
    pub records: Vec<u32>,
    pub wedges: FacePlan,
}

/// `near` of storey 0, with the storey under the ground from the same slice where the graph has a bore.
pub fn near_under(
    graph: &WayGraph,
    input: &CellInput,
    rules: &Rules,
    cell: CellKey,
) -> (FacePlan, Records, Result<Vec<u32>, String>, Option<Under>) {
    let (faces, near, _, far_block, under) = pass(graph, input, rules, cell, 0, true, false);
    (faces, near, far_block, under)
}

/// What a pass gives (`pass`).
type Passed = (FacePlan, Records, Option<Records>, Result<Vec<u32>, String>, Option<Under>);

/// One pass of candidates and one slice: the faces, the near records, with `far_records` the far
/// records, and the far block of the candidates' lines, the lines of `level` (`far_block` gives level
/// 0's, as every build asks).
fn pass(
    graph: &WayGraph,
    input: &CellInput,
    rules: &Rules,
    cell: CellKey,
    level: i8,
    slopes: bool,
    far_records: bool,
) -> Passed {
    let mut c = candidates(graph, input, rules, cell, level, if slopes { LAYERS } else { SLOPE }, true, None);
    // With the bores, storey 0 and the storey under it are two labellings of one slice. A cell whose graph has no bore
    // takes the path of a build with no bores.
    let bores = (crate::graph::BORES && level == 0 && crate::faces::any_bore(graph))
        .then(|| candidates(graph, input, rules, cell, -1, LAYERS, true, Some(&c.lines)))
        .filter(|u| !u.cands.is_empty());
    let s = match &bores {
        Some(u) => Sliced::joint(&c, u),
        None => Sliced::new(&c),
    };
    let (faces, storeys) = s.cells(&c, cell, level);
    let map = s.map();
    let ceilings = if level == 0 { super::ceiling_lines(graph, input, rules, cell) } else { Vec::new() };
    let plan = s.plan(cell, level, &map, &s.labels);
    let near = encode(cell, graph, input, rules, (&c.lines, &ceilings), (&c.cands, &c.walk_ends), &plan, true);
    let under = bores.as_ref().zip(storeys).map(|(u, (faces, wedges))| {
        let plan = s.plan(cell, -1, &map, &s.under);
        let records = encode(cell, graph, input, rules, (&u.lines, &[]), (&u.cands, &u.walk_ends), &plan, false).words;
        Under { faces, records, wedges }
    });
    // The far block and the far level hold no water: their lines are the way lines.
    let far_block = far::encode(cell, graph, input, rules, &c.lines[..c.ways]);
    let records = far_records.then(|| {
        let labels = c.far(&s);
        c.cands.retain(|c| !near_only(c));
        let plan = s.plan(cell, level, &map, &labels);
        encode(cell, graph, input, rules, (&c.lines[..c.ways], &[]), (&c.cands, &c.walk_ends), &plan, false)
    });
    (faces, near, records, far_block, under)
}

/// How far an outline edge's cones reach: the greatest slope reach of a class or a water row. The
/// candidates are the neighbours' own only up to `MARGIN_M` past the cell (the input margin holds no more
/// past the faces' longest chain), so past it two cells hold the same outline edges only as far as the
/// border check shows.
pub fn outline_m(sections: &crate::sections::Sections) -> f64 {
    let ways = (0..).map_while(|rank| sections.class_faces(rank)).map(|c| c.reach_m);
    ways.chain(sections.bank_reaches()).fold(0.0, f64::max)
}

/// Frame units of `m` metres at the cell's edge nearer the pole: at least `m` at every point of it, so
/// a bin lists every outline edge whose cones reach a point of it.
fn outline_units(cell: CellKey, m: f64) -> f64 {
    let o = cell.origin();
    let pole = if o.y < 1 << (crate::frame::FRAME_BITS - 1) { o.y } else { o.y + CELL_UNITS };
    m / metres_per_unit(pole)
}

/// The words of a block's outline edges.
pub fn outline_words(words: &[u32]) -> &[u32] {
    &words[words[14] as usize..words[9] as usize]
}

/// An outline edge's grade in these steps per metre (`i16`; `i16::MIN` unknown).
pub const GRADE_STEPS: f64 = 4096.0;

/// The ends a and b of an outline edge's words (`EDGE`): b as its offset from a.
pub fn edge_ends(e: &[u32]) -> (P, P) {
    let a = [e[0] as i32, e[1] as i32];
    (a, [a[0] + i32::from(e[2] as u16 as i16), a[1] + i32::from((e[2] >> 16) as u16 as i16)])
}

/// The host line of an outline edge's words.
pub fn edge_line(e: &[u32]) -> u32 {
    e[3] & 0xffff
}

/// Segment ab cut where it crosses the lines of the bin grid: its ends and the crossings in order from a,
/// each rounded to the nearest unit from the exact line. Each piece lies in one bin. The cell origins lie
/// on the grid, so the grid is global, and two cells that hold segments of one line cut them at the same
/// points, whatever ends each of them sees.
fn bin_cuts(a: P, b: P) -> Vec<P> {
    let (a64, d) = (a.map(i64::from), [i64::from(b[0] - a[0]), i64::from(b[1] - a[1])]);
    let unit = i64::from(BIN_UNITS);
    // The crossings of one axis's grid lines in order from a: the share num / |d[axis]| of ab and the point.
    let crossings = |axis: usize| -> Vec<(i64, P)> {
        let (lo, hi) = (a64[axis].min(a64[axis] + d[axis]), a64[axis].max(a64[axis] + d[axis]));
        let (den, o) = (d[axis].abs(), 1 - axis);
        let mut out: Vec<(i64, P)> = (lo.div_euclid(unit) + 1..=(hi - 1).div_euclid(unit))
            .map(|k| {
                let num = (k * unit - a64[axis]) * d[axis].signum();
                // The other coordinate on the line through a and b, (a·den + num·d) / den, rounded half up.
                let other = (2 * (a64[o] * den + num * d[o]) + den).div_euclid(2 * den);
                let mut q = [(k * unit) as i32; 2];
                q[o] = other as i32;
                (num, q)
            })
            .collect();
        if d[axis] < 0 {
            out.reverse();
        }
        out
    };
    let (x, y) = (crossings(0), crossings(1));
    let (mut i, mut j, mut out) = (0, 0, vec![a]);
    while i < x.len() || j < y.len() {
        let take_x = j == y.len() || (i < x.len() && x[i].0 * d[1].abs() <= y[j].0 * d[0].abs());
        out.push(if take_x { x[i].1 } else { y[j].1 });
        (i, j) = if take_x { (i + 1, j) } else { (i, j + 1) };
    }
    out.push(b);
    out.dedup();
    out
}

/// Per bin the outline edges (by index, under 2^16) within their host's reach of its square, in the
/// order of their host lines. `reach`: a record line's slope reach in metres.
fn outline_bins(cell: CellKey, edges: &[u32], reach: &dyn Fn(u32) -> f64) -> Vec<Vec<u32>> {
    let mut bins: Vec<Vec<(u32, u32)>> = vec![Vec::new(); (BINS * BINS) as usize];
    let all = edges.as_chunks::<EDGE>().0;
    crate::probe::field(crate::probe::Field::OutlineEdges, all.len());
    assert!(all.len() < 1 << 16, "a cell's outline edges overflow a bin's half words");
    for (k, e) in all.iter().enumerate() {
        let (a, b) = edge_ends(e);
        let (a, b) = ([f64::from(a[0]), f64::from(a[1])], [f64::from(b[0]), f64::from(b[1])]);
        let r = outline_units(cell, reach(edge_line(e)));
        let bx = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])];
        let Some((c, rows)) = bins_of(bx, r) else { continue };
        for row in rows[0]..=rows[1] {
            for col in c[0]..=c[1] {
                if near_box(a, b, square(col, row, 0.0), r) {
                    bins[(row * BINS + col) as usize].push((edge_line(e), k as u32));
                }
            }
        }
    }
    bins.into_iter()
        .map(|mut v| {
            v.sort_unstable();
            v.into_iter().map(|(_, k)| k).collect()
        })
        .collect()
}

/// Whether segment ab comes within r of the box [x0, y0, x1, y1]: an end lies within r of it, a corner
/// within r of the segment, or the segment meets it. Squared distances, no roots.
fn near_box(a: [f64; 2], b: [f64; 2], bx: [f64; 4], r: f64) -> bool {
    let r2 = r * r;
    let to_box = |p: [f64; 2]| {
        let (dx, dy) = ((bx[0] - p[0]).max(p[0] - bx[2]).max(0.0), (bx[1] - p[1]).max(p[1] - bx[3]).max(0.0));
        dx * dx + dy * dy
    };
    if to_box(a) <= r2 || to_box(b) <= r2 {
        return true;
    }
    let u = [b[0] - a[0], b[1] - a[1]];
    let l2 = u[0] * u[0] + u[1] * u[1];
    let to_seg = |q: [f64; 2]| {
        let t = if l2 > 0.0 { (((q[0] - a[0]) * u[0] + (q[1] - a[1]) * u[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
        let (dx, dy) = (q[0] - a[0] - t * u[0], q[1] - a[1] - t * u[1]);
        dx * dx + dy * dy
    };
    let corners = [[bx[0], bx[1]], [bx[2], bx[1]], [bx[0], bx[3]], [bx[2], bx[3]]];
    corners.iter().any(|&c| to_seg(c) <= r2)
        || clip([a[0] as i32, a[1] as i32], [b[0] as i32, b[1] as i32], bx).is_some()
}

/// An outline edge's height runs linearly between its ends: a rim splits at its middle while the paved
/// field leaves that line by more than this at the middle, or on a piece longer than `QUARTER_M` at
/// either quarter, down to `SPLIT_PAVED_MIN_M`: the slope starts from that line, so the paved side and
/// the slope side meet there with no step where the paved field bends. Half of the least step that the
/// heights check counts (`check::STEP_M`).
const SPLIT_M: f64 = 0.005;
/// The paved split stops at this length: a break of k m/m in the paved grade leaves k · L / 4 at a piece's
/// middle, so a shorter piece leaves its line by at most `check::STEP_M` where the grade breaks by up to
/// 2 m/m.
const SPLIT_PAVED_MIN_M: f64 = 0.02;
/// The ground's split (`SPLIT_GROUND_M`) goes down to this.
const SPLIT_MIN_M: f64 = 0.25;
/// A rim also splits while the ground where its cones let go leaves the line between its ends by more than
/// this: the cones read the need linearly between the ends, so a ground they did not see would move the
/// slope with the cuts.
const SPLIT_GROUND_M: f64 = 0.25;
/// The quarters find a field that crosses the line at the middle. Its offset there grows with the
/// cube of the piece's length, so a shorter piece reads its middle alone.
const QUARTER_M: f64 = 1.0;

/// The outline edges' words (`EDGE` each) of the near plan's rims (a, b, paved label, the paved face on
/// the left): the host line, the paved field at both ends (`heights::paved_end`) from the block so far
/// through the window's bins (`items`), so two cells give an end the same bits, and the plain terrain
/// where the host's cones start to let go (`ground`), and each end's turn to the edge that goes on from it.
/// The host is the face's material line, else the paved field's host at the middle of the rim's piece. A rim
/// splits at the bin grid (`bin_cuts`), then while the paved field or that ground leaves the line between a
/// piece's ends (`SPLIT_*`). An edge with an end where the face has no height of its own stays out: a fault
/// that `heights::check` counts.
fn outline_edges<'a>(
    words: &[u32],
    input: &CellInput,
    rules: &Rules,
    rims: &[(P, P, u32)],
    items: &dyn Fn([f64; 2]) -> Items<'a>,
) -> Vec<u32> {
    let origin = input.key.origin();
    let fp = |p: P| [f64::from(p[0]), f64::from(p[1])];
    // The terrain at whole-unit point x moved by d units: global whatever the cell.
    let terrain = |x: P, d: [f64; 2]| {
        let at = |o: i64, x: i32, d: f64| o + i64::from(x) + libm::round(d) as i64;
        let g = GlobalPoint { x: at(origin.x, x[0], d[0]), y: at(origin.y, x[1], d[1]) };
        input.terrain.height(g).unwrap_or(f64::NAN)
    };
    let mpu = |x: P| metres_per_unit(origin.y + i64::from(x[1]));
    let mut ends: BTreeMap<(P, u32), Option<Height>> = BTreeMap::new();
    let mut end =
        |p: P, id: u32| *ends.entry((p, id)).or_insert_with(|| heights::paved_end(words, fp(p), id, &items(fp(p))));
    // At point x of host line l's outline, along the line's frame there (not along the rim, so every rim
    // through x reads the same): the plain terrain where its cones start to let go, `go` metres out, as a mean
    // along the way with a tent weight over `go` metres each side, so the cones and walls follow the hillside
    // and not each bump of it; and the terrain's grade outward there. NaN unknown.
    let mut grounds: BTreeMap<(P, u32), [f64; 2]> = BTreeMap::new();
    let mut ground = |x: P, l: u32, go: f64| {
        *grounds.entry((x, l)).or_insert_with(|| {
            let Some((out, along)) = heights::frame(words, fp(x), l, &items(fp(x))) else { return [f64::NAN; 2] };
            let u = go / mpu(x);
            let at = |m: f64, s: f64| terrain(x, [out[0] * m + along[0] * s, out[1] * m + along[1] * s]);
            let (mut sw, mut sz) = (0.0, 0.0);
            for k in -2i32..=2 {
                let z = at(u, f64::from(k) * u / 3.0);
                if !z.is_nan() {
                    let w = f64::from(3 - k.abs());
                    (sw, sz) = (sw + w, sz + w * z);
                }
            }
            [if sw > 0.0 { sz / sw } else { f64::NAN }, (at(u, 0.0) - at(u / 2.0, 0.0)) / (go / 2.0)]
        })
    };
    let metres = |p: P, q: P| {
        libm::hypot(f64::from(q[0] - p[0]), f64::from(q[1] - p[1])) * metres_per_unit(origin.y + i64::from(p[1]))
    };
    // Whole-unit middles, the same in every cell.
    let mid = |p: P, q: P| [(p[0] + q[0]).div_euclid(2), (p[1] + q[1]).div_euclid(2)];
    // The rims' edges with a height at both ends: ends, host, paved heights, whether its face is a slab.
    let mut edges: Vec<(P, P, u32, [f64; 2], bool)> = Vec::with_capacity(rims.len());
    let cell = f64::from(CELL_UNITS as i32);
    for &(a, b, id) in rims.iter().filter(|(a, b, _)| a != b) {
        let material = label(words, id)[2];
        let slab = label(words, id)[0] & 0xff == Surface::Sidewalk as u32;
        let cuts = bin_cuts(a, b);
        for (&r0, &r1) in cuts.iter().zip(&cuts[1..]) {
            // The middle is the first point that the split reads.
            let host = if material != u32::MAX { material } else { end(mid(r0, r1), id).map_or(u32::MAX, |h| h.owner) };
            if host == u32::MAX {
                continue;
            }
            // A bin lists the edge within its host's reach: else the cell has no use for it.
            let reach = f32w(words[words[6] as usize + LINE * host as usize + 6]);
            if seg_box(r0, r1, [0.0, 0.0, cell, cell]) > outline_units(input.key, reach) {
                continue;
            }
            // The cones let go from this many metres.
            let go = reach * (1.0 - rules.plan.heights.fade_share);
            // The piece's edges from r0: an edge splits while the paved field, or the ground where its
            // cones let go, leaves the line between its ends.
            let mut pieces = vec![(r0, end(r0, id))];
            let mut ahead = vec![(r1, end(r1, id))];
            while let Some(&(q, hq)) = ahead.last() {
                let (p, hp) = pieces[pieces.len() - 1];
                let m = mid(p, q);
                let off = |x: P, f: f64, end: &mut dyn FnMut(P, u32) -> Option<Height>| match (hp, hq, end(x, id)) {
                    (Some(hp), Some(hq), Some(hx)) => (hx.h - (hp.h + f * (hq.h - hp.h))).abs() > SPLIT_M,
                    (hp, hq, hx) => hx.is_some() != (hp.is_some() && hq.is_some()),
                };
                let (gp, gq) = (ground(p, host, go)[0], ground(q, host, go)[0]);
                let mut bent = |x: P, f: f64| (ground(x, host, go)[0] - (gp + f * (gq - gp))).abs() > SPLIT_GROUND_M;
                let long = metres(p, q);
                let quarters = long > QUARTER_M;
                let split = (long > SPLIT_PAVED_MIN_M
                    && (off(m, 0.5, &mut end)
                        || (quarters && (off(mid(p, m), 0.25, &mut end) || off(mid(m, q), 0.75, &mut end)))))
                    || (long > SPLIT_MIN_M
                        && (bent(m, 0.5) || (quarters && (bent(mid(p, m), 0.25) || bent(mid(m, q), 0.75)))));
                if split {
                    ahead.push((m, end(m, id)));
                    continue;
                }
                pieces.push((q, hq));
                ahead.pop();
            }
            for w in pieces.windows(2) {
                if let ((p, Some(hp)), (q, Some(hq))) = (w[0], w[1]) {
                    if p != q {
                        edges.push((p, q, host, [hp.h, hq.h], slab));
                    }
                }
            }
        }
    }
    // Each end's turn to the one edge of the same host that goes on from it (a cut, a split or the rim's
    // corner) with the same paved height bits there: the angle between the two edges' integer directions, so
    // two cells that hold both give it alike. Where two faces of one host meet with two heights, the end has
    // none: a fan's far ray would be a step there, and a free end's full cone is continuous. A slab's end where an
    // edge of another face stands lower by a step (the kerb's end) turns back by half a turn: its cone covers no fan
    // and falls on past the end as a rock face, so the kerb's rise stands over no lower face past its corner.
    let mut at: BTreeMap<(P, u32, bool), Vec<usize>> = BTreeMap::new();
    for (k, e) in edges.iter().enumerate() {
        at.entry((e.0, e.2, true)).or_default().push(k);
        at.entry((e.1, e.2, false)).or_default().push(k);
    }
    // The edges of any host that start (their height 0) or end (their height 1) at x.
    let lower = |k: usize, x: P, h: f64| {
        let meet = at.range((x, 0, false)..=(x, u32::MAX, true));
        let mut ends = meet.flat_map(|(key, v)| v.iter().map(move |&j| (j, usize::from(!key.2))));
        edges[k].4 && ends.any(|(j, n)| j != k && edges[j].3[n] < h - heights::check::STEP_M)
    };
    let dir = |k: usize| [f64::from(edges[k].1[0] - edges[k].0[0]), f64::from(edges[k].1[1] - edges[k].0[1])];
    let turn = |from: [f64; 2], to: [f64; 2]| {
        let t = libm::atan2(from[0] * to[1] - from[1] * to[0], from[0] * to[0] + from[1] * to[1]);
        u32::from(libm::round(t / PI * TURN_STEPS).clamp(-TURN_STEPS, TURN_STEPS) as i16 as u16)
    };
    let (none, back) = (u32::from(i16::MIN as u16), u32::from(-(TURN_STEPS as i16) as u16));
    let mut out = Vec::with_capacity(EDGE * edges.len());
    for (k, &(p, q, host, h, _)) in edges.iter().enumerate() {
        let one = |key: (P, u32, bool), h: f64| {
            let there = |j: usize| edges[j].3[usize::from(!key.2)];
            at.get(&key).filter(|v| v.len() == 1).map(|v| v[0]).filter(|&j| f(there(j)) == f(h))
        };
        let turn_a =
            if lower(k, p, h[0]) { back } else { one((p, host, false), h[0]).map_or(none, |j| turn(dir(j), dir(k))) };
        let turn_b =
            if lower(k, q, h[1]) { back } else { one((q, host, true), h[1]).map_or(none, |j| turn(dir(k), dir(j))) };
        let go = f32w(words[words[6] as usize + LINE * host as usize + 6]) * (1.0 - rules.plan.heights.fade_share);
        let ([tp, gp], [tq, gq]) = (ground(p, host, go), ground(q, host, go));
        let grade = |g: f64| {
            let g = if g.is_nan() { i16::MIN } else { libm::round(g * GRADE_STEPS).clamp(-32767.0, 32767.0) as i16 };
            u32::from(g as u16)
        };
        let d = [q[0] - p[0], q[1] - p[1]].map(|v| u32::from(v as i16 as u16));
        crate::probe::field(crate::probe::Field::Line, host as usize);
        assert!(host < 1 << 16, "a cell's record lines overflow an outline edge's half word");
        out.extend([p[0] as u32, p[1] as u32, d[0] | d[1] << 16, host | grade(gp) << 16]);
        out.extend([f(h[0]), f(h[1]), f(tp), f(tq), grade(gq) | turn_b << 16, turn_a]);
    }
    out
}

fn f32w(w: u32) -> f64 {
    f64::from(f32::from_bits(w))
}

fn f(v: f64) -> u32 {
    (v as f32).to_bits()
}

/// A candidate's key as its word: rank, class, kind.
fn key_word(key: (u8, u8, u8)) -> u32 {
    u32::from(key.0) << 16 | u32::from(key.1) << 8 | u32::from(key.2)
}

fn kind(c: &Cand) -> u32 {
    if c.relabel.is_some() {
        REGION
    } else if c.fill.is_some() {
        FILL
    } else if band(c) {
        BAND
    } else if c.glob.is_none() {
        WAY
    } else {
        POINT
    }
}

/// Whether a candidate paves: a carriageway's label that is no band layer and relabels nothing.
fn paves(c: &Cand) -> bool {
    c.label.surface == Surface::Carriageway && !matches!(kind(c), REGION | BAND)
}

pub(super) fn label_words(l: &Label) -> [u32; 4] {
    let (kind, id) = match l.owner {
        Owner::Terrain => (TERRAIN, 0),
        Owner::Way(w) => (WAY_OWNER, w),
        Owner::Junction(j) => (JUNCTION, j),
        Owner::Platform(p) => (PLATFORM, p),
    };
    [
        l.surface as u32 | kind << 8 | u32::from(l.rank) << 16 | (l.rule as u32) << 24,
        id,
        l.material.unwrap_or(u32::MAX),
        l.crossing.unwrap_or(u32::MAX),
    ]
}

/// Segment ab clipped to the box [x0, y0, x1, y1], if they meet.
fn clip(a: P, b: P, bx: [f64; 4]) -> Option<([f64; 2], [f64; 2])> {
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    let (ax, ay) = (f64::from(a[0]), f64::from(a[1]));
    let (dx, dy) = (f64::from(b[0]) - ax, f64::from(b[1]) - ay);
    for (p, q) in [(-dx, ax - bx[0]), (dx, bx[2] - ax), (-dy, ay - bx[1]), (dy, bx[3] - ay)] {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else if p < 0.0 {
            t0 = t0.max(q / p);
        } else {
            t1 = t1.min(q / p);
        }
    }
    (t0 <= t1).then_some(([ax + t0 * dx, ay + t0 * dy], [ax + t1 * dx, ay + t1 * dy]))
}

/// The distance from segment ab to the box [x0, y0, x1, y1]: 0 where they meet.
fn seg_box(a: P, b: P, bx: [f64; 4]) -> f64 {
    if clip(a, b, bx).is_some() {
        return 0.0;
    }
    let (fa, fb) = ([f64::from(a[0]), f64::from(a[1])], [f64::from(b[0]), f64::from(b[1])]);
    let to_box = |p: [f64; 2]| {
        let dx = (bx[0] - p[0]).max(p[0] - bx[2]).max(0.0);
        let dy = (bx[1] - p[1]).max(p[1] - bx[3]).max(0.0);
        libm::hypot(dx, dy)
    };
    let corners = [[bx[0], bx[1]], [bx[2], bx[1]], [bx[0], bx[3]], [bx[2], bx[3]]];
    corners.into_iter().map(|q| seg_dist(fa, fb, q)).fold(to_box(fa).min(to_box(fb)), f64::min)
}

fn seg_dist(a: [f64; 2], b: [f64; 2], q: [f64; 2]) -> f64 {
    let u = [b[0] - a[0], b[1] - a[1]];
    let t = (((q[0] - a[0]) * u[0] + (q[1] - a[1]) * u[1]) / (u[0] * u[0] + u[1] * u[1]).max(1e-12)).clamp(0.0, 1.0);
    libm::hypot(q[0] - a[0] - t * u[0], q[1] - a[1] - t * u[1])
}

/// A bin's reference point less half a unit: its middle.
pub fn reference(i: i32) -> i32 {
    i * BIN_UNITS + BIN_UNITS / 2
}

/// The bin square [x0, y0, x1, y1] of column c and row r, grown by g units.
fn square(c: i32, r: i32, g: f64) -> [f64; 4] {
    let u = f64::from(BIN_UNITS);
    [f64::from(c) * u - g, f64::from(r) * u - g, f64::from(c + 1) * u + g, f64::from(r + 1) * u + g]
}

/// The bins whose square grown by g meets the box [x0, y0, x1, y1]: columns and rows, or none.
fn bins_of(bx: [f64; 4], g: f64) -> Option<([i32; 2], [i32; 2])> {
    bins_in(bx, g, 0)
}

/// `bins_of` over the cell's bins and `wide` more on each side (columns and rows from −`wide`).
fn bins_in(bx: [f64; 4], g: f64, wide: i32) -> Option<([i32; 2], [i32; 2])> {
    let (lo, hi) = (-f64::from(wide * BIN_UNITS), f64::from((BINS + wide) * BIN_UNITS));
    if bx[2] + g < lo || bx[3] + g < lo || bx[0] - g > hi || bx[1] - g > hi {
        return None;
    }
    let to = |v: f64| ((v / f64::from(BIN_UNITS)).floor() as i32).clamp(-wide, BINS - 1 + wide);
    Some(([to(bx[0] - g), to(bx[2] + g)], [to(bx[1] - g), to(bx[3] + g)]))
}

/// The bins of the build's window: the cell's and `wide` more on each side, row by row. The records keep
/// the cell's; the build reads the paved field at outline ends past the cell square from the others.
struct Window {
    wide: i32,
}

impl Window {
    fn side(&self) -> i32 {
        BINS + 2 * self.wide
    }

    fn len(&self) -> usize {
        (self.side() * self.side()) as usize
    }

    fn at(&self, col: i32, row: i32) -> usize {
        ((row + self.wide) * self.side() + col + self.wide) as usize
    }

    /// The window bin of a point (frame units), clamped to the window.
    fn of(&self, q: [f64; 2]) -> usize {
        let to = |v: f64| ((v / f64::from(BIN_UNITS)).floor() as i32).clamp(-self.wide, BINS - 1 + self.wide);
        self.at(to(q[0]), to(q[1]))
    }
}

/// The windings of rings at the reference point of each bin of columns c and rows r, as `find` reads
/// it: moved by (ε, ε²) in frame axes. Per row a horizontal line through the reference points in
/// doubled units (odd, so it meets no vertex), and the signed crossings east of each point, exact.
fn windings(rings: &[Vec<P>], c: [i32; 2], r: [i32; 2]) -> Vec<i32> {
    let cols = (c[1] - c[0] + 1) as usize;
    let mut out = vec![0; cols * (r[1] - r[0] + 1) as usize];
    for row in r[0]..=r[1] {
        let y = 2 * i64::from(reference(row)) + 1;
        let mut edges: Vec<([i64; 2], [i64; 2], i32)> = Vec::new();
        for ring in rings {
            for (i, &a) in ring.iter().enumerate() {
                let b = ring[(i + 1) % ring.len()];
                let (a, b) = ([2 * i64::from(a[0]), 2 * i64::from(a[1])], [2 * i64::from(b[0]), 2 * i64::from(b[1])]);
                if (a[1] < y) != (b[1] < y) {
                    edges.push((a, b, if b[1] > a[1] { 1 } else { -1 }));
                }
            }
        }
        for col in c[0]..=c[1] {
            let x = 2 * i64::from(reference(col)) + 1;
            // East of the point: (x at y) − x has the sign of num / (b.y − a.y). On the edge, the
            // moved point lies east of it.
            let east = |&(a, b, _): &&([i64; 2], [i64; 2], i32)| {
                let num = (a[0] - x) * (b[1] - a[1]) + (b[0] - a[0]) * (y - a[1]);
                num != 0 && (num > 0) == (b[1] > a[1])
            };
            out[(row - r[0]) as usize * cols + (col - c[0]) as usize] = edges.iter().filter(east).map(|e| e.2).sum();
        }
    }
    out
}

/// Per vertex of a line: the mitre direction (unit) and the health radius on the left and on the right
/// (units, 1e9 for none): the nearest crossing on that side of the mitre lines of the two quads that
/// meet at the vertex. The mitres follow the centre line's direction smoothed to a least radius
/// (`least`, units per vertex): between two vertices they turn by at most the chord over it, so two
/// neighbour mitre lines cross no nearer, and a mean over that length takes out the polyline's kinks.
/// A mitre stays within `tilt_deg` of both its chords (or the bisector's angle at a sharper vertex),
/// so where that does not reach the least radius the frame keeps its fold. The positions, and so the
/// road's outline, do not change.
fn mitres(p: &[P], least: &[f64], tilt_deg: f64) -> Vec<[f64; 4]> {
    let at = |k: usize| [f64::from(p[k][0]), f64::from(p[k][1])];
    let n = p.len();
    if n < 2 {
        return vec![[1.0, 0.0, 1e9, 1e9]; n];
    }
    // The chords' lengths and directions, unwrapped; a chord of no length keeps the one before it.
    let mut len = vec![0.0; n - 1];
    let mut dir = vec![0.0; n - 1];
    for k in 0..n - 1 {
        let d = [at(k + 1)[0] - at(k)[0], at(k + 1)[1] - at(k)[1]];
        len[k] = libm::hypot(d[0], d[1]);
        let raw = if len[k] > 0.0 {
            libm::atan2(d[1], d[0])
        } else if k > 0 {
            dir[k - 1]
        } else {
            0.0
        };
        dir[k] = if k == 0 { raw } else { dir[k - 1] + libm::remainder(raw - dir[k - 1], 2.0 * PI) };
    }
    // Per vertex the bisector's angle; per chord the most turn that the least radius allows.
    let beta: Vec<f64> = (0..n)
        .map(|i| match (i.checked_sub(1).and_then(|k| dir.get(k)), dir.get(i)) {
            (Some(a), Some(b)) => (a + b) / 2.0,
            (Some(a), None) | (None, Some(a)) => *a,
            (None, None) => 0.0,
        })
        .collect();
    let most: Vec<f64> = (0..n - 1).map(|k| len[k] / least[k].min(least[k + 1])).collect();
    // The best fit of the angles that turns by at most `most`: the mean of the greatest such function
    // below them and the least one above them.
    let (mut lo, mut hi) = (beta.clone(), beta.clone());
    for k in 0..n - 1 {
        lo[k + 1] = lo[k + 1].min(lo[k] + most[k]);
        hi[k + 1] = hi[k + 1].max(hi[k] - most[k]);
    }
    for k in (0..n - 1).rev() {
        lo[k] = lo[k].min(lo[k + 1] + most[k]);
        hi[k] = hi[k].max(hi[k + 1] - most[k]);
    }
    // A mitre stays within the tilt of both its chords, or as near to them as the bisector.
    let tilt = |i: usize, a: f64| {
        let (c0, c1) = (dir[i.saturating_sub(1)], dir[i.min(n - 2)]);
        let room = (tilt_deg.to_radians() - (c1 - c0).abs() / 2.0).max(0.0);
        a.clamp(beta[i] - room, beta[i] + room)
    };
    let fit: Vec<f64> = (0..n).map(|i| tilt(i, (lo[i] + hi[i]) / 2.0)).collect();
    // The mean of the piecewise linear angle over the least radius's arc about each vertex, the window
    // shrinking toward the ends, so an end keeps its chord's direction.
    let mut s = vec![0.0; n];
    let mut area = vec![0.0; n];
    for k in 0..n - 1 {
        s[k + 1] = s[k] + len[k];
        area[k + 1] = area[k] + len[k] * (fit[k] + fit[k + 1]) / 2.0;
    }
    let integral = |x: f64| {
        let k = s.partition_point(|&v| v <= x).clamp(1, n - 1) - 1;
        let f = if len[k] > 0.0 { ((x - s[k]) / len[k]).clamp(0.0, 1.0) } else { 0.0 };
        let v = fit[k] + f * (fit[k + 1] - fit[k]);
        area[k] + (x - s[k]).clamp(0.0, len[k]) * (fit[k] + v) / 2.0
    };
    let total = s.last().copied().unwrap_or(0.0);
    let t: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let half = (least[i] / 2.0).min(s[i]).min(total - s[i]);
            let a = if half > 0.0 {
                tilt(i, (integral(s[i] + half) - integral(s[i] - half)) / (2.0 * half))
            } else {
                beta[i]
            };
            [libm::cos(a), libm::sin(a)]
        })
        .collect();
    // Where the mitre lines of vertices i and i + 1 cross: the signed offset along i's left normal.
    let crossing = |i: usize| {
        let (ma, mb) = ([t[i][1], -t[i][0]], [t[i + 1][1], -t[i + 1][0]]);
        let den = ma[0] * mb[1] - ma[1] * mb[0];
        if den.abs() < 1e-12 {
            return f64::INFINITY;
        }
        let ab = [at(i + 1)[0] - at(i)[0], at(i + 1)[1] - at(i)[1]];
        (ab[0] * mb[1] - ab[1] * mb[0]) / den
    };
    (0..n)
        .map(|i| {
            let rho = |side: f64| {
                let near = [(i > 0).then(|| crossing(i - 1)), (i + 1 < n).then(|| crossing(i))];
                near.into_iter().flatten().filter(|c| c * side > 0.0).fold(1e9, |r: f64, c| r.min(c * side))
            };
            [t[i][0], t[i][1], rho(1.0), rho(-1.0)]
        })
        .collect()
}

/// The finish code of the viewer's looks: `Finish` in order from 1.
fn code(finish: Finish) -> u32 {
    Finish::ALL.iter().position(|&x| x == finish).map_or(0, |i| i as u32 + 1)
}

/// The words of the leg of a line from point `lo` to point `hi` (`legs`), with its first sample 0, and
/// of its samples. A leg is a line of its own: its ends at cuts meet the next legs, and its frame's mitres turn
/// as a line's that ends there. A taper's vertex between two graph samples takes their values at its
/// share of the segment. A forecourt has the painter's first rank, 0, every other line its class rank + 1.
fn line_words(
    line: &WayLine,
    (lo, hi): (usize, usize),
    graph: &WayGraph,
    input: &CellInput,
    rules: &Rules,
    order: &dyn Fn(&Glob) -> u32,
) -> (Vec<u32>, Vec<u32>) {
    let way = &graph.ways[line.way as usize];
    let sec = &line.sec;
    let flags = [
        (line.rail, RAIL),
        (sec.marked, MARKED),
        (sec.motorway, MOTORWAY),
        (sec.leg_wall, WALL),
        (sec.water, WATER),
        (sec.path, PATH),
        (way.level == Level::Ground && graph.parts[way.part as usize].level == Level::Deck, BRIDGE_GROUND),
    ];
    let flags = flags.iter().fold(0, |f, &(on, bit)| f | if on { bit } else { 0 });
    let finish = sec.finish.map_or(0, code) | flags | (sec.material as u32) << MATERIAL_SHIFT;
    let mut w = vec![line.way, finish, 0, (hi - lo + 1) as u32];
    w.extend([f(sec.cut), f(sec.fill), f(sec.reach_m), if line.approach { 0 } else { sec.rank as u32 + 1 }]);
    w.extend([f(sec.shoulder_m), f(sec.verge_m), f(sec.return_grade), f(sec.half_m)]);
    // An end meets a junction or a joint whose arms all lie on the way's level; a joint to a bridge or
    // a tunnel is a level change.
    let meets = |dir: i8, st: &crate::graph::Station| {
        let arm = |a: &crate::graph::Arm| a.way == line.way && a.dir == dir && a.at.span == st.span && a.at.u == st.u;
        let level = |arms: &[crate::graph::Arm]| arms.iter().any(arm) && arms.iter().all(|a| a.level == way.level);
        graph.junctions.iter().any(|j| level(&j.arms)) || graph.joints.iter().any(|j| level(&j.arms))
    };
    for (k, (dir, st)) in [(1i8, &way.from), (-1i8, &way.to)].into_iter().enumerate() {
        w.push(if [lo > 0, hi + 1 < line.p.len()][k] {
            MEETS
        } else if line.round[k] {
            FREE
        } else if meets(dir, st) {
            MEETS
        } else if line.deck[k] {
            DECK
        } else {
            LEVEL
        });
    }
    w.extend([f(sec.fill_max), f(sec.cut_max), f(sec.rise_m), f(sec.crest_m)]);
    let samples = &graph.samples[way.samples.start as usize..way.samples.end as usize];
    // Per vertex: its graph sample and its share of the segment to the next one.
    let mut share = vec![(0usize, 0.0f64); line.p.len()];
    for (k, win) in line.index.windows(2).enumerate() {
        let (a, b) = (line.p[win[0]], line.p[win[1]]);
        let len = libm::hypot(f64::from(b[0] - a[0]), f64::from(b[1] - a[1])).max(1e-9);
        for (j, s) in share.iter_mut().enumerate().take(win[1]).skip(win[0]) {
            let p = line.p[j];
            *s = (k, libm::hypot(f64::from(p[0] - a[0]), f64::from(p[1] - a[1])) / len);
        }
    }
    if let Some(&last) = line.index.last() {
        share[last] = (line.index.len() - 1, 0.0);
    }
    let origin = input.key.origin();
    // The frame's least radius: the half-width and the health's margin and width, so the frame has
    // full health over the whole carriageway.
    let health = rules.plan.heights.health_margin_m + rules.plan.heights.health_width_m;
    let least: Vec<f64> =
        (line.p.iter().zip(&line.h)).map(|(p, h)| h + health / metres_per_unit(origin.y + i64::from(p[1]))).collect();
    let mitres = mitres(&line.p[lo..=hi], &least[lo..=hi], rules.plan.heights.frame_tilt_deg);
    let mut s = Vec::with_capacity(SAMPLE * (hi - lo + 1));
    for (i, &p) in line.p.iter().enumerate().take(hi + 1).skip(lo) {
        let (k, x) = share[i];
        let (s0, s1) = (&samples[k], &samples[(k + 1).min(samples.len() - 1)]);
        let lerp = |a: f64, b: f64| a + x * (b - a);
        s.extend([p[0] as u32, p[1] as u32, f(line.h[i]), f(lerp(s0.along_m, s1.along_m)), order(&line.key[i])]);
        s.extend([f(lerp(s0.z_m, s1.z_m)), f(lerp(s0.bank, s1.bank)), f(lerp(s0.grade, s1.grade))]);
        s.extend(mitres[i - lo].map(f));
    }
    (w, s)
}

/// The words of a disc; `line` gives the record line of a line at a foot.
fn disc_words(d: &Circle, line: &dyn Fn(usize, P) -> u32) -> [u32; DISC] {
    let (c, r) = d.corner;
    let lines = [line(d.lines[0], d.feet[0]), line(d.lines[1], d.feet[1])];
    [d.centre[0] as u32, d.centre[1] as u32, f(d.radius), lines[0], lines[1], c[0] as u32, c[1] as u32, f(r)]
}

/// The words of a cut as the slice holds it: its ends snapped as the overlay's `past` reads them.
fn cut_words(cut: &[P; 2]) -> [u32; 4] {
    let (a, b) = (snap(cut[0]), snap(cut[1]));
    [a[0] as u32, a[1] as u32, b[0] as u32, b[1] as u32]
}

/// The block of a cell's candidates and plan, with its lines and its ceiling lines (`CEILING`).
#[allow(clippy::too_many_arguments)]
fn encode(
    cell: CellKey,
    graph: &WayGraph,
    input: &CellInput,
    rules: &Rules,
    (lines, ceilings): (&[WayLine], &[WayLine]),
    (cands, walk): (&[Cand], &Ends),
    plan: &FacePlan,
    with_outline: bool,
) -> Records {
    let origin = cell.origin();
    let mpu = metres_per_unit(origin.y + CELL_UNITS / 2);
    let units = |m: f64| m / mpu;
    // The window's bins reach past the cell square as far as the ends of the outline edges that a bin
    // lists: an edge reaches a bin's square within `outline_m`, and is a bin long at most (`bin_cuts`).
    let reach_units = outline_units(cell, outline_m(&rules.sections));
    let wide = if with_outline { (reach_units / f64::from(BIN_UNITS)).ceil() as i32 + 1 } else { 0 };
    let window = Window { wide };
    // The paved outline with the circles of its fans and rounds: one union, so the distance to the
    // road's edge has no seam inside the paved area.
    let paved: Vec<Vec<P>> = cands.iter().filter(|c| paves(c)).flat_map(|c| c.rings.iter().cloned()).collect();
    let outline = union(&paved, [0, 0]);
    let outline_discs: Vec<&Circle> = cands.iter().filter(|c| paves(c)).flat_map(|c| &c.discs).collect();
    // The global names in order: a way's at its samples, a point's at its position.
    let mut globs: Vec<Glob> =
        lines.iter().flat_map(|l| l.key.iter().copied()).chain(cands.iter().filter_map(|c| c.glob)).collect();
    globs.sort_unstable();
    globs.dedup();
    let order = |g: &Glob| globs.binary_search(g).unwrap() as u32;
    // One record line per leg of each line (`legs`): its line and its first and last point.
    let mut lines_w = Vec::new();
    let mut samples_w = Vec::new();
    let mut rec: Vec<(usize, usize, usize)> = Vec::new();
    let mut rec_of: Vec<u32> = Vec::with_capacity(lines.len());
    for (l, line) in lines.iter().enumerate() {
        rec_of.push(rec.len() as u32);
        for (leg, (lo, hi)) in legs::record_ranges(&line.spans, &line.cuts, line.p.len()).into_iter().enumerate() {
            let (mut w, s) = line_words(line, (lo, hi), graph, input, rules, &order);
            w[1] |= (leg as u32) << LEG_SHIFT;
            w[2] = (samples_w.len() / SAMPLE) as u32;
            lines_w.extend(w);
            samples_w.extend(s);
            rec.push((l, lo, hi));
        }
    }
    // The ceiling lines after them, each one leg (`faces::ceiling_lines`), with the drop in word 10.
    let heights = &rules.plan.heights;
    // The ground ways' deck end lines: their end point, the unit direction into the way.
    let ends: Vec<[f64; 5]> = lines.iter().flat_map(super::deck_ends).map(|e| e.1).collect();
    let unit = |v: [f64; 2]| {
        let len = libm::hypot(v[0], v[1]);
        (len > 1e-9).then(|| [v[0] / len, v[1] / len])
    };
    // Each ceiling line's ends: the end point and the unit chord into the line. Two decks that end at one point
    // end on their mitre, the bisector of their chords, so their strokes leave no notch on the outside of a bend.
    let chord = |line: &WayLine, at: usize, next: usize| {
        let (a, b) = (line.p[at], line.p[next]);
        let own = unit([f64::from(b[0] - a[0]), f64::from(b[1] - a[1])]).unwrap_or([1.0, 0.0]);
        (a, own)
    };
    let deck_chords: Vec<(usize, (P, [f64; 2]))> = (ceilings.iter().enumerate())
        .flat_map(|(k, l)| [(k, chord(l, 0, 1)), (k, chord(l, l.p.len() - 1, l.p.len() - 2))])
        .collect();
    for (c, line) in ceilings.iter().enumerate() {
        let (mut w, s) = line_words(line, (0, line.p.len() - 1), graph, input, rules, &|_| 0);
        let n = line.p.len();
        for (k, (at, next)) in [(0, 1), (n - 1, n - 2)].into_iter().enumerate() {
            let (a, own) = chord(line, at, next);
            let grounds =
                (ends.iter()).filter(|e| e[0] == f64::from(a[0]) && e[1] == f64::from(a[1])).map(|e| [-e[2], -e[3]]);
            let mitres = (deck_chords.iter())
                .filter(|&&(m, (p, _))| m != c && p == a)
                .filter_map(|&(_, (_, other))| unit([own[0] - other[0], own[1] - other[1]]));
            let flat = (grounds.chain(mitres))
                .map(|n| (n[0] * own[0] + n[1] * own[1], n))
                .filter(|&(c, _)| c >= libm::cos(FLAT_TURN_DEG.to_radians()))
                .max_by(|x, y| x.0.total_cmp(&y.0))
                .map_or(own, |(_, n)| n);
            // A portal's end is flat on the portal line: the direction that both strokes end on (`WayLine::end_dir`).
            let flat =
                line.end_dir[k]
                    .filter(|_| crate::graph::BORES)
                    .map_or(flat, |e| if k == 0 { e } else { [-e[0], -e[1]] });
            let snorm = |v: f64| u32::from(libm::round(v.clamp(-1.0, 1.0) * 32767.0) as i16 as u16);
            w[4 + k] = snorm(flat[0]) | snorm(flat[1]) << 16;
        }
        w[1] |= CEILING;
        w[2] = (samples_w.len() / SAMPLE) as u32;
        if super::in_bore(graph, line.way) {
            // A bore's floor line: the drop turned, its least room (the least bore and the roof's least plate, as the
            // test of a way on top), and in the rise word the most that it lifts the plain terrain.
            w[10] = f(-(line.sec.bore_least_m + line.sec.roof_least_m));
            w[16] = f(rules.structures.lift_max_m);
        } else {
            w[10] = f(graph.deck_depth(input, line.way, &line.sec) + heights.ceiling_gap_m);
        }
        lines_w.extend(w);
        samples_w.extend(s);
    }
    let rec_line = |l: usize, leg: u8| rec_of[l] + u32::from(leg);
    let rec_points = |r: usize| &lines[rec[r].0].p[rec[r].1..=rec[r].2];
    let of_way: BTreeMap<u32, u32> = lines.iter().enumerate().map(|(i, l)| (l.way, i as u32)).collect();
    let line_of =
        |w: Option<u32>, leg: u8| w.and_then(|w| of_way.get(&w)).map_or(u32::MAX, |&l| rec_line(l as usize, leg));
    // The leg of a line nearest a point: a disc's foot on its line's edge.
    let legs_of: Vec<Option<Legs>> = (lines.iter())
        .map(|l| {
            let reach = |o: P| l.leg_reach_m() / metres_per_unit(origin.y + i64::from(o[1]));
            (!l.cuts.is_empty()).then(|| Legs::new(&l.p, &l.cuts, &reach))
        })
        .collect();
    let foot_line = |l: usize, foot: P| {
        if l == usize::MAX {
            return u32::MAX;
        }
        let leg = legs_of[l].as_ref().map_or(0, |g| g.nearest([f64::from(foot[0]), f64::from(foot[1])]));
        rec_line(l, leg)
    };
    // The leg of an arm of a graph point: the one it leaves along.
    let arm_line = |a: &crate::graph::Arm, pos: P| {
        of_way.get(&a.way).map_or(u32::MAX, |&l| {
            let l = l as usize;
            rec_line(l, legs::leg(&lines[l].cuts, sample_at(graph, &lines[l], &a.at, pos), a.dir))
        })
    };
    // A label's words with its material and crossing as record lines.
    let mut labels: Vec<[u32; 4]> = Vec::new();
    let mut label_id = |l: &Label| {
        let mut w = label_words(l);
        w[2] = line_of(l.material, l.legs[0]);
        w[3] = line_of(l.crossing, l.legs[1]);
        labels.iter().position(|x| *x == w).unwrap_or_else(|| {
            labels.push(w);
            labels.len() - 1
        }) as u32
    };
    let mut cands_w = Vec::new();
    let mut extras: Vec<u32> = Vec::new();
    // Per candidate, the labels it can give a point: its own and those past its seams.
    let mut given: Vec<Vec<u32>> = Vec::with_capacity(cands.len());
    for c in cands {
        let k = kind(c);
        let own = label_id(&c.label);
        let discs = extras.len() as u32;
        extras.extend(c.discs.iter().flat_map(|d| disc_words(d, &foot_line)));
        let beyond = extras.len() as u32;
        let mut ids = vec![own];
        for (cut, l) in &c.beyond {
            let id = label_id(l);
            extras.extend(cut_words(cut));
            extras.push(id);
            ids.push(id);
        }
        given.push(ids);
        let parts_at = extras.len() as u32;
        let parts = c.relabel.as_deref().unwrap_or(&[]);
        for part in parts {
            extras.push(lines[part.line].way);
            for cut in &part.cuts {
                extras.push(u32::from(cut.is_some()));
                extras.extend(cut.as_ref().map_or([0; 4], cut_words));
            }
        }
        cands_w.extend([k, key_word(c.key), c.glob.as_ref().map_or(u32::MAX, order), own]);
        // A candidate with no global name of its own (a way's carriageway, slab or shoulder) takes its line's at q.
        cands_w.push(if c.glob.is_none() { rec_line(c.line, c.label.legs[0]) } else { u32::MAX });
        cands_w.extend([discs, c.discs.len() as u32, beyond, c.beyond.len() as u32, parts_at, parts.len() as u32]);
    }
    // The blend edges that a bin lists, each side of an edge between two labels whose face blends.
    let n_bins = (BINS * BINS) as usize;
    let margin = units(MARGIN_M);
    let mut blend: Vec<u32> = Vec::new();
    let mut bedges: Vec<Vec<u32>> = vec![Vec::new(); window.len()];
    // The paved outline near the cell (near level only): (a, b, paved label) with the paved face on the
    // left of a to b.
    let mut rims: Vec<(P, P, u32)> = Vec::new();
    for e in plan.edges.iter().filter(|e| e.left != OUTSIDE && e.right != OUTSIDE) {
        let (l, r) = (Label::of(&plan.faces[e.left as usize]), Label::of(&plan.faces[e.right as usize]));
        let (a, b) = (plan.vertices[e.a as usize], plan.vertices[e.b as usize]);
        let eb = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])].map(f64::from);
        let paved = |l: &Label| l.rule as u8 >= HeightRule::Owner as u8;
        // Water casts no cone into a culvert's zone: the slopes there rise from its sides only (`culverts`). Nor past
        // its end into a water area, where the area's water goes on (`faces::in_areas`): the ground there is the
        // terrain. The slope side of the edge, 4 units past its middle (past the snap's rounding), tells which part of the
        // line ends there.
        let in_area = |water: &Label, left: bool| {
            let Some(line) = water.material.and_then(|m| lines.iter().find(|x| x.way == m && x.sec.water)) else {
                return false;
            };
            let (fa, fb) = (a.map(f64::from), b.map(f64::from));
            let len = libm::hypot(fb[0] - fa[0], fb[1] - fa[1]).max(1e-9);
            let side = if left { 4.0 } else { -4.0 } / len;
            let n = [-(fb[1] - fa[1]) * side, (fb[0] - fa[0]) * side];
            line.in_area_at([0.5 * (fa[0] + fb[0]) + n[0], 0.5 * (fa[1] + fb[1]) + n[1]])
        };
        let hidden = [(l, r, false), (r, l, true)].iter().any(|(w, s, left)| {
            w.surface == Surface::Water
                && (s.surface == Surface::Zone || (s.surface == Surface::Slope && in_area(w, *left)))
        });
        if with_outline && paved(&l) != paved(&r) && !hidden && bins_of(eb, reach_units).is_some() {
            rims.push(if paved(&l) { (a, b, label_id(&l)) } else { (b, a, label_id(&r)) });
        }
        let Some((ec, er)) = bins_in(eb, margin + 1.0, window.wide).filter(|_| l != r) else { continue };
        let listed: Vec<usize> = (er[0]..=er[1])
            .flat_map(|row| (ec[0]..=ec[1]).map(move |col| (col, row)))
            .filter(|&(col, row)| clip(a, b, square(col, row, margin + 1.0)).is_some())
            .map(|(col, row)| window.at(col, row))
            .collect();
        for (region, other, a, b) in [(l, r, a, b), (r, l, b, a)] {
            // A slab fades to the paved faces beside it only: toward the ground, its edge is the slopes' outline. Its own
            // host's face counts too: on that edge the fade gives the host's surface exactly, so the kerb is the rise.
            let fades = region.rule == HeightRule::Blend || (region.rule == HeightRule::KerbOffset && paved(&other));
            if !fades || listed.is_empty() {
                continue;
            }
            let other = if other.surface == Surface::Terrain { u32::MAX } else { label_id(&other) };
            for &k in &listed {
                bedges[k].push((blend.len() / BLEND) as u32);
            }
            blend.extend([a[0] as u32, a[1] as u32, b[0] as u32, b[1] as u32, label_id(&region), other]);
        }
    }
    let discs = extras.len() as u32;
    extras.extend(outline_discs.iter().flat_map(|d| disc_words(d, &foot_line)));
    cands_w.extend([OUTLINE, u32::MAX, u32::MAX, u32::MAX, u32::MAX, discs, outline_discs.len() as u32, 0, 0, 0, 0]);
    // The shapes in bin order: the paved outline first, then the band layers, then the rest, so a
    // point far from the paved area reads only these first.
    let shapes: Vec<&Vec<Vec<P>>> = cands.iter().map(|c| &c.rings).chain(std::iter::once(&outline)).collect();
    let mut by_order = vec![cands.len()];
    by_order.extend((0..cands.len()).filter(|&c| kind(&cands[c]) == BAND));
    by_order.extend((0..cands.len()).filter(|&c| kind(&cands[c]) != BAND));
    let mut items: Vec<Vec<u32>> = vec![Vec::new(); n_bins];
    let mut n_items = vec![0u32; n_bins];
    let mut stats = RecordStats::default();
    for ci in by_order {
        let rings = shapes[ci];
        let bb = rings.iter().flatten().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| {
            [b[0].min(f64::from(p[0])), b[1].min(f64::from(p[1])), b[2].max(f64::from(p[0])), b[3].max(f64::from(p[1]))]
        });
        let Some((c, r)) = bins_of(bb, margin).filter(|_| bb[0] <= bb[2]) else { continue };
        let wind = windings(rings, c, r);
        let cols = (c[1] - c[0] + 1) as usize;
        // Per bin, the edges (ring, index) that meet its square grown by the margin and a unit.
        let mut edges: Vec<Vec<(usize, usize)>> = vec![Vec::new(); wind.len()];
        for (ri, ring) in rings.iter().enumerate() {
            for (i, &a) in ring.iter().enumerate() {
                let b = ring[(i + 1) % ring.len()];
                let eb = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])].map(f64::from);
                let Some((ec, er)) = bins_of(eb, margin + 1.0) else { continue };
                for row in er[0].max(r[0])..=er[1].min(r[1]) {
                    for col in ec[0].max(c[0])..=ec[1].min(c[1]) {
                        if clip(a, b, square(col, row, margin + 1.0)).is_some() {
                            edges[(row - r[0]) as usize * cols + (col - c[0]) as usize].push((ri, i));
                        }
                    }
                }
            }
        }
        for row in r[0]..=r[1] {
            for col in c[0]..=c[1] {
                let k = (row - r[0]) as usize * cols + (col - c[0]) as usize;
                if edges[k].is_empty() && wind[k] == 0 {
                    continue;
                }
                // The edges as runs of a ring's consecutive vertices.
                let mut runs: Vec<Vec<P>> = Vec::new();
                let mut last: Option<(usize, usize)> = None;
                for &(ri, i) in &edges[k] {
                    let ring = &rings[ri];
                    if last != Some((ri, i.wrapping_sub(1))) {
                        runs.push(vec![ring[i]]);
                    }
                    runs.last_mut().unwrap().push(ring[(i + 1) % ring.len()]);
                    last = Some((ri, i));
                }
                let b = (row * BINS + col) as usize;
                crate::probe::field(crate::probe::Field::Candidate, ci);
                items[b].extend([ci as u32 | ((wind[k].clamp(-127, 127) + 128) as u32) << 16, runs.len() as u32]);
                for run in &runs {
                    items[b].push(run.len() as u32);
                    items[b].extend(run.iter().flat_map(|v| [v[0] as u32, v[1] as u32]));
                }
                n_items[b] += 1;
                stats.bin_items += 1;
                stats.bin_edges += edges[k].len() as u32;
            }
        }
    }
    // A carriageway over a rail bed is a crossing: its label's variant with the rail as `crossing`. A
    // point reads only the candidates of its bin, so a variant is needed only for a label that a
    // candidate can give in a bin that lists a rail bed.
    let rail = |ci: usize| {
        (cands.get(ci).filter(|c| c.label.surface == Surface::RailBed))
            .map(|c| line_of(c.label.material, c.label.legs[0]))
    };
    // The rails already paired with each label.
    let mut paired: Vec<Vec<u32>> = vec![Vec::new(); labels.len()];
    for list in &items {
        let mut listed = Vec::new();
        let mut at = 0;
        while at < list.len() {
            listed.push((list[at] & 0xffff) as usize);
            at = skip_item(list, at);
        }
        let rails: Vec<u32> = listed.iter().filter_map(|&ci| rail(ci)).collect();
        for &l in listed.iter().filter_map(|&ci| given.get(ci)).flatten() {
            let w = labels[l as usize];
            if w[0] & 0xff != Surface::Carriageway as u32 {
                continue;
            }
            for &r in &rails {
                let x = [Surface::Crossing as u32 | (w[0] & !0xff), w[1], w[2], r];
                if !paired[l as usize].contains(&r) && !labels.contains(&x) {
                    paired[l as usize].push(r);
                    labels.push(x);
                }
            }
        }
    }
    let four = |mut v: Vec<u32>| {
        v.retain(|&x| x != u32::MAX);
        v.sort_unstable();
        v.dedup();
        debug_assert!(v.len() <= 4, "a label holds four lines: {v:?}");
        v.resize(4, u32::MAX);
        [v[0], v[1], v[2], v[3]]
    };
    // The lines whose frame the paint of a way's label follows: its leg and the ways it meets at a
    // joint; and its other lines: those partners. Each arm names the leg it leaves along. A junction's
    // record holds its arms. A forecourt's are the legs of its frames (`Forecourt::frames`) nearest its front: its
    // paint follows them (`m_paint_frames` of the viewer's terrain/records.wgsl), its heights its material line.
    let joints_of = |w: u32| graph.joints.iter().filter(move |j| j.arms.iter().any(|a| a.way == w));
    let forecourt = |w: u32| graph.forecourts.iter().find(|f| f.way == w);
    let hosts: Vec<[u32; 4]> = (labels.iter())
        .map(|l| match ((l[0] >> 8) & 0xff, forecourt(l[1]).zip(of_way.get(&l[1]))) {
            (WAY_OWNER, Some((f, &own))) => {
                let front = lines[own as usize].p[0];
                four(f.frames.iter().filter_map(|w| of_way.get(w)).map(|&l| foot_line(l as usize, front)).collect())
            }
            (WAY_OWNER, None) => {
                let partners =
                    joints_of(l[1]).flat_map(|j| j.arms.iter().filter(|a| a.way != l[1]).map(|a| arm_line(a, j.pos)));
                four(std::iter::once(l[2]).chain(partners).collect())
            }
            _ => four(Vec::new()),
        })
        .collect();
    let others: Vec<[u32; 4]> = (labels.iter().zip(&hosts))
        .map(|(l, h)| match (l[0] >> 8) & 0xff {
            WAY_OWNER => four(h.iter().copied().filter(|&x| x != l[2]).collect()),
            _ => four(Vec::new()),
        })
        .collect();
    // A record per junction that a label names, in the order of the labels.
    let mut named: Vec<u32> = Vec::new();
    for l in labels.iter().filter(|l| (l[0] >> 8) & 0xff == JUNCTION) {
        if !named.contains(&l[1]) {
            named.push(l[1]);
        }
    }
    let sec = |w: u32| of_way.get(&w).map(|&l| &lines[l as usize].sec);
    let junction_words = |id: u32| {
        let j = &graph.junctions[id as usize];
        let host = (j.arms.iter().filter(|a| a.host)).filter_map(|a| sec(a.way)).min_by_key(|s| s.rank);
        let parts: Vec<&super::points::Part> = (cands.iter())
            .filter(|c| c.label.owner == Owner::Junction(id))
            .flat_map(|c| c.relabel.iter().flatten())
            .collect();
        let mut w = vec![j.pos[0] as u32, j.pos[1] as u32, 0];
        for a in &j.arms {
            let Some(&l) = of_way.get(&a.way) else { continue };
            let (l, line) = (l as usize, &lines[l as usize]);
            let at = sample_at(graph, line, &a.at, j.pos);
            let r = rec_line(l, legs::leg(&line.cuts, at, a.dir));
            let (lo, hi) = (rec[r as usize].1, rec[r as usize].2);
            // The first sample past the seam of the region's part that holds the node; the node itself
            // where the region has none.
            let x = at as f64;
            let part = parts.iter().find(|p| p.line == l && p.lo <= x + 1e-9 && x <= p.hi + 1e-9);
            let last = match part {
                Some(p) if a.dir > 0 => (p.hi.floor() as usize + 1).min(hi),
                Some(p) => (p.lo.ceil() as usize).saturating_sub(1).max(lo),
                None => at,
            };
            let next = at.checked_add_signed(isize::from(a.dir)).filter(|n| (lo..=hi).contains(n));
            let d = next.map_or([0.0, 0.0], |n| {
                [f64::from(line.p[n][0] - line.p[at][0]), f64::from(line.p[n][1] - line.p[at][1])]
            });
            let len = libm::hypot(d[0], d[1]).max(1e-9);
            let snorm = |v: f64| u32::from(libm::round((v / len).clamp(-1.0, 1.0) * 32767.0) as i16 as u16);
            let stop = !a.host && host.zip(sec(a.way)).is_some_and(|(h, g)| stops(&rules.plan, h, g));
            let flags = if a.host { ARM_HOST } else { 0 } | if stop { ARM_STOP } else { 0 };
            crate::probe::field(crate::probe::Field::Span, (at - lo).max(last - lo));
            w.extend([r | flags, (at - lo) as u32 | ((last - lo) as u32) << 16, snorm(d[0]) | snorm(d[1]) << 16]);
        }
        let n = (w.len() - JR) / JR_ARM;
        crate::probe::field(crate::probe::Field::JunctionArms, n);
        crate::probe::field(crate::probe::Field::JunctionId, id as usize);
        assert!(n < 1 << 8 && id < 1 << 16, "a junction record overflows its words");
        w[2] = n as u32 | id << 16;
        w
    };
    let junctions: Vec<Vec<u32>> = named.iter().map(|&id| junction_words(id)).collect();
    // Centre-line segments within their half-width and LINE_PAD_M of a bin.
    let mut segs: Vec<Vec<u32>> = vec![Vec::new(); n_bins];
    let pad = units(LINE_PAD_M);
    let seg_box_of = |a: P, b: P| [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])].map(f64::from);
    for (li, &(l, lo, hi)) in rec.iter().enumerate() {
        let line = &lines[l];
        for i in 0..hi - lo {
            let (a, b) = (line.p[lo + i], line.p[lo + i + 1]);
            let reach = line.h[lo + i].max(line.h[lo + i + 1]) + pad;
            let Some((c, r)) = bins_of(seg_box_of(a, b), reach) else { continue };
            crate::probe::field(crate::probe::Field::Line, li);
            crate::probe::field(crate::probe::Field::Sample, i);
            for row in r[0]..=r[1] {
                for col in c[0]..=c[1] {
                    if clip(a, b, square(col, row, reach)).is_some() {
                        segs[(row * BINS + col) as usize].push(li as u32 | (i as u32) << 16);
                    }
                }
            }
        }
    }
    // The paint reads a label's host lines, its other lines and its material line at their segment
    // nearest the point: in every bin that a point's, region's or round's label reaches, each set's
    // segments that can be nearest to a point of the bin; for a forecourt, its host lines. A segment farther
    // from the bin than the set's nearest one plus the bin's diagonal is nearer to no point of it.
    let diag = f64::from(BIN_UNITS) * std::f64::consts::SQRT_2;
    for b in 0..n_bins {
        let mut sets: Vec<[u32; 4]> = Vec::new();
        let mut at = 0;
        while at < items[b].len() {
            let ci = (items[b][at] & 0xffff) as usize;
            at = skip_item(&items[b], at);
            // A way's shoulder takes its line's glob at the point (`decide`): its line is listed wherever it reaches.
            let owned = |c: &Cand| kind(c) == BAND && c.glob.is_none();
            let Some(c) = cands.get(ci).filter(|c| c.label.owner != Owner::Terrain || owned(c)) else { continue };
            // A way's own line lies in the bins of its stroke.
            let way = kind(c) == WAY;
            if way && !matches!(c.label.owner, Owner::Way(w) if forecourt(w).is_some()) {
                continue;
            }
            for &l in &given[ci] {
                let own = [labels[l as usize][2], u32::MAX, u32::MAX, u32::MAX];
                // A junction's frames search the bin for the lines of its record's arms: its hosts and its guests.
                let [h, o] = if (labels[l as usize][0] >> 8) & 0xff == JUNCTION {
                    let j = &graph.junctions[labels[l as usize][1] as usize];
                    let lines = |host: bool| -> Vec<u32> {
                        j.arms.iter().filter(|a| a.host == host).map(|a| arm_line(a, j.pos)).collect()
                    };
                    [four(lines(true)), four(lines(false))]
                } else {
                    [hosts[l as usize], others[l as usize]]
                };
                for h in [h, o, own].into_iter().take(if way { 1 } else { 3 }) {
                    if h[0] != u32::MAX && !sets.contains(&h) {
                        sets.push(h);
                    }
                }
            }
        }
        let (col, row) = (b as i32 % BINS, b as i32 / BINS);
        let bx = square(col, row, 0.0);
        let mut wanted: Vec<u32> = Vec::new();
        for h in sets {
            let found: Vec<(u32, usize, f64)> = (h.iter().filter(|&&l| l != u32::MAX))
                .flat_map(|&l| {
                    let p = rec_points(l as usize);
                    (0..p.len().saturating_sub(1)).map(move |i| (l, i, seg_box(p[i], p[i + 1], bx)))
                })
                .collect();
            let near = found.iter().map(|s| s.2).fold(f64::INFINITY, f64::min);
            for &(l, i, _) in found.iter().filter(|s| s.2 <= near + diag) {
                crate::probe::field(crate::probe::Field::Line, l as usize);
                crate::probe::field(crate::probe::Field::Sample, i);
            }
            wanted.extend(found.iter().filter(|s| s.2 <= near + diag).map(|&(l, i, _)| l | (i as u32) << 16));
        }
        wanted.retain(|w| !segs[b].contains(w));
        wanted.sort_unstable();
        wanted.dedup();
        segs[b].append(&mut wanted);
    }
    // The heights' segments within their reach and HEIGHT_PAD_M of a bin, and the discs whose corner round
    // grown by the greater reach of its two lines meets a bin: a fan relates its lines only within their
    // feathers past that circle. A segment's reach is the one that the heights read: its half-width, the
    // class's shoulder and verge, and the class's slope reach or the least feather, whatever a taper
    // narrows the bands to.
    let mut hsegs: Vec<Vec<u32>> = vec![Vec::new(); window.len()];
    let mut hdiscs: Vec<Vec<u32>> = vec![Vec::new(); window.len()];
    let hpad = units(HEIGHT_PAD_M);
    let mut line_reach = vec![0.0f64; lines.len()];
    for (li, &(l, lo, hi)) in rec.iter().enumerate() {
        let line = &lines[l];
        let sec = &line.sec;
        let side = units(sec.shoulder_m + sec.verge_m + sec.reach_m.max(rules.plan.heights.feather_min_m));
        for i in 0..hi - lo {
            let (a, b) = (line.p[lo + i], line.p[lo + i + 1]);
            let reach = line.h[lo + i].max(line.h[lo + i + 1]) + side + hpad;
            line_reach[l] = line_reach[l].max(reach);
            let Some((c, r)) = bins_in(seg_box_of(a, b), reach, window.wide) else { continue };
            crate::probe::field(crate::probe::Field::Line, li);
            crate::probe::field(crate::probe::Field::Sample, i);
            for row in r[0]..=r[1] {
                for col in c[0]..=c[1] {
                    if clip(a, b, square(col, row, reach)).is_some() {
                        hsegs[window.at(col, row)].push(li as u32 | (i as u32) << 16);
                    }
                }
            }
        }
    }
    // A ceiling line's segments within their reach (`ceiling_end_reach` for the first and the last) and
    // HEIGHT_PAD_M of a bin of the cell: last in each bin, so a reader of storey 0 stops before them and the
    // ceiling walks them from the end.
    let release = units(heights.ceiling_release_m);
    for (k, line) in ceilings.iter().enumerate() {
        let li = rec.len() + k;
        let n = line.p.len();
        for i in 0..n - 1 {
            let (a, b) = (line.p[i], line.p[i + 1]);
            let half = line.h[i].max(line.h[i + 1]);
            let end = i == 0 || i + 2 == n;
            let reach = if end { ceiling_end_reach(half, release) } else { half + release } + hpad;
            let Some((c, r)) = bins_of(seg_box_of(a, b), reach) else { continue };
            crate::probe::field(crate::probe::Field::Line, li);
            crate::probe::field(crate::probe::Field::Sample, i);
            for row in r[0]..=r[1] {
                for col in c[0]..=c[1] {
                    if clip(a, b, square(col, row, reach)).is_some() {
                        hsegs[window.at(col, row)].push(li as u32 | (i as u32) << 16);
                    }
                }
            }
        }
    }
    for (ci, cand) in cands.iter().enumerate() {
        for (di, d) in cand.discs.iter().enumerate() {
            let reach = d.lines.iter().filter_map(|&l| line_reach.get(l)).fold(0.0, |r: f64, &x| r.max(x));
            let (c, r) = d.corner;
            let (x, y, reach) = (f64::from(c[0]), f64::from(c[1]), r + reach);
            let Some((c, r)) = bins_in([x, y, x, y], reach, window.wide) else { continue };
            crate::probe::field(crate::probe::Field::Candidate, ci);
            crate::probe::field(crate::probe::Field::Disc, di);
            for row in r[0]..=r[1] {
                for col in c[0]..=c[1] {
                    let bx = square(col, row, 0.0);
                    let (dx, dy) = ((bx[0] - x).max(x - bx[2]).max(0.0), (bx[1] - y).max(y - bx[3]).max(0.0));
                    if libm::hypot(dx, dy) <= reach {
                        hdiscs[window.at(col, row)].push(ci as u32 | (di as u32) << 16);
                    }
                }
            }
        }
    }
    let mut words = vec![0u32; HEAD];
    words[0] = MAGIC;
    words[1] = shapes.len() as u32;
    words[2] = labels.len() as u32;
    words[3] = (rec.len() + ceilings.len()) as u32;
    words[10] = (origin.y / CELL_UNITS) as u32;
    words.extend(rules.plan.heights.words());
    // The sidewalks' table before the candidates: a storey's merge keeps every word before them.
    words[15] = words.len() as u32;
    let w = &rules.plan.walk;
    let mut rows = vec![f(w.end_slope), f(w.end_round_m), rec.len() as u32];
    let mut walk_w = Vec::new();
    let cm = |m: f64| (libm::round(m * 100.0) as u32).min(0xffff);
    for &(l, _, _) in &rec {
        let first = walk_w.len() / WALK_RULE;
        for side in [-1.0, 1.0] {
            for e in walk.get(super::walk::side_of(l, side)).into_iter().flatten() {
                let dir = e.dir.map(|v| u32::from(libm::round(v * 32767.0) as i16 as u16));
                let side = cm(e.target) | u32::from(e.left) << 16 | cm(e.across).min(0x7fff) << 17;
                walk_w.extend([e.at[0] as u32, e.at[1] as u32, dir[0] | dir[1] << 16, side]);
            }
        }
        let sec = &lines[l].sec;
        let byte = |v: f64| (libm::round(v) as u32).min(0xff);
        let class = cm(sec.sidewalk_m) | byte(sec.kerb_m * 1000.0) << 16 | byte(sec.kerb_top_m * 100.0) << 24;
        rows.extend([first as u32 | ((walk_w.len() / WALK_RULE - first) as u32) << 20, class]);
    }
    words.extend(rows);
    words.extend(walk_w);
    words[4] = words.len() as u32;
    words.extend(&cands_w);
    words[5] = words.len() as u32;
    for ((l, h), o) in labels.iter().zip(&hosts).zip(&others) {
        let mut l = *l;
        if (l[0] >> 8) & 0xff == JUNCTION {
            l[1] = named.iter().position(|&j| j == l[1]).unwrap() as u32;
        }
        words.extend(l.iter().chain(h).chain(o));
    }
    words[6] = words.len() as u32;
    words.extend(&lines_w);
    words[7] = words.len() as u32;
    words.extend(&samples_w);
    words[8] = words.len() as u32;
    words.extend(&extras);
    words[12] = words.len() as u32;
    words[13] = junctions.len() as u32;
    let mut at = words.len() + junctions.len();
    for j in &junctions {
        words.push(at as u32);
        at += j.len();
    }
    words.extend(junctions.iter().flatten());
    // The blend edges that a bin of the cell lists first: the records keep only those, and the build's
    // window bins read the rest.
    let n_blend = blend.len() / BLEND;
    let mut listed = vec![false; n_blend];
    for b in 0..n_bins {
        for &k in &bedges[window.at(b as i32 % BINS, b as i32 / BINS)] {
            listed[k as usize] = true;
        }
    }
    let mut order: Vec<usize> = (0..n_blend).collect();
    order.sort_by_key(|&k| !listed[k]);
    let mut renumber = vec![0u32; n_blend];
    for (to, &k) in order.iter().enumerate() {
        renumber[k] = to as u32;
    }
    for list in &mut bedges {
        list.iter_mut().for_each(|k| *k = renumber[*k as usize]);
    }
    words[11] = words.len() as u32;
    words.extend(order.iter().flat_map(|&k| &blend[BLEND * k..BLEND * (k + 1)]));
    // The outline edges: the near level's from its plan and the block so far, which the paved field
    // reads.
    let edges = if with_outline {
        outline_edges(&words, input, rules, &rims, &|q| {
            let k = window.of(q);
            Items { segs: &hsegs[k], discs: &hdiscs[k], blend: &bedges[k] }
        })
    } else {
        Vec::new()
    };
    words.truncate(words[11] as usize + BLEND * listed.iter().filter(|&&l| l).count());
    words[14] = words.len() as u32;
    words.extend(&edges);
    // Per bin the outline edges within their host's reach of its square, by host line. A block with no
    // outline edges lists none.
    let oedges = outline_bins(cell, &edges, &|l| lines[rec[l as usize].0].sec.reach_m);
    words[9] = words.len() as u32;
    let heads = words.len();
    words.resize(heads + HEADER * n_bins, 0);
    for b in 0..n_bins {
        let w = window.at(b as i32 % BINS, b as i32 / BINS);
        if items[b].is_empty()
            && segs[b].is_empty()
            && hsegs[w].is_empty()
            && hdiscs[w].is_empty()
            && bedges[w].is_empty()
            && oedges[b].is_empty()
        {
            continue;
        }
        let before = words.len();
        {
            use crate::probe::{field, Field};
            field(Field::BinCandidates, n_items[b] as usize);
            field(Field::BinSegments, segs[b].len());
            field(Field::HeightSegments, hsegs[w].len());
            field(Field::HeightDiscs, hdiscs[w].len());
            field(Field::BinItems, items[b].len());
            field(Field::BlendEdges, bedges[w].len());
        }
        words[heads + HEADER * b] = before as u32;
        words[heads + HEADER * b + 1] = n_items[b] << 16 | segs[b].len() as u32;
        words[heads + HEADER * b + 2] = (hsegs[w].len() as u32) << 16 | hdiscs[w].len() as u32;
        // The words of the items let a reader find the segments without walking the items.
        assert!(
            items[b].len() < 1 << 16 && bedges[w].len() < 1 << 16,
            "a bin's items or blend edges overflow its header"
        );
        words[heads + HEADER * b + 3] = (items[b].len() as u32) << 16 | bedges[w].len() as u32;
        words.extend(items[b].iter().chain(&segs[b]).chain(&hsegs[w]).chain(&hdiscs[w]).chain(&bedges[w]));
        // The count of its outline edges, then the edges: half words, the first in the low half.
        if !edges.is_empty() {
            assert!(oedges[b].len() < 1 << 16, "a bin's outline edges overflow a half word");
            let half: Vec<u32> = std::iter::once(oedges[b].len() as u32).chain(oedges[b].iter().copied()).collect();
            words.extend(half.chunks(2).map(|k| k[0] | k.get(1).map_or(0, |&x| x << 16)));
        }
        stats.bins_used += 1;
        stats.max_bin_words = stats.max_bin_words.max((words.len() - before) as u32);
    }
    stats.cands = shapes.len() as u32;
    stats.labels = labels.len() as u32;
    stats.lines = (rec.len() + ceilings.len()) as u32;
    stats.samples = (samples_w.len() / SAMPLE) as u32;
    Records { cell, words, stats }
}

/// An edge of a blend face: its ends in frame units from the cell's origin, with the blend face on
/// its left, the blend face's label and the label of the face beyond it (None for terrain).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlendEdge {
    pub a: [i32; 2],
    pub b: [i32; 2],
    pub region: u32,
    pub other: Option<u32>,
}

/// The blend edges that q's bin lists (q in the closed cell square, as `find`): every one within
/// `MARGIN_M` of the bin.
pub fn blend_edges(words: &[u32], q: [f64; 2]) -> impl Iterator<Item = BlendEdge> + '_ {
    let cell = f64::from(CELL_UNITS as i32);
    let inside = (0.0..=cell).contains(&q[0]) && (0.0..=cell).contains(&q[1]);
    let bin = |v: f64| ((v / f64::from(BIN_UNITS)).floor() as i32).clamp(0, BINS - 1);
    let head = words[9] as usize + HEADER * (bin(q[1]) * BINS + bin(q[0])) as usize;
    let (start, n) = if inside { blend_items(words, head) } else { (0, 0) };
    words[start..start + n].iter().map(move |&k| blend_edge(words, k))
}

/// Blend edge k of a block.
pub fn blend_edge(words: &[u32], k: u32) -> BlendEdge {
    let e = &words[words[11] as usize + BLEND * k as usize..][..BLEND];
    BlendEdge {
        a: [e[0] as i32, e[1] as i32],
        b: [e[2] as i32, e[3] as i32],
        region: e[4],
        other: (e[5] != u32::MAX).then_some(e[5]),
    }
}

/// The start and the count of the blend edge items of the bin whose header is at `head`.
fn blend_items(words: &[u32], head: usize) -> (usize, usize) {
    let h = words[head + 2];
    let at = words[head] as usize + (words[head + 3] >> 16) as usize;
    let at = at + (words[head + 1] & 0xffff) as usize + (h >> 16) as usize + (h & 0xffff) as usize;
    (at, (words[head + 3] & 0xffff) as usize)
}

/// The words of label `id` of a block.
pub fn label(words: &[u32], id: u32) -> &[u32] {
    &words[words[5] as usize + LABEL * id as usize..][..LABEL]
}

/// The junction record of label `id` (`JR`), none for a label that no junction owns.
pub fn junction(words: &[u32], id: u32) -> Option<&[u32]> {
    let l = label(words, id);
    if (l[0] >> 8) & 0xff != JUNCTION {
        return None;
    }
    let at = words[words[12] as usize + l[1] as usize] as usize;
    Some(&words[at..at + JR + JR_ARM * (words[at + 2] & 0xff) as usize])
}

/// The graph's id of the owner of label `id`: a junction's from its record.
pub fn owner(words: &[u32], id: u32) -> u32 {
    junction(words, id).map_or(label(words, id)[1], |j| j[2] >> 16)
}

fn cand(words: &[u32], ci: u32) -> &[u32] {
    &words[words[4] as usize + CAND * ci as usize..][..CAND]
}

/// The word after the candidate item at `at`.
pub(crate) fn skip_item(words: &[u32], mut at: usize) -> usize {
    let runs = words[at + 1];
    at += 2;
    for _ in 0..runs {
        at += 1 + 2 * words[at] as usize;
    }
    at
}

fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

/// Whether point p moved by (ε, ε²) lies left of the line through a along e.
fn left(e: [f64; 2], a: [f64; 2], p: [f64; 2]) -> bool {
    let s = cross(e, [p[0] - a[0], p[1] - a[1]]);
    if s != 0.0 {
        return s > 0.0;
    }
    e[1] < 0.0 || (e[1] == 0.0 && e[0] > 0.0)
}

/// The change of the winding number from c to q, both moved by (ε, ε²), across edge ab: +1 where q
/// enters the side on the edge's left. In doubled units.
fn crossing(a: [f64; 2], b: [f64; 2], c: [f64; 2], q: [f64; 2]) -> i32 {
    let e = [b[0] - a[0], b[1] - a[1]];
    let (sc, sq) = (left(e, a, c), left(e, a, q));
    if sc == sq {
        return 0;
    }
    // The ends of the edge against the moved segment: v − (c + (ε, ε²)) across d.
    let d = [q[0] - c[0], q[1] - c[1]];
    let side = |v: [f64; 2]| {
        let s = cross(d, [v[0] - c[0], v[1] - c[1]]);
        if s != 0.0 {
            s > 0.0
        } else {
            d[1] > 0.0 || (d[1] == 0.0 && d[0] < 0.0)
        }
    };
    if side(a) == side(b) {
        0
    } else if sq {
        1
    } else {
        -1
    }
}

/// Whether q lies past a cut: on its right, within its length, as the overlay's `past`.
fn past(cut: &[u32], q: [f64; 2]) -> bool {
    let [a0, a1, b0, b1] = [0, 1, 2, 3].map(|k| f64::from(cut[k] as i32));
    let (u, v) = ([b0 - a0, b1 - a1], [q[0] - a0, q[1] - a1]);
    let along = u[0] * v[0] + u[1] * v[1];
    cross(u, v) < 0.0 && (0.0..=u[0] * u[0] + u[1] * u[1]).contains(&along)
}

/// The label of a block at point q of the closed cell square (frame units from the cell's origin),
/// none for terrain: the overlay's decision over the candidates that cover q. A point on an edge
/// reads as moved by (ε, ε²) in frame axes, so every cell breaks a tie alike; the tests are exact
/// for q on a grid of 1/1024 unit. A fan or round leaves out the disc of its circle: its arc is the
/// true circle where the overlay's is its chords.
pub fn find(words: &[u32], q: [f64; 2]) -> Option<u32> {
    let cell = f64::from(CELL_UNITS as i32);
    if !(0.0..=cell).contains(&q[0]) || !(0.0..=cell).contains(&q[1]) {
        return None;
    }
    let bin = |v: f64| ((v / f64::from(BIN_UNITS)).floor() as i32).min(BINS - 1);
    let (col, row) = (bin(q[0]), bin(q[1]));
    let head = words[9] as usize + HEADER * (row * BINS + col) as usize;
    let (mut at, n_cands, n_segs) = (words[head] as usize, (words[head + 1] >> 16) as usize, words[head + 1] & 0xffff);
    let c = [2.0 * f64::from(reference(col)) + 1.0, 2.0 * f64::from(reference(row)) + 1.0];
    let q2 = [2.0 * q[0], 2.0 * q[1]];
    let extras = &words[words[8] as usize..];
    let mut covered = Vec::new();
    for _ in 0..n_cands {
        let ci = words[at] & 0xffff;
        let mut w = ((words[at] >> 16) & 0xff) as i32 - 128;
        let runs = words[at + 1];
        at += 2;
        for _ in 0..runs {
            let n = words[at] as usize;
            let v = |k: usize| {
                [2.0 * f64::from(words[at + 1 + 2 * k] as i32), 2.0 * f64::from(words[at + 2 + 2 * k] as i32)]
            };
            for k in 0..n.saturating_sub(1) {
                w += crossing(v(k), v(k + 1), c, q2);
            }
            at += 1 + 2 * n;
        }
        let k = cand(words, ci);
        let in_disc = (0..k[6] as usize).any(|d| {
            let e = &extras[k[5] as usize + DISC * d..];
            libm::hypot(q[0] - f64::from(e[0] as i32), q[1] - f64::from(e[1] as i32)) < f64::from(f32::from_bits(e[2]))
        });
        if w != 0 && !in_disc {
            covered.push(ci);
        }
    }
    decide(words, &covered, q, &words[at..at + n_segs as usize])
}

/// The units from q to the paved outline's chords (negative inside), from q's bin; infinity where the bin does not
/// list the outline (its first item) or q lies off the cell square.
pub fn paved_outline_units(words: &[u32], q: [f64; 2]) -> f64 {
    let cell = f64::from(CELL_UNITS as i32);
    if !(0.0..=cell).contains(&q[0]) || !(0.0..=cell).contains(&q[1]) {
        return f64::INFINITY;
    }
    let bin = |v: f64| ((v / f64::from(BIN_UNITS)).floor() as i32).min(BINS - 1);
    let (col, row) = (bin(q[0]), bin(q[1]));
    let head = words[9] as usize + HEADER * (row * BINS + col) as usize;
    let mut at = words[head] as usize;
    if words[head + 1] >> 16 == 0 || cand(words, words[at] & 0xffff)[0] != OUTLINE {
        return f64::INFINITY;
    }
    let c = [2.0 * f64::from(reference(col)) + 1.0, 2.0 * f64::from(reference(row)) + 1.0];
    let (mut w, mut d) = (((words[at] >> 16) & 0xff) as i32 - 128, f64::INFINITY);
    let runs = words[at + 1];
    at += 2;
    for _ in 0..runs {
        let n = words[at] as usize;
        let v = |k: usize| [f64::from(words[at + 1 + 2 * k] as i32), f64::from(words[at + 2 + 2 * k] as i32)];
        for k in 0..n.saturating_sub(1) {
            let (a, b) = (v(k), v(k + 1));
            w += crossing([2.0 * a[0], 2.0 * a[1]], [2.0 * b[0], 2.0 * b[1]], c, [2.0 * q[0], 2.0 * q[1]]);
            d = d.min(seg_dist(a, b, q));
        }
        at += 1 + 2 * n;
    }
    if w != 0 {
        -d
    } else {
        d
    }
}

/// The glob order of a line at q: of its sample nearest q among the bin's segments.
fn way_glob(words: &[u32], line: u32, q: [f64; 2], segs: &[u32]) -> u32 {
    let first = words[words[6] as usize + LINE * line as usize + 2] as usize;
    let mut best = (f64::INFINITY, u32::MAX);
    for &s in segs.iter().filter(|&&s| s & 0xffff == line) {
        for i in [(s >> 16) as usize, (s >> 16) as usize + 1] {
            let w = &words[words[7] as usize + SAMPLE * (first + i)..];
            let (dx, dy) = (q[0] - f64::from(w[0] as i32), q[1] - f64::from(w[1] as i32));
            if dx * dx + dy * dy < best.0 {
                best = (dx * dx + dy * dy, w[4]);
            }
        }
    }
    best.1
}

fn decide(words: &[u32], covered: &[u32], q: [f64; 2], segs: &[u32]) -> Option<u32> {
    let extras = &words[words[8] as usize..];
    let glob = |ci: u32| {
        let k = cand(words, ci);
        if k[4] != u32::MAX {
            way_glob(words, k[4], q, segs)
        } else {
            k[2]
        }
    };
    let surface = |c: u32| label(words, cand(words, c)[3])[0] & 0xff;
    let own = |c: u32| !matches!(cand(words, c)[0], REGION | OUTLINE);
    let zone = covered.iter().any(|&c| own(c) && surface(c) == Surface::Zone as u32);
    // Where a zone covers q, line water does not count: the water ends at the zone.
    let water = |c: u32| {
        let line = label(words, cand(words, c)[3])[2];
        line != u32::MAX && words[words[6] as usize + LINE * line as usize + 1] & WATER != 0
    };
    let rest: Vec<u32> = covered.iter().copied().filter(|&c| own(c) && !(zone && water(c))).collect();
    let best = rest.iter().map(|&c| cand(words, c)[1]).min()?;
    let win = rest.iter().copied().filter(|&c| cand(words, c)[1] == best).min_by_key(|&c| glob(c))?;
    let k = cand(words, win);
    if k[0] == FILL {
        return Some(k[3]);
    }
    let across = (0..k[8] as usize).map(|b| &extras[k[7] as usize + BEYOND * b..][..BEYOND]).find(|e| past(e, q));
    let mut id = across.map_or(k[3], |e| e[4]);
    let l = label(words, id);
    // A zone keeps itself in a region of its owner way, as the overlay's.
    if (l[0] >> 8) & 0xff == WAY_OWNER && across.is_none() && l[0] & 0xff != Surface::Zone as u32 {
        let w = l[1];
        let outside = |p: &[u32]| !(p[1] == 1 && past(&p[2..6], q)) && !(p[6] == 1 && past(&p[7..11], q));
        let region = (covered.iter().copied())
            .filter(|&c| cand(words, c)[0] == REGION)
            .filter(|&c| {
                let r = cand(words, c);
                let parts = (0..r[10] as usize).map(|p| &extras[r[9] as usize + PART * p..][..PART]);
                let mine: Vec<&[u32]> = parts.filter(|p| p[0] == w).collect();
                !mine.is_empty() && mine.iter().all(|p| outside(p))
            })
            .min_by_key(|&c| (cand(words, c)[1], cand(words, c)[2]));
        if let Some(r) = region {
            id = cand(words, r)[3];
        }
    }
    let l = label(words, id);
    let rail = rest.iter().find(|&&c| label(words, cand(words, c)[3])[0] & 0xff == Surface::RailBed as u32);
    if let (true, Some(&r)) = (l[0] & 0xff == Surface::Carriageway as u32, rail) {
        let want = [Surface::Crossing as u32 | (l[0] & !0xff), l[1], l[2], label(words, cand(words, r)[3])[2]];
        let found = (0..words[2]).find(|&x| label(words, x)[..4] == want);
        debug_assert!(found.is_some(), "no crossing variant of label {id} over a rail of the bin");
        if let Some(x) = found {
            id = x;
        }
    }
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_segments_of_one_line_are_cut_at_the_same_points_whatever_their_far_ends() {
        // From a point on a cell line, along one exact line, to two far ends; north-south and oblique.
        for (a, step, far) in [([1000, 0], [0, 1], [32222, 32768]), ([5, 40], [3, 7], [4600, 4681])] {
            let end = |n: i32| [a[0] + n * step[0], a[1] + n * step[1]];
            let (p, q) = (bin_cuts(a, end(far[0])), bin_cuts(a, end(far[1])));
            let shared = p.len().min(q.len()) - 1;
            assert!(shared >= 3, "{p:?}");
            assert_eq!(p[..shared], q[..shared]);
            // Each piece spans at most a bin.
            assert!(q.windows(2).all(|w| (0..2).all(|i| (w[1][i] - w[0][i]).abs() <= BIN_UNITS)), "{q:?}");
        }
    }

    #[test]
    fn a_guest_stops_where_its_look_is_not_the_hosts_or_its_finish_keeps_its_tread() {
        let sections = crate::sections::Sections::embedded();
        let plan = &Rules::embedded().plan;
        let way = |kind: &str, tags: &[(&str, &str)]| {
            sections.way(kind, &tags.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), false)
        };
        let road = way("road", &[("highway", "residential")]);
        let service = way("road", &[("highway", "service")]);
        let dirt = way("path", &[("highway", "path"), ("surface", "dirt")]);
        let gravel = way("road", &[("highway", "track"), ("surface", "gravel")]);
        let pavers = way("path", &[("highway", "path"), ("surface", "paving_stones")]);
        let cycleway = way("path", &[("highway", "cycleway"), ("surface", "asphalt")]);
        assert!(stops(plan, &road, &dirt) && stops(plan, &road, &gravel));
        // Paved guests of another look keep it too: pavers at a service road, asphalt at a gravel track.
        assert!(stops(plan, &service, &pavers) && stops(plan, &gravel, &cycleway));
        // A reach pair keeps the junction's look: asphalt at a gravel footway.
        let gravel_footway = way("path", &[("highway", "footway"), ("surface", "gravel")]);
        assert_eq!(plan.pair(gravel_footway.group, cycleway.group).mouth, Mouth::Reach);
        assert!(!stops(plan, &gravel_footway, &cycleway));
        // A paved guest of the host's look does not stop; a soil one keeps its tread (`tread_finishes`).
        let paved = way("road", &[("highway", "track"), ("surface", "asphalt")]);
        let gravel_path = way("path", &[("highway", "path"), ("surface", "gravel")]);
        assert!(!stops(plan, &road, &paved) && !stops(plan, &road, &road) && stops(plan, &gravel, &gravel_path));
        // Steps of another look stop at a road too, but their corners have no radius: no mouth.
        let steps = way("path", &[("highway", "steps"), ("surface", "dirt")]);
        assert_eq!(plan.pair(road.group, steps.group).mouth, Mouth::Stop);
        assert_eq!(steps.corner_radius_m.max(steps.corner_radius_walk_m), 0.0);
        assert!(!stops(plan, &road, &steps));
    }

    /// The angle of a unit vector, and the turn between two.
    fn angle(v: [f64; 2]) -> f64 {
        libm::atan2(v[1], v[0])
    }

    #[test]
    fn the_frame_turns_no_tighter_than_its_least_radius_and_keeps_ordinary_bends_square() {
        let least = 4000.0;
        // A U of radius 4,500 units between two legs, sampled at uneven angles, so that the polyline's
        // own mitre lines cross well within the least radius.
        let mut p: Vec<P> = (0..6).map(|k| [0, -20_000 + 4_000 * k]).collect();
        let mut a = 0.0f64;
        for step in [0.3, 0.05, 0.4, 0.1, 0.35, 0.05, 0.45, 0.2, 0.3, 0.1, 0.4, 0.2, 0.12] {
            a += step;
            p.push([(4_500.0 - 4_500.0 * libm::cos(a)) as i32, (4_500.0 * libm::sin(a)) as i32]);
        }
        p.extend((1..6).map(|k| [9_000, -4_000 * k]));
        let raw = mitres(&p, &vec![1.0; p.len()], 30.0);
        assert!(raw.iter().any(|m| m[2].min(m[3]) < 0.5 * least), "the polyline itself folds");
        let m = mitres(&p, &vec![least; p.len()], 30.0);
        for (i, w) in m.iter().enumerate() {
            assert!(w[2].min(w[3]) >= 0.99 * least, "vertex {i}: health radius {:?}", &w[2..]);
        }
        // The ends keep their chords, and a straight leg away from the bend stays square.
        let n = p.len();
        let chord = |i: usize| angle([f64::from(p[i + 1][0] - p[i][0]), f64::from(p[i + 1][1] - p[i][1])]);
        assert_eq!(angle([m[0][0], m[0][1]]), chord(0));
        assert!((angle([m[n - 1][0], m[n - 1][1]]) - chord(n - 2)).abs() < 1e-12);
        assert!((angle([m[1][0], m[1][1]]) - chord(0)).abs() < 1e-12);
        // An evenly sampled arc wider than the least radius stays square to the arc away from its ends.
        let arc: Vec<P> = (0..40)
            .map(|k| f64::from(k) * 0.05)
            .map(|a| [libm::round(9_000.0 * libm::cos(a)) as i32, libm::round(9_000.0 * libm::sin(a)) as i32])
            .collect();
        let m = mitres(&arc, &vec![least; arc.len()], 30.0);
        for (i, w) in m.iter().enumerate().take(arc.len() - 6).skip(6) {
            let square = f64::from(i as u32) * 0.05 + PI / 2.0;
            assert!(libm::remainder(angle([w[0], w[1]]) - square, 2.0 * PI).abs() < 1e-3, "vertex {i}");
        }
    }
}
