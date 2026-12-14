//! The measure of the openings: the ground of the ground plan about each, as the device builds it, with the road's cut
//! in it and the stretch to a moved opening on the ground.

use std::collections::BTreeMap;

use obc_ground_plan::faces::heights::check;
use obc_ground_plan::faces::{records, Rules};
use obc_ground_plan::frame::{CellKey, GlobalPoint, FRAME_BITS};
use obc_ground_plan::graph::{self, CrossingKind, Family, Level, OpenEnd};
use obc_ground_plan::terrain::Terrain as Pages;
use obc_ground_plan::tile::Geometry;

use super::{left_of, offset, Input};
use crate::levels::{run, Reader};
use crate::tiles::{Tile, MAX_ZOOM};

/// What to read about one opening: its point and unit direction into the tube, the metres across its frame row to the
/// right and to the left, per metre in from it the points of the centre line and of both outer walls, the metres out
/// from the row of each row in front of it (read each `FRONT_STEP_M` across the row's span), and the ids of its chain's
/// ways.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Ask {
    pub p: [f64; 2],
    pub dir: [f64; 2],
    pub right: u32,
    pub left: u32,
    pub stations: Vec<[[f64; 2]; 3]>,
    pub front: Vec<f64>,
    pub ids: Vec<u32>,
}

/// The metres between the reads of a row in front of an opening.
pub(crate) const FRONT_STEP_M: f64 = 0.5;

/// What the ground plan gives about an opening: the ground at each station point (centre, left wall, right wall); the
/// ground each metre along the frame row, from `right` metres right to `left` metres left, and each `FRONT_STEP_M`
/// along each row in front of it; per deck way over the row its metres to the left and its underside; the room of
/// each crossing where a way of the chain is the lower way; whether a building ring holds a station of the centre line.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Site {
    pub stations: Vec<[Option<f64>; 3]>,
    pub row: Vec<Option<f64>>,
    pub front: Vec<Vec<Option<f64>>>,
    pub decks: Vec<(f64, f64)>,
    pub rooms: Vec<f64>,
    pub building: bool,
}

impl Site {
    /// The ground at metres `m` to the left of the axis on the row (negative: right), linear between its metres.
    pub fn across(&self, right: u32, m: f64) -> Option<f64> {
        linear(&self.row, m + f64::from(right))
    }

    /// The ground on front row r at metres `m` to the left of the axis (negative: right), linear between its reads.
    pub fn in_front(&self, right: u32, r: usize, m: f64) -> Option<f64> {
        linear(self.front.get(r)?, (m + f64::from(right)) / FRONT_STEP_M)
    }
}

/// The value of a row of reads at place x (in reads), linear between them.
fn linear(row: &[Option<f64>], x: f64) -> Option<f64> {
    if x < 0.0 || x > (row.len() - 1) as f64 {
        return None;
    }
    let (k, f) = (x.floor() as usize, x - x.floor());
    let a = row[k]?;
    if f <= 0.0 {
        return Some(a);
    }
    Some(a + f * (row.get(k + 1).copied().flatten()? - a))
}

/// A cell as the measure reads it: its record words and terrain for the heights, the rooms of the crossings over a
/// tunnel way (its feature id and the room), the deck undersides (two frame points and their undersides) and the
/// building rings.
struct Cell {
    words: Vec<u32>,
    terrain: Pages,
    rooms: Vec<(u32, f64)>,
    decks: Vec<([f64; 2], [f64; 2], f64, f64)>,
    buildings: Vec<Vec<Vec<[i64; 2]>>>,
}

/// The side of the Web Mercator square in frame units.
pub(super) const SQUARE: f64 = (1u64 << FRAME_BITS) as f64;

fn frame(p: [f64; 2]) -> [f64; 2] {
    [p[0] * SQUARE, p[1] * SQUARE]
}

fn key_of(q: [f64; 2]) -> CellKey {
    CellKey::of(GlobalPoint { x: q[0].floor() as i64, y: q[1].floor() as i64 })
}

/// The cell built as the device builds it, with the open stretches of `ends` near it, and what the measure reads.
fn cell(key: CellKey, reader: &mut Reader, ends: &[OpenEnd], id: &dyn Fn(u32, u32, u32) -> Option<u32>) -> Cell {
    let rules = Rules::embedded();
    let input = reader.input(key);
    let [x0, y0, x1, y1] = key.grown();
    let near: Vec<OpenEnd> =
        (ends.iter().copied()).filter(|e| (x0..=x1).contains(&e.way.x) && (y0..=y1).contains(&e.way.y)).collect();
    let band = rules.structures.edge_band_m;
    let mut g = graph::build_open(key, &input, &rules.sections, Some(band), &near);
    let (_, near_records, _) = records::near(&g, &input, rules, key, 0, true);
    let o = key.origin();
    let global = |pos: [i32; 2]| [(o.x + i64::from(pos[0])) as f64, (o.y + i64::from(pos[1])) as f64];
    let feature =
        |g: &graph::WayGraph, w: u32| &input.features[g.parts[g.ways[w as usize].part as usize].feature.0 as usize];
    let mut decks = Vec::new();
    for (w, way) in g.ways.iter().enumerate() {
        if way.level != Level::Deck || way.family == Family::Water {
            continue;
        }
        let f = feature(&g, w as u32);
        let depth = g.deck_depth(&input, w as u32, &rules.sections.way(&f.kind, &f.tags, false));
        let samples = &g.samples[way.samples.start as usize..way.samples.end as usize];
        for pair in samples.windows(2) {
            decks.push((global(pair[0].pos), global(pair[1].pos), pair[0].z_m - depth, pair[1].z_m - depth));
        }
    }
    // The ladders after the faces: the faces read none.
    graph::levels(&mut g, &input, &rules.sections, &rules.structures);
    let mut rooms = Vec::new();
    for c in g.crossings.iter().filter(|c| c.kind != CrossingKind::LevelCrossing) {
        let Some(l) = &c.ladder else { continue };
        let (lower, upper) = (&g.ways[l.lower as usize], &g.ways[l.upper as usize]);
        if lower.level != Level::Tunnel || upper.family == Family::Water || lower.family == Family::Water {
            continue;
        }
        let f = feature(&g, l.lower);
        if let Some(id) = id(f.parts[0].tile.0, f.parts[0].tile.1, f.index) {
            rooms.push((id, l.room_m));
        }
    }
    let buildings = (input.features.iter())
        .filter(|f| f.kind == "building" && f.geometry == Geometry::Area)
        .map(|f| f.parts.iter().map(|p| p.points.iter().map(|q| [q.x, q.y]).collect()).collect())
        .collect();
    Cell { words: near_records.words, terrain: input.terrain, rooms, decks, buildings }
}

/// Whether the rings of a polygon (outer and holes) hold frame point q, even-odd.
fn holds(rings: &[Vec<[i64; 2]>], q: [f64; 2]) -> bool {
    let mut inside = false;
    for ring in rings.iter().filter(|r| r.len() >= 3) {
        for i in 0..ring.len() {
            let (a, b) = (ring[i].map(|v| v as f64), ring[(i + 1) % ring.len()].map(|v| v as f64));
            if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < a[0] + (q[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                inside = !inside;
            }
        }
    }
    inside
}

/// Where segment p-q meets segment a-b: the share along p-q and along a-b.
pub(crate) fn meet(p: [f64; 2], q: [f64; 2], a: [f64; 2], b: [f64; 2]) -> Option<(f64, f64)> {
    let (r, s) = ([q[0] - p[0], q[1] - p[1]], [b[0] - a[0], b[1] - a[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    if den == 0.0 {
        return None;
    }
    let w = [a[0] - p[0], a[1] - p[1]];
    let (t, u) = ((w[0] * s[1] - w[1] * s[0]) / den, (w[0] * r[1] - w[1] * r[0]) / den);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
}

/// A point that an ask reads: the ask, its station and the point there (centre, left wall, right wall), or its place
/// on the row.
#[derive(Clone, Copy)]
enum Read {
    Station(usize, usize, usize),
    Row(usize, usize),
    Front(usize, usize, usize),
}

/// The reads in one cell, each with its world point.
type Reads = Vec<(Read, [f64; 2])>;

/// The points that ask k reads: its stations, its row, then its rows in front.
fn reads(k: usize, a: &Ask) -> impl Iterator<Item = (Read, [f64; 2])> + '_ {
    let stations = (a.stations.iter().enumerate())
        .flat_map(move |(i, st)| st.iter().enumerate().map(move |(w, &p)| (Read::Station(k, i, w), p)));
    let left = left_of(a.dir);
    let row = (0..=(a.right + a.left))
        .map(move |j| (Read::Row(k, j as usize), offset(a.p, left, f64::from(j) - f64::from(a.right))));
    let front = (a.front.iter().enumerate()).flat_map(move |(r, &d)| {
        let line = offset(a.p, a.dir, -d);
        (0..front_reads(a))
            .map(move |j| (Read::Front(k, r, j), offset(line, left, j as f64 * FRONT_STEP_M - f64::from(a.right))))
    });
    stations.chain(row).chain(front)
}

/// The reads of each row in front of an ask.
fn front_reads(a: &Ask) -> usize {
    (f64::from(a.right + a.left) / FRONT_STEP_M).round() as usize + 1
}

/// What a cell answers: the ground at its points, and per ask that reads in it the decks over its row, the rooms of the
/// ways on top of its chain and whether a building holds a station of its centre line in the cell.
type Answers = (Vec<(Read, Option<f64>)>, Vec<(usize, Vec<(f64, f64)>, Vec<f64>, bool)>);

/// The sites of the asks. Each cell that holds a point to read is built once: a job takes the cells of one zoom-13
/// tile, one at a time; as many jobs run at once as `memory` holds.
pub(crate) fn sites(asks: &[Ask], input: &Input, ends: &[OpenEnd], memory: usize) -> Vec<Site> {
    let z13 = |c: u32, r: u32| input.tiles.tiles.get(&(MAX_ZOOM, c, r));
    let id = |c: u32, r: u32, index: u32| z13(c, r).and_then(|t: &Tile| t.id(index));
    let mut sites: Vec<Site> = (asks.iter())
        .map(|a| Site {
            stations: vec![[None; 3]; a.stations.len()],
            row: vec![None; (a.right + a.left + 1) as usize],
            front: vec![vec![None; front_reads(a)]; a.front.len()],
            ..Site::default()
        })
        .collect();
    // The reads by cell, the cells by zoom-13 tile.
    let mut by_cell: BTreeMap<CellKey, Reads> = BTreeMap::new();
    for (r, p) in asks.iter().enumerate().flat_map(|(k, a)| reads(k, a)) {
        by_cell.entry(key_of(frame(p))).or_default().push((r, p));
    }
    let shift = obc_ground_plan::frame::CELL_ZOOM - u32::from(MAX_ZOOM);
    let mut jobs: BTreeMap<(u32, u32), Vec<(CellKey, Reads)>> = BTreeMap::new();
    for (key, reads) in by_cell {
        jobs.entry((key.x >> shift, key.y >> shift)).or_default().push((key, reads));
    }
    let jobs: Vec<_> = jobs.into_values().collect();
    let done: Vec<Vec<Answers>> = run(&jobs, memory, |job| {
        let mut reader = Reader::new(&z13, input.terrain, Some(input.levels));
        job.iter()
            .map(|(key, reads)| {
                let c = cell(*key, &mut reader, ends, &id);
                let o = key.origin();
                let ground = |p: [f64; 2]| {
                    let q = frame(p);
                    check::at(&c.words, &c.terrain, *key, [q[0] - o.x as f64, q[1] - o.y as f64]).map(|(h, _)| h.h)
                };
                let heights: Vec<(Read, Option<f64>)> = reads.iter().map(|&(r, p)| (r, ground(p))).collect();
                // The rows in front feed the checks only, not the decks, rooms and buildings of an ask.
                let mut readers: Vec<usize> = (reads.iter())
                    .filter_map(|(r, _)| match *r {
                        Read::Station(k, ..) | Read::Row(k, _) => Some(k),
                        Read::Front(..) => None,
                    })
                    .collect();
                readers.sort_unstable();
                readers.dedup();
                let per_ask = (readers.into_iter())
                    .map(|k| {
                        let a = &asks[k];
                        let left = left_of(a.dir);
                        let (r0, r1) = (
                            frame(offset(a.p, left, -f64::from(a.right))),
                            frame(offset(a.p, left, f64::from(a.left))),
                        );
                        let width = f64::from(a.right + a.left);
                        let decks = (c.decks.iter())
                            .filter_map(|&(da, db, ua, ub)| {
                                let (t, u) = meet(r0, r1, da, db)?;
                                Some((t * width - f64::from(a.right), ua + u * (ub - ua)))
                            })
                            .collect();
                        let rooms = c.rooms.iter().filter(|r| a.ids.contains(&r.0)).map(|r| r.1).collect();
                        let building = (reads.iter())
                            .filter(|(r, _)| matches!(*r, Read::Station(j, _, 0) if j == k))
                            .any(|(_, p)| c.buildings.iter().any(|b| holds(b, frame(*p))));
                        (k, decks, rooms, building)
                    })
                    .collect();
                (heights, per_ask)
            })
            .collect()
    });
    for (heights, per_ask) in done.into_iter().flatten() {
        for (r, h) in heights {
            match r {
                Read::Station(k, i, w) => sites[k].stations[i][w] = h,
                Read::Row(k, j) => sites[k].row[j] = h,
                Read::Front(k, r, j) => sites[k].front[r][j] = h,
            }
        }
        for (k, decks, rooms, building) in per_ask {
            let site = &mut sites[k];
            site.decks.extend(decks);
            site.rooms.extend(rooms);
            site.building |= building;
        }
    }
    for site in &mut sites {
        site.decks.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.total_cmp(&y.1)));
        site.decks.dedup();
        site.rooms.sort_by(f64::total_cmp);
    }
    sites
}

/// The sites of the asks, each measured once for one ask and the open ends that its cells hold: as `sites` gives them,
/// as the rooms are made again with the same openings; and the cells of all the asks.
#[derive(Default)]
pub(crate) struct Memo(std::cell::RefCell<Vec<(Ask, Vec<OpenEnd>, Site)>>);

impl Memo {
    pub fn sites(&self, asks: &[Ask], input: &Input, ends: &[OpenEnd], memory: usize) -> (Vec<Site>, usize) {
        // The cells of an ask.
        let cells_of = |a: &Ask| -> Vec<CellKey> {
            let mut keys: Vec<CellKey> = reads(0, a).map(|(_, p)| key_of(frame(p))).collect();
            keys.sort_unstable();
            keys.dedup();
            keys
        };
        let cells: Vec<Vec<CellKey>> = asks.iter().map(cells_of).collect();
        // The open ends that the cells of an ask build with.
        let inside = |e: &&OpenEnd, k: &CellKey| {
            let [x0, y0, x1, y1] = k.grown();
            (x0..=x1).contains(&e.way.x) && (y0..=y1).contains(&e.way.y)
        };
        let near: Vec<Vec<OpenEnd>> = cells
            .iter()
            .map(|keys| ends.iter().filter(|e| keys.iter().any(|k| inside(e, k))).copied().collect())
            .collect();
        let mut memo = self.0.borrow_mut();
        let known = |memo: &[(Ask, Vec<OpenEnd>, Site)], i: usize| {
            memo.iter().position(|(x, m, _)| *x == asks[i] && *m == near[i])
        };
        let missing: Vec<usize> = (0..asks.len()).filter(|&i| known(&memo, i).is_none()).collect();
        let measured = sites(&missing.iter().map(|&i| asks[i].clone()).collect::<Vec<_>>(), input, ends, memory);
        for (&i, site) in missing.iter().zip(measured) {
            memo.push((asks[i].clone(), near[i].clone(), site));
        }
        let out = (0..asks.len()).map(|i| memo[known(&memo, i).expect("measured")].2.clone()).collect();
        let all: std::collections::BTreeSet<CellKey> = cells.into_iter().flatten().collect();
        (out, all.len())
    }
}

/// The ask of an opening: `in_m` metres in along its chain from `s` (in `sign` of the chain's metres), with its walls at
/// `wall` metres across, its row and its rows `front` metres out.
pub(crate) fn ask(
    curve: &super::Curve,
    (s, sign): (f64, f64),
    (p, dir): ([f64; 2], [f64; 2]),
    (right, left): (u32, u32),
    (in_m, wall): (f64, f64),
    front: Vec<f64>,
    ids: Vec<u32>,
) -> Ask {
    let mut stations = Vec::new();
    let mut k = 0.0;
    while k <= in_m {
        let at = s + sign * k;
        if !(0.0..=curve.len).contains(&at) {
            break;
        }
        let c = curve.at(at).0.p;
        let d = curve.dir(at);
        let l = left_of(d);
        stations.push([c, offset(c, l, wall), offset(c, l, -wall)]);
        k += 1.0;
    }
    Ask { p, dir, right, left, stations, front, ids }
}
