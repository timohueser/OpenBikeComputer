//! The planner product selects sources and assembles the steps for a region. The modules under
//! `planner/` declare the routing, search, terrain, climate, snow and TrailView steps. Their
//! transport grids feed the release index and catalog. `data/planner.toml` holds the options
//! shared by all regions.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use obc_bake::coverage::Coverage;
use obc_data::engine::{Client, Input, Layer, LayerFile, Reader, Run, Shape, Step};
use obc_data::prepared::Manifest;
use obc_data::product::{version, Addition, Inputs, Pointer, Product, Steps, Unplanned, Wanted};
use obc_data::regions::{geofabrik, Area, Regions};
use obc_data::release::{Output, Release};
use obc_data::sources::attribution;
use obc_data::store::Store;
use obc_dem::step::GLO30;
use obc_map_core::grid::CellId;
use serde::Deserialize;
use serde_json::json;

use crate::device::{invalid, text, TILE_LIST};
use crate::readers::{IOS, WEB_PLANNER};
use crate::region_sources::OSM;
use crate::{functions, python};

mod bake;
pub use bake::BAKES;
pub(crate) mod catalog;
mod climate;
#[cfg(test)]
mod fixtures;
mod grids;
mod relief;
mod routing;
mod search;
mod snow;
mod survey_dates;
mod terrain;
#[cfg(test)]
mod tests;
mod trailview;

pub use climate::PLANNER_CLIMATE;
pub use grids::PLANNER_INDEX;
pub use routing::{
    PLANNER_ROUTE_FACTS, PLANNER_ROUTING, PLANNER_ROUTING_COSTS, PLANNER_ROUTING_ROADS, PLANNER_ROUTING_SOURCE,
    PLANNER_ROUTING_WAYS, PLANNER_WAYS,
};
pub use search::{PLANNER_PLACES, PLANNER_SEARCH};
pub use snow::PLANNER_SNOW;
pub use terrain::PLANNER_TERRAIN;
pub use trailview::{
    PLANNER_TRAILVIEW_CANOPY, PLANNER_TRAILVIEW_COLOUR, PLANNER_TRAILVIEW_FEATURES, PLANNER_TRAILVIEW_GROUND,
    PLANNER_TRAILVIEW_RULES,
};

const BOUNDED_OSM: &str = "planner/osm/bounds";

/// The offline Protomaps map, with its fonts and sprites.
pub static PLANNER_BASEMAP: Layer = whole("planner/basemap", 1, &[&WEB_PLANNER, &IOS]);

const WORLDCOVER_GRID: &str = "esa-worldcover-grid";

const fn whole(name: &'static str, format: u32, readers: &'static [&'static Reader]) -> Layer {
    Layer { name, shape: Shape::Whole, format, revision: 1, readers, cache: false }
}

const BASEMAP_SOURCES: [&str; 7] = [
    "protomaps-basemaps",
    "natural-earth",
    "water-polygons",
    "land-polygons",
    "daylight-landcover",
    "qrank",
    "pgf-encoding",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    osm: Osm,
    routing: Routing,
    climate: Climate,
    snow: Snow,
    trailview: TrailView,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrailView {
    colour_year: u16,
    colour: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Climate {
    first_year: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Snow {
    seasons: [u16; 2],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Osm {
    margin_m: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Routing {
    profiles: Vec<String>,
    cell_sizes: Vec<u32>,
    download_level: u8,
}

fn config() -> Result<Config, String> {
    toml::from_str(include_str!("../../../data/planner.toml")).map_err(|e| format!("data/planner.toml: {e}"))
}

/// `snow.seasons` of `data/planner.toml`: the first and the last season of the snow layer.
pub fn snow_seasons() -> Result<[u16; 2], String> {
    Ok(config()?.snow.seasons)
}

/// `climate.first_year` of `data/planner.toml`: the first of the ten years that the climate layer reads.
pub fn climate_first_year() -> Result<u16, String> {
    Ok(config()?.climate.first_year)
}

/// `trailview.colour_year` of `data/planner.toml`: the year of the satellite colour.
pub fn colour_year() -> Result<u16, String> {
    Ok(config()?.trailview.colour_year)
}

pub struct Planner;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Goal {
    Release,
    Routing,
    TrailView,
}

const REQUIRED_PARTS: [&str; 3] = ["map", "routing", "search"];

impl Product for Planner {
    // All other reads follow the release, including bounded OSM for navigation and
    // search, the terrain grid for TrailView, and the reference heights for routing.
    fn refreshes(&self) -> &'static [obc_data::product::Refresh] {
        use crate::region_sources::MERGED;
        use obc_data::product::Refresh;
        static RULES: &[Refresh] = &[
            Refresh { name: "terrain", input: MERGED, layers: &[PLANNER_TERRAIN.name] },
            Refresh {
                name: "trailview",
                input: MERGED,
                layers: &[PLANNER_TRAILVIEW_FEATURES.name, PLANNER_TRAILVIEW_GROUND.name],
            },
        ];
        RULES
    }

    fn name(&self) -> &'static str {
        "planner"
    }

    fn status_steps(&self, root: &Path, inputs: &Inputs, regions: &Regions, store: &Store) -> Result<Steps, Unplanned> {
        self.steps_with_tool(root, inputs, regions, store, Ok(()))
    }

    fn pointer(&self) -> Pointer {
        Pointer { key: "planner/catalog.json", step: catalog::STEP, path: "catalog.json" }
    }

    /// The sources of the step table of `specs/obc-data-products.md`, and the ground sources that are
    /// fetched: `osm-planet` of the ground chain is `planner/osm`.
    fn reads(&self, root: &Path) -> Vec<String> {
        let mut reads: Vec<String> = [
            "geofabrik-extracts",
            "geofabrik-poly",
            "geofabrik-index",
            "protomaps-basemaps",
            "natural-earth",
            "water-polygons",
            "land-polygons",
            "daylight-landcover",
            "qrank",
            "pgf-encoding",
            "terrain",
            GLO30,
            TILE_LIST,
            "protomaps-assets",
            "tangrams-icons",
            "query-model",
            "nominatim-country-data",
            "wiki",
            "climate",
            crate::snow_reference::ID,
            "esa-worldcover",
            WORLDCOVER_GRID,
            crate::forest_reference::ID,
        ]
        .map(str::to_string)
        .into();
        let ground = obc_data::ground::Ground::load(root).map(|ground| {
            let chains = ground.material.sources.into_iter().chain(ground.lithology.sources);
            chains.map(|step| step.source).filter(|id| id != "osm-planet").collect::<Vec<_>>()
        });
        for id in ground.unwrap_or_default() {
            if !reads.contains(&id) {
                reads.push(id);
            }
        }
        reads.extend(routing::route_sources(root).into_iter().flatten().map(|source| source.id));
        reads
    }

    fn named(&self, outputs: &[Output]) -> Result<Vec<Vec<(String, LayerFile)>>, String> {
        let folders = catalog::folders(outputs.iter().map(|output| (output.step.as_str(), output.files.as_slice())))?;
        Ok(folders.into_values().collect())
    }

    fn verify(&self, root: &Path, previous: Option<&Release>, release: &Release, store: &Store) -> Result<(), String> {
        catalog::verify(root, previous, release, store)
    }

    fn additions(&self) -> &'static [Addition] {
        const ADDITIONS: &[Addition] = &[
            Addition {
                parts: &["trailview-features", "trailview-rules", "trailview-ground", "trailview-colour"],
                source: Some("colour"),
                ..Addition::single("trailview")
            },
            Addition {
                requires: Some((
                    "trailview",
                    "Forest needs all of TrailView. Complete TrailView or remove forest first.",
                )),
                source: Some("forest"),
                model_prefix: Some("canopy-"),
                ..Addition::single("trailview-canopy")
            },
            Addition { source: Some("snow"), ..Addition::single("snow") },
            Addition { source: Some("climate"), ..Addition::single("climate") },
            Addition::single("route-facts"),
            Addition::single("route-sources"),
        ];
        ADDITIONS
    }

    fn required(&self) -> &'static [&'static str] {
        &REQUIRED_PARTS
    }

    fn steps(&self, root: &Path, inputs: &Inputs, regions: &Regions, store: &Store) -> Result<Steps, Unplanned> {
        let osmium = obc_osm::ShardRunner::check(&obc_osm::OsmiumRunner::default());
        self.steps_with_tool(root, inputs, regions, store, osmium)
    }
}

impl Planner {
    /// Its steps. `osmium` says whether Osmium runs here: more than one source area, a box and the
    /// TrailView features need it.
    pub fn steps_with_tool(
        &self,
        root: &Path,
        inputs: &Inputs,
        regions: &Regions,
        store: &Store,
        osmium: Result<(), String>,
    ) -> Result<Steps, Unplanned> {
        Self::build(root, inputs, regions, store, osmium, Goal::Release)
    }

    fn build(
        root: &Path,
        inputs: &Inputs,
        regions: &Regions,
        store: &Store,
        osmium: Result<(), String>,
        goal: Goal,
    ) -> Result<Steps, Unplanned> {
        let config = config().map_err(Unplanned::Failed)?;
        let id = &inputs.settings.region;
        let region = regions.get(id).ok_or_else(|| Unplanned::Failed(format!("no region `{id}`")))?;
        // A region without a time zone, such as a box, gives the times of the search in UTC.
        let time_zone = region.time_zone.as_deref().unwrap_or("UTC");
        let on = |layer: &str| inputs.settings.layers.iter().any(|name| name == layer);
        let mut wanted = Vec::new();
        let glo30 = version(inputs, store, GLO30, &[]).map_err(Unplanned::Failed)?.map_err(|fetch| wanted.push(fetch));
        let selection = crate::region_sources::resolve(inputs, regions, store, &mut wanted)?;
        let tile_list = text(inputs, store, TILE_LIST, &[], &mut wanted)?;
        let (Some(selection), Some(tile_list), Ok(glo30)) = (selection, tile_list, glo30) else {
            return Err(Unplanned::NeedsFetch(wanted));
        };
        let land: HashSet<&str> = tile_list.lines().map(str::trim).collect();
        let requested = Coverage::union(&selection.outlines.iter().collect::<Vec<_>>())
            .ok_or_else(|| Unplanned::Failed("cannot union planner region coverage".into()))?;
        let (west, south, east, north) = requested.bbox();
        let bounds = [west, south, east, north].map(|udeg| udeg as f64 / 1e6);
        let areas = reach(&selection.outlines, bounds, config.osm.margin_m);
        let mut steps = crate::region_sources::chain(&selection, &osmium)?;
        let terrain_areas: Vec<_> = areas.iter().map(|area| terrain::zoom_10_neighbourhood(*area)).collect();
        let reference = terrain::reference(inputs, store, &terrain_areas, &mut wanted)?;
        let heights = |areas: &[[f64; 4]]| terrain::tiles(areas, &land, &glo30);
        let coverage = terrain::zoom_10_neighbourhood(bounds);
        let terrain = || terrain::step(coverage, &terrain_areas, heights(&terrain_areas), reference.as_ref());

        if goal == Goal::TrailView {
            osmium.map_err(Unplanned::Invalid)?;
            let sea = snapshot(inputs, store, "water-polygons", Vec::new(), &mut wanted)?;
            let preview = |part: &str| {
                matches!(part, "trailview-rules" | "trailview-ground" | "trailview-colour")
                    || (part == "trailview-canopy" && on("canopy"))
            };
            let mut layers =
                trailview::layers(root, inputs, store, &preview, (bounds, &requested), &config.trailview, &mut wanted)?;
            if on("snow") {
                layers.extend(snow::steps(inputs, store, (bounds, &requested), config.snow.seasons, &mut wanted)?);
            }
            if !wanted.is_empty() {
                return Err(Unplanned::NeedsFetch(wanted));
            }
            let terrain = terrain();
            let grid = grids::map_grid(&terrain, "terrain", None, bounds);
            steps.extend(reference);
            steps.extend([terrain, grid, trailview::features(bounds, sea)?]);
            steps.extend(layers.into_iter().filter(|s| !s.name.ends_with("/grid")));
            return Ok(steps.into());
        }
        // The TrailView steps read `planner/osm`: they look past the bounds. A region without a box
        // is its whole extracts, so it passes them on as they are.
        let leaves = regions.leaves(id).map_err(Unplanned::Failed)?;
        let boxed =
            leaves.iter().any(|leaf| regions.get(leaf).is_some_and(|leaf| matches!(leaf.area, Area::Box { .. })));
        let (run, options) = match boxed {
            true => {
                osmium.clone().map_err(Unplanned::Invalid)?;
                let polygon = boxes_polygon(&selection.outlines, config.osm.margin_m).map_err(Unplanned::Failed)?;
                (&functions::CUT, json!({ "polygon": polygon }))
            }
            false => (&obc_data::engine::PASS, json!({"path": "osm.pbf"})),
        };
        let cut = Step {
            layer: &OSM,
            name: BOUNDED_OSM.into(),
            inputs: vec![Input::step(crate::region_sources::MERGED)],
            options,
            outputs: vec!["osm.pbf".into()],
            run: Run::Rust(run),
            client: Client::None,
        };
        // The last part of the id: the old planner names its files after it.
        let name = region.id.rsplit('/').next();
        routing::validate(&config.routing, id)?;
        let reference_name = reference.as_ref().map(|step| step.name.clone());
        let road_heights = || heights(&areas).into_iter().chain(reference_name.as_deref().map(Input::step)).collect();
        if goal == Goal::Routing {
            if !wanted.is_empty() {
                return Err(Unplanned::NeedsFetch(wanted));
            }
            steps.extend(reference);
            steps.push(cut);
            steps.extend(routing::steps(&config.routing, name, bounds, &areas, road_heights(), None));
            return Ok(steps.into());
        }
        let terrain = terrain::split(terrain(), coverage, &terrain_areas, reference.as_ref());
        let origins = catalog::publication(root).map_err(Unplanned::Failed)?;
        let assets = vec![
            snapshot(inputs, store, "protomaps-assets", Vec::new(), &mut wanted)?,
            snapshot(inputs, store, "tangrams-icons", Vec::new(), &mut wanted)?,
        ];
        let model = snapshot(inputs, store, "query-model", Vec::new(), &mut wanted)?;
        let country_data = snapshot(inputs, store, "nominatim-country-data", Vec::new(), &mut wanted)?;
        let countries = match &region.countries[..] {
            [] => {
                let Some(body) = text(inputs, store, crate::device::catalog::INDEX, &[], &mut wanted)? else {
                    return Err(Unplanned::NeedsFetch(wanted));
                };
                let index = geofabrik::parse(body.as_bytes()).map_err(Unplanned::Failed)?;
                let mut countries: Vec<String> = selection
                    .sources
                    .iter()
                    .filter_map(|source| index.get(&source.id))
                    .flat_map(|area| area.countries.clone())
                    .collect();
                countries.sort();
                countries.dedup();
                countries
            }
            countries => countries.to_vec(),
        };
        if countries.is_empty() {
            return Err(invalid(format!("the Geofabrik areas of region `{id}` name no country, which search needs")));
        }
        let mut reads = vec![Input::step(cut.name.clone())];
        for source in BASEMAP_SOURCES {
            let mut input = snapshot(inputs, store, source, Vec::new(), &mut wanted)?;
            if let Input::Snapshot { files, .. } = &mut input {
                if source == "protomaps-basemaps" {
                    *files = vec![obc_data::fetch::basemap_jar()];
                }
            }
            reads.push(input);
        }
        let credit = ["osm-planet", "natural-earth", "daylight-landcover"].map(attribution).join("; ");
        let basemap = python(
            &PLANNER_BASEMAP,
            PLANNER_BASEMAP.name,
            reads,
            json!({"areas": areas, "attribution": credit}),
            ("tools.planner_basemap", None),
            &["basemap.pmtiles"],
        );

        // The part `route-sources` adds the routes of the second sources to the catalog.
        let route_sources = match on("route-sources") {
            true => routing::route_source_step(root, inputs, store, (countries.as_slice(), bounds), &mut wanted)?,
            false => None,
        };
        let routing = routing::steps(&config.routing, name, bounds, &areas, road_heights(), route_sources.as_ref());
        let assets =
            python(&PLANNER_BASEMAP, "planner/assets", assets, json!({}), ("tools.planner_assets", None), &["assets"]);
        let content = crate::device::content_declarations(inputs, store, &selection)?;
        let search = search::steps(model, country_data, &content, name, bounds, &countries, time_zone);
        steps.extend(content.steps);
        steps.extend(reference);
        steps.extend(route_sources);
        steps.push(cut);
        steps.extend(terrain);
        steps.extend(routing);
        steps.push(routing::overlays());
        steps.push(assets);
        steps.extend(search);
        steps.push(basemap);
        if on("climate") {
            steps.extend(climate::step(inputs, store, (bounds, &requested), config.climate.first_year, &mut wanted)?);
        }
        if on("snow") {
            steps.extend(snow::steps(inputs, store, (bounds, &requested), config.snow.seasons, &mut wanted)?);
        }
        let sea = if on("trailview-features") {
            osmium.map_err(Unplanned::Invalid)?;
            Some(snapshot(inputs, store, "water-polygons", Vec::new(), &mut wanted)?)
        } else {
            None
        };
        let layers = trailview::layers(root, inputs, store, &on, (bounds, &requested), &config.trailview, &mut wanted)?;
        // The listing repeats after each fetch round. Build the stamp bundle only for the final list.
        if !wanted.is_empty() {
            return Err(Unplanned::NeedsFetch(wanted));
        }
        if let Some(sea) = sea {
            steps.extend([trailview::features(bounds, sea)?, trailview::stamps(root, bounds)?]);
        }
        steps.extend(layers);
        if on("route-facts") {
            let listed =
                ["planner/trailview-canopy", "planner/snow"].map(|name| steps.iter().any(|step| step.name == name));
            routing::walks(&mut steps, road_heights(), listed[0]);
            steps.extend(routing::route_facts(bounds, &areas, road_heights(), listed));
        }
        steps.extend(routing::ways(bounds));
        grids::finish(&mut steps, region, name, bounds, &areas, origins);
        let mut listed: Steps = steps.into();
        listed.blocked.extend(content.blocked);
        listed.block_dependents();
        Ok(listed)
    }
}

fn layer_files(name: &str, files: &[&str]) -> Input {
    Input::Step { name: name.into(), files: files.iter().map(|file| (*file).into()).collect() }
}

/// The input of the fetch of `source` with `params`, at its version. While the store lacks that
/// fetch, `wanted` names it, and the input has no version: the step list is not used then.
fn snapshot(
    inputs: &Inputs,
    store: &Store,
    source: &str,
    params: Vec<(String, String)>,
    wanted: &mut Vec<Wanted>,
) -> Result<Input, Unplanned> {
    let version = version(inputs, store, source, &params).map_err(Unplanned::Failed)?.unwrap_or_else(|fetch| {
        wanted.push(fetch);
        String::new()
    });
    Ok(Input::Snapshot { source: source.into(), version, params, files: Vec::new() })
}

/// The files among `needed` of the version of the prepared source `id` that the target reads, with
/// that version. None while the store lacks its manifest; then `wanted` has its fetch. A version of
/// another format than `format`, or one whose `covered` paths lack one of `needed`, refuses.
fn prepared(
    inputs: &Inputs,
    store: &Store,
    (id, format): (&str, u32),
    needed: &BTreeSet<String>,
    covered: impl Fn(&Manifest) -> Result<BTreeSet<String>, Unplanned>,
    wanted: &mut Vec<Wanted>,
) -> Result<Option<(String, Vec<String>)>, Unplanned> {
    let pinned = match version(inputs, store, id, &[]).map_err(Unplanned::Failed)? {
        Ok(pinned) => pinned,
        Err(fetch) => {
            wanted.push(fetch);
            return Ok(None);
        }
    };
    let Some(manifest) = crate::device::manifest(store, id, &pinned, wanted)? else { return Ok(None) };
    let fix = || {
        let region = &inputs.settings.region;
        let regions = inputs.settings.regions().ok();
        let area = match regions.as_ref().and_then(|r| r.get(region)).map(|r| &r.area) {
            Some(Area::Box { bbox }) => format!("--box {},{},{},{}", bbox.west, bbox.south, bbox.east, bbox.north),
            Some(Area::Geofabrik { areas }) if region == "areas" => format!("--region {}", areas.join(",")),
            _ => format!("--region {region}"),
        };
        format!("Fix: obc data source prepare {id} {area} --dry-run")
    };
    if manifest.format != format {
        let held = manifest.format;
        return Err(invalid(format!("{id}@{} is of format {held}, not {format}. {}", manifest.version, fix())));
    }
    if !needed.is_subset(&covered(&manifest)?) {
        let region = &inputs.settings.region;
        return Err(invalid(format!(
            "{id}@{} does not cover all of the region `{region}`. {}",
            fix(),
            manifest.version
        )));
    }
    let files = manifest.files.into_iter().map(|file| file.path).filter(|path| needed.contains(path)).collect();
    Ok(Some((pinned, files)))
}

/// The cells of [`reach`]: 2^18 µdeg, about 29 km of latitude. Chosen: the ground of a release
/// reaches at most a cell and the margin past its outlines, and a continent is a few thousand
/// cells.
const REACH_LOG2: u32 = 18;

/// The ground of the release in `bounds`: the cells of its `outlines` as boxes, each grown by
/// `margin_m` and cut to `bounds`. Outlines far apart give boxes far apart, and the ground between
/// them is in none. An outline across the antimeridian is split there, as a `.poly` has no
/// longitude past ±180°, so its halves are far apart too.
fn reach(outlines: &[Coverage], bounds: [f64; 4], margin_m: f64) -> Vec<[f64; 4]> {
    let cells: BTreeSet<CellId> = outlines.iter().flat_map(|outline| outline.cells(REACH_LOG2)).collect();
    // The runs of each row, west to east, as (row, first column, last column).
    let mut runs: Vec<(i64, i64, i64)> = Vec::new();
    for cell in cells {
        match runs.last_mut() {
            Some((i, _, last)) if *i == cell.i && *last + 1 == cell.j => *last = cell.j,
            _ => runs.push((cell.i, cell.j, cell.j)),
        }
    }
    // A run of the same columns as the run of the row below joins its box.
    runs.sort_by_key(|&(i, first, last)| (first, last, i));
    let mut boxes: Vec<[i64; 4]> = Vec::new();
    for (i, first, last) in runs {
        match boxes.last_mut() {
            Some([_, top, west, east]) if *west == first && *east == last && *top + 1 == i => *top = i,
            _ => boxes.push([i, i, first, last]),
        }
    }
    let corner = |i, j| CellId { log2: REACH_LOG2, i, j }.square();
    let boxes = boxes.into_iter().map(|[bottom, top, west, east]| {
        let ((w, s, ..), (.., e, n)) = (corner(bottom, west), corner(top, east));
        // The cells of the poles reach past ±90°, where the margin of a longitude has no meaning.
        let area = [w as f64 / 1e6, (s as f64 / 1e6).max(-90.), e as f64 / 1e6, (n as f64 / 1e6).min(90.)];
        // Outward to µdeg: the boxes go into the catalogue pointer that each page load reads.
        let [w, s, e, n] = around(area, margin_m).map(|degrees| degrees * 1e6);
        let [w, s, e, n] = [w.floor(), s.floor(), e.ceil(), n.ceil()].map(|udeg| udeg / 1e6);
        [w.max(bounds[0]), s.max(bounds[1]), e.min(bounds[2]), n.min(bounds[3])]
    });
    boxes.filter(|[w, s, e, n]| w < e && s < n).collect()
}

/// The OSM cut of a region with a box: the box of each of its `outlines`, grown by `margin_m`, as
/// one GeoJSON multipolygon.
fn boxes_polygon(outlines: &[Coverage], margin_m: f64) -> Result<serde_json::Value, String> {
    let boxes = outlines.iter().map(|outline| {
        let (w, s, e, n) = outline.bbox();
        let [west, south, east, north] = around([w, s, e, n].map(|udeg| udeg as f64 / 1e6), margin_m);
        let bbox = obc_data::regions::Bbox { west, south, east, north };
        Coverage::parse_poly(&crate::device::box_poly(&bbox))
    });
    let boxes = boxes.collect::<Result<Vec<_>, _>>()?;
    let union = Coverage::union(&boxes.iter().collect::<Vec<_>>()).ok_or("cannot union the boxes of the region")?;
    serde_json::from_str(&union.geojson()).map_err(|e| e.to_string())
}

/// `bounds` and at least `margin_m` metres around them, within ±180° and ±90°: Osmium makes a box
/// with a corner outside them a point, without an error.
fn around([west, south, east, north]: [f64; 4], margin_m: f64) -> [f64; 4] {
    let latitude = margin_m / 110_000.0;
    let longitude = latitude / south.abs().max(north.abs()).to_radians().cos();
    [
        (west - longitude).max(-180.),
        (south - latitude).max(-90.),
        (east + longitude).min(180.),
        (north + latitude).min(90.),
    ]
}
