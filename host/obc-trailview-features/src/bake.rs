//! The bake of a region: the features of the kind table with their heights, cut into the tiles of
//! one archive.

mod bridge_walks;
mod galleries;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Instant;

use obc_data::pmtiles::tile_id;
use obc_ground_plan::sections::{is_track, leading_number, water_width_m, WidthRules};
use rstar::primitives::Rectangle;
use serde_json::{json, Map, Value};

use crate::crossings::{self, On, Side};
use crate::gate::{Census, GATE_M};
use crate::geometry::{area, bounds, contains, key, Boxes};
use crate::kinds::{kind_of, Entry, Waterway};
use crate::osm::{self, Selected, LANDUSE, LIFT_REACH_M};
use crate::pmtiles::{self, Header};
use crate::roads::{self, Classes, Lake, River, Surroundings};
use crate::structures::{self, is_bridge, KeepOut, GROUND};
use crate::tiles::{simplified, Geometry, Tiles, BUFFER_M, EXTENT, FORMAT, MAX_ZOOM, MIN_ZOOM, TOLERANCE};
use crate::water::{self, Kind, Level};
use crate::{barriers, levels, lifts, metres, parts, rails, sea, summits, world, world_reach, Part, Tags, Terrain};

/// The bake's log lists the first this many places that the at-grade pass joins.
const AT_GRADE_LOGGED: usize = 100;

const EARTH_RADIUS_KM: f64 = 6371.0088;
/// The waterways and lakes that the water solver sets, and the falls, weirs and dams that keep the
/// smoothing of a level from crossing them.
const RIVERS: [&str; 2] = ["river", "stream"];
const LAKES: [&str; 1] = ["lake"];
const MARKS: [&str; 3] = ["waterfall", "dam", "dam-point"];
/// The ways that the road solver sets the heights of, but a cable route on rock: it has no bench to stamp.
const ROADS: [&str; 6] = ["main-road", "road", "path", "railway", "tunnel", "gallery"];
/// The `tunnel` values of a waterway part that can be a culvert.
const CULVERT_TUNNELS: [&str; 2] = ["culvert", "yes"];
/// The `surface` values of a way that is not paved, as `surfaceOf` of bins.ts reads them.
const UNPAVED: [&str; 12] = [
    "gravel",
    "compacted",
    "fine_gravel",
    "pebblestone",
    "dirt",
    "ground",
    "earth",
    "mud",
    "unpaved",
    "sand",
    "grass",
    "grass_paver",
];

/// What the step bakes: the kind table, the region, the credit, the road classes, their widths and the
/// archive of the water polygons, without which the tiles hold no sea. `crossings` is the file that takes a record per
/// crossing of the road solver, as JSON lines.
pub struct Options {
    pub kinds: Vec<Entry>,
    pub bounds: [f64; 4],
    pub attribution: String,
    pub classes: Classes,
    pub class_names: Vec<String>,
    pub widths: WidthRules,
    pub waterways: BTreeMap<String, Waterway>,
    pub parts: obc_trailview_parts::Ladder,
    pub sea: Option<PathBuf>,
    pub crossings: Option<PathBuf>,
}

/// A feature as it enters the tiles: its kind, geometry and lowest zoom, its tags and parts.
struct Placed {
    id: Option<u32>,
    kind: String,
    geometry: Geometry,
    min_zoom: u8,
    tags: Tags,
    parts: Vec<Part>,
}

/// The tiles of the bake, and what the low zooms need of the features that reach them.
struct Placer {
    tiles: Tiles,
    low: Vec<Placed>,
    shared: HashMap<[u64; 2], u32>,
    counts: BTreeMap<String, u64>,
}

impl Placer {
    fn place(&mut self, kind: &str, geometry: Geometry, min_zoom: u8, tags: Tags, parts: Vec<Part>) {
        self.place_with(kind, geometry, min_zoom, tags, parts, None);
    }

    /// `place`, with an id on the zoom-13 copies where the feature can take more tags after the cut.
    fn place_with(
        &mut self,
        kind: &str,
        geometry: Geometry,
        min_zoom: u8,
        tags: Tags,
        parts: Vec<Part>,
        id: Option<u32>,
    ) {
        if self.tiles.add(MAX_ZOOM, kind, geometry, &tags, &parts, id) {
            *self.counts.entry(kind.to_string()).or_default() += 1;
        }
        if min_zoom < MAX_ZOOM && self.tiles.meets(min_zoom, &parts) {
            for point in parts.iter().flat_map(|p| &p.points) {
                *self.shared.entry(key(*point)).or_default() += 1;
            }
            self.low.push(Placed { id, kind: kind.to_string(), geometry, min_zoom, tags, parts });
        }
    }

    fn entry(&mut self, entry: &Entry, tags: Tags, parts: Vec<Part>) {
        self.place(&entry.kind, entry.geometry, entry.min_zoom, tags, parts);
    }
}

fn line(points: Vec<[f64; 2]>, z: Option<Vec<f64>>) -> Vec<Part> {
    vec![Part { outer: false, points, z, plan: None }]
}

/// What the solvers give the placement: the waters with their levels and their OSM IDs, the vertices that the levels add to
/// each river part and the metrics of the water; the solved roads, the ways of the region that they solve
/// and the number of ways whose bridge or tunnel the input cuts.
struct Solution {
    waters: Vec<(usize, Tags, Vec<Part>)>,
    water_ids: Vec<i64>,
    drawn: water::Kept,
    water: Value,
    roads: roads::Solved,
    kept: Vec<usize>,
    galleries: Vec<galleries::Pair>,
    cut: usize,
    ways: usize,
    at_grade: roads::Joined,
}

/// Write the archive of the region to `output` from the OSM `pbf` and the `terrain`; the metrics.
/// `work` holds the cut of the OSM, `memory` is what the road jobs may take.
pub fn bake(
    options: &Options,
    pbf: &Path,
    terrain: &dyn Terrain,
    output: &Path,
    work: &Path,
    memory: usize,
) -> Result<Value, String> {
    let kinds = &options.kinds;
    let (binary, version) = osm::probe()?;
    let mut placer =
        Placer { tiles: Tiles::new(options.bounds), low: Vec::new(), shared: HashMap::new(), counts: BTreeMap::new() };
    let mut metrics = Map::new();
    let started = Instant::now();
    let cut = osm::selected(kinds, pbf, &binary, &placer.tiles, work, options.crossings.is_some())?;
    let Solution {
        waters,
        water_ids,
        drawn,
        water,
        roads: solved,
        kept,
        galleries,
        cut: cut_features,
        ways: solved_ways,
        at_grade,
    } = solve(options, &cut, &binary, &placer.tiles, terrain, memory)?;
    // The second read places the features in the order of the file. The lifts wait for the other lifts, as the
    // lifts that end at one point share a station, and for the roads, which their pylons keep off. The features
    // of the solvers wait for all of their kind.
    let (mut lift_ways, mut lift_entry, mut landuse) = (Vec::new(), None, Vec::new());
    let (mut ways, mut way_ids, mut stations, mut river_areas) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut crosses, mut peaks, mut barriers) = (Vec::new(), Vec::new(), Vec::new());
    osm::objects(kinds, &cut, &binary, &osm::ALL, |(selected, mut tags, mut parts, id)| {
        let Selected::Entry(e) = selected else {
            if placer.tiles.meets(MAX_ZOOM, &parts) {
                landuse.push((tags, parts));
            }
            return;
        };
        let entry = &kinds[e];
        let kind = entry.kind.as_str();
        if lifts::solves(kind, &tags) {
            lift_entry = Some(e);
            lift_ways.extend(parts.into_iter().map(|part| (tags.clone(), part.points)));
            return;
        }
        if kind == "building" {
            return;
        }
        if summits::solves(kind) {
            let found = (tags, parts[0].points[0]);
            if kind == "peak" {
                peaks.push(found)
            } else {
                crosses.push(found)
            }
            return;
        }
        if placer.tiles.meets(MAX_ZOOM, &parts) {
            if solves_water(kind, &tags) {
                return;
            }
            if solves_road(kind, &tags) {
                ways.push((e, tags, parts));
                way_ids.push(id);
                return;
            }
            if rails::solves(kind) {
                stations.push((e, tags, parts));
                return;
            }
        }
        if barriers::cuts(kind) {
            barriers.push((e, tags, parts));
            return;
        }
        if kind == "river-area" {
            river_areas.push(parts.iter().map(|p| p.points.clone()).collect::<Vec<_>>());
        }
        decided(&mut tags);
        parts.iter_mut().for_each(|p| p.z = None);
        placer.entry(entry, tags, parts);
    })?;
    if ways.len() != solved_ways {
        return Err(format!(
            "the second read of the OSM holds {} ways of the solver, the first {solved_ways}",
            ways.len()
        ));
    }
    eprintln!("osm: {:.1} s", started.elapsed().as_secs_f64());
    if let Some(cross) = kinds.iter().find(|k| k.kind == "cross") {
        let (crosses, added) = summits::crosses(crosses, &peaks);
        for (tags, point) in crosses.into_iter().chain(added) {
            placer.entry(cross, tags, line(vec![point], None));
        }
    }
    // The buildings come in a read of the areas of their own, after the landuse areas: a building of the
    // region takes the landuse of the area that holds it. A building that holds the end of a lift has no
    // place: the station of the lift stands there.
    let ends = lifts::Ends::new(&lift_ways);
    let landuse_at = landuse_of(&landuse);
    let (mut station_buildings, mut counts) = (0usize, [0usize; LANDUSE.len()]);
    osm::objects(kinds, &cut, &binary, &[osm::AREAS], |(selected, mut tags, parts, _)| {
        let Selected::Entry(e) = selected else { return };
        if kinds[e].kind != "building" || !placer.tiles.meets(MAX_ZOOM, &parts) {
            return;
        }
        if ends.within(&parts) {
            station_buildings += 1;
            return;
        }
        if let Some(value) = landuse_at(&parts) {
            counts[LANDUSE.iter().position(|l| *l == value).unwrap()] += 1;
            tags.insert("landuse".into(), value.to_string());
        }
        placer.entry(&kinds[e], tags, parts);
    })?;
    // The cut of a large region takes GBs, and the rest of the bake runs long after it is read.
    std::fs::remove_file(&cut).map_err(|e| e.to_string())?;
    let landuse_counts: Map<String, Value> =
        LANDUSE.iter().zip(counts).map(|(l, n)| (l.to_string(), n.into())).collect();
    metrics.insert("landuse".into(), landuse_counts.into());
    drop(landuse_at);
    drop(landuse);
    eprintln!("placed: {:.1} s", started.elapsed().as_secs_f64());

    let (mut ground_census, mut water_census) = (Census::default(), Census::default());
    // The ways of kind `tunnel` as the tiles hold them, by id: the parts place their openings.
    let mut tunnels: HashMap<u32, (Tags, Vec<Part>)> = HashMap::new();
    let mut tunnel_ways: HashSet<usize> = HashSet::new();
    if !(waters.is_empty() && ways.is_empty() && stations.is_empty() && lift_ways.is_empty()) {
        metrics.insert("water".into(), water);
        let is_river = |e: usize| RIVERS.contains(&kinds[e].kind.as_str());
        let waterways: Vec<(f64, &[[f64; 2]])> = waters
            .iter()
            .filter(|(e, _, _)| is_river(*e))
            .flat_map(|(e, tags, parts)| {
                let half = half_width(waterway(&kinds[*e].kind, tags, options), tags);
                parts.iter().map(move |p| (half, p.points.as_slice()))
            })
            .collect();
        let areas: Vec<Vec<&[[f64; 2]]>> = waters
            .iter()
            .filter(|(e, _, _)| LAKES.contains(&kinds[*e].kind.as_str()))
            .map(|(_, _, parts)| parts.iter().map(|p| p.points.as_slice()).collect())
            .chain(river_areas.iter().map(|rings| rings.iter().map(Vec::as_slice).collect()))
            .collect();
        let m = &solved.metrics;
        eprintln!(
            "roads: jobs at the round cap per scale {:?}, largest move of the model of their last round {:?} m",
            m.capped,
            m.capped_step_m.map(|v| round(v, 3))
        );
        let mut road_metrics = road_metrics(&solved.metrics);
        road_metrics.insert("cut_features".into(), cut_features.into());
        road_metrics.insert(
            "at_grade".into(),
            json!({"ends": at_grade.ends, "feet": at_grade.feet, "crossings": at_grade.crossings}),
        );
        let culverts: Vec<usize> = solved.culverts.iter().map(|&i| kept[i]).collect();
        let underpasses: Vec<usize> = solved.underpasses.iter().map(|&i| kept[i]).collect();
        // A vertex on a bed lies at the height of its leader, which the census reads. The census measures each other
        // vertex against the band of the solve, and leaves out one that the solve bounds with none.
        let mut on_bed: HashSet<[u64; 2]> = HashSet::new();
        let mut rims: HashMap<[u64; 2], f64> = HashMap::new();
        for (&f, parts) in kept.iter().zip(solved.ways) {
            for (part, way) in ways[f].2.iter_mut().zip(parts) {
                if let Some(way) = way {
                    on_bed.extend(way.points.iter().zip(&way.bed).filter(|(_, &bed)| bed).map(|(&p, _)| key(p)));
                    for (&p, &rim) in way.points.iter().zip(&way.rim).filter_map(|(p, rim)| Some((p, rim.as_ref()?))) {
                        rims.entry(key(p)).and_modify(|r| *r = r.max(rim)).or_insert(rim);
                    }
                    (part.points, part.z, part.plan) = (way.points, Some(way.z), Some(way.plan));
                }
            }
        }
        galleries::roofs(&mut ways, &galleries, terrain);
        // The roads read the levels at the map's vertices, the tiles and the census the vertices that the levels
        // add: this road solver's active set moves places far from any changed input. The cost: at a crossing a
        // road reads the straight level between two vertices of the map, which on a long span can lie metres off
        // the water of the tiles.
        for ((e, tags, parts), drawn) in waters.iter().zip(&drawn) {
            let parts: Vec<Part> =
                (parts.iter().zip(drawn)).map(|(p, k)| k.as_ref().map_or_else(|| p.clone(), river_part)).collect();
            if is_river(*e) && tags.get("bridge").is_none_or(|b| GROUND.contains(&b.as_str())) {
                water_census.add(&kinds[*e].kind, &parts, 0.0, terrain, &|_| Some(f64::NEG_INFINITY));
            }
            placer.entry(&kinds[*e], tags.clone(), parts);
        }
        let mut tracks: Vec<(String, Tags, Part)> = Vec::new();
        if !ways.is_empty() {
            // A culvert is a road: the stamps build it over the ground.
            for &n in &culverts {
                ways[n].1.remove("bridge");
            }
            let mut decks: Vec<usize> = (0..ways.len())
                .filter(|&n| is_bridge(&kinds[ways[n].0].kind, &ways[n].1) && ways[n].2[0].z.is_some())
                .collect();
            bridge_walks::apply(&mut ways, &mut decks, options);
            ways.iter_mut().for_each(|(_, tags, _)| decided(tags));
            // A pier stands on the curve of its deck, and off the outer half-width of a road under it.
            let deck_curves: Vec<Part> = decks.iter().map(|&n| roads::polyline(&ways[n].2[0])).collect();
            let grounded =
                ways.iter().filter(|(e, tags, _)| !is_bridge(&kinds[*e].kind, tags)).flat_map(|(e, tags, parts)| {
                    let outer = options.widths.way(&kinds[*e].kind, tags, false).outer_m();
                    parts.iter().map(move |p| (outer, p))
                });
            let decks_points: Vec<&[[f64; 2]]> = deck_curves.iter().map(|p| p.points.as_slice()).collect();
            let under = near(&decks_points, grounded);
            let under: Vec<(f64, &[[f64; 2]])> = under.iter().map(|(half, p)| (*half, p.points.as_slice())).collect();
            let deck_ways: Vec<structures::Way> = decks
                .iter()
                .zip(&deck_curves)
                .map(|(&n, curve)| {
                    let (e, tags, _) = &ways[n];
                    (kinds[*e].kind.as_str(), tags, curve.points.as_slice(), curve.z.as_deref().unwrap())
                })
                .collect();
            let (added, piers, bridge_metrics) = structures::bridges(&deck_ways, &waterways, &areas, terrain, &under);
            for (&n, tags) in decks.iter().zip(added) {
                if let Some(tags) = tags {
                    ways[n].1.extend(tags);
                }
            }
            let (mut floating, mut shallow) = (None, None);
            // The vertices of the decks: a way on the ground that meets a deck there takes its height.
            let on_deck: HashSet<[u64; 2]> =
                decks.iter().flat_map(|&n| ways[n].2.iter().flat_map(|p| p.points.iter().map(|&q| key(q)))).collect();
            // The gate judges what the tiles draw: a way that runs on past them counts only on them.
            let n_tiles = (1u64 << MAX_ZOOM) as f64;
            let [c0, r0, c1, r1] = placer.tiles.span(MAX_ZOOM).map(|v| v as f64 / n_tiles);
            let on_tiles = |[x, y]: [f64; 2]| x >= c0 && x <= c1 + 1.0 / n_tiles && y >= r0 && y <= r1 + 1.0 / n_tiles;
            for (n, (e, tags, parts)) in ways.iter().enumerate() {
                if parts.is_empty() {
                    continue;
                }
                let (mut entry, mut parts) = (&kinds[*e], parts.clone());
                let mut all = tags.clone();
                if entry.kind == "gallery" && parts[0].z.is_some() {
                    let side = structures::uphill(&parts[0].points, terrain);
                    all.insert("uphill".into(), side.into());
                }
                let tunnel = entry.kind == "tunnel";
                if tunnel {
                    let count = parts.len();
                    parts.retain(|p| !p.z.as_ref().is_some_and(|z| structures::floating(&p.points, z, terrain)));
                    *floating.get_or_insert(0) += count - parts.len();
                    if parts.is_empty() {
                        continue;
                    }
                }
                let heights = || parts.iter().filter_map(|p| Some((p, p.z.as_ref()?)));
                if tunnel
                    && !underpasses.contains(&n)
                    && heights().next().is_some()
                    && heights().all(|(p, z)| structures::shallow(tags, &p.points, z, terrain))
                {
                    // A tunnel under what the terrain leaves out, such as a building, is a way on the ground. It
                    // keeps its tunnel tag: the kind decides how it draws, the tag where the drawing may hide it.
                    let mut ground = tags.clone();
                    ground.insert("tunnel".into(), "no".into());
                    entry = kind_of(kinds, Geometry::Line, &ground).map_or(entry, |i| &kinds[i]);
                    *shallow.get_or_insert(0) += 1;
                }
                if entry.kind != "tunnel" && tags.get("bridge").is_none_or(|b| GROUND.contains(&b.as_str())) {
                    let half = options.widths.way(&kinds[*e].kind, tags, false).half_m;
                    let skip = |p: [f64; 2]| on_deck.contains(&key(p)) || on_bed.contains(&key(p)) || !on_tiles(p);
                    let top = |p: [f64; 2]| rims.get(&key(p)).copied().filter(|_| !skip(p));
                    ground_census.add(&entry.kind, &parts, half, terrain, &top);
                }
                if is_track(tags) {
                    let curves = parts.iter().filter(|p| p.z.is_some()).map(roads::polyline);
                    tracks.extend(curves.map(|p| (entry.kind.clone(), tags.clone(), p)));
                }
                // A way whose parts all have an alignment takes the tags of the levels: its metres along run on.
                let id = parts.iter().all(|p| p.plan.is_some()).then_some(n as u32);
                if entry.kind == "tunnel" {
                    tunnel_ways.insert(n);
                    if let Some(id) = id {
                        tunnels.insert(id, (tags.clone(), parts.clone()));
                    }
                }
                placer.place_with(&entry.kind, entry.geometry, entry.min_zoom, all, parts, id);
            }
            for (point, z, way) in piers {
                let min_zoom = kinds[ways[decks[way]].0].min_zoom;
                placer.place("bridge-pier", Geometry::Point, min_zoom, Tags::new(), line(vec![point], Some(vec![z])));
            }
            if let Some(count) = floating {
                road_metrics.insert("floating_tunnels".into(), count.into());
            }
            if let Some(count) = shallow {
                road_metrics.insert("shallow_tunnels".into(), count.into());
            }
            metrics.insert("roads".into(), road_metrics.into());
            metrics.insert(
                "bridges".into(),
                json!({"bridges": bridge_metrics.bridges, "cable_bridges": bridge_metrics.cable_bridges,
                       "piers": bridge_metrics.piers, "piers_moved": bridge_metrics.piers_moved}),
            );
        }
        let outside: Vec<rails::Track> = tracks.iter().filter(|t| t.0 != "tunnel").map(track).collect();
        let wired: Vec<(rails::Track, bool)> = tracks
            .iter()
            .filter(|t| t.0 == "railway" && rails::electrified(&t.1))
            .map(|t| (track(t), is_bridge(&t.0, &t.1)))
            .collect();
        // A mast or a pylon keeps off the roads, paths and water: the curves of the ways near them only.
        let anchors: Vec<&[[f64; 2]]> =
            wired.iter().map(|((_, p, _), _)| *p).chain(lift_ways.iter().map(|(_, p)| p.as_slice())).collect();
        let standing = near(
            &anchors,
            ways.iter().filter(|(e, tags, _)| kinds[*e].kind != "tunnel" && !is_track(tags)).flat_map(
                |(e, tags, parts)| {
                    let outer = options.widths.way(&kinds[*e].kind, tags, false).outer_m();
                    parts.iter().map(move |p| (outer, p))
                },
            ),
        );
        let keep = KeepOut::new(
            standing.iter().map(|(half, p)| (*half, p.points.as_slice())).chain(waterways.iter().copied()),
            areas.clone(),
        );
        for (point, z, tags) in rails::masts(&wired, &outside, &keep) {
            placer.place("catenary-mast", Geometry::Point, MAX_ZOOM, tags, line(vec![point], Some(vec![z])));
        }
        let platforms =
            rails::platforms(&stations.iter().map(|(_, _, parts)| parts.clone()).collect::<Vec<_>>(), &outside);
        let unknown = platforms.iter().filter(|p| p.is_none()).count();
        for ((e, tags, parts), solved) in stations.into_iter().zip(platforms) {
            placer.entry(&kinds[e], tags, solved.unwrap_or(parts));
        }
        let masts = placer.counts.get("catenary-mast").copied().unwrap_or(0);
        metrics.insert("rails".into(), json!({"tracks": tracks.len(), "masts": masts, "platforms_unknown": unknown}));
        if let Some(e) = lift_entry {
            let (rigged, lift_metrics) = lifts::rigged(&lift_ways, terrain, &keep);
            for (tags, points) in rigged {
                placer.entry(&kinds[e], tags, line(points, None));
            }
            metrics.insert(
                "lifts".into(),
                json!({"lifts": lift_metrics.lifts, "added_pylons": lift_metrics.added_pylons,
                       "shared_ends": lift_metrics.shared_ends, "station_buildings": station_buildings}),
            );
        }
    }
    if let Some(zip) = &options.sea {
        for parts in sea::polygons(zip, &placer.tiles)? {
            placer.place("sea", Geometry::Area, MIN_ZOOM, Tags::new(), parts);
        }
        eprintln!("sea: {:.1} s", started.elapsed().as_secs_f64());
    }
    let (off, most) = ground_census.off_centre();
    eprintln!("census: {off} positions of ways on the ground lie more than {GATE_M} m off the terrain under their centre line, at most {most:.1} m");
    metrics.insert("census".into(), json!({"ground": ground_census.metrics(), "water": water_census.metrics()}));
    let pass = Instant::now();
    crate::step::release();
    let (mut levels, cells) = levels::tags(&placer.tiles, terrain, memory.saturating_sub(crate::step::resident()));
    eprintln!("levels: {cells} cells, {} ways tagged in {:.1} s", levels.len(), pass.elapsed().as_secs_f64());
    metrics.insert("levels".into(), json!({"cells": cells, "ways": levels.len()}));
    // A thin crossing caps the whole way, including its coarse copies and the clearance above a tube.
    for (&id, tags) in &levels {
        if let Some(depth) = tags.get("deck") {
            ways[id as usize].1.insert("deck".into(), depth.clone());
        }
    }
    // The solver numbers the river parts with levels. Each has one retained line in the same order.
    let rivers: Vec<_> = waters
        .iter()
        .zip(&water_ids)
        .zip(&drawn)
        .flat_map(|((water, &id), lines)| lines.iter().flatten().map(move |p| (water, id, p)))
        .collect();
    let (crossings, records) = crossings::report(&solved.crossings, |on| match on {
        On::Way(n) => {
            let (e, tags, parts) = &ways[n];
            let kind = kinds[*e].kind.as_str();
            let level = match kind {
                "tunnel" => "tunnel",
                _ if is_bridge(kind, tags) => "deck",
                _ => "ground",
            };
            Side {
                osm: way_ids[n],
                class: &options.class_names[options.widths.way(kind, tags, false).rank],
                level,
                layer: layer(tags),
                deck: tags.get("deck").and_then(|d| d.parse().ok()),
                line: parts.first().cloned(),
            }
        }
        On::River(r) => {
            let ((e, tags, _), osm, part) = rivers[r];
            let (class, line) = (kinds[*e].kind.as_str(), Some(river_part(part)));
            Side { osm, class, level: "water", layer: layer(tags), deck: None, line }
        }
    });
    metrics.insert("crossings".into(), crossings);
    if let Some(path) = &options.crossings {
        let lines: String = records.iter().map(|r| format!("{r}\n")).collect();
        std::fs::write(path, lines).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    // The tunnel parts read the tiles with the tags of the levels, and come after the sea.
    let pass = Instant::now();
    let placed_ways: Vec<_> =
        ways.iter().map(|(e, tags, parts)| (kinds[*e].kind.as_str(), tags, parts.as_slice())).collect();
    let input = parts::Input {
        tunnels: &tunnels,
        surface: parts::Surface::new(&placed_ways, &tunnel_ways, &options.widths),
        ways: placed_ways,
        tunnel_ways: &tunnel_ways,
        tiles: &placer.tiles,
        levels: &levels,
        terrain,
        rules: &options.parts,
        widths: &options.widths,
        class_names: &options.class_names,
        classes: &options.classes,
    };
    let placed = parts::place(&input, memory.saturating_sub(crate::step::resident()));
    drop(input);
    eprintln!("parts: {} features in {:.1} s", placed.features.len(), pass.elapsed().as_secs_f64());
    // The walls and hedges stand where no way on the ground and no part takes the ground. Only the ways whose box
    // meets a line's box can cross it, and only these get a polyline.
    let (mut cut_lines, mut gone) = (0, 0);
    let rings = part_rings(&placed.features);
    let kept = rings.len();
    {
        let lines: Vec<[f64; 4]> =
            barriers.iter().flat_map(|(_, _, parts)| parts.iter().map(|p| bounds(&p.points))).collect();
        let lines = Boxes::new(&lines);
        let curves: Vec<(f64, Part)> = ways
            .iter()
            .filter(|(e, tags, _)| kinds[*e].kind != "tunnel" && !is_bridge(&kinds[*e].kind, tags))
            .flat_map(|(e, tags, parts)| {
                let outer = options.widths.way(&kinds[*e].kind, tags, false).outer_m();
                parts.iter().map(move |p| (outer, p))
            })
            .filter(|(_, p)| !lines.overlapping(bounds(&p.points)).is_empty())
            .map(|(half, p)| (half, roads::polyline(p)))
            .collect();
        let ground =
            barriers::Ground::new(curves.iter().map(|(half, p)| (*half, p.points.as_slice())).collect(), rings);
        for (e, tags, parts) in barriers {
            let pieces: Vec<Part> = parts
                .iter()
                .flat_map(|p| {
                    let pieces = ground.cut(&p.points);
                    cut_lines += usize::from(pieces.len() != 1 || pieces[0] != p.points);
                    pieces
                })
                .map(|points| Part { outer: false, points, z: None, plan: None })
                .collect();
            if pieces.is_empty() {
                gone += 1;
                continue;
            }
            placer.entry(&kinds[e], tags, pieces);
        }
    }
    metrics.insert("barriers".into(), json!({"cut": cut_lines, "gone": gone, "part_rings": kept}));
    for (kind, tags, part) in placed.features {
        let geometry = if part.points.len() == 1 { Geometry::Point } else { Geometry::Line };
        placer.place(kind, geometry, MAX_ZOOM, tags, vec![part]);
    }
    for (id, tags) in placed.tags {
        levels.entry(id).or_default().extend(tags);
    }
    metrics.insert("parts".into(), placed.metrics);
    low_zooms(&mut placer, &levels);
    let size = write(&placer, &levels, options, output)?;
    eprintln!("tiles: {:.1} s", started.elapsed().as_secs_f64());
    let mut out = Map::new();
    out.insert("osmium".into(), version.lines().next().unwrap_or_default().into());
    out.insert("kinds".into(), json!(placer.counts));
    out.insert("tiles".into(), placer.tiles.tiles.len().into());
    out.insert("bytes".into(), size.into());
    out.insert("bytes_per_km2".into(), (size as f64 / area_km2(options.bounds)).round_ties_even().into());
    out.extend(metrics.into_iter().filter(|(_, v)| !v.as_object().is_some_and(Map::is_empty)));
    // The gate: no vertex of a way on the ground lies more than GATE_M off the terrain. The census of
    // the rivers and streams is in the metrics only.
    let past = ground_census.over() + ground_census.under();
    if past > 0 {
        return Err(format!(
            "the census gate: {past} vertices of ways on the ground lie more than {GATE_M} m off the terrain. \
             Highest: {}. Lowest: {}",
            ground_census.places(true),
            ground_census.places(false)
        ));
    }
    Ok(Value::Object(out))
}

/// The waters and the roads of the region, solved before the bake places a feature. The first read of the
/// cut keeps only what the solvers need: the waters, the ways of the solver near the region and past it,
/// the culverts and the boxes of the buildings. A road job takes GBs, so the features that the tiles hold
/// wait for the second read.
fn solve(
    options: &Options,
    cut: &Path,
    binary: &Path,
    tiles: &Tiles,
    terrain: &dyn Terrain,
    memory: usize,
) -> Result<Solution, String> {
    let kinds = &options.kinds;
    let started = Instant::now();
    let (mut waters, mut water_ids, mut ways, mut beyond, mut culverts, mut boxes) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    osm::objects(kinds, cut, binary, &osm::ALL, |(selected, tags, parts, id)| {
        let Selected::Entry(e) = selected else { return };
        let kind = kinds[e].kind.as_str();
        // The sidewalks count the buildings near a road by the boxes of their outer rings: a large building's
        // middle lies far from the street that it lines.
        if kind == "building" {
            boxes.extend(parts.iter().filter(|p| p.outer).map(|p| {
                let (lo, hi) = p.points.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| {
                    ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])])
                });
                Rectangle::from_corners(lo, hi)
            }));
            return;
        }
        if tiles.meets(MAX_ZOOM, &parts) {
            if solves_water(kind, &tags) {
                waters.push((e, tags, parts));
                water_ids.push(id);
                return;
            }
            if solves_road(kind, &tags) {
                ways.push(road(kind, &tags, &parts, options));
                return;
            }
            if rails::solves(kind) {
                return;
            }
        }
        if RIVERS.contains(&kind) && tags.get("tunnel").is_some_and(|t| CULVERT_TUNNELS.contains(&t.as_str())) {
            culverts.extend(parts.iter().map(|p| (kind.to_string(), tags.clone(), p.points.clone())));
        }
        if solves_road(kind, &tags) {
            beyond.push(road(kind, &tags, &parts, options));
        }
    })?;
    eprintln!("solvers' osm: {:.1} s", started.elapsed().as_secs_f64());
    let mut around = Surroundings { buildings: rstar::RTree::bulk_load(boxes), ..Default::default() };
    // The heights of a junction need every road that meets there, a river level its whole network, a
    // ford the water it crosses, and a platform its tracks.
    let mut features: Vec<water::Feature> = waters
        .iter_mut()
        .map(|(e, tags, parts)| water_feature(&kinds[*e].kind, tags, std::mem::take(parts), options))
        .collect();
    let pool = rayon::ThreadPoolBuilder::new().build().map_err(|e| e.to_string())?;
    let (levels, drawn, _, water_metrics) = pool.install(|| water::solve_by_network(&mut features, terrain));
    // The threads of the roads take over the memory of these.
    drop(pool);
    let water = json!({"lakes": water_metrics.lakes, "lakes_spilling": water_metrics.lakes_spilling,
                       "river_parts": water_metrics.river_parts, "turned": water_metrics.turned,
                       "added_vertices": water_metrics.added, "underground": water_metrics.underground});
    // A waterway that OSM draws uphill has turned round in `features`.
    for ((_, _, parts), (feature, z)) in waters.iter_mut().zip(features.into_iter().zip(levels)) {
        *parts = feature.parts.into_iter().zip(z).map(|(p, z)| Part { z, ..p }).collect();
    }
    eprintln!("water: {:.1} s", started.elapsed().as_secs_f64());
    around.rivers = waters
        .iter()
        .flat_map(|water| rivers(water, kinds).map(move |p| (kinds[water.0].kind.as_str(), &water.1, p)))
        .filter_map(|(kind, tags, p)| Some(River { levels: p.z.clone()?, ..river(kind, tags, &p.points, options) }))
        .collect();
    let lakes = waters.iter().filter(|water| LAKES.contains(&kinds[water.0].kind.as_str()));
    around.lakes = lakes
        .filter_map(|(_, _, parts)| {
            let level = parts.iter().find_map(|p| p.z.as_ref()?.first().copied()).filter(|z| z.is_finite())?;
            Some(Lake { rings: parts.iter().map(|p| p.points.clone()).collect(), level })
        })
        .collect();
    around.culverts = culvert_levels(&culverts, &around.rivers, options);
    drop(culverts);
    // A bridge or a tunnel runs between the ends of its chain, also where they lie past the region. A
    // chain that the input cuts has no ends to run between.
    let [west, south, east, north] = osm::reach(tiles, MAX_ZOOM, LIFT_REACH_M);
    let ([x0, y1], [x1, y0]) = (world(west, south), world(east, north));
    let inside = |[x, y]: [f64; 2]| x > x0 && x < x1 && y > y0 && y < y1;
    let pass = Instant::now();
    let run_on = roads::run_on(&mut ways, &mut beyond);
    eprintln!("ends of bridges: {} moved on past the way below", run_on.len());
    let mut at_grade = roads::join(&mut ways, &mut beyond, &options.classes);
    eprintln!(
        "at grade: {} crossings, {} ends joined end to end, {} ends joined to a way in {:.1} s",
        at_grade.crossings,
        at_grade.ends,
        at_grade.feet,
        pass.elapsed().as_secs_f64()
    );
    for (rule, p) in at_grade.places.iter().take(AT_GRADE_LOGGED) {
        let [lat, lon] = crate::degrees(*p);
        eprintln!("at grade: {rule} at {lat:.7}, {lon:.7}");
    }
    let (context, cut) = roads::context(&ways, &beyond, &inside);
    let kept: Vec<usize> = (0..ways.len()).filter(|f| !cut.contains(f)).collect();
    // Of the ways past the region, the solve reads only its context.
    let context: Vec<roads::Feature> = context.into_iter().map(|f| std::mem::take(&mut beyond[f])).collect();
    drop(beyond);
    let galleries = galleries::pair(&mut ways, &kept, &options.classes, terrain);
    let mut roads = roads::solve_by_area(
        &kept.iter().map(|&f| &ways[f]).collect::<Vec<_>>(),
        &context.iter().collect::<Vec<_>>(),
        terrain,
        &around,
        &options.classes,
        memory,
    );
    eprintln!("roads: {:.1} s", started.elapsed().as_secs_f64());
    for c in &mut roads.crossings {
        for on in [&mut c.upper, &mut c.lower] {
            if let On::Way(f) = on {
                *f = kept[*f];
            }
        }
    }
    let inside = |on: On| matches!(on, On::Way(f) if f < ways.len());
    roads.crossings.extend(at_grade.apart.drain(..).filter(|c| inside(c.upper) && inside(c.lower)));
    Ok(Solution { waters, water_ids, drawn, water, roads, kept, galleries, cut: cut.len(), ways: ways.len(), at_grade })
}

/// The profile shared by tile placement and the drawn clearance in the crossing report.
fn river_part((points, z): &water::Line) -> Part {
    Part { points: points.clone(), z: Some(z.clone()), ..Part::default() }
}

/// The parts of a water that the road solver takes as its rivers.
fn rivers<'a>((e, _, parts): &'a (usize, Tags, Vec<Part>), kinds: &[Entry]) -> impl Iterator<Item = &'a Part> {
    let river = RIVERS.contains(&kinds[*e].kind.as_str());
    parts.iter().filter(move |p| river && p.z.is_some())
}

/// The curves of the `ways`, (outer half-width, part), whose boxes meet a segment of `lines` grown by REACH_M.
/// Only these get a polyline: the ways of a region would take gigabytes of them.
fn near<'a>(lines: &[&[[f64; 2]]], ways: impl Iterator<Item = (f64, &'a Part)>) -> Vec<(f64, Part)> {
    let reach = |s: &[[f64; 2]]| {
        let [x0, y0, x1, y1] = bounds(s);
        let r = world_reach(structures::REACH_M, y0, y1);
        [x0 - r, y0 - r, x1 + r, y1 + r]
    };
    let boxes = Boxes::new(&lines.iter().flat_map(|p| p.windows(2).map(reach)).collect::<Vec<_>>());
    ways.filter(|(_, p)| !boxes.overlapping(bounds(&p.points)).is_empty())
        .map(|(half, p)| (half, roads::polyline(p)))
        .collect()
}

/// The rings that the built tunnel parts take from the ground, as the engine builds them from the features of
/// the parts.
fn part_rings(features: &[(&str, Tags, Part)]) -> Vec<Vec<[f64; 2]>> {
    // The parts crate works in world units of 2^30 to the Mercator square.
    const U: f64 = (1u64 << 30) as f64;
    let rules = obc_trailview_parts::Rules::embedded();
    let (mut ends, mut chords) = (Vec::new(), Vec::new());
    for (kind, tags, part) in features {
        let (Some(z), [a, ..]) = (&part.z, part.points.as_slice()) else { continue };
        let w = |p: [f64; 2]| [p[0] * U, p[1] * U];
        if *kind == "tunnel-end" {
            ends.push(obc_trailview_parts::End::from_tags(w(*a), z[0], tags, rules).expect("an end of the bake"));
        } else if let (Some(&b), Some(&zb)) = (part.points.get(1), z.get(1)) {
            let (a, b) = (w(*a), w(b));
            let chord = obc_trailview_parts::Chord::from_tags([a[0], a[1], z[0]], [b[0], b[1], zb], tags, rules);
            chords.push(chord.expect("a chord of the bake"));
        }
    }
    let rings = obc_trailview_parts::footprints(&ends, &chords, rules);
    rings.into_iter().map(|r| r.into_iter().map(|[x, y]| [x / U, y / U]).collect()).collect()
}

fn track((_, tags, part): &(String, Tags, Part)) -> rails::Track<'_> {
    (tags, part.points.as_slice(), part.z.as_deref().unwrap())
}

fn solves_water(kind: &str, tags: &Tags) -> bool {
    (RIVERS.contains(&kind) || LAKES.contains(&kind) || MARKS.contains(&kind))
        && !(RIVERS.contains(&kind) && tags.get("tunnel").is_some_and(|t| t != "no"))
}

/// Remove the `sidewalk` tags of a way: the alignment of its tiles holds the sidewalks that the bake decides.
fn decided(tags: &mut Tags) {
    tags.retain(|key, _| key != "sidewalk" && !key.starts_with("sidewalk:"));
}

/// Per side, left and right of a way, whether OSM tags a sidewalk there: `sidewalk`, then `sidewalk:both`,
/// then `sidewalk:left` and `sidewalk:right`; `no` and `separate` give none. A way that is no paved road,
/// a ford or a gallery has none.
fn sidewalks(kind: &str, tags: &Tags) -> [Option<bool>; 2] {
    let surface = tags.get("surface").map_or("", String::as_str);
    if kind == "gallery" || UNPAVED.contains(&surface) || tags.get("ford").is_some_and(|f| f != "no") {
        return [Some(false); 2];
    }
    let value = |key: &str| match tags.get(key).map(String::as_str) {
        Some("yes") => Some(true),
        Some("no" | "none" | "separate") => Some(false),
        _ => None,
    };
    let mut sides = match tags.get("sidewalk").map(String::as_str) {
        Some("both" | "yes") => [Some(true); 2],
        Some("left") => [Some(true), Some(false)],
        Some("right") => [Some(false), Some(true)],
        Some("no" | "none" | "separate") => [Some(false); 2],
        _ => [None; 2],
    };
    if let Some(both) = value("sidewalk:both") {
        sides = [Some(both); 2];
    }
    for (side, key) in sides.iter_mut().zip(["sidewalk:left", "sidewalk:right"]) {
        *side = value(key).or(*side);
    }
    sides
}

fn solves_road(kind: &str, tags: &Tags) -> bool {
    ROADS.contains(&kind) && tags.get("highway").is_none_or(|h| h != "via_ferrata")
}

/// The half-width of a waterway in metres, with no cap: the water solve also serves rivers wider than
/// the ground plan's widest way.
fn half_width(rules: &Waterway, tags: &Tags) -> f64 {
    water_width_m(tags, rules.width_m) / 2.0
}

/// The rules of a waterway: of its `waterway` value, else of its kind, `river` or `stream`.
fn waterway<'a>(kind: &str, tags: &Tags, options: &'a Options) -> &'a Waterway {
    let value = tags.get("waterway").filter(|w| options.waterways.contains_key(*w));
    &options.waterways[value.map_or(kind, String::as_str)]
}

/// A waterway of the road solver with no levels.
fn river(kind: &str, tags: &Tags, points: &[[f64; 2]], options: &Options) -> River {
    let rules = waterway(kind, tags, options);
    let (half, cover, lift) = (half_width(rules, tags), rules.cover_m, rules.cover_lift_max_m);
    // Water on a bridge, as an aqueduct, runs over the ways that cross it.
    let untagged_culvert = 2.0 * half <= rules.culvert_width_m && tags.get("bridge").is_none_or(|b| b == "no");
    River { points: points.to_vec(), levels: Vec::new(), half, cover, lift, untagged_culvert }
}

/// The culvert parts of `culverts` with the levels of their water. Parts that meet end to end are one
/// chain (`chains`). A chain up to `culvert_max_m` of its first part's kind long is a culvert: its water lies on
/// the straight line between the levels of the waterways of `rivers` at its two mouths, or at the level of the
/// one mouth that has one. A longer chain is a buried stream, and a culvert with neither level has none.
fn culvert_levels(culverts: &[(String, Tags, Vec<[f64; 2]>)], rivers: &[River], options: &Options) -> Vec<River> {
    let mut levels: HashMap<[u64; 2], f64> = HashMap::new();
    for river in rivers {
        for (point, &level) in river.points.iter().zip(&river.levels).filter(|(_, z)| z.is_finite()) {
            levels.entry(key(*point)).or_insert(level);
        }
    }
    let ends: Vec<[[f64; 2]; 2]> = culverts.iter().map(|(_, _, p)| [p[0], p[p.len() - 1]]).collect();
    let mut out = Vec::new();
    let stops: HashSet<[u64; 2]> = levels.keys().copied().collect();
    for chain in chains(&ends, &stops) {
        // The points of the chain in its order, and the parts with the place of their first point.
        let mut points: Vec<[f64; 2]> = Vec::new();
        let mut parts = Vec::new();
        for &(n, reversed) in &chain {
            let mut part = culverts[n].2.clone();
            if reversed {
                part.reverse();
            }
            parts.push((n, reversed, points.len().saturating_sub(1)));
            points.extend(part.into_iter().skip(usize::from(!points.is_empty())));
        }
        let at = |point: &[f64; 2]| levels.get(&key(*point)).copied();
        let (a, b) = match (at(&points[0]), at(&points[points.len() - 1])) {
            (Some(a), Some(b)) => (a, b),
            (Some(z), None) | (None, Some(z)) => (z, z),
            (None, None) => continue,
        };
        let mut along = vec![0.0];
        for pair in points.windows(2) {
            let step =
                (pair[1][0] - pair[0][0]).hypot(pair[1][1] - pair[0][1]) * metres((pair[0][1] + pair[1][1]) / 2.0);
            along.push(along[along.len() - 1] + step);
        }
        let total = along[along.len() - 1].max(1e-300);
        let (kind, tags, _) = &culverts[chain[0].0];
        if total > waterway(kind, tags, options).culvert_max_m {
            continue;
        }
        for (n, reversed, first) in parts {
            let (kind, tags, part) = &culverts[n];
            let mut z: Vec<f64> = along[first..first + part.len()].iter().map(|s| a + (b - a) * s / total).collect();
            if reversed {
                z.reverse();
            }
            out.push(River { levels: z, ..river(kind, tags, part, options) });
        }
    }
    out
}

/// The parts with these ends as chains of (part, reversed) that meet end to end. A chain stops where other
/// than two ends meet, and at a point of `stops`: where open water has a level. A loop with no such point is
/// one chain.
fn chains(ends: &[[[f64; 2]; 2]], stops: &HashSet<[u64; 2]>) -> Vec<Vec<(usize, bool)>> {
    let mut at: HashMap<[u64; 2], Vec<(usize, usize)>> = HashMap::new();
    for (n, pair) in ends.iter().enumerate() {
        for (e, point) in pair.iter().enumerate() {
            at.entry(key(*point)).or_default().push((n, e));
        }
    }
    let next = |n: usize, e: usize| {
        let point = key(ends[n][e]);
        let meeting = &at[&point];
        (meeting.len() == 2 && !stops.contains(&point))
            .then(|| meeting.iter().copied().find(|&(m, _)| m != n))
            .flatten()
    };
    let mut used = vec![false; ends.len()];
    let mut out = Vec::new();
    for first in 0..ends.len() {
        if used[first] {
            continue;
        }
        // Walk back to the start of the chain, then forward through it.
        let (mut head, mut seen) = ((first, 0), vec![first]);
        while let Some((m, e)) = next(head.0, head.1) {
            if seen.contains(&m) || used[m] {
                break;
            }
            seen.push(m);
            head = (m, 1 - e);
        }
        let mut chain = Vec::new();
        let mut piece = Some((head.0, head.1 == 1));
        while let Some((n, reversed)) = piece.filter(|p| !used[p.0]) {
            used[n] = true;
            chain.push((n, reversed));
            piece = next(n, usize::from(!reversed)).map(|(m, e)| (m, e == 1));
        }
        out.push(chain);
    }
    out
}

fn water_feature(name: &str, tags: &Tags, parts: Vec<Part>, options: &Options) -> water::Feature {
    let kind = if RIVERS.contains(&name) {
        Kind::River
    } else if LAKES.contains(&name) {
        Kind::Lake
    } else {
        Kind::Mark
    };
    let level = if tags.get("water").is_some_and(|w| w == "pond") {
        Level::Pond
    } else if tags.get("water").is_some_and(|w| w == "reservoir")
        || tags.get("landuse").is_some_and(|l| l == "reservoir")
    {
        Level::Reservoir
    } else {
        Level::Natural
    };
    let (half, bank, freeboard, underground, curve) = if kind == Kind::River {
        let rules = waterway(name, tags, options);
        let curve = water::Curve { turn_max_deg: rules.curve_turn_max_deg, off_max_m: rules.curve_off_max_m };
        (half_width(rules, tags), rules.bank_m, rules.freeboard_m, rules.underground_m, curve)
    } else {
        (0.0, 0.0, 0.0, f64::INFINITY, water::Curve::default())
    };
    water::Feature {
        kind,
        level,
        half,
        bank,
        freeboard,
        underground,
        curve,
        ele: tags.get("ele").and_then(|e| leading_number(e)).unwrap_or(f64::NAN),
        parts,
    }
}

fn layer(tags: &Tags) -> i64 {
    tags.get("layer").and_then(|l| l.trim().parse().ok()).unwrap_or(0)
}

/// A way of the road solver, with the facts of its tags. Its class's rank in the width rule is its row
/// of the class table: both keep the order of `solver_rows`.
fn road(kind: &str, tags: &Tags, parts: &[Part], options: &Options) -> roads::Feature {
    let tag = |key: &str| tags.get(key).map(String::as_str);
    let free = kind == "tunnel" || tag("bridge").is_some_and(|b| !GROUND.contains(&b));
    let layer = layer(tags);
    let widths = options.widths.way(kind, tags, false);
    let stones = kind == "path" && tag("ford") == Some("stepping_stones");
    let ford = !stones && (tag("ford").is_some_and(|f| f != "no") || tag("bridge") == Some("low_water_crossing"));
    roads::Feature {
        free,
        tunnel: kind == "tunnel",
        ford,
        stones,
        gallery: kind == "gallery",
        gallery_bed: None,
        layer,
        layered: tags.contains_key("layer"),
        indoor: !free && layer < 0 && tag("tunnel").is_none_or(|t| t == "no"),
        half: widths.half_m,
        outer: widths.outer_m(),
        sidewalks: sidewalks(kind, tags),
        rule: widths.rank,
        parts: parts.iter().map(|p| p.points.clone()).collect(),
    }
}

fn round(value: f64, digits: i32) -> f64 {
    let scale = 10f64.powi(digits);
    (value * scale).round_ties_even() / scale
}

fn road_metrics(m: &roads::Metrics) -> Map<String, Value> {
    let value = json!({
        "ways": m.ways, "variables": m.variables, "known": m.known, "approaches": m.approaches, "fords": m.fords,
        "culverts": m.culverts, "rounds": m.rounds, "rounds_capped": m.capped,
        "rounds_capped_step_m": m.capped_step_m.map(|v| round(v, 3)),
        "held": m.held, "clearances": m.clearances,
        "clearances_low_over_1cm": m.clearances_low_over_1cm, "passes": m.passes, "passes_low_over_1cm": m.passes_low_over_1cm,
        "grade_excess_m": round(m.grade_excess_m, 4), "grade_excess_at": m.grade_excess_at.map(|v| round(v, 5)),
        "grade_excess_over_1cm": m.grade_excess_over_1cm, "grounded": m.grounded,
        "bed_m": m.bed_m.round(), "beds_apart": m.beds_apart, "beside_apart": m.beside_apart,
        "residual_p99_m": round(m.residual_p99_m, 2),
        "refinements_unconverged": m.refinements_unconverged, "covers": m.covers, "covers_lifted": m.covers_lifted,
        "covers_untagged": m.covers_untagged, "covers_untagged_lifted": m.covers_untagged_lifted,
        "covers_capped": m.covers_capped, "covers_untagged_capped": m.covers_untagged_capped,
        "cover_lift_top_m": round(m.cover_lift_top_m, 2),
        "sidewalk_tagged_m": m.sidewalks.tagged_m.round(), "sidewalk_built_m": m.sidewalks.built_m.round(),
        "sidewalk_bend_m": m.sidewalks.bend_m.round(), "sidewalk_footprint_m": m.sidewalks.footprint_m.round(),
        "sidewalk_short_m": m.sidewalks.short_m.round(),
    });
    value.as_object().unwrap().clone()
}

/// The `landuse` of the smallest of the `areas` that holds the middle of the outer ring of a building, or
/// None. A point lies in an area when it lies inside an odd number of its rings.
fn landuse_of<'a>(areas: &'a [(Tags, Vec<Part>)]) -> impl Fn(&[Part]) -> Option<&'a str> + 'a {
    let boxes: Vec<[f64; 4]> = areas.iter().map(|(_, parts)| bounds(parts.iter().flat_map(|p| &p.points))).collect();
    let boxes = Boxes::new(&boxes);
    let sizes: Vec<f64> = areas.iter().map(|(_, parts)| area(parts)).collect();
    move |parts: &[Part]| {
        let ring = &parts[0].points;
        let (sx, sy) = ring.iter().fold((0.0, 0.0), |(x, y), p| (x + p[0], y + p[1]));
        let (x, y) = (sx / ring.len() as f64, sy / ring.len() as f64);
        let hits = boxes.overlapping([x, y, x, y]).into_iter().filter(|&k| {
            let rings: Vec<&[[f64; 2]]> = areas[k].1.iter().map(|p| p.points.as_slice()).collect();
            contains(&rings, [x, y])
        });
        let smallest = hits.fold(None, |best: Option<usize>, k| match best {
            Some(b) if sizes[b] <= sizes[k] => Some(b),
            _ => Some(k),
        });
        smallest.and_then(|k| areas[k].0.get("landuse").map(String::as_str))
    }
}

/// The area of the region in km².
fn area_km2([west, south, east, north]: [f64; 4]) -> f64 {
    EARTH_RADIUS_KM.powi(2) * (east - west).to_radians() * (north.to_radians().sin() - south.to_radians().sin())
}

/// Write the tiles to the archive at `output`; its bytes.
/// Write the archive, with the tags of the levels on the ways of each id.
fn write(placer: &Placer, levels: &HashMap<u32, Tags>, options: &Options, output: &Path) -> Result<u64, String> {
    let mut tiles: Vec<(u64, Vec<u8>)> = placer
        .tiles
        .tiles
        .iter()
        .map(|(&(z, x, y), tile)| (tile_id(z, x, y), pmtiles::gzip(&tile.bytes_with(&|id| levels.get(&id)))))
        .collect();
    if tiles.is_empty() {
        return Err("The region has no TrailView features".into());
    }
    tiles.sort_by_key(|t| t.0);
    let [west, south, east, north] = options.bounds;
    let e7 = |value: f64| (value * 1e7).round_ties_even() as i32;
    let header = Header {
        tile_type: 0,
        tile_compression: 2,
        bounds_e7: [e7(west), e7(south), e7(east), e7(north)],
        center_zoom: MAX_ZOOM,
        center_e7: [e7((west + east) / 2.0), e7((south + north) / 2.0)],
    };
    let metadata = json!({"features_format": FORMAT, "extent": EXTENT, "buffer_m": BUFFER_M,
                          "attribution": options.attribution, "bounds": options.bounds});
    pmtiles::write(output, &tiles, &header, &metadata.to_string())
}

/// Add the features that reach the low zooms to them, simplified at each zoom. The vertices that
/// other features share stay.
fn low_zooms(placer: &mut Placer, levels: &HashMap<u32, Tags>) {
    let low = std::mem::take(&mut placer.low);
    for mut feature in low {
        if let Some(depth) = feature.id.and_then(|id| levels.get(&id)).and_then(|tags| tags.get("deck")) {
            feature.tags.insert("deck".into(), depth.clone());
        }
        let anchors: Vec<Vec<usize>> = feature
            .parts
            .iter()
            .map(|p| (0..p.points.len()).filter(|&i| placer.shared[&key(p.points[i])] > 1).collect())
            .collect();
        for zoom in feature.min_zoom..MAX_ZOOM {
            let tolerance = TOLERANCE / ((1u64 << zoom) as f64 * EXTENT as f64);
            let parts = simplified(feature.geometry, &feature.parts, &anchors, tolerance);
            placer.tiles.add(zoom, &feature.kind, feature.geometry, &feature.tags, &parts, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(pairs: &[(&str, &str)]) -> Tags {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn a_streams_retained_sample_changes_the_drawn_room_but_not_the_solve() {
        let place = [0.53, 0.3218];
        let d = 10.0 / metres(place[1]);
        let stream = (vec![[0.53 - d, place[1]], place, [0.53 + d, place[1]]], vec![510.0, 509.0, 500.0]);
        let crossing = crossings::Crossing {
            place,
            upper: On::Way(0),
            lower: On::River(0),
            by: "bridge",
            asked: 2.0,
            deck: 1.0,
            rule: crossings::Rule::Met,
            solved: 5.0,
        };
        let (_, records) = crossings::report(&[crossing], |on| {
            let (osm, class, level, part) = match on {
                On::Way(_) => (
                    1,
                    "road",
                    "deck",
                    Part {
                        points: vec![[0.53, place[1] - d], [0.53, place[1] + d]],
                        z: Some(vec![510.0; 2]),
                        ..Part::default()
                    },
                ),
                On::River(_) => (2, "stream", "water", river_part(&stream)),
            };
            Side { osm, class, level, layer: 0, deck: None, line: Some(part) }
        });
        assert_eq!(records[0]["solved_m"], 5.0);
        assert_eq!(records[0]["drawn_m"], 1.0);
    }

    #[test]
    fn a_road_beside_a_deck_holds_its_piers_off_and_one_far_away_gets_no_polyline() {
        let y = 0.3218;
        let unit = 1.0 / metres(y);
        let line = |north: f64, east: f64| Part {
            points: vec![[0.25, y - north * unit], [0.25 + east * unit, y - north * unit]],
            ..Part::default()
        };
        let deck = line(0.0, 120.0);
        let (beside, far) = (line(3.5, 120.0), line(300.0, 120.0));
        let near = near(&[deck.points.as_slice()], [(3.0, &beside), (3.0, &far)].into_iter());
        assert_eq!(near.len(), 1);
        let none = Tags::new();
        let ways = [("road", &none, deck.points.as_slice(), &[510.0, 510.0][..])];
        let under = [(near[0].0, near[0].1.points.as_slice())];
        let flat = |_: f64, _: f64| 500.0;
        assert!(structures::bridges(&ways, &[], &[], &flat, &under).1.is_empty(), "the road takes the whole deck");
    }

    /// The options of the committed tables, with no kinds.
    pub(super) fn options() -> Options {
        let table = |text: &str| serde_json::from_str::<Value>(text).unwrap();
        let roads = crate::kinds::solver_rows(&table(include_str!("../../../data/trailview/roads.json")));
        let finishes = crate::kinds::finish_rows(&table(include_str!("../../../data/trailview/finishes.json")));
        let (class_names, classes) = crate::kinds::classes(&roads).unwrap();
        let waterways = table(include_str!("../../../data/trailview/waterways.json"));
        Options {
            kinds: Vec::new(),
            bounds: [0.0; 4],
            attribution: String::new(),
            classes,
            class_names,
            widths: crate::kinds::widths(&roads, &finishes).unwrap(),
            waterways: crate::kinds::waterways(&crate::kinds::waterway_rows(&waterways)).unwrap(),
            parts: obc_trailview_parts::Ladder::parse(&crate::kinds::part_rows(&table(include_str!(
                "../../../data/trailview/parts.json"
            ))))
            .unwrap(),
            sea: None,
            crossings: None,
        }
    }

    #[test]
    fn a_way_of_the_solver_takes_the_shared_widths_and_the_ground_and_ford_tags_of_the_graph() {
        let options = options();
        let of = |kind: &str, pairs: &[(&str, &str)]| road(kind, &tags(pairs), &[], &options);
        let boardwalk = of("path", &[("highway", "footway"), ("bridge", "boardwalk")]);
        assert!(!boardwalk.free && !boardwalk.ford);
        let low = of("road", &[("highway", "track"), ("bridge", "low_water_crossing")]);
        assert!(!low.free && low.ford);
        let stones = of("path", &[("highway", "path"), ("ford", "stepping_stones")]);
        assert!(stones.stones && !stones.ford);
        let track = of("road", &[("highway", "track"), ("ford", "stepping_stones")]);
        assert!(!track.stones && track.ford);
        let primary = of("main-road", &[("highway", "primary")]);
        assert_eq!((primary.half, primary.outer, options.class_names[primary.rule].as_str()), (4.0, 6.0, "primary"));
        assert_eq!(of("road", &[("highway", "residential"), ("width", "60")]).half, 15.0);
        assert!(of("road", &[("highway", "residential"), ("bridge", "yes")]).free);
    }

    #[test]
    fn a_culvert_of_three_ways_takes_its_levels_between_its_two_mouths() {
        let options = options();
        // A stream flows west to east: its culvert is three ways, the middle one drawn against the flow.
        let at = |east: f64| [0.5 + east / metres(0.3), 0.3];
        let stream = tags(&[("waterway", "stream"), ("tunnel", "culvert")]);
        let pipe = tags(&[("waterway", "stream"), ("tunnel", "yes")]);
        let part = |points: Vec<[f64; 2]>| ("stream".to_string(), stream.clone(), points);
        let culverts = [part(vec![at(0.0), at(10.0)]), part(vec![at(20.0), at(10.0)]), part(vec![at(20.0), at(30.0)])];
        let open = |points: Vec<[f64; 2]>, level: f64| River {
            levels: vec![level; 2],
            ..river("stream", &stream, &points, &options)
        };
        let rivers = [open(vec![at(-10.0), at(0.0)], 10.0), open(vec![at(30.0), at(40.0)], 7.0)];
        let solved = culvert_levels(&culverts, &rivers, &options);
        let levels: Vec<Vec<f64>> =
            solved.iter().map(|r| r.levels.iter().map(|z| (z * 100.0).round() / 100.0).collect()).collect();
        assert_eq!(levels, [vec![10.0, 9.0], vec![8.0, 9.0], vec![8.0, 7.0]]);
        // Twin pipes from P to Q, and two parts with a ditch that joins between them, take the levels at their
        // own ends.
        let twins = [part(vec![at(0.0), at(20.0)]), part(vec![at(0.0), at(20.0)])];
        let rivers = [open(vec![at(-10.0), at(0.0)], 10.0), open(vec![at(20.0), at(30.0)], 8.0)];
        let twin_levels: Vec<Vec<f64>> =
            culvert_levels(&twins, &rivers, &options).iter().map(|r| r.levels.clone()).collect();
        assert_eq!(twin_levels, [vec![10.0, 8.0], vec![10.0, 8.0]]);
        let rivers = [
            open(vec![at(-10.0), at(0.0)], 10.0),
            open(vec![[0.5 + 10.0 / metres(0.3), 0.3 - 10.0 / metres(0.3)], at(10.0)], 9.5),
            open(vec![at(20.0), at(30.0)], 8.0),
        ];
        let ditch = [part(vec![at(0.0), at(10.0)]), part(vec![at(10.0), at(20.0)])];
        let ditch_levels: Vec<Vec<f64>> =
            culvert_levels(&ditch, &rivers, &options).iter().map(|r| r.levels.clone()).collect();
        assert_eq!(ditch_levels, [vec![10.0, 9.5], vec![9.5, 8.0]]);
        // A `tunnel=yes` chain of 50 m is a culvert; one of 70 m is a buried stream, with no levels.
        for (length, culvert) in [(50.0, true), (70.0, false)] {
            let pipes = [
                ("stream".to_string(), pipe.clone(), vec![at(0.0), at(length / 2.0)]),
                ("stream".to_string(), pipe.clone(), vec![at(length / 2.0), at(length)]),
            ];
            let rivers = [open(vec![at(-10.0), at(0.0)], 10.0), open(vec![at(length), at(length + 10.0)], 7.0)];
            assert_eq!(culvert_levels(&pipes, &rivers, &options).len() == 2, culvert, "{length} m");
        }
    }

    #[test]
    fn bridge_walks_follow_both_banks_and_only_absorb_a_confirmed_sidewalk() {
        let mut opt = options();
        opt.kinds =
            crate::kinds::validate(&serde_json::from_str(include_str!("../../../data/trailview/kinds.json")).unwrap())
                .unwrap();
        let way = |a: f64, b: f64, y: f64, bridge: bool, walk: u8| {
            let path = y != 0.0;
            let kind = if path { "path" } else { "road" };
            let e = opt.kinds.iter().position(|k| k.kind == kind).unwrap();
            let mut t = if path {
                tags(&[("highway", "footway"), ("footway", "sidewalk")])
            } else {
                tags(&[("highway", "residential")])
            };
            if bridge {
                t.insert("bridge".into(), "yes".into());
            }
            let points = [a, b].map(|x| [0.5 + x / metres(0.3), 0.3 + y / metres(0.3)]).to_vec();
            let plan = vec![crate::Plan { walk, bank: 0.04, ..Default::default() }; 2];
            (
                e,
                t,
                vec![Part {
                    points,
                    plan: Some(plan),
                    z: Some(vec![if path { -0.68 } else { 0.0 }; 2]),
                    ..Default::default()
                }],
            )
        };
        let left = way(-5., 0., 0., false, 1);
        let right = way(15., 10., 0., false, 2);
        let mut split = [way(0., 5., 0., true, 0), way(10., 5., 0., true, 0), left.clone(), right.clone()];
        split[1].1.insert("layer".into(), "0".into());
        for (n, want) in [(3, [0, 0]), (4, [1, 2])] {
            let mut ways = split.clone();
            bridge_walks::apply(&mut ways[..n], &mut vec![0, 1], &opt);
            assert_eq!([0, 1].map(|i| ways[i].2[0].plan.as_ref().unwrap()[0].walk), want);
        }
        let mut crossing = [
            way(0., 10., 0., true, 0),
            way(10., 0., -2.7, true, 0),
            left,
            right,
            way(-5., 0., -2.7, false, 0),
            way(10., 15., -2.7, false, 0),
        ];
        crossing[2].2[0].plan.as_mut().unwrap()[0].walk = 0;
        crossing[0].1.insert("sidewalk".into(), "left".into());
        crossing[1].1.insert("layer".into(), "0".into());
        for independent in [
            "separate",
            "footbridge",
            "material",
            "bridge:material",
            "lower",
            "layer",
            "offset",
            "one end",
            "rival",
            "",
        ] {
            let mut ways = crossing.to_vec();
            let mut decks = vec![0, 1];
            match independent {
                "separate" => {
                    ways[0].1.insert("sidewalk".into(), "separate".into());
                }
                "footbridge" => {
                    ways[1].1.remove("footway");
                }
                "material" | "bridge:material" => {
                    ways[1].1.insert(independent.into(), "wood".into());
                    if independent == "bridge:material" {
                        ways[1].1.insert("surface".into(), "asphalt".into());
                    }
                }
                "lower" => ways[1].2[0].z = Some(vec![-1.2; 2]),
                "layer" => {
                    ways[1].1.insert("layer".into(), "1".into());
                }
                "offset" => {
                    for i in [1, 4, 5] {
                        for p in &mut ways[i].2[0].points {
                            p[1] -= 1.5 / metres(0.3);
                        }
                    }
                }
                "one end" => {
                    ways.pop();
                }
                "rival" => {
                    ways.push(ways[1].clone());
                    decks.push(6);
                }
                _ => {}
            }
            let original = ways.clone();
            bridge_walks::apply(&mut ways, &mut decks, &opt);
            assert_eq!(decks.len() == 1, independent.is_empty(), "{independent}");
            if independent.is_empty() {
                assert_eq!(ways[0].2[0].plan.as_ref().unwrap()[0].walk, 1);
                for (i, k) in [(4, 1), (5, 0)] {
                    let p = &ways[i].2[0];
                    assert!(p.plan.as_ref().unwrap()[k].landed);
                    assert_eq!(p.z.as_ref().unwrap()[k], 0.1);
                }
            } else {
                assert_eq!(ways, original);
            }
        }
    }

    #[test]
    fn the_sidewalk_tags_decide_each_side_and_a_road_that_is_not_paved_has_none() {
        let of = |pairs: &[(&str, &str)]| sidewalks("road", &tags(pairs));
        assert_eq!(of(&[("sidewalk", "separate")]), [Some(false); 2]);
        assert_eq!(of(&[("sidewalk", "both"), ("sidewalk:right", "no")]), [Some(true), Some(false)]);
        assert_eq!(of(&[("sidewalk:left", "yes")]), [Some(true), None]);
        assert_eq!(of(&[("sidewalk", "both"), ("surface", "gravel")]), [Some(false); 2]);
        assert_eq!(of(&[]), [None; 2]);
        let mut kept = tags(&[("highway", "residential"), ("sidewalk", "left"), ("sidewalk:left", "yes")]);
        decided(&mut kept);
        assert_eq!(kept, tags(&[("highway", "residential")]));
    }
}
