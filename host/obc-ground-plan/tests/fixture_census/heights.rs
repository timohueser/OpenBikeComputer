//! The heights over every cell of the TrailView fixture: steps inside faces, steps at label edges
//! with no rule and slopes steeper than a rock face do not grow, no cap acts, every paved face finds
//! its host, every deck end has its end face and the ground stays under every deck, and two cells give
//! a point on their shared line the same bits. The scan's steps with no rule and the ripple of the
//! carriageways are guidelines: printed, not gated. A fault within the reach of a tile's water vertex whose
//! level lies far off the terrain is the bake's: a level never rises downstream, so a dip upstream holds it
//! under the later terrain (a pit), and where the map's line runs on a slope beside the valley floor, the
//! level is the low ground across the line. Those faults are counted apart and gated apart: the reader
//! cannot move its own faults out of the gate.

use std::collections::BTreeMap;

use obc_ground_plan::faces::heights::check::{
    at, border, deck_ends, edge_steps, held_over_cap, kerb_of, ripple, scan, slope_steps, under_decks, wall_steps,
    BorderKey, BorderValue, Class, DeckEnds, HeldOver, Scan, EDGE_GRID_M, KERB_SLACK_M, RIPPLE_M,
};
use obc_ground_plan::faces::heights::Step;
use obc_ground_plan::faces::records;
use obc_ground_plan::faces::Surface;
use obc_ground_plan::frame::{from_lon_lat, metres_per_unit, CellKey, GlobalPoint, CELL_UNITS, FRAME_BITS};
use obc_ground_plan::sections::WATER_KINDS;
use obc_ground_plan::CellInput;

use crate::Census;

/// The grid of the step scan, metres.
const GRID_M: f64 = 0.5;
/// Steps inside faces, measured on the revision 17 fixture with the slopes from the paved outline and line
/// water, on the revision 22 fixture, with each way's own shoulders, and on the revision 51 fixture, whose ways on the
/// ground meet only at the vertices they share and blend only on a bed: the count must not grow.
const INSIDE_MAX: usize = 2;
/// Steps at label edges with no rule (`check::edge_steps`), measured on the revision 17 fixture with the
/// slopes from the outline pieces of `records::outline_edges` and the vertex values of `heights::groups`
/// (an end's cone over the fan of its turn only), walls up to the highest wall, faces past it as steep as
/// their need, line water and its culverts and fords, and on the revision 22 fixture, whose junction radii and
/// kept vertices follow more walk bits, and the sidewalks' slabs on the revision 23 fixture: their kerbs' corner rounds
/// move the seams of two paved faces and leave steps between them too small to show, and a slab's end whose lower face's edge lies beside it at a right or acute corner keeps the
/// kerb's rise for a few centimetres, where as many steps of the faces without slabs go, and with each way's own
/// shoulders, whose heights never change lines inside a face, and on the revision 45 fixture a joint's face that blends
/// its arms: two steps of 0.8 m and 0.49 m between arms go, and seven steps to the slope come, the largest 0.26 m where
/// two paths' joint meets a main road 1.3 m lower (46.82169, 8.40134), and on the revision 51 fixture, whose ways on
/// the ground meet only at the vertices they share and blend only on a bed: a side that leaves a way at a shallow angle
/// steps to it where its band still overlaps the way past the approach that the bake pins, and a level crossing at a
/// switch steps 0.03 m to the bed of the track that it does not cross (46.81984, 8.39920). The count must not grow.
const EDGE_MAX: usize = 144;
/// The scan's kerb steps whose size is more than `KERB_SLACK_M` off the kerb's rise there (`check::kerb_of`), measured
/// on the revision 22 fixture with the sidewalks' slabs: a kerb's end against a slope, whose step the slope's cone
/// makes less than the rise at the corner where slab, carriageway and slope meet, and on the revision 51 fixture, whose
/// ways on the ground meet only at the vertices they share and blend only on a bed. The count must not grow.
const KERB_OFF_MAX: usize = 35;
/// Pairs of grid points on a slope steeper than a rock face where the terrain is not (`Scan::steep`),
/// measured on the revision 17 fixture with cones on their outward side, the outline pieces of
/// `records::outline_edges` and the vertex values of `heights::groups`, faces past the highest wall as steep
/// as their need, the faces' rings with a vertex at each tile line, and the banks of line water, whose cuts
/// climb as steep as the terrain asks beside a gorge, its culverts, the ground under the decks' ceilings, and a
/// paved outline that holds no water, and on the revision 22 fixture, whose junction radii and kept vertices
/// follow more walk bits, and the sidewalks' slabs on the revision 23 fixture, whose back edge leaves the slope a slab's
/// width less room, and with each way's own shoulders: the count must not grow.
const STEEP_MAX: usize = 2481;
/// Of those, the pairs steeper than 6 m/m, measured the same way: the bank of one way that crosses a gully
/// inside its ground band, which spans the terrain across the way's width (46.809177, 8.451817, all of them). The
/// count, measured on the revision 51 fixture, whose ways on the ground meet only at the vertices they share and blend
/// only on a bed, must not grow, and no pair is steeper than 12 m/m: a near-vertical rim that the total hides
/// must not come back.
const NEAR_VERTICAL_MAX: usize = 7;
/// A no-room wall's height that changes along it by more than this per metre is a step in its top
/// (`check::wall_steps`): pairs of points measured on the revision 17 fixture with the slope and the wall of
/// each point from the need at its foot (`heights::fit`) and line water, and on the revision 22 fixture with the
/// sidewalks' slabs: the count must not grow.
const WALL_STEP_GRADE: f64 = 0.5;
const WALL_STEPS_MAX: usize = 14;
/// The ground's grade along the rim that changes across a piece end by more than this is a shading band
/// (`check::slope_steps`), measured the same way, with the faces' rings with a vertex at each tile line (it
/// moves piece ends by a few units), the crease where a deck's ceiling takes the ground, and line water, whose
/// curved banks end many short pieces, its culverts, and a paved outline that holds no water, and on the revision
/// 22 fixture, whose junction radii and kept vertices follow more walk bits, and the sidewalks' slabs, whose tapers
/// and rings end short rim pieces, whose heights fade to the faces beside them and whose ends that a lower face meets
/// cover no fan, on the revision 23 fixture, and with each way's own shoulders, whose rims end at each seam of a
/// junction, where its band's painter meets the arm's own line, and on the revision 45 fixture a joint's face that
/// blends its arms, whose edges to the slope meet a field that bends near another way, and on the revision 51 fixture,
/// whose ways on the ground meet only at the vertices they share and blend only on a bed: the count must not grow.
const SLOPE_STEP_GRADE: f64 = 0.1;
const SLOPE_STEPS_MAX: usize = 13390;
/// A tile's water vertex whose level lies more than this off the terrain at the vertex has a level that
/// the bake holds away from its line (a pit, or the low ground beside it): the design keeps the water at
/// most `freeboard_m` (0.8 m) under its bank and `depth_m` (1 m) deep.
const LEVEL_OFF_M: f64 = 3.0;
/// The faults within this of such a vertex, or of a tile segment between two such vertices, are its: a
/// river's bank reach (15 m) and a half-width.
const LEVEL_REACH_M: f64 = 20.0;
/// The faults near such levels (steps, edge steps, steep pairs, wall-top steps, slope steps), measured on
/// the revision 17 fixture and on the revision 51 fixture, whose ways on the ground meet only at the vertices they
/// share and blend only on a bed: the counts must not grow.
const LEVEL_MAX: [usize; 5] = [16, 87, 11099, 0, 1647];
/// Steps that another line's cone holds higher than the paved side's wall cap (`check::held_over_cap`) between
/// two ways, measured the same way with a rail bed's fill counted past its wall cap: all at the edge of a class
/// without a wall, most where the two outlines leave no room for the steep face (the gap is printed), and on the
/// revision 22 fixture with the sidewalks' slabs, and on the revision 51 fixture, whose ways on the ground meet only at
/// the vertices they share and blend only on a bed: the count must not grow.
const HELD_OVER_CAP_MAX: usize = 83;
/// Such steps where a side is line water, which has no wall (a way's fill that holds a bank over a waterline, or a
/// bank's fill over a way's edge), counted apart and measured the same way with a paved outline that holds no water
/// (where a way's edge meets the water, the bank's fill stands against it, and no round of the way's paving covers
/// the corner; 90 of them stand within 25 m of 46.82015, 8.3866, at the river's bank against two paths' edges), and
/// with the sidewalks' slabs on the revision 23 fixture, where a slab moves a road's paved outline out to its back edge,
/// so the road's cone holds a stream's bank lower: the count must not grow.
const HELD_WATER_MAX: usize = 664;
/// The grid of the ground under the decks, metres.
const DECK_GRID_M: f64 = 0.5;
/// An end face may fall short of the deck's depth and the gap by this much, where its paved end's height is not
/// the way's own surface (a junction's blend face) or the two ways' frames tilt their banks apart.
const SHORT_M: f64 = 0.1;
/// End line points shorter than that, measured on the revision 17 fixture: the count must not grow.
const SHORT_MAX: usize = 22;
/// Steps between the carriageways' owner faces of two lines, measured on the revision 51 fixture, whose ways on the
/// ground meet only at the vertices they share and blend only on a bed: the count must not grow.
const BESIDE_MAX: usize = 1157;
/// The places of the ripple report (latitude, longitude).
const PLACES: [(&str, f64, f64); 5] = [
    ("v17-sharp-corners", 46.821753, 8.404913),
    ("i07-hairpin", 46.82177, 8.40497),
    ("d-hairpin", 46.827088, 8.391039),
    ("main-road-15m", 46.827847, 8.380036),
    ("valley-junction", 46.828466, 8.378529),
];
/// The side of a place's square, metres.
const PLACE_M: f64 = 64.0;

/// What the heights check finds in one cell alone: the scan with the faults near the bake's water levels taken
/// out; the edge, wall-top and slope steps and the kerbs off their rise; the border points; the faults near the
/// water levels; the steps between water and a way; the steps held over the cap; and the decks' ends and the
/// ground under them.
pub struct Found {
    scan: Scan,
    counts: [usize; 4],
    line: Vec<(BorderKey, BorderValue)>,
    levels: [usize; 5],
    apart: (usize, f64),
    beside: usize,
    held: Vec<HeldOver>,
    decks: (DeckEnds, [usize; 4]),
}

pub fn cell(key: CellKey, input: &CellInput, words: &[u32]) -> Found {
    let mut s = scan(words, &input.terrain, key, GRID_M);
    let mut e = edge_steps(words, &input.terrain, key, EDGE_GRID_M);
    let mut w = wall_steps(words, &input.terrain, key, WALL_STEP_GRADE);
    let mut g = slope_steps(words, &input.terrain, key, SLOPE_STEP_GRADE);
    // The steps between water and a way (the ends that B's crossings close): count and greatest.
    let water = |l: Option<u32>| l.is_some_and(|id| records::label(words, id)[0] & 0xff == Surface::Water as u32);
    let apart = (s.steps.iter())
        .filter(|st| st.class == Class::Named(Step::Unrelated) && water(st.labels[0]) != water(st.labels[1]))
        .fold((0, 0.0f64), |(n, m), st| (n + 1, m.max(st.dh.abs())));
    // The steps between the carriageways' owner faces of two ways: where their carriageways overlap.
    let owner = |l: Option<u32>| {
        let w = l.map(|id| records::label(words, id))?;
        (w[0] & 0xff == Surface::Carriageway as u32 && w[0] >> 24 == 2).then_some(w[2])
    };
    let beside = (s.steps.iter()).filter(|st| matches!(st.labels.map(owner), [Some(a), Some(b)] if a != b)).count();
    // The faults of the bake's water levels, apart: steps, edge steps, steep pairs, wall-top and slope steps.
    let off = off_level(input, key);
    let n = [s.steps.len(), e.len(), s.steep.len(), w.len(), g.len()];
    s.steps.retain(|st| !off(st.a));
    e.retain(|st| !off(st.a));
    s.steep.retain(|st| !off(st.0));
    w.retain(|st| !off(st.0));
    g.retain(|st| !off(st.0));
    let kept = [s.steps.len(), e.len(), s.steep.len(), w.len(), g.len()];
    let off_rise = |(dh, rise): (f64, f64)| (dh - rise).abs() > KERB_SLACK_M;
    let kerbs = s.steps.iter().filter_map(|st| kerb_of(words, st)).filter(|&k| off_rise(k)).count();
    Found {
        counts: [e.len(), w.len(), g.len(), kerbs],
        scan: s,
        line: border(words, &input.terrain, key, 512),
        levels: std::array::from_fn(|k| n[k] - kept[k]),
        apart,
        beside,
        held: held_over_cap(words, &input.terrain, key, EDGE_GRID_M),
        decks: (deck_ends(words, &input.terrain, key), under_decks(words, &input.terrain, key, DECK_GRID_M)),
    }
}

/// The cells of the places past the fixture's `cells`: for their ripple only.
pub fn places(cells: &[CellKey]) -> Vec<CellKey> {
    let mut places: Vec<CellKey> = PLACES.iter().flat_map(|&(_, lat, lon)| place_cells(lat, lon)).collect();
    places.retain(|k| !cells.contains(k));
    places.sort();
    places.dedup();
    places
}

pub fn every_fixture_cell_keeps_its_steps_on_face_edges_and_agrees_with_its_neighbours(census: &Census) {
    assert!(census.cells.len() > 100, "{} cells", census.cells.len());
    let (mut inside, mut unnamed, mut full, mut missing, mut water_off) = (0, 0, 0, 0, 0);
    let [mut edges, mut walls, mut slopes, mut kerbs] = [0; 4];
    let mut levels = [0; 5];
    let (mut apart, mut beside) = ((0, 0.0f64), 0);
    let mut steep = Vec::new();
    let mut lines: BTreeMap<_, Vec<_>> = BTreeMap::new();
    let mut by_key = BTreeMap::new();
    let (mut held, mut ends, mut points, mut under, mut faults) = (Vec::new(), 0, 0, [0; 4], Vec::new());
    let (mut uncovered, mut paved_beyond, mut short) = (0, 0, Vec::new());
    for (&key, cell) in &census.cells {
        let Found { scan: s, counts: e, line, levels: l, apart: a, beside: b, held: h, decks: (d, u) } = &cell.heights;
        (apart, beside) = ((apart.0 + a.0, apart.1.max(a.1)), beside + b);
        levels = std::array::from_fn(|k| levels[k] + l[k]);
        held.extend(h.iter().map(|h| (key, h)));
        (ends, points) = (ends + d.ends, points + d.points);
        under = [0, 1, 2, 3].map(|k| under[k] + u[k]);
        faults.extend(d.over.iter().map(|(q, m)| format!("{key:?} {q:?}: ground {m:.3} m over the deck's bound")));
        let named = d.short.iter().filter(|s| s.3 != Step::EndFace);
        faults.extend(named.map(|(q, m, drop, r)| format!("{key:?} {q:?}: end face {m:.3} m of {drop:.3}, {r:?}")));
        short.extend(d.short.iter().filter(|s| s.3 == Step::EndFace).map(|s| s.2 - s.1));
        (uncovered, paved_beyond) = (uncovered + d.uncovered.len(), paved_beyond + d.paved_beyond.len());
        inside += s.steps.iter().filter(|st| st.class == Class::Inside).count();
        (edges, walls, slopes, kerbs) = (edges + e[0], walls + e[1], slopes + e[2], kerbs + e[3]);
        unnamed += s.steps.iter().filter(|st| st.class == Class::Unnamed).count();
        let o = key.origin();
        steep.extend(s.steep.iter().map(|st| ([o.x as f64 + st.0[0], o.y as f64 + st.0[1]], st.1)));
        (full, missing) = (full + s.slots_full.len(), missing + s.host_missing.len());
        water_off += s.water_off.len();
        for (k, v) in line {
            lines.entry(k).or_default().push(v);
        }
        by_key.insert(key, (&cell.built.near.words[..], &cell.input));
    }
    by_key.extend(census.places.iter().map(|(&key, (words, input))| (key, (&words[..], input))));
    let over = |m: f64| steep.iter().filter(|c| c.1 > m).count();
    let (over_6, over_12) = (over(6.0), over(12.0));
    println!(
        "inside {inside}, unnamed {unnamed}, edge steps {edges}, wall-top steps {walls}, slope steps {slopes}, steep {} (over 6 m/m {over_6}, over 12 m/m {over_12}), slots full {full}, host missing {missing}, kerbs off their rise {kerbs}",
        steep.len()
    );
    println!(
        "near water levels over {LEVEL_OFF_M} m off the terrain: steps {}, edge steps {}, steep {}, wall-top steps {}, slope steps {}",
        levels[0], levels[1], levels[2], levels[3], levels[4]
    );
    println!("steps between water and a way (not gated): {}, greatest {:.2} m", apart.0, apart.1);
    println!("steps between the carriageways of two lines: {beside}");
    // The five steepest places, each the steepest pair within `LEVEL_REACH_M` of it.
    steep.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut worst: Vec<([f64; 2], f64)> = Vec::new();
    for &(g, climb) in &steep {
        let near = |p: &([f64; 2], f64)| {
            libm::hypot(p.0[0] - g[0], p.0[1] - g[1]) * metres_per_unit(g[1] as i64) < LEVEL_REACH_M
        };
        if worst.len() < 5 && !worst.iter().any(near) {
            worst.push((g, climb));
        }
    }
    for (g, climb) in worst {
        let [lat, lon] = lat_lon(g);
        println!("steep {climb:.1} m/m at {lat:.6},{lon:.6}");
    }
    println!(
        "deck ends {ends} ({points} end line points, {uncovered} under no deck, {paved_beyond} with a paved face beyond), {} faults, end faces short of the drop {} (over {SHORT_M} m {}, most {:.3} m); under the decks {} points, ground over {}, paved over {}, notches at deck joints {}; held over the cap {}",
        faults.len(),
        short.len(),
        short.iter().filter(|&&m| m > SHORT_M).count(),
        short.iter().copied().fold(0.0, f64::max),
        under[0],
        under[1],
        under[2],
        under[3],
        held.len()
    );
    let (wet, held): (Vec<_>, Vec<_>) = held.into_iter().partition(|(_, h)| h.water);
    for (key, h) in &held {
        println!("  held over the cap {key:?} {:?}: {:.2} m, gap {:.2} m, caps {:?}", h.at, h.height, h.gap, h.caps);
    }
    let mut heights: Vec<f64> = wet.iter().map(|(_, h)| h.height).collect();
    heights.sort_by(f64::total_cmp);
    let share = |q: f64| heights.get(((heights.len() as f64 - 1.0) * q) as usize).copied().unwrap_or(0.0);
    println!(
        "held over the cap at line water {}: height p50 {:.2} m, p90 {:.2} m, max {:.2} m",
        wet.len(),
        share(0.5),
        share(0.9),
        share(1.0)
    );
    assert!(inside <= INSIDE_MAX, "{inside} steps inside faces");
    assert!(beside <= BESIDE_MAX, "{beside} steps between the carriageways of two lines");
    assert!(edges <= EDGE_MAX, "{edges} steps at label edges with no rule");
    assert!(kerbs <= KERB_OFF_MAX, "{kerbs} kerb steps off their rise");
    assert!(walls <= WALL_STEPS_MAX, "{walls} wall-top steps over {WALL_STEP_GRADE} m/m");
    assert!(slopes <= SLOPE_STEPS_MAX, "{slopes} slope steps over {SLOPE_STEP_GRADE} m/m");
    assert!(steep.len() <= STEEP_MAX, "{} slope pairs steeper than a rock face", steep.len());
    assert!(
        over_6 <= NEAR_VERTICAL_MAX && over_12 == 0,
        "{over_6} slope pairs steeper than 6 m/m, {over_12} than 12 m/m"
    );
    assert!((0..5).all(|k| levels[k] <= LEVEL_MAX[k]), "{levels:?} faults near water levels off the terrain");
    assert_eq!((full, missing, water_off), (0, 0, 0), "slots full, host missing, water off its level");
    assert!(ends > 0, "no deck end in the fixture");
    assert!(faults.is_empty(), "{} deck end faults: {:#?}", faults.len(), &faults[..faults.len().min(10)]);
    assert_eq!(under[1], 0, "ground points over a deck's bound");
    assert_eq!(under[3], 0, "points at a joint of two decks under no deck");
    assert!(short.iter().filter(|&&m| m > SHORT_M).count() <= SHORT_MAX, "end faces short by over {SHORT_M} m");
    assert!(held.len() <= HELD_OVER_CAP_MAX, "{} held steps over the cap", held.len());
    assert!(wet.len() <= HELD_WATER_MAX, "{} held steps over the cap at line water", wet.len());
    let shared: Vec<_> = lines.values().filter(|v| v.len() == 2).collect();
    assert!(shared.len() > 100_000, "{} shared points", shared.len());
    let differ: Vec<_> = shared.iter().filter(|v| v[0].h != v[1].h || v[0].t != v[1].t).collect();
    assert!(
        differ.is_empty(),
        "{} of {} border points differ: {:?}",
        differ.len(),
        shared.len(),
        &differ[..differ.len().min(3)]
    );
    for (name, lat, lon) in PLACES {
        let [along, across] = place_ripple(&by_key, lat, lon);
        println!("{name}: ripple p99 along {:.2} mm, across {:.2} mm", along * 1e3, across * 1e3);
    }
}

/// Whether a point of a cell (frame units) lies within `LEVEL_REACH_M` of a tile's ground water vertex
/// whose own level is more than `LEVEL_OFF_M` off the terrain there, or of a tile segment between two
/// such vertices. It reads the input only, never the reader's levels.
fn off_level(input: &CellInput, key: CellKey) -> impl Fn([f64; 2]) -> bool {
    let o = key.origin();
    let reach = LEVEL_REACH_M / metres_per_unit(o.y + CELL_UNITS / 2);
    let ground = |f: &&obc_ground_plan::tile::Feature| {
        WATER_KINDS.contains(&f.kind.as_str()) && f.tags.get("tunnel").is_none_or(|t| t == "no")
    };
    let mut off: Vec<[[f64; 2]; 2]> = Vec::new();
    for part in input.features.iter().filter(ground).flat_map(|f| &f.parts) {
        let Some(heights) = &part.heights else { continue };
        let far: Vec<bool> = (part.points.iter().zip(heights))
            .map(|(&g, z)| z.zip(input.terrain.height(g)).is_some_and(|(z, t)| (z - t).abs() > LEVEL_OFF_M))
            .collect();
        let local = |i: usize| [(part.points[i].x - o.x) as f64, (part.points[i].y - o.y) as f64];
        for i in (0..far.len()).filter(|&i| far[i]) {
            let next = if far.get(i + 1) == Some(&true) { i + 1 } else { i };
            off.push([local(i), local(next)]);
        }
    }
    move |q| off.iter().any(|&[a, b]| distance(q, a, b) < reach)
}

/// The distance of q from the segment ab.
fn distance(q: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len2 = d[0] * d[0] + d[1] * d[1];
    let t = if len2 > 0.0 { (((q[0] - a[0]) * d[0] + (q[1] - a[1]) * d[1]) / len2).clamp(0.0, 1.0) } else { 0.0 };
    libm::hypot(a[0] + t * d[0] - q[0], a[1] + t * d[1] - q[1])
}

/// The latitude and longitude of a global point in frame units.
fn lat_lon(g: [f64; 2]) -> [f64; 2] {
    let square = (1u64 << FRAME_BITS) as f64;
    let lat = libm::atan(libm::sinh(std::f64::consts::PI * (1.0 - 2.0 * g[1] / square))).to_degrees();
    [lat, g[0] / square * 360.0 - 180.0]
}

/// The cells of a place's square.
fn place_cells(lat: f64, lon: f64) -> Vec<CellKey> {
    let centre = from_lon_lat(lon, lat);
    let half = (PLACE_M / 2.0 / metres_per_unit(centre.y)) as i64;
    let (a, b) = (
        CellKey::of(GlobalPoint { x: centre.x - half, y: centre.y - half }),
        CellKey::of(GlobalPoint { x: centre.x + half, y: centre.y + half }),
    );
    (a.y..=b.y).flat_map(|y| (a.x..=b.x).map(move |x| CellKey { x, y })).collect()
}

/// The p99 of the carriageway's second differences along and across at a place, metres.
fn place_ripple(cells: &BTreeMap<CellKey, (&[u32], &CellInput)>, lat: f64, lon: f64) -> [f64; 2] {
    let centre = from_lon_lat(lon, lat);
    let upm = 1.0 / metres_per_unit(centre.y);
    let n = (PLACE_M / RIPPLE_M) as i64;
    let mut d2: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
    for j in 0..n {
        for i in 0..n {
            let g = [
                centre.x as f64 + ((i - n / 2) as f64 * RIPPLE_M) * upm,
                centre.y as f64 + ((j - n / 2) as f64 * RIPPLE_M) * upm,
            ];
            let key = CellKey::of(GlobalPoint { x: g[0].floor() as i64, y: g[1].floor() as i64 });
            let o = key.origin();
            let q = [g[0] - o.x as f64, g[1] - o.y as f64];
            let Some(&(words, input)) = cells.get(&key) else { continue };
            let Some(h) = at(words, &input.terrain, key, q) else { continue };
            if let Some(r) = ripple(words, &input.terrain, key, q, h) {
                for (k, v) in r.into_iter().enumerate().filter(|(_, v)| !v.is_nan()) {
                    d2[k].push(v.abs());
                }
            }
        }
    }
    d2.map(|mut v| {
        assert!(v.len() > 500, "{} points", v.len());
        v.sort_by(f64::total_cmp);
        v[v.len() * 99 / 100]
    })
}
