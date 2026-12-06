//! The planner. Its layers cover the region of the settings: `planner/osm` is the OSM of the
//! region, `planner/osm/bounds` its cut to the bounds and a margin, `planner/basemap` the offline
//! Protomaps map, `planner/terrain` the terrain of the maps, `planner/routing` the routing package
//! with its grid, and `planner/search/dump` the search records of the OSM. `planner/overlays`,
//! `planner/ways`, `planner/assets`, `planner/model`, `planner/places`, the other `planner/search/*` layers and
//! the optional layers `planner/climate`, `planner/snow` and `planner/trailview-*`
//! are Python steps.
//! Each map producer is intermediate. Its `/grid` step partitions and packs the client tiles.
//! The release document, the public files and the grid indexes are the files that a client finds
//! by name; `planner/catalog` points at them. `data/planner.toml` holds the options that are the
//! same for each region.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use obc_bake::coverage::Coverage;
use obc_data::engine::{snapshot_files, Client, Input, Layer, LayerFile, Reader, Run, Shape, Step};
use obc_data::ground::GroundSource;
use obc_data::prepared::Manifest;
use obc_data::product::{version, Inputs, Pointer, Product, Steps, Unplanned, Wanted};
use obc_data::regions::{geofabrik, Area, Regions};
use obc_data::release::{Output, Release};
use obc_data::settings::Settings;
use obc_data::sources::{attribution, embedded};
use obc_data::store::Store;
use obc_dem::reference::TILE_LOG2;
use obc_dem::step::GLO30;
use obc_map_core::grid::CellId;
use planner_router_build::grid::{mercator, tile_bounds};
use planner_router_build::step;
use serde::Deserialize;
use serde_json::json;

use crate::device::{invalid, text, Models, TILE_LIST};
use crate::readers::{self, DOWNLOADS_SERVICE, IOS, IOS_OFFLINE_ROUTER, ROUTER_SERVICE, SEARCH_SERVICE, WEB_PLANNER};
use crate::region_sources::OSM;
use crate::{functions, python};

/// The OSM extracts whose coastlines and summits shape the terrain. Its policy is `manual`, so a
/// newer extract of `geofabrik-extracts` does not bake the terrain again.
const TERRAIN_OSM: &str = "terrain-osm";
/// The offline Protomaps map, with its fonts and sprites.
pub static PLANNER_BASEMAP: Layer = whole("planner/basemap", 1, &[&WEB_PLANNER, &IOS]);
/// The terrain of the maps and of TrailView: its format is that of the terrain tiles of
/// `specs/planner-release.md`.
pub static PLANNER_TERRAIN: Layer =
    Layer { revision: 5, ..whole("planner/terrain", 2, &[&WEB_PLANNER, &readers::PLANNER_TRAILVIEW_FEATURES]) };
/// The work layers of the routing bake, each of the step of its name: the source, the roads and the
/// costs of `planner_router_build::step`. A change of their bytes changes their format (`work`), a
/// change of their content their revision: of the import rules the source, of the split, the order
/// or the terrain the roads, of the cost code the costs.
pub static PLANNER_ROUTING_SOURCE: Layer = Layer { revision: 2, ..work(step::SOURCE) };
pub static PLANNER_ROUTING_ROADS: Layer = work(step::ROADS);
pub static PLANNER_ROUTING_COSTS: Layer = Layer { revision: 4, ..work(step::COSTS) };
/// `ways.sqlite` holds no router types: its format is its `user_version`.
pub static PLANNER_ROUTING_WAYS: Layer = Layer { format: 1, ..work(step::WAYS) };
/// The routing package, its grid and the route network overlays.
pub static PLANNER_ROUTING: Layer = Layer {
    revision: 37,
    ..whole("planner/routing", planner_router::cells::FORMAT, &[&ROUTER_SERVICE, &IOS_OFFLINE_ROUTER])
};
/// The facts of the catalog routes for the search of the Explore page, `specs/route-catalog.md`,
/// section "Facts files". Its format is `FORMAT` of `planner_router_build::facts`.
pub static PLANNER_ROUTE_FACTS: Layer = whole(step::FACTS, planner_router_build::facts::FORMAT, &[&WEB_PLANNER]);
/// The search databases and the query model. Its format is the search schema of
/// `specs/planner-release.md`.
pub static PLANNER_SEARCH: Layer = Layer { revision: 4, ..whole("planner/search", 7, &[&SEARCH_SERVICE, &IOS]) };
/// The rider places of the search.
pub static PLANNER_PLACES: Layer = Layer { revision: 2, ..whole("planner/places", 1, &[&WEB_PLANNER]) };
/// The steepness and the trail grades of the ways. Its format is `ways_format` of
/// `specs/planner-release.md`.
pub static PLANNER_WAYS: Layer = whole("planner/ways", 1, &[&WEB_PLANNER]);
pub static PLANNER_CLIMATE: Layer = whole("planner/climate", 1, &[&WEB_PLANNER]);
/// The snow archives of `specs/planner-snow-tiles.md`.
pub static PLANNER_SNOW: Layer = whole("planner/snow", 2, &[&WEB_PLANNER]);
/// Its format is `features_format` of `specs/trailview-features.md`. Its step `planner/trailview-stamps`
/// holds what the stamp worker makes of the tiles; `stamp_version` of `specs/trailview-tiles.md` says
/// which stamp code made it.
pub static PLANNER_TRAILVIEW_FEATURES: Layer =
    Layer { revision: 51, ..whole("planner/trailview-features", 5, &[&WEB_PLANNER]) };
/// The TrailView ruleset, `rules.json` of `specs/trailview-tiles.md`. Its format is `format` of
/// `rules.json`, `FORMAT` of `tools/trailview/rules.py`.
pub static PLANNER_TRAILVIEW_RULES: Layer =
    whole("planner/trailview-rules", 3, &[&WEB_PLANNER, &readers::PLANNER_TRAILVIEW_GROUND]);
/// The TrailView ground tiles: the material, the lithology and the region in one tile. Its format is
/// `trailview_format` of the ground archive in `specs/trailview-tiles.md`.
pub static PLANNER_TRAILVIEW_GROUND: Layer =
    Layer { revision: 3, ..whole("planner/trailview-ground", 3, &[&WEB_PLANNER]) };
/// The TrailView colour tiles. Its format is `trailview_format` of a colour archive in
/// `specs/trailview-tiles.md`.
pub static PLANNER_TRAILVIEW_COLOUR: Layer = whole("planner/trailview-colour", 2, &[&WEB_PLANNER]);
/// Its format is `canopy_format` of `specs/trailview-tiles.md`.
pub static PLANNER_TRAILVIEW_CANOPY: Layer = whole("planner/trailview-canopy", 1, &[&WEB_PLANNER]);
/// The offline catalog with its cell files, the release document, the joined fonts of every planner
/// layer and the pointer. Its format is that of the offline files and of `search/<region>.grid.json`,
/// which the downloads and search services check: a change of either file format changes it, and
/// `INDEX_FORMAT` of `tools/planner_runtime.py` and `GRID` of `planner/search/installation.mjs`.
pub static PLANNER_INDEX: Layer =
    Layer { revision: 3, ..whole("planner/index", 5, &[&WEB_PLANNER, &IOS, &SEARCH_SERVICE, &DOWNLOADS_SERVICE]) };

const WORLDCOVER_GRID: &str = "esa-worldcover-grid";

const fn whole(name: &'static str, format: u32, readers: &'static [&'static Reader]) -> Layer {
    Layer { name, shape: Shape::Whole, format, revision: 1, readers, cache: false }
}

/// The files of a work layer hold router types: the closure sets, `Point` and the postcard
/// `CostBasis` of the dictionary. Its format only grows, and it does not follow the router
/// `FORMAT`: raise it by hand when the files of a work layer change. The three work layers share
/// this format, so a change of the files of one bakes all three again.
const fn work(name: &'static str) -> Layer {
    Layer { name, shape: Shape::Whole, format: 13, revision: 1, readers: &[], cache: true }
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

pub(crate) mod catalog;
mod survey_dates;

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

const REQUIRED_PARTS: [&str; 3] = ["map", "routing", "search"];

impl Product for Planner {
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
            "terrain-osm",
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
        reads.extend(route_sources(root).into_iter().flatten().map(|source| source.id));
        reads
    }

    fn named(&self, outputs: &[Output]) -> Result<Vec<(String, LayerFile)>, String> {
        catalog::named(outputs.iter().map(|output| (output.step.as_str(), output.files.as_slice())))
    }

    fn verify(&self, root: &Path, previous: Option<&Release>, release: &Release, store: &Store) -> Result<(), String> {
        catalog::verify(root, previous, release, store)
    }

    fn optional(&self) -> &'static [&'static str] {
        &[
            "map",
            "routing",
            "route-facts",
            "route-sources",
            "search",
            "climate",
            "snow",
            "trailview-features",
            "trailview-rules",
            "trailview-ground",
            "trailview-colour",
            "trailview-canopy",
        ]
    }

    /// The planner bakes while one of its parts is on.
    fn on(&self, settings: &Settings) -> bool {
        settings.layers.iter().any(|layer| self.optional().contains(&layer.as_str()))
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
        let missing = self.missing_parts(&inputs.settings);
        if !missing.is_empty() {
            return Err(invalid(format!(
                "This target lacks {}. Use `--add` to switch on the missing parts.",
                missing.join(", ")
            )));
        }
        let config = config().map_err(Unplanned::Failed)?;
        let origins = catalog::publication(root).map_err(Unplanned::Failed)?;
        let id = &inputs.settings.region;
        let region = regions.get(id).ok_or_else(|| Unplanned::Failed(format!("no region `{id}`")))?;
        // A region without a time zone, such as a box, gives the times of the search in UTC.
        let time_zone = region.time_zone.as_deref().unwrap_or("UTC");
        let on = |layer: &str| inputs.settings.layers.iter().any(|name| name == layer);
        let mut wanted = Vec::new();
        let glo30 = version(inputs, store, GLO30, &[]).map_err(Unplanned::Failed)?.map_err(|fetch| wanted.push(fetch));
        let selection = crate::region_sources::resolve(inputs, regions, store, &mut wanted)?;
        let tile_list = text(inputs, store, TILE_LIST, &[], &mut wanted)?;
        let assets = vec![
            snapshot(inputs, store, "protomaps-assets", Vec::new(), &mut wanted)?,
            snapshot(inputs, store, "tangrams-icons", Vec::new(), &mut wanted)?,
        ];
        let model = snapshot(inputs, store, "query-model", Vec::new(), &mut wanted)?;
        let country_data = snapshot(inputs, store, "nominatim-country-data", Vec::new(), &mut wanted)?;
        let (Some(selection), Some(tile_list), Ok(glo30)) = (selection, tile_list, glo30) else {
            return Err(Unplanned::NeedsFetch(wanted));
        };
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
        let land: HashSet<&str> = tile_list.lines().map(str::trim).collect();
        let requested = obc_bake::coverage::Coverage::union(&selection.outlines.iter().collect::<Vec<_>>())
            .ok_or_else(|| Unplanned::Failed("cannot union planner region coverage".into()))?;
        let (west, south, east, north) = requested.bbox();
        let bounds = [west, south, east, north].map(|udeg| udeg as f64 / 1e6);
        let coverage = zoom_10_neighbourhood(bounds);
        let areas = reach(&selection.outlines, bounds, config.osm.margin_m);
        // The contours of a tile read a 3 × 3 neighbourhood of zoom 10 tiles.
        let terrain_areas: Vec<[f64; 4]> = areas.iter().map(|area| zoom_10_neighbourhood(*area)).collect();
        let source_steps = crate::region_sources::inputs("planner", &selection);
        let osm = if selection.sources.len() == 1 {
            Step {
                layer: &OSM,
                name: "planner/osm".into(),
                inputs: vec![Input::Step { name: source_steps[0].name.clone(), files: vec!["source.osm.pbf".into()] }],
                options: json!({"path": "osm.pbf"}),
                outputs: vec!["osm.pbf".into()],
                run: Run::Rust(&obc_data::engine::PASS),
                client: Client::None,
            }
        } else {
            osmium.clone().map_err(Unplanned::Invalid)?;
            crate::region_sources::combined("planner/osm", &source_steps)
        };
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
            name: "planner/osm/bounds".into(),
            inputs: vec![Input::step(osm.name.clone())],
            options,
            outputs: vec!["osm.pbf".into()],
            run: Run::Rust(run),
            client: Client::None,
        };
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
            "planner/basemap",
            reads,
            json!({"bounds": bounds, "attribution": credit}),
            ("tools.planner_basemap", None),
            &["basemap.pmtiles"],
        );
        let reference = reference(inputs, store, &terrain_areas, &mut wanted)?;
        // One step per area, so that each area keeps its own version; more than one area merge as
        // `planner/osm` does.
        let mut shapes = Vec::new();
        for source in &selection.sources {
            let extract = snapshot(inputs, store, TERRAIN_OSM, vec![("area".into(), source.id.clone())], &mut wanted)?;
            shapes.push(Step {
                layer: &OSM,
                name: format!("planner/{TERRAIN_OSM}/{}", source.id),
                inputs: vec![extract],
                options: json!({"path": "source.osm.pbf"}),
                outputs: vec!["source.osm.pbf".into()],
                run: Run::Rust(&obc_data::engine::PASS),
                client: Client::None,
            });
        }
        if shapes.len() > 1 {
            let merged = crate::region_sources::combined(&format!("planner/{TERRAIN_OSM}"), &shapes);
            shapes.push(merged);
        }
        let terrain = Step {
            layer: &PLANNER_TERRAIN,
            name: "planner/terrain".into(),
            inputs: tiles(&terrain_areas, &land, &glo30)
                .into_iter()
                .chain(reference.iter().map(|step| Input::step(&step.name)))
                .chain(shapes.last().map(|step| Input::step(&step.name)))
                .collect(),
            options: json!({"bounds": coverage, "areas": terrain_areas, "attribution": attribution(GLO30), "osm_attribution": attribution("osm-planet")}),
            outputs: vec!["terrain.mbtiles".into()],
            run: Run::Rust(&functions::PLANNER_TERRAIN),
            client: Client::All,
        };
        // The last part of the id: the old planner names its files after it.
        let name = region.id.rsplit('/').next();
        // A bad profile, cell size or download level of the routing fails before any bake.
        let routing = &config.routing;
        let profiles: Vec<&str> = routing.profiles.iter().map(String::as_str).collect();
        planner_router_build::profiles(&profiles)
            .and_then(|profiles| planner_router_build::catalog::check(&profiles))
            .and_then(|()| planner_router_build::partition::check_sizes(&routing.cell_sizes))
            .and_then(|()| planner_router_build::cells::download_level(routing.download_level.into()).map(drop))
            .map_err(|reason| invalid(format!("the routing of region `{id}`: {reason}")))?;
        let work = |layer: &'static Layer, inputs: Vec<Input>, options, run| Step {
            layer,
            name: layer.name.into(),
            inputs,
            options,
            outputs: vec![step::folder_name(layer.name).into()],
            run: Run::Rust(run),
            client: Client::None,
        };
        let routing_source = work(
            &PLANNER_ROUTING_SOURCE,
            vec![Input::step(cut.name.clone())],
            json!({"bounds": bounds}),
            &functions::ROUTING_SOURCE,
        );
        let routing_roads = work(
            &PLANNER_ROUTING_ROADS,
            std::iter::once(Input::step(step::SOURCE))
                .chain(tiles(&areas, &land, &glo30))
                .chain(reference.iter().map(|step| Input::step(&step.name)))
                .collect(),
            json!({"bounds": bounds, "terrain_attribution": attribution(GLO30), "cell_sizes": config.routing.cell_sizes}),
            &functions::ROUTING_ROADS,
        );
        let routing_costs = work(
            &PLANNER_ROUTING_COSTS,
            vec![Input::step(step::SOURCE), Input::step(step::ROADS)],
            json!({"bounds": bounds, "profiles": config.routing.profiles}),
            &functions::ROUTING_COSTS,
        );
        // The part `route-sources` adds the routes of the second sources to the catalog.
        let route_sources = match on("route-sources") {
            true => route_source_step(root, inputs, store, (countries.as_slice(), bounds), &mut wanted)?,
            false => None,
        };
        let routing = Step {
            layer: &PLANNER_ROUTING,
            name: "planner/routing".into(),
            inputs: [step::SOURCE, step::ROADS, step::COSTS]
                .into_iter()
                .chain(route_sources.as_ref().map(|step| step.name.as_str()))
                .map(Input::step)
                .collect(),
            options: json!({
                "region": name,
                "bounds": bounds,
                "attribution": attribution("osm-planet"),
                "download_level": config.routing.download_level,
                "areas": areas,
            }),
            outputs: vec!["routing".into(), "routes".into(), "cells".into()],
            run: Run::Rust(&functions::ROUTING),
            client: Client::All,
        };
        let overlays = python(
            &PLANNER_ROUTING,
            "planner/overlays",
            vec![Input::step(routing.name.clone()), Input::step(basemap.name.clone())],
            json!({"attribution": attribution("osm-planet")}),
            ("tools.planner_overlays", Some("planner-maps")),
            &["overlays.pmtiles"],
        );
        let assets =
            python(&PLANNER_BASEMAP, "planner/assets", assets, json!({}), ("tools.planner_assets", None), &["assets"]);
        let model = python(
            &PLANNER_SEARCH,
            "planner/model",
            vec![model],
            json!({}),
            ("planner/search/setup.py", None),
            &["model"],
        );
        let policy = Step {
            client: Client::None,
            ..python(
                &PLANNER_SEARCH,
                "planner/search/policy",
                vec![country_data],
                json!({}),
                ("host/obc-search-bake/policy.py", Some("planner-search")),
                &["policy.json", "country_osm_grid.sql.gz"],
            )
        };
        let dump = Step {
            layer: &PLANNER_SEARCH,
            name: "planner/search/dump".into(),
            inputs: vec![Input::step(cut.name.clone()), Input::step(policy.name.clone())],
            options: json!({"country": countries[0].to_lowercase()}),
            outputs: vec!["search.jsonl.zst".into()],
            run: Run::Rust(&functions::SEARCH),
            client: Client::None,
        };
        let records = Step {
            client: Client::None,
            ..python(
                &PLANNER_SEARCH,
                "planner/search/records",
                vec![Input::step(dump.name.clone())],
                json!({}),
                ("planner/search/split.py", Some("planner-search")),
                &["pois.jsonl.zst", "addresses.jsonl.zst"],
            )
        };
        let content = crate::device::content_declarations(inputs, store, &selection)?;
        let content_inputs = || {
            content
                .steps
                .iter()
                .map(|step| step.name.clone())
                .chain(content.blocked.iter().map(|blocked| blocked.step.clone()))
                .map(|name| Input::Step {
                    files: vec![if name.contains("landmark-content") {
                        "landmarks/content.json".into()
                    } else {
                        "peaks/peaks.json".into()
                    }],
                    name,
                })
                .collect::<Vec<_>>()
        };
        // One search database per component: the POIs and the addresses.
        let search = |component: &str| {
            python(
                &PLANNER_SEARCH,
                &format!("planner/search/{component}"),
                std::iter::once(layer_files(&records.name, &[&format!("{component}.jsonl.zst")]))
                    .chain((component == "pois").then(content_inputs).into_iter().flatten())
                    .collect(),
                json!({
                    "component": component,
                    "region": name,
                    "bounds": bounds,
                    "countries": countries,
                    "time_zone": time_zone,
                    "attribution": attribution("osm-planet"),
                }),
                ("planner/search/build.py", Some("planner-search")),
                &[component],
            )
        };
        let (pois, addresses) = (search("pois"), search("addresses"));
        let places = python(
            &PLANNER_PLACES,
            "planner/places",
            vec![Input::step(pois.name.clone())],
            json!({}),
            ("tools.planner_places", Some("planner-maps")),
            &["places.pmtiles"],
        );
        let mut steps = source_steps;
        steps.extend(shapes);
        steps.extend(content.steps);
        steps.extend(reference);
        steps.extend(route_sources);
        steps.extend([
            osm,
            cut,
            terrain,
            routing_source,
            routing_roads,
            routing_costs,
            routing,
            overlays,
            assets,
            model,
            policy,
            dump,
            records,
            pois,
            addresses,
            places,
            basemap,
        ]);
        if on("climate") {
            steps.extend(climate(inputs, store, (bounds, &requested), config.climate.first_year, &mut wanted)?);
        }
        if on("snow") {
            if let Some(step) = snow(inputs, store, (bounds, &requested), config.snow.seasons, &mut wanted)? {
                let grids = SNOW_ARCHIVES.map(|archive| map_grid(&step, archive, Some(archive), bounds));
                steps.push(Step { client: Client::None, ..step });
                steps.extend(grids);
            }
        }
        if on("trailview-features") {
            osmium.map_err(Unplanned::Invalid)?;
            let kinds: serde_json::Value = serde_json::from_str(include_str!("../../../data/trailview/kinds.json"))
                .map_err(|e| Unplanned::Failed(format!("data/trailview/kinds.json: {e}")))?;
            let roads: serde_json::Value = serde_json::from_str(include_str!("../../../data/trailview/roads.json"))
                .map_err(|e| Unplanned::Failed(format!("data/trailview/roads.json: {e}")))?;
            let waterways: serde_json::Value =
                serde_json::from_str(include_str!("../../../data/trailview/waterways.json"))
                    .map_err(|e| Unplanned::Failed(format!("data/trailview/waterways.json: {e}")))?;
            let finishes: serde_json::Value =
                serde_json::from_str(include_str!("../../../data/trailview/finishes.json"))
                    .map_err(|e| Unplanned::Failed(format!("data/trailview/finishes.json: {e}")))?;
            let parts: serde_json::Value = serde_json::from_str(include_str!("../../../data/trailview/parts.json"))
                .map_err(|e| Unplanned::Failed(format!("data/trailview/parts.json: {e}")))?;
            // The heights of roads, rivers and lakes come from the master terrain, by the class rules of the
            // roads; the sea, which OSM maps only as coastlines, from the water polygons.
            let sea = snapshot(inputs, store, "water-polygons", Vec::new(), &mut wanted)?;
            let plan: serde_json::Value = serde_json::from_str(include_str!("../../../data/trailview/plan.json"))
                .map_err(|e| Unplanned::Failed(format!("data/trailview/plan.json: {e}")))?;
            // The rules of the ground plan's levels that the bake runs, as the solver's rows of the roads.
            let levels = obc_trailview_features::kinds::level_rows(&roads, &waterways, &plan);
            let roads = obc_trailview_features::kinds::solver_rows(&roads);
            let waterways = obc_trailview_features::kinds::waterway_rows(&waterways);
            let finishes = obc_trailview_features::kinds::finish_rows(&finishes);
            let parts = obc_trailview_features::kinds::part_rows(&parts);
            steps.push(Step {
                layer: &PLANNER_TRAILVIEW_FEATURES,
                name: "planner/trailview-features".into(),
                inputs: vec![Input::step("planner/osm"), Input::step("planner/terrain/grid"), sea],
                options: json!({"bounds": bounds, "kinds": kinds, "roads": roads, "finishes": finishes,
                                "waterways": waterways, "levels": levels, "parts": parts,
                                "attribution": attribution("osm-planet")}),
                outputs: vec!["trailview-features.pmtiles".into()],
                run: Run::Rust(&functions::TRAILVIEW_FEATURES),
                client: Client::All,
            });
            steps.push(Step {
                layer: &PLANNER_TRAILVIEW_FEATURES,
                name: "planner/trailview-stamps".into(),
                inputs: vec![Input::step("planner/trailview-features")],
                // A change of the stamp code stales this step only; the feature tiles stay.
                options: json!({"bounds": bounds, "attribution": attribution("osm-planet"),
                                "stamp_sources": stamp_sources(root).map_err(Unplanned::Failed)?}),
                outputs: vec!["trailview-stamps.pmtiles".into()],
                run: Run::Rust(&functions::TRAILVIEW_STAMPS),
                client: Client::All,
            });
        }
        steps.extend(trailview(root, inputs, store, &on, (bounds, &requested), &config.trailview, &mut wanted)?);
        if on("trailview-canopy") {
            steps.extend(trailview_canopy(inputs, store, (bounds, &requested), &mut wanted)?);
        }
        if on("route-facts") {
            let listed =
                ["planner/trailview-canopy", "planner/snow"].map(|name| steps.iter().any(|step| step.name == name));
            steps.extend(route_facts(bounds, &areas, tiles(&areas, &land, &glo30), listed));
        }
        let roads = vec![Input::step(step::SOURCE), Input::step(step::ROADS)];
        steps.push(work(&PLANNER_ROUTING_WAYS, roads, json!({}), &functions::ROUTING_WAYS));
        steps.push(python(
            &PLANNER_WAYS,
            "planner/ways",
            vec![Input::step(step::WAYS)],
            json!({"bounds": bounds, "attribution": attribution("osm-planet")}),
            ("tools.planner_ways", Some("planner-maps")),
            &["ways.pmtiles"],
        ));
        let maps = [
            "basemap",
            "places",
            "terrain",
            "overlays",
            "climate",
            "trailview-features",
            "trailview-stamps",
            "trailview-ground",
            "trailview-canopy",
            "ways",
        ];
        let grids = steps
            .iter_mut()
            .filter_map(|step| {
                let kind = step.name.strip_prefix("planner/")?;
                if !maps.contains(&kind) {
                    return None;
                }
                step.client = Client::None;
                Some(map_grid(step, kind, None, bounds))
            })
            .collect::<Vec<_>>();
        steps.extend(grids);
        for kind in ["routing", "assets", "model", "search/pois", "search/addresses"] {
            let source = steps.iter_mut().find(|step| step.name == format!("planner/{kind}")).unwrap();
            source.client = Client::None;
            let (source, layer) = (source.name.clone(), source.layer);
            let search = kind.strip_prefix("search/");
            let (module, group) = match search {
                Some(_) => ("tools.planner_grid_search", Some("planner-search")),
                None => ("tools.planner_grid_pack", None),
            };
            let options = match search {
                Some(component) => json!({"kind": component, "component": component, "bounds": bounds, "areas": areas}),
                None => json!({"kind": kind}),
            };
            steps.push(Step {
                client: Client::Paths(vec!["objects".into(), "index.json".into()]),
                ..python(
                    layer,
                    &format!("{source}/grid"),
                    vec![Input::step(source)],
                    options,
                    (module, group),
                    &["objects", "index.json"],
                )
            });
        }
        steps.push(Step {
            layer: &PLANNER_ROUTING,
            name: "planner/routing/cells/grid".into(),
            inputs: vec![Input::step("planner/routing")],
            options: json!({}),
            outputs: vec!["objects".into(), "index.json".into()],
            run: Run::Rust(&functions::ROUTING_CELLS),
            client: Client::Paths(vec!["objects".into(), "index.json".into()]),
        });
        steps.push(Step {
            client: Client::Paths(vec!["objects".into(), "index.json".into()]),
            ..python(
                &PLANNER_INDEX,
                "planner/fonts/grid",
                ["basemap", "places", "overlays", "assets"]
                    .map(|kind| Input::step(format!("planner/{kind}/grid")))
                    .into(),
                json!({"kind": "fonts"}),
                ("tools.planner_grid_fonts", Some("planner-maps")),
                &["objects", "index.json"],
            )
        });
        let overlays = steps.iter_mut().find(|step| step.name == "planner/overlays/grid").unwrap();
        overlays.inputs.push(layer_files("planner/routing/cells/grid", &["index.json"]));
        let grid_index = |grid: &str| layer_files(grid, &["index.json"]);
        let release = json!({
            "region": name, "name": region.name, "bounds": bounds, "areas": areas,
            "attribution": attribution("osm-planet"),
            "landcover_attribution": attribution("daylight-landcover"),
        });
        // Optional grids and the ways grid do not affect the offline bundle.
        let offline_grids = [
            "planner/basemap/grid",
            "planner/places/grid",
            "planner/assets/grid",
            "planner/terrain/grid",
            "planner/routing/grid",
            "planner/routing/cells/grid",
            "planner/overlays/grid",
            "planner/model/grid",
            "planner/search/pois/grid",
            "planner/search/addresses/grid",
            "planner/fonts/grid",
        ];
        steps.push(Step {
            client: Client::Paths(vec!["objects".into(), "index.json".into()]),
            ..python(
                &PLANNER_INDEX,
                "planner/offline/grid",
                offline_grids.into_iter().map(grid_index).collect(),
                release.clone(),
                ("tools.planner_grid_offline", None),
                &["objects", "index.json"],
            )
        });
        let grids: Vec<String> =
            steps.iter().filter(|step| step.name.ends_with("/grid")).map(|step| step.name.clone()).collect();
        steps.push(Step {
            client: Client::Paths(["objects", "release.json", "public"].map(String::from).into()),
            ..python(
                &PLANNER_INDEX,
                "planner/index",
                grids.iter().map(String::as_str).map(grid_index).collect(),
                release,
                ("tools.planner_grid_index", None),
                &["objects", "release.json", "public"],
            )
        });
        steps.push(Step {
            layer: &PLANNER_INDEX,
            name: catalog::STEP.into(),
            inputs: std::iter::once(Input::step("planner/index"))
                .chain(grids.iter().map(String::as_str).map(grid_index))
                .collect(),
            options: json!({"origins": origins}),
            outputs: vec!["catalog.json".into()],
            run: Run::Rust(&functions::PLANNER_CATALOG),
            client: Client::All,
        });
        match wanted.is_empty() {
            true => {
                let mut listed: Steps = steps.into();
                listed.blocked.extend(content.blocked);
                listed.block_dependents();
                Ok(listed)
            }
            false => Err(Unplanned::NeedsFetch(wanted)),
        }
    }
}

/// A route source of `data/routes/`: its id, the countries of its routes and the text of its
/// description.
struct RouteSource {
    id: String,
    countries: Vec<String>,
    text: String,
}

/// The route sources of `data/routes/`, in the order of their rows in `data/sources.toml`. A
/// description without a row fails.
fn route_sources(root: &Path) -> Result<Vec<RouteSource>, String> {
    #[derive(Deserialize)]
    struct Description {
        countries: Vec<String>,
    }
    let folder = root.join("data/routes");
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let Some(id) =
            path.file_stem().and_then(|stem| stem.to_str()).filter(|_| path.extension() == Some("toml".as_ref()))
        else {
            continue;
        };
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let countries = toml::from_str::<Description>(&text).map_err(|e| format!("{}: {e}", path.display()))?.countries;
        found.insert(id.to_string(), RouteSource { id: id.into(), countries, text });
    }
    let sources = obc_data::sources::all().iter().filter_map(|row| found.remove(&row.id)).collect();
    match found.into_keys().next() {
        Some(id) => Err(format!("data/routes/{id}.toml has no row in data/sources.toml")),
        None => Ok(sources),
    }
}

/// The step `planner/route-sources`: it reads the route sources whose `countries` share a code
/// with those of the region and whose extent meets its bounds. `None` when no source does.
fn route_source_step(
    root: &Path,
    inputs: &Inputs,
    store: &Store,
    (countries, bounds): (&[String], [f64; 4]),
    wanted: &mut Vec<Wanted>,
) -> Result<Option<Step>, Unplanned> {
    let read = |source: &RouteSource| {
        source.countries.iter().any(|code| countries.contains(code)) && embedded(&source.id).meets(bounds)
    };
    let sources: Vec<RouteSource> = route_sources(root).map_err(Unplanned::Failed)?.into_iter().filter(read).collect();
    if sources.is_empty() {
        return Ok(None);
    }
    let snapshots = sources.iter().map(|source| snapshot(inputs, store, &source.id, Vec::new(), wanted));
    let snapshots: Vec<Input> = snapshots.collect::<Result<_, _>>()?;
    let options: Vec<_> = sources
        .iter()
        .zip(&snapshots)
        .map(|(source, input)| {
            // `{year}` is the year of the version that the step reads.
            let year = match input {
                Input::Snapshot { version, .. } => version.get(..4).unwrap_or_default(),
                Input::Step { .. } => "",
            };
            let credit = attribution(&source.id).replace("{year}", year);
            json!({"id": source.id, "credit": credit, "description": source.text})
        })
        .collect();
    Ok(Some(Step {
        client: Client::None,
        ..python(
            &PLANNER_ROUTING,
            step::ROUTE_SOURCES,
            snapshots,
            json!({"bounds": bounds, "sources": options}),
            ("tools.planner_route_sources", Some("route-sources")),
            &[planner_router_build::catalog::sources::FILE],
        )
    }))
}

/// The route facts and their grid. The facts read the canopy and the `snow-seasons` archive when
/// `listed` says that their steps are in the list.
fn route_facts(bounds: [f64; 4], areas: &[[f64; 4]], glo30: Vec<Input>, [canopy, snow]: [bool; 2]) -> [Step; 2] {
    let reads = ["planner/osm/bounds", step::SOURCE, "planner/routing"].map(Input::step);
    let canopy = canopy.then(|| layer_files("planner/trailview-canopy", &["trailview-canopy.pmtiles"]));
    let snow = snow.then(|| layer_files("planner/snow", &["snow-seasons.pmtiles"]));
    let facts = Step {
        layer: &PLANNER_ROUTE_FACTS,
        name: step::FACTS.into(),
        inputs: reads.into_iter().chain(glo30).chain(canopy).chain(snow).collect(),
        options: json!({"bounds": bounds, "areas": areas, "terrain_attribution": attribution(GLO30)}),
        outputs: vec!["facts".into()],
        run: Run::Rust(&functions::ROUTE_FACTS),
        client: Client::None,
    };
    let grid = Step {
        client: Client::Paths(vec!["objects".into(), "index.json".into()]),
        ..python(
            &PLANNER_ROUTE_FACTS,
            &format!("{}/grid", step::FACTS),
            vec![Input::step(step::FACTS)],
            json!({"kind": "facts"}),
            ("tools.planner_grid_pack", None),
            &["objects", "index.json"],
        )
    };
    [facts, grid]
}

fn layer_files(name: &str, files: &[&str]) -> Input {
    Input::Step { name: name.into(), files: files.iter().map(|file| (*file).into()).collect() }
}

/// A map's transport objects and its small index ship; the index is input to the offline catalog too.
/// With `archive`, the grid reads only `<archive>.pmtiles` of a step that writes more than one.
fn map_grid(source: &Step, kind: &str, archive: Option<&str>, bounds: [f64; 4]) -> Step {
    let bounds = source.options.get("bounds").cloned().unwrap_or_else(|| json!(bounds));
    let (name, input, options) = match archive {
        None => {
            (format!("{}/grid", source.name), Input::step(source.name.clone()), json!({"kind": kind, "bounds": bounds}))
        }
        Some(archive) => (
            format!("{}/{archive}/grid", source.name),
            layer_files(&source.name, &[&format!("{archive}.pmtiles")]),
            json!({"kind": kind, "bounds": bounds, "step": source.name}),
        ),
    };
    Step {
        client: Client::Paths(vec!["objects".into(), "index.json".into()]),
        ..python(
            source.layer,
            &name,
            vec![input],
            options,
            ("tools.planner_grid_maps", Some("planner-maps")),
            &["objects", "index.json"],
        )
    }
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

/// The mean tiles of `terrain` that the heights in `areas` read, as one archive: the step
/// `planner/reference`. `None` when the version has no tile there.
fn reference(
    inputs: &Inputs,
    store: &Store,
    areas: &[[f64; 4]],
    wanted: &mut Vec<Wanted>,
) -> Result<Option<Step>, Unplanned> {
    let tile = |(ti, tj): (u32, u32)| CellId::new(TILE_LOG2.into(), ti.into(), tj.into()).expect("a tile is a cell");
    let reach = areas.iter().flat_map(|area| obc_dem::planner::reach(*area).tiles());
    let tiles: BTreeSet<CellId> = reach.map(tile).collect();
    // Without a layer, the read writes no note and reads no polygon.
    let models = Models { tiles: &tiles, pool: "mean/", layer: None };
    let Some(read) = models.read(inputs, store, &mut BTreeMap::new(), wanted, &mut Vec::new())? else {
        return Ok(None);
    };
    let Input::Snapshot { version, files, .. } = &read else { unreachable!("the models are a snapshot input") };
    let in_version = |tile: &&CellId| files.contains(&crate::terrain_reference::block_file("mean/", tile.i, tile.j));
    let held: Vec<String> =
        tiles.iter().filter(in_version).map(|tile| format!("{:04}/{:04}", tile.i, tile.j)).collect();
    let Some(unbiased) = unbiased(store, version, held.iter().map(String::as_str), wanted)? else { return Ok(None) };
    if let Some(key) = unbiased {
        let id = crate::terrain_reference::ID;
        let example = obc_data::sources::all().iter().find(|source| source.id == format!("dtm-{key}"));
        let example = example.and_then(|source| source.extent).map_or("W,S,E,N".to_string(), |[w, s, e, n]| {
            // About four tiles around the middle of the extent: enough samples to measure.
            let (lat, lon) = ((s + n) / 2.0, (w + e) / 2.0);
            [(lon - 0.1).max(w), (lat - 0.1).max(s), (lon + 0.1).min(e), (lat + 0.1).min(n)]
                .map(|degrees| format!("{degrees:.2}"))
                .join(",")
        });
        return Err(invalid(format!(
            "{id}@{version} states no GLO-30 bias of `{key}`, the best model of a tile of the planner terrain. Fix: a \
             prepare of a small box inside the extent of dtm-{key} extends the version and measures it: obc data \
             source prepare {id} --box {example} --dry-run"
        )));
    }
    let tiles: Vec<String> = tiles.iter().map(|tile| format!("{:04}/{:04}", tile.i, tile.j)).collect();
    Ok(Some(Step {
        client: Client::None,
        ..python(
            &PLANNER_TERRAIN,
            "planner/reference",
            vec![read],
            json!({"source": crate::terrain_reference::ID, "tiles": tiles, "pool": "mean"}),
            ("host/obc-dem/reference/merge.py", Some("terrain-reference")),
            &["reference"],
        )
    }))
}

/// The first best model of the tiles `held` that `index.json` of `version` of `terrain` states no
/// bias of, as `Some(None)` when it states each one. `None` while the store lacks the index; then
/// `wanted` has its fetch.
fn unbiased<'a>(
    store: &Store,
    version: &str,
    held: impl Iterator<Item = &'a str>,
    wanted: &mut Vec<Wanted>,
) -> Result<Option<Option<String>>, Unplanned> {
    let id = crate::terrain_reference::ID;
    let params = vec![("file".to_string(), "index.json".to_string())];
    let Some(files) = snapshot_files(store, id, version, &params, &[]).map_err(Unplanned::Failed)? else {
        wanted.push(Wanted { source: id.into(), version: Some(version.into()), params });
        return Ok(None);
    };
    let path = &files["index.json"];
    let bytes = std::fs::read(path).map_err(|e| Unplanned::Failed(format!("{}: {e}", path.display())))?;
    let index: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| Unplanned::Failed(format!("{id}@{version} index.json: {e}")))?;
    let biased = |key: &str| index["sources"][key]["glo30_bias_m"].is_number();
    let mut best = held.filter_map(|tile| index["contributors"][tile][0].as_str());
    Ok(Some(best.find(|key| !biased(key)).map(String::from)))
}

/// The GLO-30 tiles of `areas` that the tile list names, as an input. A square that it does not
/// name is sea, and `areas` at sea read no snapshot.
fn tiles(areas: &[[f64; 4]], land: &HashSet<&str>, glo30: &str) -> Vec<Input> {
    let squares = areas.iter().flat_map(|area| obc_dem::planner::tiles(*area));
    let squares: BTreeSet<_> = squares.map(|tile| ((tile.lat, tile.lon), tile.stem())).collect();
    let tiles = squares.into_iter().map(|(_, stem)| stem);
    let params: Vec<_> =
        tiles.filter(|tile| land.contains(tile.as_str())).map(|tile| ("tile".to_string(), tile)).collect();
    match params.is_empty() {
        true => Vec::new(),
        false => vec![Input::Snapshot { source: GLO30.into(), version: glo30.into(), params, files: Vec::new() }],
    }
}

/// The archives of `planner/snow`; each has a grid of its own, of the kind of its name.
const SNOW_ARCHIVES: [&str; 3] = ["snow", "snow-levels", "snow-seasons"];

/// The snow layer of the region of `outline`: the files of `snow` of its blocks for each season.
/// None while the store lacks the manifest; then `wanted` has its fetch.
fn snow(
    inputs: &Inputs,
    store: &Store,
    (bounds, outline): ([f64; 4], &Coverage),
    [first, last]: [u16; 2],
    wanted: &mut Vec<Wanted>,
) -> Result<Option<Step>, Unplanned> {
    use crate::snow_reference::{blocks, files, FORMAT, ID};
    let needed = files(&blocks(outline).map_err(Unplanned::Failed)?, first..=last);
    let held = |manifest: &Manifest| Ok(manifest.files.iter().map(|file| file.path.clone()).collect());
    let Some((pinned, files)) = prepared(inputs, store, (ID, FORMAT), &needed, held, wanted)? else { return Ok(None) };
    let mut credit = format!("{}; tree canopy: {}", attribution("modis-snow"), attribution("hansen-gfc"));
    if embedded("hr-wsi").meets(bounds) {
        credit = format!("{}; {credit}", attribution("hr-wsi"));
    }
    // The credit of HR-WSI names a year: the year of the version.
    let year = obc_data::prepared::day(&pinned).get(..4).and_then(|year| year.parse::<u16>().ok());
    let outputs = SNOW_ARCHIVES.map(|archive| format!("{archive}.pmtiles"));
    Ok(Some(python(
        &PLANNER_SNOW,
        "planner/snow",
        vec![Input::Snapshot { source: ID.into(), version: pinned, params: Vec::new(), files }],
        json!({"bounds": bounds, "seasons": [first, last], "year": year, "attribution": credit}),
        ("tools.planner_snow", Some("planner-snow")),
        &outputs.iter().map(String::as_str).collect::<Vec<_>>(),
    )))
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
    let fix = format!("Fix: obc data source prepare {id} --region {}", inputs.settings.region);
    if manifest.format != format {
        let held = manifest.format;
        return Err(invalid(format!("{id}@{} is of format {held}, not {format}. {fix}", manifest.version)));
    }
    if !needed.is_subset(&covered(&manifest)?) {
        let region = &inputs.settings.region;
        return Err(invalid(format!("{id}@{} does not cover all of the region `{region}`. {fix}", manifest.version)));
    }
    let files = manifest.files.into_iter().map(|file| file.path).filter(|path| needed.contains(path)).collect();
    Ok(Some((pinned, files)))
}

/// The climate layer of the region of `outline`: the files of `climate` of its blocks for the ten
/// years from `first_year`. None while the store lacks the manifest; then `wanted` has its fetch.
fn climate(
    inputs: &Inputs,
    store: &Store,
    (bounds, outline): ([f64; 4], &Coverage),
    first_year: u16,
    wanted: &mut Vec<Wanted>,
) -> Result<Option<Step>, Unplanned> {
    use crate::climate_reference::{blocks, files, FORMAT, ID};
    let needed = files(&blocks(outline).map_err(Unplanned::Failed)?, first_year);
    let held = |manifest: &Manifest| Ok(manifest.files.iter().map(|file| file.path.clone()).collect());
    let Some((pinned, files)) = prepared(inputs, store, (ID, FORMAT), &needed, held, wanted)? else { return Ok(None) };
    // `{year}` of the credit is the year after the ten years; the archive names the version that it read.
    let options =
        json!({"bounds": bounds, "first_year": first_year, "attribution": attribution("era5-land"), "climate": pinned});
    Ok(Some(python(
        &PLANNER_CLIMATE,
        "planner/climate",
        vec![Input::Snapshot { source: ID.into(), version: pinned, params: Vec::new(), files }],
        options,
        ("tools.planner_climate", Some("planner-climate")),
        &["climate.pmtiles"],
    )))
}

/// The canopy layer of `bounds`: the blocks of `forest` that `outline`, the outline of the region,
/// meets, with the credits of the canopy models of their tiles and of the leaf type. None while the
/// store lacks a manifest; then `wanted` has its fetch. A version that lacks one of those blocks
/// refuses.
fn trailview_canopy(
    inputs: &Inputs,
    store: &Store,
    (bounds, outline): ([f64; 4], &Coverage),
    wanted: &mut Vec<Wanted>,
) -> Result<Option<Step>, Unplanned> {
    use crate::forest_reference::{block_models, path, region, FORMAT, ID, LEAF_TYPE};
    let sources = obc_data::sources::all();
    let mut needed: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for block in region(outline).map_err(Unplanned::Failed)? {
        let models = block_models(sources, block).into_values().flatten().map(|(_, model)| model.id.clone());
        let mut models: Vec<String> = models.collect();
        if !models.is_empty() {
            let mut seen = BTreeSet::new();
            models.retain(|model| seen.insert(model.clone()));
            needed.insert(path(block), models);
        }
    }
    let held = |manifest: &Manifest| Ok(manifest.files.iter().map(|file| file.path.clone()).collect());
    let paths = needed.keys().cloned().collect();
    let Some((pinned, files)) = prepared(inputs, store, (ID, FORMAT), &paths, held, wanted)? else {
        return Ok(None);
    };
    let mut credits: Vec<&str> = Vec::new();
    for model in files.iter().flat_map(|path| needed[path].iter().map(String::as_str)).chain([LEAF_TYPE]) {
        let credit = attribution(model);
        if !credits.contains(&credit) {
            credits.push(credit);
        }
    }
    Ok(Some(python(
        &PLANNER_TRAILVIEW_CANOPY,
        "planner/trailview-canopy",
        vec![Input::Snapshot { source: ID.into(), version: pinned, params: Vec::new(), files }],
        json!({"bounds": bounds, "attribution": credits.join("; ")}),
        ("tools.planner_trailview_canopy", Some("planner-snow")),
        &["trailview-canopy.pmtiles"],
    )))
}

/// The version of `colour` that the target reads, and its files of `year` of the blocks that `outline`
/// meets. None while the store lacks the manifest; then `wanted` has its fetch.
fn trailview_colour(
    inputs: &Inputs,
    store: &Store,
    outline: &Coverage,
    year: u16,
    wanted: &mut Vec<Wanted>,
) -> Result<Option<(String, Vec<String>)>, Unplanned> {
    use crate::colour_reference::{files, FORMAT, ID};
    let needed = files(&crate::forest_reference::region(outline).map_err(Unplanned::Failed)?, year);
    let held = |manifest: &Manifest| Ok(manifest.files.iter().map(|file| file.path.clone()).collect());
    prepared(inputs, store, (ID, FORMAT), &needed, held, wanted)
}

/// The TrailView layers of `bounds`, as `specs/trailview-tiles.md` defines them. The ruleset step is the
/// one reader of `data/trailview/`: its option `ruleset` is the digest of the files, and the ground
/// steps read its outputs, so the region ids of the tiles are those of `rules.json`. The material, the
/// lithology and the region bake in their own steps, so a change of the regions does not bake the
/// material again, and `planner/trailview-ground` joins them.
fn trailview(
    root: &Path,
    inputs: &Inputs,
    store: &Store,
    on: &dyn Fn(&str) -> bool,
    (bounds, outline): ([f64; 4], &Coverage),
    config: &TrailView,
    wanted: &mut Vec<Wanted>,
) -> Result<Vec<Step>, Unplanned> {
    let mut steps = Vec::new();
    let tool = |module| (module, Some("trailview"));
    if on("trailview-ground") && !on("trailview-rules") {
        return Err(invalid("the layer trailview-ground reads trailview-rules: name both".into()));
    }
    if on("trailview-rules") {
        let ruleset = json!({"ruleset": ruleset(root).map_err(Unplanned::Failed)?});
        let outputs = ["rules.json", "regions.json", "materials.json", "ground.json"];
        let rules = python(
            &PLANNER_TRAILVIEW_RULES,
            "planner/trailview-rules",
            Vec::new(),
            ruleset,
            tool("tools.trailview.rules"),
            &outputs,
        );
        steps.push(Step { client: Client::None, ..rules });
        steps.push(Step {
            client: Client::Paths(vec!["objects".into(), "index.json".into()]),
            ..python(
                &PLANNER_TRAILVIEW_RULES,
                "planner/trailview-rules/grid",
                vec![layer_files("planner/trailview-rules", &["rules.json"])],
                json!({"kind": "trailview-rules"}),
                ("tools.planner_grid_pack", None),
                &["objects", "index.json"],
            )
        });
    }
    let bbox = ("bbox".to_string(), bounds.map(|degrees| degrees.to_string()).join(","));
    let year = config.colour_year.to_string();
    let colour = match on("trailview-ground") || on("trailview-colour") {
        true => trailview_colour(inputs, store, outline, config.colour_year, wanted)?,
        false => None,
    };
    let colour_input = || {
        let (version, files) = colour.clone().unwrap_or_default();
        Input::Snapshot { source: crate::colour_reference::ID.into(), version, params: Vec::new(), files }
    };
    let credit = |sources: &[&str]| {
        sources.iter().map(|id| attribution(id).replace("{year}", &year)).collect::<Vec<_>>().join("; ")
    };
    let grid = match on("trailview-ground") {
        true => crate::device::text(inputs, store, WORLDCOVER_GRID, &[], wanted)?,
        false => None,
    };
    if let Some(grid) = grid {
        let rules = |file: &str| layer_files("planner/trailview-rules", &[file]);
        let tiles: Vec<_> =
            worldcover_tiles(bounds, &grid)?.into_iter().map(|tile| ("tile".to_string(), tile)).collect();
        let ground = |layer: &str, reads: Vec<Input>| {
            let output = format!("{layer}.pmtiles");
            let mut options = json!({"layer": layer, "bounds": bounds});
            if layer == "material" {
                options["year"] = json!(config.colour_year);
            }
            python(
                &PLANNER_TRAILVIEW_GROUND,
                &format!("planner/trailview-{layer}"),
                reads,
                options,
                tool("tools.trailview.ground"),
                &[&output],
            )
        };
        let chains = obc_data::ground::Ground::load(root).map_err(Unplanned::Failed)?;
        let mut read = |chain: &[GroundSource], mut reads: Vec<Input>| {
            for step in ground_sources(chain, bounds)? {
                let id = step.source.as_str();
                reads.push(match id {
                    "osm-planet" => layer_files("planner/osm", &["osm.pbf"]),
                    "esa-worldcover" => snapshot(inputs, store, id, tiles.clone(), wanted)?,
                    crate::colour_reference::ID => colour_input(),
                    _ if step.per_box() => {
                        let digest = ("ground".to_string(), step.capture_digest());
                        snapshot(inputs, store, id, vec![bbox.clone(), digest], wanted)?
                    }
                    _ => {
                        let parts = step.parts_in(bounds).map(|part| ("part".into(), part.clone())).collect();
                        snapshot(inputs, store, id, parts, wanted)?
                    }
                });
            }
            Ok::<_, Unplanned>(reads)
        };
        let lithology_output = layer_files("planner/trailview-lithology", &["lithology.pmtiles"]);
        let chain_rules = || layer_files("planner/trailview-rules", &["materials.json", "ground.json"]);
        let material = read(&chains.material.sources, vec![chain_rules(), lithology_output])?;
        let lithology = read(&chains.lithology.sources, vec![chain_rules()])?;
        let dates = survey_dates::dates(store, &material, wanted)?;
        let parts = [("material", material), ("lithology", lithology), ("region", vec![rules("regions.json")])];
        let joined = parts
            .iter()
            .map(|(layer, _)| layer_files(&format!("planner/trailview-{layer}"), &[&format!("{layer}.pmtiles")]));
        let mut joined = ground("ground", joined.collect());
        let read = ground_sources(chains.material.sources.iter().chain(&chains.lithology.sources), bounds)?;
        let mut credits: Vec<&str> = read.iter().map(|step| step.source.as_str()).collect();
        credits.extend(["resolve-ecoregions", "natural-earth"]);
        joined.options["attribution"] =
            json!([credit(&credits), dates].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("; "));
        steps.extend(parts.into_iter().map(|(layer, reads)| Step { client: Client::None, ..ground(layer, reads) }));
        steps.push(joined);
    }
    if on("trailview-colour") {
        let archives = ["q1", "q2", "q3", "q4"];
        let outputs = archives.map(|archive| format!("{archive}.pmtiles"));
        let colour = python(
            &PLANNER_TRAILVIEW_COLOUR,
            "planner/trailview-colour",
            vec![colour_input()],
            json!({"bounds": bounds, "year": config.colour_year, "variant": config.colour,
                   "attribution": credit(&["sentinel-2-mosaics"])}),
            tool("tools.trailview.colour"),
            &outputs.iter().map(String::as_str).collect::<Vec<_>>(),
        );
        let grids =
            archives.map(|archive| map_grid(&colour, &format!("trailview-colour-{archive}"), Some(archive), bounds));
        steps.push(Step { client: Client::None, ..colour });
        steps.extend(grids);
    }
    Ok(steps)
}

/// The digest of the JSON files of `data/trailview/`, by their paths in it, as `digest` of
/// `tools/trailview/rules.py` gives it.
fn ruleset(root: &Path) -> Result<String, String> {
    let base = root.join("data/trailview");
    let mut files = Vec::new();
    walk(&base, &base, &|path| path.extension().is_some_and(|extension| extension == "json"), &mut files)?;
    Ok(obc_data::engine::digest(files.iter().map(|(name, sha256)| (name.as_str(), sha256.as_str()))))
}

/// The digest of the files that the TrailView stamp code can read, by their paths in the repository: the
/// TypeScript of `builder/web/src/lib/trailview/` but its tests and generated packages, the JSON of
/// `data/trailview/`, the tracked sources of the parts bridge that it inlines, the bake module, the stamp process and
/// the npm lock. It changes with each change of the stamp version, and with more: the exact version needs Node and the
/// npm packages, which a plan has not.
fn stamp_sources(root: &Path) -> Result<String, String> {
    let mut files = Vec::new();
    let typescript = |path: &Path| {
        let name = path.to_string_lossy();
        name.ends_with(".ts") && !name.ends_with(".test.ts") && !path.components().any(|part| part.as_os_str() == "pkg")
    };
    walk(&root.join("builder/web/src/lib/trailview"), root, &typescript, &mut files)?;
    walk(&root.join("data/trailview"), root, &|path| path.extension().is_some_and(|e| e == "json"), &mut files)?;
    // The tracked sources of the parts bridge but their Markdown, as `partsSources` of the stamp bundle takes them.
    let listed = std::process::Command::new("git")
        .args(["ls-files", "-z", "--", "host/obc-trailview-parts", "builder/trailview-parts-wasm", ":(exclude)*.md"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("git ls-files: {e}"))?;
    if !listed.status.success() {
        return Err(format!("git ls-files: {}", String::from_utf8_lossy(&listed.stderr)));
    }
    for name in listed.stdout.split(|&b| b == 0).filter(|n| !n.is_empty()) {
        let name = String::from_utf8_lossy(name).into_owned();
        let bytes = std::fs::read(root.join(&name)).map_err(|e| format!("{name}: {e}"))?;
        files.push((name, obc_data::store::sha256_hex(&bytes)));
    }
    for name in [
        "builder/web/vite/stamp-bundle.ts",
        "builder/web/scripts/trailview-stamps.mjs",
        "builder/web/package-lock.json",
    ] {
        let bytes = std::fs::read(root.join(name)).map_err(|e| format!("{name}: {e}"))?;
        files.push((name.to_string(), obc_data::store::sha256_hex(&bytes)));
    }
    Ok(obc_data::engine::digest(files.iter().map(|(name, sha256)| (name.as_str(), sha256.as_str()))))
}

/// The SHA-256 of each file under `dir` that `keep` takes, by its path from `base`.
fn walk(dir: &Path, base: &Path, keep: &dyn Fn(&Path) -> bool, out: &mut Vec<(String, String)>) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            walk(&path, base, keep, out)?;
        } else if keep(&path) {
            let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let name = path.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            out.push((name, obc_data::store::sha256_hex(&bytes)));
        }
    }
    Ok(())
}

/// The sources of a ground chain that its step reads over `bounds`, each once: a source with an
/// `extent` only where the extent meets the bounds.
fn ground_sources<'a>(
    chain: impl IntoIterator<Item = &'a GroundSource>,
    bounds: [f64; 4],
) -> Result<Vec<&'a GroundSource>, Unplanned> {
    let mut found: Vec<&GroundSource> = Vec::new();
    for step in chain {
        let Some(source) = obc_data::sources::all().iter().find(|source| source.id == step.source) else {
            return Err(invalid(format!(
                "data/trailview/ground.json reads `{}`, which data/sources.toml lacks",
                step.source
            )));
        };
        if (source.extent.is_none() || source.meets(bounds))
            && (step.parts.is_empty() || step.parts_in(bounds).next().is_some())
            && !found.iter().any(|seen| seen.source == step.source)
        {
            found.push(step);
        }
    }
    Ok(found)
}

/// The 3° WorldCover tiles that `bounds` overlaps and that its grid lists, named by their south-west
/// corner. WorldCover has no tile over open sea.
fn worldcover_tiles(bounds: [f64; 4], grid: &str) -> Result<Vec<String>, Unplanned> {
    let grid: serde_json::Value =
        serde_json::from_str(grid).map_err(|e| Unplanned::Failed(format!("{WORLDCOVER_GRID}: {e}")))?;
    let land: HashSet<&str> = grid["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|feature| feature["properties"]["ll_tile"].as_str())
        .collect();
    Ok(worldcover_squares(bounds).into_iter().filter(|tile| land.contains(tile.as_str())).collect())
}

fn worldcover_squares([west, south, east, north]: [f64; 4]) -> Vec<String> {
    let corner = |degrees: f64| (degrees / 3.0).floor() as i32 * 3;
    let name = |lat: i32, lon: i32| {
        let (ns, ew) = (if lat >= 0 { 'N' } else { 'S' }, if lon >= 0 { 'E' } else { 'W' });
        format!("{ns}{:02}{ew}{:03}", lat.abs(), lon.abs())
    };
    let lats: Vec<i32> = (corner(south)..=corner(north - 1e-9)).step_by(3).collect();
    let lons: Vec<i32> = (corner(west)..=corner(east - 1e-9)).step_by(3).collect();
    lats.iter().flat_map(|&lat| lons.iter().map(move |&lon| name(lat, lon))).collect()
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

/// The terrain of the maps around `bounds`: the zoom 10 tiles that it touches and their
/// neighbours, because the contours of a tile read a 3 × 3 tile neighbourhood.
fn zoom_10_neighbourhood([west, south, east, north]: [f64; 4]) -> [f64; 4] {
    const ZOOM: u32 = 10;
    let last = (1 << ZOOM) - 1;
    let ((left, top), (right, bottom)) = (mercator(west, north, ZOOM), mercator(east, south, ZOOM));
    let (left, top) = ((left.floor() as u32).saturating_sub(1), (top.floor() as u32).saturating_sub(1));
    let (right, bottom) = ((right.floor() as u32 + 1).min(last), (bottom.floor() as u32 + 1).min(last));
    let [west, south, ..] = tile_bounds(ZOOM, left, bottom);
    let [.., east, north] = tile_bounds(ZOOM, right, top);
    [west, south, east, north]
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use obc_data::regions::{parse_region, Bbox};

    use super::*;
    use crate::device::tests::{fetched, root, temp, Temp};
    use crate::device::{Device, EXTRACTS};
    use obc_data::prepared::MANIFEST;

    const AREA: &str = "europe/test";
    const OPTIONAL_SOURCES: [&str; 10] = [
        "climate",
        "snow",
        "esa-worldcover",
        "corine-land-cover",
        "colour",
        "egdi-geology",
        "igme5000",
        "land-cover-de",
        "geology-de",
        "rpg-fr",
    ];
    const OPTIONAL: [&str; 7] = [
        "climate",
        "snow",
        "route-facts",
        "trailview-features",
        "trailview-rules",
        "trailview-ground",
        "trailview-colour",
    ];
    /// The day of the version of `wiki` in the store.
    const DAY: &str = "2026-10-01";

    /// The inputs of `region` with `layers` on, whose serving release reads each source without
    /// params of the planner at `1`, and the canopy at `v1.11`.
    fn inputs(region: &str, layers: &[&str]) -> Inputs {
        let read = [GLO30, TILE_LIST, "protomaps-assets", "tangrams-icons", "query-model", "nominatim-country-data"];
        let read = read.into_iter().chain(BASEMAP_SOURCES).map(|source| (source, "1")).chain([("hansen-gfc", "v1.11")]);
        let serving = read.map(|(source, version)| ((source.to_string(), Vec::new()), version.to_string())).collect();
        let layers = REQUIRED_PARTS.iter().chain(layers).map(|layer| layer.to_string()).collect();
        let mut inputs = Inputs {
            settings: Settings { region: region.into(), layers, ..Settings::default() },
            serving,
            ..Inputs::default()
        };
        // The version of `wiki` that [`store`] has.
        inputs.resolved.insert((obc_pack::step::WIKI.into(), Vec::new()), crate::device::tests::wiki(DAY).0);
        inputs
    }

    /// `inputs` with the version `2026-10-01` for each fetch of the optional layers that the steps
    /// ask for.
    fn resolved(mut inputs: Inputs, regions: &Regions, store: &Store) -> Inputs {
        for _ in 0..3 {
            let Err(Unplanned::NeedsFetch(wanted)) = Planner.steps_with_tool(&root(), &inputs, regions, store, Ok(()))
            else {
                return inputs;
            };
            for wanted in &wanted {
                assert!(OPTIONAL_SOURCES.contains(&wanted.source.as_str()), "{wanted:?}");
                inputs.resolve(wanted, "2026-10-01".into());
            }
        }
        panic!("the steps still ask for a fetch");
    }

    fn regions() -> Regions {
        let region = |id: &str, text: &str| parse_region(id, &format!("name = \"{id}\"\n{text}")).unwrap();
        Regions::new(vec![
            region(AREA, "kind = \"geofabrik\"\nareas = [\"europe/test\"]\ncountries = [\"DE\"]\ntime_zone = \"Europe/Berlin\"\n"),
            region("no-countries", "kind = \"geofabrik\"\nareas = [\"europe/test\"]\ntime_zone = \"Europe/Berlin\"\n"),
            region("no-time-zone", "kind = \"geofabrik\"\nareas = [\"europe/test\"]\ncountries = [\"DE\"]\n"),
            region("boxed", "kind = \"box\"\nbox = [7.79, 47.99, 7.82, 48.02]\ncountries = [\"DE\"]\n"),
            region("far-apart", "kind = \"geofabrik\"\nareas = [\"europe/test\", \"north-america/test\"]\ncountries = [\"DE\", \"US\"]\n"),
        ])
        .unwrap()
    }

    /// A store with what the step list of `AREA` reads: its `.poly`, a box near Freiburg; the
    /// tile list, which names the two squares west of 8°; the land polygons; a version of `wiki`;
    /// and the extract of each of `days`, of `geofabrik-extracts` and of `terrain-osm`.
    fn store(temp: &Temp, days: &[&str]) -> Store {
        let store = Store::at(temp.0.join("store"));
        crate::device::tests::with_index(&store);
        crate::device::tests::wiki_in(&store, DAY);
        let area = [("area".to_string(), AREA.to_string())];
        let poly = "test\n1\n   7.79 47.99\n   7.82 47.99\n   7.82 48.02\n   7.79 48.02\n   7.79 47.99\nEND\nEND\n";
        fetched(&store, "geofabrik-poly", "2026-10-01", &area, &[(format!("{AREA}.poly"), poly.into())]);
        let list = "Copernicus_DSM_COG_10_N47_00_E007_00_DEM\nCopernicus_DSM_COG_10_N48_00_E007_00_DEM\n";
        fetched(&store, TILE_LIST, "1", &[], &[("tileList.txt".into(), list.into())]);
        fetched(&store, obc_bake::step::LAND, "1", &[], &[("land-polygons-split-3857.zip".into(), "land".into())]);
        fetched(&store, "protomaps-basemaps", "1", &[], &[(obc_data::fetch::basemap_jar(), "jar".into())]);
        // The box of the region touches the WorldCover squares N45E006 and N48E006; the second is sea here.
        let grid = r#"{"features": [{"properties": {"ll_tile": "N45E006"}}, {"properties": {"ll_tile": "N45E003"}}]}"#;
        fetched(&store, WORLDCOVER_GRID, "v200", &[], &[("esa_worldcover_grid.geojson".into(), grid.into())]);
        // The climate of the box: the files of block 19, 21; its snow: block 33, 22.
        let climate = climate_manifest(crate::climate_reference::FORMAT, &[(19, 21)], &[]);
        let snow = snow_manifest(crate::snow_reference::FORMAT, &[(33, 22)], &[]);
        // The colour of the box, block 534, 355, and of the Kerry box.
        let blocks = [(534, 355), (484, 337), (484, 338)].into();
        let colour_files = crate::colour_reference::files(&blocks, 2025);
        let colour = prepared_manifest("colour", crate::colour_reference::FORMAT, colour_files);
        for (source, manifest) in [("climate", climate), ("snow", snow), ("colour", colour)] {
            let manifest = String::from_utf8(manifest.canonical()).unwrap();
            fetched(&store, source, "2026-10-01", &[], &[(MANIFEST.into(), manifest)]);
        }
        for day in days {
            crate::device::tests::extracted(&store, day, &area, &format!("{AREA}-{day}.osm.pbf"));
            let pbf = include_bytes!("../tests/data/planner.osm.pbf").to_vec();
            crate::device::tests::stored(&store, TERRAIN_OSM, day, &area, &[(format!("{AREA}-{day}.osm.pbf"), pbf)]);
        }
        store
    }

    /// A manifest of `climate` in `format` with the files of `blocks` of the ten years from 2016,
    /// except `without`.
    fn climate_manifest(format: u32, blocks: &[(u32, u32)], without: &[&str]) -> Manifest {
        let paths = crate::climate_reference::files(&blocks.iter().copied().collect(), 2016);
        prepared_manifest("climate", format, paths.into_iter().filter(|path| !without.contains(&path.as_str())))
    }

    /// A manifest of `snow` in `format` with the files of `blocks` of the seasons 2016 to 2025,
    /// except `without`.
    fn snow_manifest(format: u32, blocks: &[(u32, u32)], without: &[&str]) -> Manifest {
        let paths = crate::snow_reference::files(&blocks.iter().copied().collect(), 2016..=2025);
        prepared_manifest("snow", format, paths.into_iter().filter(|path| !without.contains(&path.as_str())))
    }

    /// The files of `colour` of the box of `AREA` in 2025: block 534, 355.
    fn colour_files() -> BTreeSet<String> {
        crate::colour_reference::files(&[(534, 355)].into(), 2025)
    }

    /// A manifest of `source` of 2026-10-01 in `format` with `paths`.
    fn prepared_manifest(source: &str, format: u32, paths: impl IntoIterator<Item = String>) -> Manifest {
        let file = |path: String| LayerFile { sha256: obc_data::store::sha256_hex(path.as_bytes()), path, size: 1 };
        Manifest {
            source: source.into(),
            version: "2026-10-01".into(),
            format,
            revision: 1,
            inputs: Vec::new(),
            files: paths.into_iter().map(file).collect(),
            reused: BTreeMap::new(),
            scope: None,
            extends: Vec::new(),
            languages: Vec::new(),
            publish_text: None,
            licence: None,
            attribution: None,
            machine: "test".into(),
            time: "2026-10-01T00:00:00Z".into(),
            cost: obc_data::prepared::Cost { wall_ms: 0, peak_rss_bytes: None },
        }
    }

    #[test]
    fn the_climate_reads_the_files_of_the_blocks_of_the_region_and_refuses_a_version_that_lacks_one() {
        use obc_data::store::sha256_hex;

        let temp = temp("planner-climate-files");
        let store = Store::at(temp.0.join("store"));
        let mut inputs = Inputs::default();
        let mut pin = |manifest: &Manifest| {
            let bytes = manifest.canonical();
            let pinned = format!("2026-10-01/{}", sha256_hex(&bytes));
            inputs.resolved.insert(("climate".into(), Vec::new()), pinned.clone());
            fetched(&store, "climate", &pinned, &[], &[(MANIFEST.into(), String::from_utf8(bytes).unwrap())]);
            (inputs.clone(), pinned)
        };
        // A box 0.1° from the north edge of block 19, 21 also reads block 19, 22.
        let bounds = [8.0, 50.5, 8.1, 50.6];
        let outline =
            Coverage::parse_poly(&crate::device::box_poly(&Bbox { west: 8.0, south: 50.5, east: 8.1, north: 50.6 }))
                .unwrap();
        let read = |inputs: &Inputs| climate(inputs, &store, (bounds, &outline), 2016, &mut Vec::new());

        let format = crate::climate_reference::FORMAT;
        let (inputs, pinned) = pin(&climate_manifest(format, &[(19, 21), (19, 22), (20, 21)], &[]));
        let step = read(&inputs).unwrap().unwrap();
        let [Input::Snapshot { source, version, files, .. }] = &step.inputs[..] else { panic!("one snapshot") };
        assert_eq!((source.as_str(), version), ("climate", &pinned));
        let both = crate::climate_reference::files(&[(19, 21), (19, 22)].into(), 2016);
        assert_eq!(files, &both.into_iter().collect::<Vec<_>>());
        assert_eq!(step.options["first_year"], 2016);

        let (inputs, _) = pin(&climate_manifest(format, &[(19, 21), (19, 22)], &["2025/19/22.gz"]));
        let Err(Unplanned::Invalid(message)) = read(&inputs) else { panic!("a version without a year refuses") };
        assert!(message.contains("does not cover") && message.contains("obc data source prepare climate"), "{message}");
        let (inputs, _) = pin(&climate_manifest(format + 1, &[(19, 21), (19, 22)], &[]));
        let Err(Unplanned::Invalid(message)) = read(&inputs) else { panic!("another format refuses") };
        assert!(message.contains("is of format"), "{message}");
    }

    fn tiles(input: &Input) -> Vec<&str> {
        let Input::Snapshot { params, .. } = input else { panic!("not a snapshot") };
        params.iter().map(|(_, tile)| &tile["Copernicus_DSM_COG_10_".len()..][..11]).collect()
    }

    #[test]
    fn a_saved_single_area_id_reads_the_selected_upstream_path() {
        let temp = temp("planner-saved-source");
        let store = store(&temp, &["2026-10-01"]);
        let region = parse_region("ride/freiburg", "name = \"My ride\"\nkind = \"geofabrik\"\nareas = [\"europe/test\"]\ncountries = [\"DE\"]\ntime_zone = \"Europe/Berlin\"\n").unwrap();
        let regions = Regions::new(vec![region]).unwrap();
        let listed = Planner.steps(&root(), &inputs("ride/freiburg", &[]), &regions, &store).unwrap();
        let osm = listed.steps.iter().find(|step| step.name == "planner/source/europe/test").unwrap();
        let Input::Snapshot { params, .. } = &osm.inputs[0] else {
            panic!("OSM snapshot");
        };
        assert_eq!(params, &[("area".into(), AREA.into())]);
    }

    #[test]
    fn multiple_areas_keep_each_request_and_use_the_union_bounds() {
        let temporary = temp("planner-multi-source");
        let store = store(&temporary, &["2026-10-01"]);
        let area = [("area".into(), "europe/second".into())];
        let shape = "second\n1\n 7.82 47.99\n 7.85 47.99\n 7.85 48.02\n 7.82 48.02\n 7.82 47.99\nEND\nEND\n";
        fetched(&store, "geofabrik-poly", "2026-10-02", &area, &[("europe/second.poly".into(), shape.into())]);
        let bytes = include_bytes!("../tests/data/planner.osm.pbf");
        let sha256 = obc_data::store::sha256_hex(bytes);
        let file = store.partial("file");
        obc_data::store::write_atomic(&file, bytes).unwrap();
        store.insert(&file, &sha256).unwrap();
        let name = "europe/second.osm.pbf";
        let files = vec![obc_data::store::FileRecord {
            name: name.into(),
            url: format!("https://example.org/{name}"),
            size: bytes.len() as u64,
            sha256,
            retrieved: String::new(),
            archive: None,
        }];
        store
            .put_snapshot(&obc_data::store::Snapshot { source: EXTRACTS.into(), version: "2026-10-02".into(), files })
            .unwrap();
        store
            .put_requested(
                EXTRACTS,
                &obc_data::store::Requested {
                    version: "2026-10-02".into(),
                    params: area.to_vec(),
                    files: vec![name.into()],
                },
            )
            .unwrap();
        crate::device::tests::stored(&store, TERRAIN_OSM, "2026-10-02", &area, &[(name.into(), bytes.to_vec())]);
        let region = parse_region("ride", "name='Ride'\nkind='geofabrik'\nareas=['europe/test','europe/second']\ncountries=['DE']\ntime_zone='Europe/Berlin'\n").unwrap();
        let (inputs, regions) = (inputs("ride", &[]), Regions::new(vec![region]).unwrap());
        let steps = Planner.steps_with_tool(&root(), &inputs, &regions, &store, Ok(())).unwrap().steps;
        let versions = steps
            .iter()
            .filter(|step| step.name.starts_with("planner/source/"))
            .map(|step| {
                let Input::Snapshot { version, params, .. } = &step.inputs[0] else { panic!("area request") };
                (params[0].1.as_str(), version.as_str())
            })
            .collect::<Vec<_>>();
        assert_eq!(versions, [("europe/second", "2026-10-02"), ("europe/test", "2026-10-01")]);
        let osm = steps.iter().find(|step| step.name == "planner/osm").unwrap();
        assert_eq!(osm.inputs.len(), 2);
        let routing = steps.iter().find(|step| step.name == "planner/routing").unwrap();
        assert_eq!(routing.options["bounds"], json!([7.79, 47.99, 7.85, 48.02]));
        assert_eq!(inputs.requests.borrow().iter().filter(|(source, _)| source == EXTRACTS).count(), 2);
        // The terrain reads the merge of the extract of each area, each through a step of its own.
        let step = |name: &str| steps.iter().find(|step| step.name == name).unwrap();
        let reads = |name: &str| {
            let names = step(name).inputs.iter().filter_map(|input| match input {
                Input::Step { name, .. } => Some(name.as_str()),
                Input::Snapshot { .. } => None,
            });
            names.collect::<Vec<_>>()
        };
        assert_eq!(reads("planner/terrain"), ["planner/terrain-osm"]);
        assert_eq!(
            reads("planner/terrain-osm"),
            ["planner/terrain-osm/europe/second", "planner/terrain-osm/europe/test"]
        );
        assert!(terrain_keys(&store, "ride", &regions).contains_key("planner/terrain"), "the engine plans the terrain");
    }

    #[test]
    fn the_terrain_and_the_routing_read_the_mean_tiles_of_terrain_in_their_bounds() {
        let temp = temp("planner-reference");
        let (store, mut inputs) = (store(&temp, &["2026-10-01"]), inputs(AREA, &[]));
        let paths = ["18/1206/1054.tif", "mean/18/1206/1054.tif", "mean/18/1000/1000.tif"];
        terrain_with_bias(&store, &mut inputs, &paths, Some(-1.5));
        let steps = Planner.steps(&root(), &inputs, &regions(), &store).unwrap().steps;
        let reference = steps.iter().find(|step| step.name == "planner/reference").unwrap();
        let [Input::Snapshot { files, .. }] = &reference.inputs[..] else { panic!("one model") };
        assert_eq!(
            (&files[..], &reference.options["pool"]),
            (&["mean/18/1206/1054.tif".to_string(), "index.json".to_string()][..], &json!("mean"))
        );
        for reader in ["planner/terrain", "planner/routing-roads"] {
            let step = steps.iter().find(|step| step.name == reader).unwrap();
            let reads = |input: &Input| matches!(input, Input::Step { name, .. } if name == "planner/reference");
            assert!(step.inputs.iter().any(reads), "{reader} reads the national models");
        }
    }

    #[test]
    fn the_profiles_are_an_option_of_the_costs_step_alone() {
        let temp = temp("planner-routing-steps");
        let store = store(&temp, &["2026-10-01"]);
        let steps = Planner.steps(&root(), &inputs(AREA, &[]), &regions(), &store).unwrap().steps;
        let get = |name: &str| steps.iter().find(|step| step.name == name).unwrap();
        let options = |name: &str| {
            let mut keys: Vec<String> = get(name).options.as_object().unwrap().keys().cloned().collect();
            keys.sort();
            keys
        };
        let reads = |name: &str| {
            let names = get(name).inputs.iter().filter_map(|input| match input {
                Input::Step { name, .. } => Some(name.clone()),
                Input::Snapshot { .. } => None,
            });
            names.collect::<Vec<_>>()
        };
        // The key holds the options and the digests of the inputs: a new profile list changes the
        // key of the costs, and so of the package, and no other.
        assert_eq!(options(step::SOURCE), ["bounds"]);
        assert_eq!(options(step::ROADS), ["bounds", "cell_sizes", "terrain_attribution"]);
        assert_eq!(options(step::COSTS), ["bounds", "profiles"]);
        assert_eq!(options("planner/routing"), ["areas", "attribution", "bounds", "download_level", "region"]);
        assert_eq!(reads(step::SOURCE), ["planner/osm/bounds"]);
        assert_eq!(reads(step::ROADS), [step::SOURCE]);
        assert_eq!(reads(step::COSTS), [step::SOURCE, step::ROADS]);
        assert_eq!(reads("planner/routing"), [step::SOURCE, step::ROADS, step::COSTS]);
        for name in [step::SOURCE, step::ROADS, step::COSTS] {
            assert!(get(name).layer.cache && get(name).client.is_none(), "{name}");
        }
        assert!(!get("planner/routing").layer.cache);
    }

    /// With the part `route-sources`, a region reads the route sources of its countries whose extent
    /// meets its bounds, in the order of `data/sources.toml`, and the catalog reads them. A region of
    /// another country reads none, and so does a region without the part. `{year}` of a credit is
    /// the year of the version that the step reads.
    #[test]
    fn the_routing_reads_the_route_sources_of_the_countries_of_its_region() {
        let temp = temp("planner-route-sources");
        let store = store(&temp, &["2026-10-01"]);
        // A box in Switzerland, south of the box of `AREA`, and one in Saarland.
        for (area, [west, south]) in [("swiss", [7.79, 47.80]), ("saar", [6.95, 49.25])] {
            let (east, north) = (west + 0.03, south + 0.03);
            let poly = format!(
                "{area}\n1\n {west} {south}\n {east} {south}\n {east} {north}\n {west} {north}\n {west} {south}\nEND\nEND\n"
            );
            let params = [("area".to_string(), format!("europe/{area}"))];
            fetched(&store, "geofabrik-poly", "2026-10-01", &params, &[(format!("europe/{area}.poly"), poly)]);
            let name = format!("europe/{area}-2026-10-01.osm.pbf");
            crate::device::tests::extracted(&store, "2026-10-01", &params, &name);
            let pbf = include_bytes!("../tests/data/planner.osm.pbf").to_vec();
            crate::device::tests::stored(&store, TERRAIN_OSM, "2026-10-01", &params, &[(name, pbf)]);
        }
        let region = |id: &str, area: &str, country: &str| {
            let text = format!(
                "name = \"{id}\"\nkind = \"geofabrik\"\nareas = [\"europe/{area}\"]\ncountries = [\"{country}\"]\n"
            );
            parse_region(id, &text).unwrap()
        };
        let regions = Regions::new(vec![
            region("swiss", "swiss", "CH"),
            region("tyrol", "swiss", "AT"),
            region("saar", "saar", "DE"),
        ])
        .unwrap();
        let ids = ["schweizmobil-hiking", "schweizmobil-cycling", "schweizmobil-mtb"];
        let steps = |region: &str, parts: &[&str]| {
            let mut inputs = inputs(region, parts);
            for id in ids {
                inputs.resolved.insert((id.into(), Vec::new()), "2026-02-25".into());
            }
            inputs.resolved.insert(("saarland-premiumwanderwege".into(), Vec::new()), "2026-11-20".into());
            Planner.steps_with_tool(&root(), &inputs, &regions, &store, Ok(())).unwrap().steps
        };
        let names = |inputs: &[Input]| -> Vec<String> {
            let name = |input: &Input| match input {
                Input::Snapshot { source, .. } => source.clone(),
                Input::Step { name, .. } => name.clone(),
            };
            inputs.iter().map(name).collect()
        };
        let swiss = steps("swiss", &["route-sources"]);
        let read = swiss.iter().find(|step| step.name == step::ROUTE_SOURCES).unwrap();
        assert_eq!(names(&read.inputs), ids);
        let options: Vec<&str> =
            read.options["sources"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
        assert_eq!(options, ids);
        let routing = swiss.iter().find(|step| step.name == "planner/routing").unwrap();
        assert_eq!(names(&routing.inputs), [step::SOURCE, step::ROADS, step::COSTS, step::ROUTE_SOURCES]);
        for steps in [steps("tyrol", &["route-sources"]), steps("swiss", &[])] {
            assert!(!steps.iter().any(|step| step.name == step::ROUTE_SOURCES));
            let routing = steps.iter().find(|step| step.name == "planner/routing").unwrap();
            assert_eq!(names(&routing.inputs), [step::SOURCE, step::ROADS, step::COSTS]);
        }
        let saar = steps("saar", &["route-sources"]);
        let read = saar.iter().find(|step| step.name == step::ROUTE_SOURCES).unwrap();
        assert_eq!(names(&read.inputs), ["saarland-premiumwanderwege"]);
        assert_eq!(read.options["sources"][0]["credit"], "© GDI-SL (2026)");
    }

    /// A version of `terrain` with `paths` and an `index.json` whose tile 4825/4218 is of `ch`, with
    /// the bias `bias`.
    fn terrain_with_bias(store: &Store, inputs: &mut Inputs, paths: &[&str], bias: Option<f64>) {
        let (pinned, manifest) = crate::device::tests::terrain_version(inputs, paths);
        let manifest = [(obc_data::prepared::MANIFEST.to_string(), manifest)];
        crate::device::tests::stored(store, "terrain", &pinned, &[], &manifest);
        let ch = bias.map_or(json!({}), |bias| json!({"glo30_bias_m": bias}));
        let index = json!({"contributors": {"4825/4218": ["ch"]}, "sources": {"ch": ch}}).to_string();
        let params = [("file".to_string(), "index.json".to_string())];
        crate::device::tests::stored(store, "terrain", &pinned, &params, &[("index.json".into(), index.into())]);
    }

    /// The plan refuses a version of `terrain` without the bias of the best model of a tile that the
    /// planner reads, and names a box inside the extent of that model.
    #[test]
    fn a_version_of_terrain_without_a_bias_is_refused_in_the_plan() {
        let temp = temp("planner-unbiased");
        let (store, mut inputs) = (store(&temp, &["2026-10-01"]), inputs(AREA, &[]));
        terrain_with_bias(&store, &mut inputs, &["mean/18/1206/1054.tif"], None);
        let Err(Unplanned::Invalid(error)) = Planner.steps(&root(), &inputs, &regions(), &store) else {
            panic!("the plan reads a version without a bias")
        };
        assert!(error.contains("no GLO-30 bias of `ch`"), "{error}");
        assert!(error.ends_with("--box 8.10,46.75,8.30,46.95 --dry-run"), "{error}");
    }

    #[test]
    fn a_partial_planner_is_refused_before_it_reads_inputs() {
        let temp = temp("planner-parts");
        let store = store(&temp, &[]);
        for (parts, missing) in [
            (&["routing"][..], "map, search"),
            (&["device", "map", "search"][..], "routing"),
            (&["trailview-features"][..], "map, routing, search"),
        ] {
            let mut inputs = inputs(AREA, &[]);
            inputs.settings.layers = parts.iter().map(|part| part.to_string()).collect();
            assert!(Planner.on(&inputs.settings));
            let Err(Unplanned::Invalid(reason)) = Planner.status_steps(&root(), &inputs, &regions(), &store) else {
                panic!("a partial planner must fail before asking for fetches");
            };
            assert!(reason.contains(&format!("This target lacks {missing}.")), "{reason}");
            assert!(reason.contains("--add"), "{reason}");
            assert!(inputs.requests.borrow().is_empty());
        }
    }

    #[test]
    fn trailview_features_list_both_the_features_and_stamps_grids() {
        let temp = temp("planner-features");
        let store = store(&temp, &["2026-10-01"]);
        let steps = Planner.steps(&root(), &inputs(AREA, &["trailview-features"]), &regions(), &store).unwrap().steps;
        let features = steps.iter().find(|step| step.name == "planner/trailview-features").unwrap();
        let options = &features.options;
        assert!(options["finishes"]["gravel"]["shoulder_m"].is_number() && options["roads"][0]["half_m"].is_number());
        let stamps = steps.iter().find(|step| step.name == "planner/trailview-stamps").unwrap();
        assert_eq!(stamps.options["stamp_sources"], json!(stamp_sources(&root()).unwrap()));
        assert!(["planner/trailview-features/grid", "planner/trailview-stamps/grid"]
            .iter()
            .all(|name| steps.iter().any(|step| step.name == *name)));
    }

    #[test]
    fn a_geofabrik_region_reads_its_newest_extract_and_the_tiles_of_its_bounds() {
        let temp = temp("planner-steps");
        let Err(Unplanned::NeedsFetch(wanted)) =
            Planner.steps(&root(), &inputs(AREA, &[]), &regions(), &store(&temp, &[]))
        else {
            panic!("the store has no extract");
        };
        let area = vec![("area".to_string(), AREA.to_string())];
        assert_eq!(wanted, [Wanted { source: EXTRACTS.into(), version: None, params: area.clone() }]);

        let steps = Planner
            .steps(&root(), &inputs(AREA, &[]), &regions(), &store(&temp, &["2026-10-01", "2026-10-02"]))
            .unwrap()
            .steps;
        let names: Vec<&str> = steps.iter().map(|step| step.name.as_str()).collect();
        let layers = [
            "source/europe/test",
            "terrain-osm/europe/test",
            "osm",
            "osm/bounds",
            "terrain",
            "routing-source",
            "routing-roads",
            "routing-costs",
            "routing",
            "overlays",
            "assets",
            "model",
            "search/policy",
            "search/dump",
            "search/records",
            "search/pois",
            "search/addresses",
            "places",
            "basemap",
            "routing-ways",
            "ways",
            "terrain/grid",
            "overlays/grid",
            "places/grid",
            "basemap/grid",
            "ways/grid",
            "routing/grid",
            "assets/grid",
            "model/grid",
            "search/pois/grid",
            "search/addresses/grid",
            "routing/cells/grid",
            "fonts/grid",
            "offline/grid",
            "index",
            "catalog",
        ];
        let mut expected = layers.map(|layer| format!("planner/{layer}")).to_vec();
        expected.splice(2..2, ["device/landmark-content".into(), "device/peak-content".into()]);
        assert_eq!(names, expected, "content uses the same producers as device maps");
        let intermediate: Vec<&str> =
            steps.iter().filter(|step| step.client.is_none()).map(|step| step.name.as_str()).collect();
        assert_eq!(
            intermediate,
            [
                "planner/source/europe/test",
                "planner/terrain-osm/europe/test",
                "device/landmark-content",
                "device/peak-content",
                "planner/osm",
                "planner/osm/bounds",
                "planner/terrain",
                "planner/routing-source",
                "planner/routing-roads",
                "planner/routing-costs",
                "planner/routing",
                "planner/overlays",
                "planner/assets",
                "planner/model",
                "planner/search/policy",
                "planner/search/dump",
                "planner/search/records",
                "planner/search/pois",
                "planner/search/addresses",
                "planner/places",
                "planner/basemap",
                "planner/routing-ways",
                "planner/ways"
            ]
        );
        let get = |name: &str| steps.iter().find(|step| step.name == name).unwrap();
        let (source, osm, terrain, routing) =
            (get("planner/source/europe/test"), get("planner/osm"), get("planner/terrain"), get("planner/routing"));
        assert!(
            matches!(&osm.inputs[0], Input::Step { name, files } if name == "planner/source/europe/test" && files == &["source.osm.pbf"])
        );
        let pois = steps.iter().find(|step| step.name == "planner/search/pois").unwrap();
        for name in ["device/landmark-content", "device/peak-content"] {
            assert!(pois.inputs.iter().any(|input| matches!(input,Input::Step {name:found,..} if found == name)));
        }
        let Input::Snapshot { source, version, params, .. } = &source.inputs[0] else { panic!("not a snapshot") };
        assert_eq!((source.as_str(), version.as_str(), params), (EXTRACTS, "2026-10-02", &area));
        // The terrain covers the zoom 10 tiles of the region and their neighbours.
        let bounds: [f64; 4] = serde_json::from_value(terrain.options["bounds"].clone()).unwrap();
        let expected = [7.3828125_f64, 47.754097979680026, 8.4375, 48.45835188280866];
        for (coordinate, want) in bounds.into_iter().zip(expected) {
            // The inverse Mercator projection can round to a neighbouring float across platforms.
            assert!((want.next_down()..=want.next_up()).contains(&coordinate), "{coordinate} differs from {want}");
        }
        assert_eq!(
            tiles(&terrain.inputs[0]),
            ["N47_00_E007", "N48_00_E007"],
            "the tile list names no square east of 8°"
        );
        // The basemap, the routing and the search read `planner/osm/bounds`. A region without a box
        // passes its extract on.
        let cut = get("planner/osm/bounds");
        assert!(matches!(&cut.inputs[..], [Input::Step { name, files }] if name == "planner/osm" && files.is_empty()));
        assert!(matches!(cut.run, Run::Rust(function) if function.name == obc_data::engine::PASS.name));
        for reader in ["planner/routing-source", "planner/basemap", "planner/search/dump"] {
            assert!(get(reader)
                .inputs
                .iter()
                .any(|input| matches!(input, Input::Step { name, .. } if name == "planner/osm/bounds")));
        }
        assert_eq!(tiles(&get("planner/routing-roads").inputs[1]), ["N47_00_E007", "N48_00_E007"]);
        assert_eq!(routing.options["bounds"], json!([7.79, 47.99, 7.82, 48.02]));
        assert_eq!(routing.options["region"], json!("test"));
        assert_eq!(
            (&pois.options["bounds"], &pois.options["time_zone"]),
            (&routing.options["bounds"], &json!("Europe/Berlin"))
        );
        let basemap = steps.iter().find(|step| step.name == "planner/basemap").unwrap();
        let sources: Vec<&str> = basemap
            .inputs
            .iter()
            .filter_map(|input| match input {
                Input::Snapshot { source, .. } => Some(source.as_str()),
                Input::Step { .. } => None,
            })
            .collect();
        assert_eq!(sources, BASEMAP_SOURCES);
        assert!(
            matches!(&basemap.inputs[1], Input::Snapshot { files, .. } if files == &[obc_data::fetch::basemap_jar()])
        );
        assert_eq!(basemap.options["bounds"], routing.options["bounds"]);
        assert!(basemap.options["attribution"].as_str().unwrap().contains("Natural Earth"));

        let store = store(&temp, &["2026-10-01"]);
        let result = Planner.steps(&root(), &inputs("no-countries", &[]), &regions(), &store);
        assert!(matches!(result, Err(Unplanned::Invalid(reason)) if reason.contains("no country")));
        // A newer index names the country of the area.
        let index = serde_json::json!({"type":"FeatureCollection", "features":[{"type":"Feature",
            "properties":{"id":"test","name":"Test","parent":null,"iso3166-1:alpha2":["DE"],
                "urls":{"pbf":"https://download.geofabrik.de/europe/test-latest.osm.pbf"}},
            "geometry":{"type":"Polygon","coordinates":[[[7.79,47.99],[7.82,47.99],[7.82,48.02],[7.79,48.02],[7.79,47.99]]]}}]});
        fetched(&store, crate::device::catalog::INDEX, "2", &[], &[("index-v1.json".into(), index.to_string())]);
        let steps = Planner.steps(&root(), &inputs("no-countries", &[]), &regions(), &store).unwrap().steps;
        let dump = steps.iter().find(|step| step.name == "planner/search/dump").unwrap();
        assert_eq!(dump.options["country"], json!("de"));
        let steps = Planner.steps(&root(), &inputs("no-time-zone", &[]), &regions(), &store).unwrap().steps;
        let pois = steps.iter().find(|step| step.name == "planner/search/pois").unwrap();
        assert_eq!(pois.options["time_zone"], "UTC");
    }

    /// `prepare` makes only the blocks that the outlines meet, so a bake of a region whose box holds
    /// other blocks finds each block that it reads.
    #[test]
    fn the_colour_reads_the_blocks_of_the_outline_and_not_of_its_box() {
        let temp = temp("planner-colour");
        let store = Store::at(temp.0.join("store"));
        let id = crate::colour_reference::ID;
        let part = |west, east| {
            let bbox = Bbox { west, south: 46.84, east, north: 46.85 };
            Coverage::parse_poly(&crate::device::box_poly(&bbox)).unwrap()
        };
        let (near, far) = (part(8.40, 8.41), part(9.40, 9.41));
        let outline = Coverage::union(&[&near, &far]).unwrap();
        let blocks: BTreeSet<(u32, u32)> =
            [&near, &far].iter().flat_map(|part| crate::forest_reference::region(part).unwrap()).collect();
        let needed = crate::colour_reference::files(&blocks, 2025);
        let manifest = prepared_manifest(id, crate::colour_reference::FORMAT, needed.clone());
        let bytes = manifest.canonical();
        let pinned = format!("2026-10-20/{}", obc_data::store::sha256_hex(&bytes));
        fetched(&store, id, &pinned, &[], &[(MANIFEST.into(), String::from_utf8(bytes).unwrap())]);
        let mut inputs = Inputs::default();
        inputs.resolved.insert((id.into(), Vec::new()), pinned.clone());

        let (version, files) = trailview_colour(&inputs, &store, &outline, 2025, &mut Vec::new()).unwrap().unwrap();
        assert_eq!(version, pinned);
        assert_eq!(files.into_iter().collect::<BTreeSet<_>>(), needed);
    }

    #[test]
    fn the_canopy_reads_the_blocks_of_the_outline_and_refuses_a_version_that_lacks_one() {
        use obc_data::prepared::{Cost, Read};
        use obc_data::store::sha256_hex;

        let temp = temp("planner-canopy");
        let store = Store::at(temp.0.join("store"));
        let id = crate::forest_reference::ID;
        let file = |path: &str| LayerFile { path: path.into(), size: 1, sha256: sha256_hex(path.as_bytes()) };
        let manifest = |files: &[&str]| Manifest {
            source: id.into(),
            version: "2026-10-20".into(),
            format: crate::forest_reference::FORMAT,
            revision: 1,
            inputs: vec![Read { source: "canopy-ch".into(), version: "2026-10-20".into(), digest: "d".into() }],
            files: files.iter().map(|path| file(path)).collect(),
            reused: BTreeMap::new(),
            scope: None,
            extends: Vec::new(),
            languages: Vec::new(),
            publish_text: None,
            licence: None,
            attribution: None,
            machine: "test".into(),
            time: "2026-10-20T00:00:00Z".into(),
            cost: Cost { wall_ms: 0, peak_rss_bytes: None },
        };
        let pin = |inputs: &mut Inputs, manifest: &Manifest| {
            let bytes = manifest.canonical();
            let pinned = format!("2026-10-20/{}", sha256_hex(&bytes));
            inputs.resolved.insert((id.into(), Vec::new()), pinned.clone());
            fetched(&store, id, &pinned, &[], &[(MANIFEST.into(), String::from_utf8(bytes).unwrap())]);
            pinned
        };
        // Engelberg: the outline meets the zoom 10 blocks 535/360 and 536/360.
        let outline = Coverage::parse_poly(&crate::device::box_poly(&Bbox {
            west: 8.40,
            south: 46.84,
            east: 8.45,
            north: 46.90,
        }))
        .unwrap();
        let swiss = ([8.40, 46.84, 8.45, 46.90], &outline);
        let held = ["10/535/359.tif", "10/535/360.tif", "10/536/360.tif"];
        let mut inputs = Inputs::default();
        let mut wanted = Vec::new();
        let first = manifest(&held);
        let pinned = format!("2026-10-20/{}", sha256_hex(&first.canonical()));
        inputs.resolved.insert((id.into(), Vec::new()), pinned.clone());
        assert!(trailview_canopy(&inputs, &store, swiss, &mut wanted).unwrap().is_none());
        assert_eq!(wanted, [Wanted { source: id.into(), version: Some(pinned), params: Vec::new() }]);

        let pinned = pin(&mut inputs, &first);
        let step = trailview_canopy(&inputs, &store, swiss, &mut Vec::new()).unwrap().unwrap();
        let [Input::Snapshot { source, version, files, .. }] = &step.inputs[..] else { panic!("one snapshot") };
        assert_eq!((source.as_str(), version), (id, &pinned));
        assert_eq!(files, &held[1..]);
        let credits =
            [attribution("canopy-ch"), attribution("canopy-global"), attribution("hrl-dominant-leaf-type")].join("; ");
        assert_eq!(step.options["attribution"], credits);

        // A version that lacks a block of the outline refuses.
        pin(&mut inputs, &manifest(&held[..2]));
        let Err(Unplanned::Invalid(message)) = trailview_canopy(&inputs, &store, swiss, &mut Vec::new()) else {
            panic!("a version that lacks a block refuses")
        };
        assert!(message.contains("obc data source prepare forest --region"), "{message}");

        // A version of the format before refuses.
        pin(&mut inputs, &Manifest { format: crate::forest_reference::FORMAT - 1, ..manifest(&held) });
        let Err(Unplanned::Invalid(message)) = trailview_canopy(&inputs, &store, swiss, &mut Vec::new()) else {
            panic!("a version of the format before refuses")
        };
        assert!(message.contains("is of format"), "{message}");
    }

    #[test]
    fn each_step_belongs_to_the_layer_of_its_producer() {
        let temp = temp("planner-layers");
        let store = store(&temp, &["2026-10-01"]);
        let inputs = resolved(inputs(AREA, &OPTIONAL), &regions(), &store);
        crate::device::tests::with_model_areas(&store);
        let mut steps = Planner.steps(&root(), &inputs, &regions(), &store).unwrap().steps;
        steps.extend(Device.steps_with_tool(&root(), &inputs, &regions(), &store, Ok(())).unwrap().steps);
        let layer = |name: &str| {
            let parts: Vec<&str> = name.split('/').collect();
            match parts[..] {
                ["device" | "planner", "source", ..]
                | ["device", "region-osm" | "osm"]
                | ["planner", "osm" | "terrain-osm", ..] => "osm",
                ["device", "reference" | "terrain", _] => "device/terrain",
                ["device", "map", _] => "device/map",
                ["device", "landmark-content" | "peak-content", ..] | ["device", "landmarks" | "peaks", _] => {
                    "device/landmarks"
                }
                ["device", "catalog"] => "device/catalog",
                ["planner", "basemap" | "assets", ..] => "planner/basemap",
                ["planner", "terrain", ..] => "planner/terrain",
                ["planner", "routing-source"] => "planner/routing-source",
                ["planner", "routing-roads"] => "planner/routing-roads",
                ["planner", "routing-costs"] => "planner/routing-costs",
                ["planner", "routing-ways"] => "planner/routing-ways",
                ["planner", "ways", ..] => "planner/ways",
                ["planner", "routing" | "overlays", ..] => "planner/routing",
                ["planner", "route-facts", ..] => "planner/route-facts",
                ["planner", "search" | "model", ..] => "planner/search",
                ["planner", "places", ..] => "planner/places",
                ["planner", "climate", ..] => "planner/climate",
                ["planner", "snow", ..] => "planner/snow",
                ["planner", "trailview-features" | "trailview-stamps", ..] => "planner/trailview-features",
                ["planner", "trailview-rules", ..] => "planner/trailview-rules",
                ["planner", "trailview-material" | "trailview-lithology" | "trailview-region" | "trailview-ground", ..] => {
                    "planner/trailview-ground"
                }
                ["planner", "trailview-colour", ..] => "planner/trailview-colour",
                ["planner", "fonts" | "offline" | "index" | "catalog", ..] => "planner/index",
                _ => panic!("{name} has no layer"),
            }
        };
        for step in &steps {
            assert_eq!(step.layer.name, layer(&step.name), "{}", step.name);
        }
        let named: BTreeSet<&str> = steps.iter().map(|step| step.layer.name).collect();
        assert_eq!(
            named.len(),
            23,
            "eighteen operator layers, the OSM of the region and the work layers of the routing: {named:?}"
        );

        // A target holds only client files: a step reads only those of a step of another layer that
        // a program reads, so another machine can bake it without baking that step again. A read of
        // an internal layer is exempt: a machine without it makes it from its sources, as the map
        // leaves split `device/osm` again. A read of the own layer is exempt: a new version of the
        // layer bakes both steps. The reads below bake their step again on such a machine: the
        // basemap grid holds the basemap whose roads the overlays follow in another form, and a new
        // OSM bakes both; the POI database is large, and its grid holds it in another form; the
        // landmark and peak content is compiled again from the `wiki` shards, which the target
        // holds; the TrailView ruleset step reads only the repository; the routing grid holds the
        // catalog cells of the route facts in another form, and the snow grid the snow archive of
        // the route facts.
        let mut unheld = Vec::new();
        for step in &steps {
            for input in &step.inputs {
                let Input::Step { name, files } = input else { continue };
                let read = steps.iter().find(|other| &other.name == name).unwrap();
                if read.layer.readers.is_empty() || read.layer.name == step.layer.name {
                    continue;
                }
                let paths = if files.is_empty() { &read.outputs } else { files };
                if !paths.iter().all(|path| read.client.includes(path)) {
                    unheld.push((step.name.as_str(), name.as_str()));
                }
            }
        }
        let exempt = [
            ("planner/overlays", "planner/basemap"),
            ("planner/search/pois", "device/landmark-content"),
            ("planner/search/pois", "device/peak-content"),
            ("planner/places", "planner/search/pois"),
            ("planner/trailview-material", "planner/trailview-rules"),
            ("planner/trailview-lithology", "planner/trailview-rules"),
            ("planner/trailview-region", "planner/trailview-rules"),
            ("planner/route-facts", "planner/routing"),
            ("planner/route-facts", "planner/snow"),
        ];
        assert_eq!(unheld, exempt, "a step reads files of another layer that no client reads");
    }

    /// A new version of `wiki` rebuilds the landmarks and what reads them, such as the search of
    /// the planner, and nothing of the maps, the terrain or the routing.
    #[test]
    fn a_new_wiki_version_stales_the_landmarks_and_the_search() {
        use obc_data::engine::state::{state, Environment, Newer, Verdict};
        let temp = temp("planner-wiki");
        let store = store(&temp, &[DAY]);
        crate::device::tests::with_model_areas(&store);
        let mut inputs = inputs(AREA, &[]);
        let listed = |inputs: &Inputs| {
            let mut steps = Planner.steps(&root(), inputs, &regions(), &store).unwrap().steps;
            let device = Device.steps_with_tool(&root(), inputs, &regions(), &store, Ok(())).unwrap().steps;
            steps.extend(device.into_iter().filter(|step| !step.name.ends_with("-content")));
            steps
        };
        let declared = |step: &Step| (step.name.clone(), crate::device::tests::declared(step, step.layer.format));
        let release = listed(&inputs).iter().map(declared).collect();
        let newer = crate::device::tests::wiki_in(&store, "2026-11-01");
        inputs.resolved.insert((obc_pack::step::WIKI.into(), Vec::new()), newer.clone());
        let environment = Environment { release, newer: Newer::new() };
        let states = state(&Store::at(temp.0.join("empty")), &listed(&inputs), &environment).unwrap();
        let stale: Vec<(&str, &str)> = states
            .iter()
            .filter(|layer| layer.state != Verdict::Ok)
            .map(|layer| (layer.layer.as_str(), layer.text.as_deref().unwrap()))
            .collect();
        let show = obc_data::prepared::show;
        let cause = format!("wiki {} → {}", show(&crate::device::tests::wiki(DAY).0), show(&newer));
        let expected = [
            ("device/landmarks", cause.as_str()),
            ("planner/search", "follows device/landmarks"),
            ("device/catalog", "follows device/landmarks"),
            ("planner/places", "follows planner/search"),
            ("planner/index", "follows planner/places"),
        ];
        assert_eq!(stale, expected);
    }

    #[test]
    fn a_box_and_trailview_features_need_osmium_in_the_plan() {
        let temp = temp("planner-osmium");
        let store = store(&temp, &["2026-10-01"]);
        let plan = |region: &str, layers: &[&str]| {
            Planner.steps_with_tool(&root(), &inputs(region, layers), &regions(), &store, Err("no osmium".into()))
        };
        assert!(plan(AREA, &[]).is_ok(), "one source area needs no Osmium");
        for plan in [plan(AREA, &["trailview-features"]), plan("boxed", &[])] {
            assert!(matches!(plan, Err(Unplanned::Invalid(reason)) if reason == "no osmium"));
        }
    }

    /// The key of each OSM step and of the terrain in a plan of `region`. The store gets the GLO-30
    /// tiles of the terrain, and the layers of the `terrain-osm` steps, which the key of the terrain
    /// reads.
    fn terrain_keys(store: &Store, region: &str, regions: &Regions) -> BTreeMap<String, Option<String>> {
        let steps = Planner.steps_with_tool(&root(), &inputs(region, &[]), regions, store, Ok(())).unwrap().steps;
        let terrain = steps.iter().find(|step| step.name == "planner/terrain").unwrap();
        let Input::Snapshot { version, params, .. } = &terrain.inputs[0] else { panic!("the GLO-30 tiles") };
        let tiles: Vec<_> = params.iter().map(|(_, tile)| (format!("{tile}.tif"), tile.clone().into_bytes())).collect();
        crate::device::tests::stored(store, GLO30, version, params, &tiles);
        let read = |name: &str| {
            ["planner/source/", "planner/terrain-osm"].iter().any(|prefix| name.starts_with(prefix))
                || name == "planner/terrain"
        };
        let (mut shapes, rest): (Vec<Step>, Vec<Step>) = steps
            .into_iter()
            .filter(|step| read(&step.name))
            .partition(|step| step.name.starts_with("planner/terrain-osm/"));
        let (root, http, kept) = (root(), obc_data::fetch::http::Http::new(), obc_data::engine::plan::Kept::new());
        let context = obc_data::engine::runs::Context {
            store,
            root: &root,
            sources: &[],
            http: &http,
            kept: &kept,
            served: &Default::default(),
            limits: obc_data::engine::runs::Limits::machine(),
        };
        let mut run = obc_data::engine::runs::Run::create(store, ["build", "test"]).unwrap();
        run.build(&context, &shapes, &obc_data::engine::plan::plan(store, &shapes).unwrap()).unwrap();
        run.finish(None).unwrap();
        shapes.extend(rest);
        let plan = obc_data::engine::plan::plan(store, &shapes).unwrap();
        plan.builds().map(|build| (build.step.clone(), build.key.clone())).collect()
    }

    /// The terrain reads `terrain-osm`, whose policy is `manual`: after a newer extract of
    /// `geofabrik-extracts`, the OSM of the planner has a new key and the terrain keeps its key.
    #[test]
    fn a_newer_extract_does_not_bake_the_terrain_again() {
        assert_eq!(embedded(TERRAIN_OSM).refresh, obc_data::sources::Refresh::Manual);
        let temp = temp("planner-pinned-osm");
        let store = store(&temp, &["2026-10-01"]);
        let before = terrain_keys(&store, AREA, &regions());
        let area = [("area".to_string(), AREA.to_string())];
        crate::device::tests::extracted(&store, "2026-10-08", &area, &format!("{AREA}-2026-10-08.osm.pbf"));
        let after = terrain_keys(&store, AREA, &regions());
        let osm = "planner/source/europe/test";
        assert_ne!(before[osm], after[osm], "the OSM reads the newer extract");
        assert!(before["planner/terrain"].is_some(), "the terrain has a key");
        assert_eq!(before["planner/terrain"], after["planner/terrain"], "the terrain keeps its extract");
    }

    /// The corners of each polygon of the GeoJSON multipolygon `polygon`: west, south, east, north.
    fn corners(polygon: &serde_json::Value) -> Vec<[f64; 4]> {
        let polygons = polygon["coordinates"].as_array().unwrap();
        let ring = |polygon: &serde_json::Value| polygon[0].as_array().unwrap().clone();
        let corners = polygons.iter().map(|polygon| {
            ring(polygon).iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |[w, s, e, n], point| {
                let (lon, lat) = (point[0].as_f64().unwrap(), point[1].as_f64().unwrap());
                [w.min(lon), s.min(lat), e.max(lon), n.max(lat)]
            })
        });
        corners.collect()
    }

    /// A box cuts its OSM to the bounds and 15 km around them, within ±180° and ±90°.
    #[test]
    fn a_box_cuts_its_osm_to_the_bounds_and_a_margin() {
        let temp = temp("planner-cut");
        let store = store(&temp, &["2026-10-01"]);
        let steps = Planner.steps(&root(), &inputs("boxed", &[]), &regions(), &store).unwrap().steps;
        let cut = steps.iter().find(|step| step.name == "planner/osm/bounds").unwrap();
        assert!(matches!(cut.run, Run::Rust(function) if function.name == functions::CUT.name));
        assert_eq!(corners(&cut.options["polygon"]), [[7.586129, 47.853636, 8.023871, 48.156364]]);
        let [west, south, east, north] = around([179.95, 89.8, 180., 89.95], 15_000.);
        assert_eq!((east, north), (180., 90.));
        assert!((-180.0..179.95).contains(&west) && (-90.0..89.8).contains(&south));
    }

    /// A release of an area near Freiburg and one near Boulder: its terrain and its roads read the
    /// GLO-30 squares near them, not the land between them.
    #[test]
    fn a_release_of_two_areas_far_apart_reads_only_their_ground() {
        let temp = temp("planner-far-apart");
        let store = store(&temp, &["2026-10-01"]);
        let far = [("area".to_string(), "north-america/test".to_string())];
        let poly = "test\n1\n -105.3 39.9\n -105.2 39.9\n -105.2 40.0\n -105.3 40.0\n -105.3 39.9\nEND\nEND\n";
        fetched(&store, "geofabrik-poly", "2026-10-01", &far, &[("north-america/test.poly".into(), poly.into())]);
        crate::device::tests::extracted(&store, "2026-10-01", &far, "north-america/test-2026-10-01.osm.pbf");
        let pbf = include_bytes!("../tests/data/planner.osm.pbf").to_vec();
        crate::device::tests::stored(
            &store,
            TERRAIN_OSM,
            "2026-10-01",
            &far,
            &[("north-america/test.osm.pbf".into(), pbf)],
        );
        // The tile list also names a square in the Atlantic, between the two.
        let squares = ["N47_00_E007", "N39_00_W106", "N45_00_W030"];
        let list: String = squares.iter().map(|square| format!("Copernicus_DSM_COG_10_{square}_00_DEM\n")).collect();
        fetched(&store, TILE_LIST, "2", &[], &[("tileList.txt".into(), list)]);
        let mut inputs = inputs("far-apart", &["route-facts"]);
        inputs.serving.insert((TILE_LIST.into(), Vec::new()), "2".into());

        let steps = Planner.steps_with_tool(&root(), &inputs, &regions(), &store, Ok(())).unwrap().steps;
        let step = |name: &str| steps.iter().find(|step| step.name == name).unwrap();
        for name in ["planner/terrain", "planner/routing-roads"] {
            let glo30 = |input: &&Input| matches!(input, Input::Snapshot { source, .. } if source == GLO30);
            let read: Vec<&str> = step(name).inputs.iter().filter(glo30).flat_map(tiles).collect();
            assert_eq!(read, ["N39_00_W106", "N47_00_E007"], "{name}");
        }
        // The route files and the search shards of the cells near them, the release and the pointer name the reach.
        let reach = step("planner/routing").options["areas"].clone();
        for name in [step::FACTS, "planner/search/pois/grid", "planner/search/addresses/grid", "planner/index"] {
            assert_eq!(step(name).options["areas"], reach, "{name}");
        }
        let areas: Vec<[f64; 4]> = serde_json::from_value(reach).unwrap();
        let terrain: Vec<[f64; 4]> = serde_json::from_value(step("planner/terrain").options["areas"].clone()).unwrap();
        assert_eq!(terrain, areas.iter().map(|area| zoom_10_neighbourhood(*area)).collect::<Vec<_>>());
        let (west, east): (Vec<&[f64; 4]>, Vec<&[f64; 4]>) = areas.iter().partition(|area| area[2] < -100.0);
        assert!(!west.is_empty() && east.iter().all(|area| area[0] > 6.0), "{areas:?}");
    }

    /// Two areas far apart: the release reads, bakes and cuts only their ground and its margin,
    /// not the box between them.
    #[test]
    fn two_areas_far_apart_read_and_cut_only_their_ground() {
        let outline = |[w, s, e, n]: [f64; 4]| {
            Coverage::parse_poly(&format!("a\n1\n {w} {s}\n {e} {s}\n {e} {n}\n {w} {n}\n {w} {s}\nEND\nEND\n"))
                .unwrap()
        };
        let (freiburg, boulder) = ([7.79, 47.99, 7.82, 48.02], [-105.3, 39.9, -105.2, 40.0]);
        let outlines = [outline(freiburg), outline(boulder)];
        let bounds = [-105.3, 39.9, 7.82, 48.02];
        let areas = reach(&outlines, bounds, 15_000.);
        let near = |area: &[f64; 4], [w, s, e, n]: [f64; 4]| {
            area[0] >= w - 0.7 && area[2] <= e + 0.7 && area[1] >= s - 0.5 && area[3] <= n + 0.5
        };
        assert!(areas.iter().all(|area| near(area, freiburg) || near(area, boulder)), "{areas:?}");
        assert!(areas.iter().any(|area| near(area, freiburg)) && areas.iter().any(|area| near(area, boulder)));

        // The tile list names land between the two; the release reads none of it.
        let stem = |square: &str| format!("Copernicus_DSM_COG_10_{square}_00_DEM");
        let land = ["N47_00_E007", "N48_00_E007", "N39_00_W106", "N40_00_W106", "N45_00_W050", "N46_00_E000"];
        let land: Vec<String> = land.iter().map(|square| stem(square)).collect();
        let land: HashSet<&str> = land.iter().map(String::as_str).collect();
        let [Input::Snapshot { params, .. }] = &super::tiles(&areas, &land, "1")[..] else {
            panic!("one GLO-30 input")
        };
        let read: Vec<&str> =
            params.iter().map(|(_, tile)| tile.trim_start_matches("Copernicus_DSM_COG_10_")).collect();
        assert_eq!(read, ["N39_00_W106_00_DEM", "N40_00_W106_00_DEM", "N47_00_E007_00_DEM", "N48_00_E007_00_DEM"]);

        let cut = boxes_polygon(&outlines, 15_000.).unwrap();
        let cut = corners(&cut);
        assert_eq!(cut.len(), 2, "one box around each area: {cut:?}");
        assert!(cut.iter().all(|area| near(area, freiburg) || near(area, boulder)));

        // An island across the antimeridian is two rings, one at each edge of the map.
        let poly = "a\n1\n 179.5 51\n 180 51\n 180 52\n 179.5 52\n 179.5 51\nEND\n2\n -180 51\n -179.5 51\n -179.5 52\n -180 52\n -180 51\nEND\nEND\n";
        let areas = reach(&[Coverage::parse_poly(poly).unwrap()], [-180., 51., 180., 52.], 15_000.);
        assert!(areas.iter().all(|area| area[2] <= -179.0 || area[0] >= 179.0), "{areas:?}");
    }

    #[test]
    fn snow_reads_the_seasons_of_the_blocks_of_the_region_and_credits_hr_wsi_inside_its_extent() {
        use obc_data::store::sha256_hex;

        let temp = temp("planner-snow-files");
        let store = Store::at(temp.0.join("store"));
        let mut inputs = Inputs::default();
        let mut pin = |manifest: &Manifest| {
            let bytes = manifest.canonical();
            let pinned = format!("2026-10-01/{}", sha256_hex(&bytes));
            inputs.resolved.insert(("snow".into(), Vec::new()), pinned.clone());
            fetched(&store, "snow", &pinned, &[], &[(MANIFEST.into(), String::from_utf8(bytes).unwrap())]);
            inputs.clone()
        };
        let read = |inputs: &Inputs, [west, south, east, north]: [f64; 4]| {
            let outline = Coverage::parse_poly(&crate::device::box_poly(&Bbox { west, south, east, north })).unwrap();
            snow(inputs, &store, ([west, south, east, north], &outline), [2016, 2025], &mut Vec::new())
        };
        let format = crate::snow_reference::FORMAT;

        // A box across 11.25° E reads the blocks 33, 22 and 34, 22, and not 34, 21.
        let inputs = pin(&snow_manifest(format, &[(33, 22), (34, 22), (34, 21)], &[]));
        let step = read(&inputs, [11.0, 47.0, 11.5, 47.5]).unwrap().unwrap();
        let [Input::Snapshot { files, .. }] = &step.inputs[..] else { panic!("one snapshot") };
        let both = crate::snow_reference::files(&[(33, 22), (34, 22)].into(), 2016..=2025);
        assert_eq!(files, &both.into_iter().collect::<Vec<_>>());
        assert_eq!(step.options["year"], 2026);
        assert!(step.options["attribution"].as_str().unwrap().starts_with("© European Union"));

        let inputs = pin(&snow_manifest(format, &[(33, 22)], &["2025/33/22.pmtiles"]));
        let Err(Unplanned::Invalid(message)) = read(&inputs, [11.0, 47.0, 11.1, 47.1]) else {
            panic!("a version without a season refuses")
        };
        assert!(message.contains("does not cover") && message.contains("obc data source prepare snow"), "{message}");

        // Colorado is outside the extent of HR-WSI.
        let inputs = pin(&snow_manifest(format, &[(13, 24)], &[]));
        let step = read(&inputs, [-106.0, 39.5, -105.5, 40.0]).unwrap().unwrap();
        assert!(step.options["attribution"].as_str().unwrap().starts_with("MODIS"));
    }

    #[test]
    fn trailview_ground_reads_the_ruleset_step_and_each_archive_has_a_grid() {
        let temp = temp("planner-trailview");
        let store = store(&temp, &["2026-10-01"]);
        let steps = |layers: &[&str]| {
            let inputs = resolved(inputs(AREA, layers), &regions(), &store);
            Planner.steps(&root(), &inputs, &regions(), &store).map(|listed| listed.steps)
        };
        let result = steps(&["trailview-ground"]);
        assert!(matches!(result, Err(Unplanned::Invalid(reason)) if reason.contains("reads trailview-rules")));
        let steps = steps(&["trailview-rules", "trailview-ground", "trailview-colour"]).unwrap();
        let get = |name: &str| steps.iter().find(|step| step.name == name).unwrap();
        let rules = get("planner/trailview-rules");
        assert_eq!(rules.options["ruleset"], json!(ruleset(&root()).unwrap()));
        let read = |step: &Step| {
            step.inputs
                .iter()
                .map(|input| match input {
                    Input::Snapshot { source, params, .. } => format!("{source}{params:?}"),
                    Input::Step { name, files } => format!("{name}{files:?}"),
                })
                .collect::<Vec<_>>()
        };
        let ground = obc_data::ground::Ground::load(&root()).unwrap();
        let lbm = ground.material.sources.iter().find(|step| step.source == "land-cover-de").unwrap();
        assert_eq!(
            read(get("planner/trailview-material")),
            [
                r#"planner/trailview-rules["materials.json", "ground.json"]"#,
                r#"planner/trailview-lithology["lithology.pmtiles"]"#,
                r#"esa-worldcover[("tile", "N45E006")]"#,
                "colour[]",
                r#"planner/osm["osm.pbf"]"#,
                "corine-land-cover[]",
                &format!(r#"land-cover-de[("bbox", "7.79,47.99,7.82,48.02"), ("ground", "{}")]"#, lbm.capture_digest()),
                r#"rpg-fr[("part", "RPG_4-0__GPKG_LAMB93_R44_2025-01-01")]"#,
            ]
        );
        assert_eq!(
            read(get("planner/trailview-lithology")),
            [
                r#"planner/trailview-rules["materials.json", "ground.json"]"#,
                "igme5000[]",
                "egdi-geology[]",
                "geology-de[]"
            ]
        );
        assert_eq!(read(get("planner/trailview-region")), [r#"planner/trailview-rules["regions.json"]"#]);
        assert_eq!(
            read(get("planner/trailview-ground")),
            [
                r#"planner/trailview-material["material.pmtiles"]"#,
                r#"planner/trailview-lithology["lithology.pmtiles"]"#,
                r#"planner/trailview-region["region.pmtiles"]"#,
            ]
        );
        assert_eq!(worldcover_squares([7.79, 47.99, 7.82, 48.02]), ["N45E006", "N48E006"]);
        let grids: Vec<(&str, &serde_json::Value)> = steps
            .iter()
            .filter(|step| step.name.starts_with("planner/trailview") && step.name.ends_with("/grid"))
            .map(|step| (step.name.as_str(), &step.options["kind"]))
            .collect();
        assert_eq!(grids.len(), 6, "the ruleset, the ground archive and four colour archives: {grids:?}");
        let colour = get("planner/trailview-colour");
        let [Input::Snapshot { source, files, .. }] = &colour.inputs[..] else { panic!("one snapshot") };
        assert_eq!((source.as_str(), files), ("colour", &colour_files().into_iter().collect::<Vec<_>>()));
        assert_eq!(get("planner/trailview-material").options["year"], 2025);
        let q1 = get("planner/trailview-colour/q1/grid");
        assert_eq!(read(q1), [r#"planner/trailview-colour["q1.pmtiles"]"#]);
        let index = get("planner/index");
        assert!(index
            .inputs
            .iter()
            .any(|input| matches!(input, Input::Step { name, .. } if name == "planner/trailview-colour/q4/grid")));
    }

    #[test]
    fn a_ground_step_reads_each_source_once_and_a_national_map_only_where_its_extent_meets_the_bounds() {
        let chains = obc_data::ground::Ground::load(&root()).unwrap();
        let kerry = [-9.8, 51.9, -9.6, 52.1];
        let ids =
            |chain| ground_sources(chain, kerry).unwrap().iter().map(|step| step.source.clone()).collect::<Vec<_>>();
        assert_eq!(
            ids(&chains.material.sources),
            [
                "esa-worldcover",
                "colour",
                "osm-planet",
                "land-cover-ie",
                "corine-land-cover",
                "geology-ie",
                "habitats-ie-ssco"
            ]
        );
        assert_eq!(ids(&chains.lithology.sources), ["igme5000", "egdi-geology", "geology-ie"]);
        let unknown: obc_data::ground::Ground =
            serde_json::from_str(r#"{"material": {"sources": [{"source": "nowhere"}]}, "lithology": {"sources": []}}"#)
                .unwrap();
        let refused = ground_sources(&unknown.material.sources, kerry).unwrap_err();
        assert!(
            matches!(refused, Unplanned::Invalid(reason) if reason.contains("`nowhere`, which data/sources.toml lacks"))
        );
    }

    #[test]
    fn a_national_map_is_captured_over_the_box_and_corine_is_one_file() {
        let temp = temp("planner-trailview-kerry");
        let store = store(&temp, &[]);
        let (kerry, config) = ([-9.8, 51.9, -9.6, 52.1], TrailView { colour_year: 2025, colour: "test".into() });
        let on = |layer: &str| ["trailview-rules", "trailview-ground"].contains(&layer);
        let mut inputs = inputs(AREA, &[]);
        let mut wanted = Vec::new();
        let [west, south, east, north] = kerry;
        let outline = Coverage::parse_poly(&crate::device::box_poly(&Bbox { west, south, east, north })).unwrap();
        let kerry = (kerry, &outline);
        trailview(&root(), &inputs, &store, &on, kerry, &config, &mut wanted).unwrap();
        wanted.iter().for_each(|wanted| inputs.resolve(wanted, "2026-10-01".into()));
        let steps = trailview(&root(), &inputs, &store, &on, kerry, &config, &mut Vec::new()).unwrap();
        let material = steps.iter().find(|step| step.name == "planner/trailview-material").unwrap();
        let read = |id: &str| {
            material.inputs.iter().find_map(|input| match input {
                Input::Snapshot { source, params, .. } if source == id => Some(params.clone()),
                _ => None,
            })
        };
        let digest = obc_data::ground::Ground::load(&root()).unwrap().entry("land-cover-ie").unwrap().capture_digest();
        let bbox = ("bbox".to_string(), "-9.8,51.9,-9.6,52.1".to_string());
        assert_eq!(read("land-cover-ie"), Some(vec![bbox, ("ground".to_string(), digest)]));
        assert_eq!(read("corine-land-cover"), Some(Vec::new()));
    }

    #[test]
    fn snow_has_a_grid_for_each_archive() {
        let temp = temp("planner-snow-grids");
        let store = store(&temp, &["2026-10-01"]);
        let inputs = resolved(inputs(AREA, &["snow"]), &regions(), &store);
        let steps = Planner.steps(&root(), &inputs, &regions(), &store).unwrap().steps;
        let get = |name: &str| steps.iter().find(|step| step.name == name).unwrap();
        let snow = get("planner/snow");
        assert_eq!(snow.outputs, ["snow.pmtiles", "snow-levels.pmtiles", "snow-seasons.pmtiles"]);
        assert_eq!(snow.client, Client::None);
        for kind in SNOW_ARCHIVES {
            let grid = get(&format!("planner/snow/{kind}/grid"));
            let [Input::Step { name, files }] = &grid.inputs[..] else { panic!("{} reads one step", grid.name) };
            assert_eq!((name.as_str(), &files[..]), ("planner/snow", &[format!("{kind}.pmtiles")][..]));
            assert_eq!((&grid.options["kind"], &grid.options["step"]), (&json!(kind), &json!("planner/snow")));
        }
        let index = get("planner/index");
        let reads =
            |grid: &str| index.inputs.iter().any(|input| matches!(input, Input::Step { name, .. } if name == grid));
        assert!(SNOW_ARCHIVES.iter().all(|kind| reads(&format!("planner/snow/{kind}/grid"))));
    }

    #[test]
    fn climate_changes_only_its_steps_and_the_final_index() {
        let temp = temp("planner-climate");
        let store = store(&temp, &["2026-10-01"]);
        let steps = |layers: &[&str]| {
            let inputs = resolved(inputs(AREA, layers), &regions(), &store);
            Planner.steps(&root(), &inputs, &regions(), &store).unwrap().steps
        };
        let (without, with) = (steps(&[]), steps(&["climate"]));
        let changed: Vec<&str> = with
            .iter()
            .filter(|step| {
                without
                    .iter()
                    .find(|before| before.name == step.name)
                    .is_none_or(|before| obc_data::engine::recipe(before) != obc_data::engine::recipe(step))
            })
            .map(|step| step.name.as_str())
            .collect();
        assert_eq!(changed, ["planner/climate", "planner/climate/grid", "planner/index", "planner/catalog"]);
        let index = with.iter().find(|step| step.name == "planner/index").unwrap();
        assert!(index
            .inputs
            .iter()
            .all(|input| matches!(input, Input::Step { files, .. } if files == &["index.json"])));
    }
}
