//! The planner routing steps of `obc data`. Three work layers hold the bake up to the package, so
//! that a stop or a new profile list repeats only the steps after it: `planner/routing-source`
//! (the OSM objects with their facts), `planner/routing-roads` (the roads with their terrain and
//! their topology) and `planner/routing-costs` (the costs of each profile). `planner/routing-ways`
//! writes the stretches of the ways with their steepness and trail grades. `planner/routing`
//! writes the package of format 10, its overlay index, its route catalog and the routes of each
//! grid cell. `planner/routing/cells/grid` publishes the files of the package.
//! `planner/route-facts` writes the facts of the routes of each grid cell.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use obc_data::engine::Request;
use obc_data::pmtiles::Archive;
use obc_dem::planner::{Recent, Terrain};
use serde_json::{json, Value};

use crate::base::Topology;
use crate::column::Layout;
use crate::facts::{places::Places, shares::Roads, Route};
use crate::osm::{Counts, Source};
use crate::source::{Data, Sets};
use crate::tables::{self, Tables};
use crate::work::{Guard, OWN_BYTES};
use crate::{catalog, grid, overlays, Costs, Graph, SETS};

/// The step of the source layer. The last part of the name of a work layer names its folder.
pub const SOURCE: &str = "planner/routing-source";
pub const ROADS: &str = "planner/routing-roads";
pub const COSTS: &str = "planner/routing-costs";
pub const WAYS: &str = "planner/routing-ways";
pub const FACTS: &str = "planner/route-facts";
pub const ROUTE_SOURCES: &str = "planner/route-sources";

fn text(options: &Value, name: &str) -> Result<String, String> {
    options[name].as_str().map(str::to_string).ok_or(format!("option `{name}` is not a string"))
}

fn list(options: &Value, name: &str) -> Result<Vec<String>, String> {
    let values = options[name].as_array().ok_or(format!("option `{name}` is not a list"))?;
    values
        .iter()
        .map(|value| value.as_str().map(str::to_string).ok_or(format!("option `{name}` lists a non-string")))
        .collect()
}

/// The option `cell_sizes`: the largest number of junctions in a cell of level 1, 2, ….
fn cell_sizes(options: &Value) -> Result<Vec<u32>, String> {
    let values = options["cell_sizes"].as_array().ok_or("option `cell_sizes` is not a list")?;
    let sizes = values
        .iter()
        .map(|value| value.as_u64().and_then(|size| u32::try_from(size).ok()))
        .collect::<Option<Vec<_>>>()
        .ok_or("option `cell_sizes` lists a value that is not a 32-bit count")?;
    crate::partition::check_sizes(&sizes)?;
    Ok(sizes)
}

/// The option `download_level`: the level of the download cells of format 10.
fn download_level(options: &Value) -> Result<u8, String> {
    crate::cells::download_level(options["download_level"].as_u64().ok_or("option `download_level` is not a number")?)
}

/// Starts the memory guard with the stage `first`, and reads the page budget first, so that a bad
/// value fails before the work.
fn start(first: &'static str) -> Result<Guard, String> {
    let guard = Guard::start(first, OWN_BYTES);
    let (budget, source) = crate::work::page_budget()?;
    eprintln!("Page budget: {} MiB, from {source}", budget >> 20);
    Ok(guard)
}

/// The folder of the layer of a work step in its output: the last part of the step name.
pub fn folder_name(step: &str) -> &str {
    step.rsplit('-').next().expect("a step name")
}

/// The folder of the input layer of `step`, by the names of its files in the folder.
fn folder(request: &Request, step: &str) -> Result<Layout, String> {
    let files = request.layers.get(step).ok_or(format!("the step reads no layer {step}"))?;
    let prefix = format!("{}/", folder_name(step));
    let paths = files.iter().filter_map(|(path, object)| Some((path.strip_prefix(&prefix)?.into(), object.clone())));
    Layout::read(paths.collect())
}

/// The new folder of the layer of `step` in the output.
fn output(request: &Request, step: &str) -> Result<Layout, String> {
    Layout::create(&request.output.join(folder_name(step)))
}

fn read_json(layout: &Layout, name: &str) -> Result<Value, String> {
    let path = layout.path(name)?;
    let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("{name}: {e}"))
}

fn write(layout: &Layout, name: &str, bytes: &[u8]) -> Result<(), String> {
    let path = layout.path(name)?;
    fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

fn read_sets(layout: &Layout) -> Result<Sets, String> {
    let path = layout.path(SETS)?;
    Sets::from_bytes(&fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?)
}

fn strings(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
}

/// The source step. It reads the OSM files of its input layer and the option `bounds`. The layer
/// `source/` holds the ways with their node references and facts, the relations, the present node
/// members, the turn rules of the relations (`rules`), the closure sets, and `source.json`: the
/// counts of the import so far and the SHA-256 of each OSM file, which `layer_files` gives.
pub fn source(request: &Request) -> Result<(), String> {
    let guard = start("import")?;
    let bounds = obc_dem::step::bounds(&request.options)?;
    let (mut inputs, mut sha256) = (Vec::<PathBuf>::new(), Vec::new());
    for (step, files) in &request.layers {
        for (path, object) in files {
            let record = request.layer_files.get(step).into_iter().flatten().find(|file| &file.path == path);
            sha256.push(record.ok_or(format!("the request gives no SHA-256 of {step}/{path}"))?.sha256.clone());
            inputs.push(object.clone());
        }
    }
    eprintln!("Importing the source");
    let Source { osm, sets, rules, counts } = crate::osm::source(&inputs, bounds)?;
    let mut layout = output(request, SOURCE)?;
    osm.save(&mut layout)?;
    layout.save("rules", rules)?;
    write(&layout, SETS, &sets.to_bytes())?;
    write(&layout, "source.json", json!({"counts": counts, "sha256": sha256}).to_string().as_bytes())?;
    layout.finish()?;
    guard.write(request, json!({}))
}

/// The roads step. It reads the source layer, the terrain of its bounds and, when the request
/// has it, the layer `planner/reference`: the heights of the planner terrain without its shapes.
/// The options are `bounds`, `terrain_attribution`, the credit of GLO-30, and `cell_sizes`
/// (`partition::check_sizes`). The layer `roads/` holds the junctions and the roads in their final
/// order, the roads with their heights, the cells with their sizes (`partition::Cells`), the
/// forbidden turns, the closure sets with those of the roads, the topology (`first`, `head`), and
/// `roads.json`: the warnings of `package.json` and the identities of its inputs, the OSM files and
/// then the terrain.
pub fn roads(request: &Request) -> Result<(), String> {
    let sizes = cell_sizes(&request.options)?;
    let guard = start("import")?;
    let bounds = obc_dem::step::bounds(&request.options)?;
    let credit = text(&request.options, "terrain_attribution")?;
    let source = folder(request, SOURCE)?;
    let summary = read_json(&source, "source.json")?;
    let counts: Counts = serde_json::from_value(summary["counts"].clone()).map_err(|e| e.to_string())?;
    let rules = source.open("rules")?;
    let source = Source { osm: Data::open(&source)?, sets: read_sets(&source)?, rules, counts };
    let reference = obc_dem::step::reference(request)?;
    let terrain = Terrain::open(&obc_dem::step::glo30(request, bounds), &credit, reference.as_deref(), bounds)?;
    eprintln!("Building the roads");
    let heights = crate::terrain::heights(&terrain);
    let mut graph = crate::osm::roads(source, &sizes, Some(&heights))?;
    let mut warnings = std::mem::take(&mut graph.warnings);
    warnings.retain(|w| !w.starts_with("No DEM applied"));
    warnings.push(crate::terrain::WARNING.into());
    warnings.extend(terrain.attribution());
    let mut identities = strings(&summary["sha256"]);
    identities.extend(terrain.identities()?);
    // The decoded squares and tiles are not needed after the heights.
    drop(heights);
    drop(terrain);
    let topology = Topology::new(&graph.roads, graph.points.len())?;
    let mut layout = output(request, ROADS)?;
    layout.save("first", topology.first)?;
    layout.save("head", topology.head)?;
    write(&layout, "roads.json", json!({"warnings": warnings, "identities": identities}).to_string().as_bytes())?;
    graph.save(&mut layout)?;
    layout.finish()?;
    guard.write(request, json!({}))
}

/// The graph of the source and the roads layers, its topology, and the identities of its inputs.
fn graph(request: &Request) -> Result<(Graph, Topology, Vec<String>), String> {
    let osm = Data::open(&folder(request, SOURCE)?)?;
    let roads = folder(request, ROADS)?;
    let summary = read_json(&roads, "roads.json")?;
    let graph = Graph::open(&roads, osm, strings(&summary["warnings"]))?;
    let topology = Topology { first: roads.open("first")?, head: roads.open("head")? };
    if topology.first.len() != graph.roads.len() + 1 {
        return Err("the topology has another number of roads than the roads".into());
    }
    Ok((graph, topology, strings(&summary["identities"])))
}

/// The graph, the topology, the costs and the cost tables of a roads layer and a costs layer in the
/// folders `roads` and `costs`, without the source objects: the input of `cells::write` for a tool.
pub fn layers(roads: &Path, costs: &Path) -> Result<(Graph, Topology, Costs, Tables), String> {
    let read = |dir: &Path| {
        let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let paths = entries
            .map(|entry| entry.map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path())))
            .collect::<Result<_, _>>()
            .map_err(|e| e.to_string())?;
        Layout::read(paths)
    };
    let roads = read(roads)?;
    let summary = read_json(&roads, "roads.json")?;
    let graph = Graph::open(&roads, Data::default(), strings(&summary["warnings"]))?;
    let topology = Topology { first: roads.open("first")?, head: roads.open("head")? };
    let layout = read(costs)?;
    let costs = Costs::open(&layout)?;
    let tables = Tables::open(&layout, graph.cells.levels(), costs.profiles.len())?;
    Ok((graph, topology, costs, tables))
}

/// The costs step. It reads the source and the roads layers and the option `profiles`, the profile
/// IDs or `all`; its option `bounds` is only part of its key. The layer `costs/` holds the costs of each profile
/// (`Costs::save`) and the cost tables of each level (`Tables::save`).
pub fn costs(request: &Request) -> Result<(), String> {
    let guard = start("open")?;
    let names = list(&request.options, "profiles")?;
    let profiles = crate::profiles(&names.iter().map(String::as_str).collect::<Vec<_>>())?;
    let (graph, topology, _) = graph(request)?;
    crate::check(&graph, &profiles)?;
    eprintln!("Preparing {} profiles for {} directed roads", profiles.len(), graph.roads.len());
    let costs = crate::costs(&graph, &topology, &profiles)?;
    Guard::stage("tables");
    eprintln!("Building the cost tables");
    let (first, head) = (topology.first.values(), topology.head.values());
    let tables = tables::build(&graph.cells, first, head, &costs.columns(), tables::COLUMNS_FROM)?;
    let mut layout = output(request, COSTS)?;
    costs.save(&mut layout)?;
    tables.save(&mut layout)?;
    layout.finish()?;
    guard.write(request, json!({}))
}

/// The ways step. It reads the source and the roads layers. The layer `ways/` holds `ways.sqlite`
/// (`ways::write`). Its metrics are the counts of the ways and of the stretches, and the share of
/// the length without a steepness class.
pub fn ways(request: &Request) -> Result<(), String> {
    let guard = start("open")?;
    let (graph, _, _) = graph(request)?;
    Guard::stage("ways");
    eprintln!("Writing the stretches of {} directed roads", graph.roads.len());
    let folder = request.output.join(folder_name(WAYS));
    fs::create_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let report = crate::ways::write(&folder.join(crate::ways::FILE), &graph)?;
    let unclassified = report.unclassified_m / report.length_m.max(1.0);
    let metrics = json!({"ways": report.ways, "stretches": report.stretches, "unclassified_share": unclassified});
    guard.write(request, metrics)
}

/// The package step. It reads the three work layers, the options `region`, `bounds`, `areas`,
/// `attribution`, the credit of the OSM data, and `download_level`, and, when the request has it,
/// `route-sources.json` of the layer `planner/route-sources`: the routes of the second sources.
/// The layer:
///
/// - `routing/`: `overlays.sqlite` and `route-catalog.json`;
/// - `cells/`: the objects, `package.json` and `directory.bin` of the package (`cells::write`);
/// - `routes/<cell>.json`: the routes of each grid cell of [`grid::cells_in`];
/// - `routes/trails/<cell>.json`: the far file of each such cell at `grid::TRAIL_ZOOM`;
/// - `routes/long/<id>.json`: the record of each trail.
///
/// Its metrics are the report of the route catalog and `trail_files`, the sizes of the trail files.
pub fn step(request: &Request) -> Result<(), String> {
    let options = &request.options;
    let guard = start("open")?;
    let bounds = obc_dem::step::bounds(options)?;
    let areas = obc_dem::step::boxes(options, "areas")?;
    let (region, attribution) = (text(options, "region")?, text(options, "attribution")?);
    let level = download_level(options)?;
    let costs = Costs::open(&folder(request, COSTS)?)?;
    catalog::check(&costs.profiles)?;
    let (mut graph, topology, identities) = graph(request)?;
    let routing = request.output.join("routing");
    fs::create_dir(&routing).map_err(|e| format!("{}: {e}", routing.display()))?;
    let info = crate::cells::Info { region, bounds, source_sha256: identities, attribution };
    Guard::stage("cells");
    eprintln!("Writing the package of {} profiles", costs.profiles.len());
    let tables = Tables::open(&folder(request, COSTS)?, graph.cells.levels(), costs.profiles.len())?;
    let input = crate::cells::Input {
        graph: &graph,
        topology: &topology,
        costs: &costs,
        tables: &tables,
        download_level: level,
        info,
        level: crate::cells::LEVEL,
    };
    let cells = request.output.join("cells");
    let summary = crate::cells::write(&input, &cells)?;
    eprintln!("Cells: {}", summary.to_json());
    drop((costs, tables, topology));
    // The overlay index and the route catalog read only the source objects. The road graph is
    // freed here, so the catalog routers get its memory.
    let osm = std::mem::take(&mut graph.osm);
    drop(graph);
    Guard::stage("overlays");
    eprintln!("Writing the overlay index");
    overlays::write(&routing.join(overlays::FILE), &summary.identity, bounds, &osm)?;
    Guard::exempt("catalog");
    eprintln!("Writing the route catalog");
    let sources = request.layers.get(ROUTE_SOURCES).and_then(|files| files.get(catalog::sources::FILE));
    let walks = if let Some(files) = request.layers.get("planner/osm/bounds") {
        let pbf = files.get("osm.pbf").ok_or("missing bounded osm.pbf")?;
        let credit = text(options, "terrain_attribution")?;
        let reference = obc_dem::step::reference(request)?;
        let terrain = Terrain::open(&obc_dem::step::glo30(request, bounds), &credit, reference.as_deref(), bounds)?;
        let mut recent = Recent::default();
        let canopy = archive(request, "planner/trailview-canopy", "trailview-canopy.pmtiles")?;
        Some(catalog::loops::candidates(&osm, pbf, canopy.as_ref(), |p| terrain.height(p[1], p[0], &mut recent))?)
    } else {
        None
    };
    let (trails, report) = catalog::write(&routing, &cells, osm, sources.map(PathBuf::as_path), walks)?;
    let cells = grid::cells_in(bounds, &areas, grid::ZOOM);
    let catalog = fs::read(routing.join(catalog::FILE)).map_err(|e| e.to_string())?;
    let catalog: Value = serde_json::from_slice(&catalog).map_err(|e| e.to_string())?;
    let ids: Vec<&str> = cells.iter().map(|(id, _)| id.as_str()).collect();
    let routes = request.output.join("routes");
    let files = |folder: &Path, documents: Vec<(String, Value)>| -> Result<Vec<(String, usize)>, String> {
        fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let sizes = documents.into_iter().map(|(name, document)| {
            let bytes = grid::file_bytes(&document);
            fs::write(folder.join(format!("{name}.json")), &bytes).map_err(|e| e.to_string())?;
            Ok((name, bytes.len()))
        });
        sizes.collect()
    };
    files(&routes, grid::route_tiles(&catalog, &ids)?.into_iter().collect())?;
    let far_cells = grid::cells_in(bounds, &areas, grid::TRAIL_ZOOM);
    let far_ids: Vec<&str> = far_cells.iter().map(|(id, _)| id.as_str()).collect();
    let entries: Vec<&Value> = trails.iter().map(|(entry, _)| entry).collect();
    let far = grid::trail_tiles(&entries, &far_ids, catalog::trails::TRAIL_FILE_BYTES)?;
    let tolerances: BTreeMap<String, Value> =
        far.iter().map(|(cell, file)| (cell.clone(), file["tolerance_m"].clone())).collect();
    let far = files(&routes.join("trails"), far.into_iter().collect())?;
    let long =
        trails.into_iter().map(|(entry, record)| (entry["id"].to_string(), json!({"format": 1, "routes": [record]})));
    let long = files(&routes.join("long"), long.collect())?;
    let largest = |files: &[(String, usize)]| files.iter().map(|f| f.1).max().unwrap_or(0);
    let mut metrics = report.to_json();
    metrics["trail_files"] = json!({
        "far_files": far.len(), "largest_far_bytes": largest(&far), "tolerances_m": tolerances,
        "record_files": long.len(), "largest_record_bytes": largest(&long),
    });
    guard.write(request, metrics)
}

/// The grid step of the package. It reads `cells/` of `planner/routing` and writes `objects/`, each
/// file under its SHA-256, and `index.json` with the files `routing/package.json`,
/// `routing/directory.bin` and `routing/objects/SHA256`, each with the transport `identity`, and
/// `metadata`: `region`, `bounds`, `source_sha256` and the sorted profile names of `package.json`.
pub fn cells_step(request: &Request) -> Result<(), String> {
    const STEP: &str = "planner/routing";
    let files = request.layers.get(STEP).ok_or("the step reads no planner/routing")?;
    let records = request.layer_files.get(STEP).ok_or("the request gives no receipts of planner/routing")?;
    let records: std::collections::HashMap<&str, _> = records.iter().map(|file| (file.path.as_str(), file)).collect();
    let objects = request.output.join("objects");
    fs::create_dir_all(&objects).map_err(|e| format!("{}: {e}", objects.display()))?;
    let mut index = serde_json::Map::new();
    let mut metadata = None;
    for (path, source) in files {
        let Some(name) = path.strip_prefix("cells/") else { continue };
        let record = records.get(path.as_str()).ok_or(format!("no receipt of {path}"))?;
        if name == crate::cells::PACKAGE {
            let bytes = fs::read(source).map_err(|e| format!("{}: {e}", source.display()))?;
            let info: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))?;
            let mut profiles: Vec<&str> = info["profiles"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|entry| entry["profile"]["name"].as_str())
                .collect();
            profiles.sort_unstable();
            metadata = Some(json!({
                "region": info["region"], "bounds": info["bounds"], "source_sha256": info["source_sha256"],
                "profiles": profiles,
            }));
        }
        let logical = match name {
            crate::cells::PACKAGE | crate::cells::DIRECTORY => format!("routing/{name}"),
            object if object == record.sha256 => format!("routing/objects/{object}"),
            _ => return Err(format!("{path} is not named by its SHA-256")),
        };
        let target = objects.join(&record.sha256);
        if !target.exists() && fs::hard_link(source, &target).is_err() {
            fs::copy(source, &target).map_err(|e| format!("{}: {e}", target.display()))?;
        }
        let transport = json!({"bytes": record.size, "sha256": record.sha256, "encoding": "identity"});
        index.insert(logical, json!({"bytes": record.size, "sha256": record.sha256, "transport": transport}));
    }
    for name in [crate::cells::PACKAGE, crate::cells::DIRECTORY] {
        if !index.contains_key(&format!("routing/{name}")) {
            return Err(format!("planner/routing has no cells/{name}"));
        }
    }
    let count = index.len();
    let document = json!({"format": 1, "kind": "routing-cells", "files": index, "metadata": metadata});
    let document = crate::sort_keys(document);
    let mut bytes = serde_json::to_vec(&document).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    fs::write(request.output.join("index.json"), bytes).map_err(|e| e.to_string())?;
    fs::write(&request.metrics, json!({"files": count}).to_string()).map_err(|e| e.to_string())
}

/// The route records of the catalog cells, for the route facts.
struct Catalog {
    /// Each record with a line once, by id.
    routes: Vec<Route>,
    /// The ids of the records of each cell file.
    cells: BTreeMap<String, Vec<i64>>,
    /// The size of each cell file.
    bytes: Vec<usize>,
    /// The routes of kind `hiking` or `foot`, and of them those with no `hardest`.
    hiking: usize,
    ungraded: usize,
}

/// The catalog of the files `routes/<cell>.json` of the routing layer `files` for each of
/// `cells`. The far files and the trail record files do not count.
fn catalog(files: &BTreeMap<String, PathBuf>, cells: impl IntoIterator<Item = String>) -> Result<Catalog, String> {
    let cells = cells.into_iter().map(|id| (id, Vec::new())).collect();
    let mut catalog = Catalog { routes: Vec::new(), cells, bytes: Vec::new(), hiking: 0, ungraded: 0 };
    let mut routes = BTreeMap::new();
    for (path, object) in files {
        let name = path.strip_prefix("routes/").and_then(|name| name.strip_suffix(".json"));
        let Some(ids) = name.and_then(|name| catalog.cells.get_mut(name)) else { continue };
        let bytes = fs::read(object).map_err(|e| format!("{path}: {e}"))?;
        catalog.bytes.push(bytes.len());
        let file: Value = serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))?;
        for record in file["routes"].as_array().into_iter().flatten() {
            let id = record["id"].as_i64().ok_or(format!("{path}: a record has no id"))?;
            ids.push(id);
            if routes.contains_key(&id) {
                continue;
            }
            if let Some(route) = Route::read(record)? {
                if matches!(route.kind.as_str(), "hiking" | "foot") {
                    catalog.hiking += 1;
                    catalog.ungraded += usize::from(record.get("hardest").is_none());
                }
                routes.insert(id, route);
            }
        }
    }
    catalog.routes = routes.into_values().collect();
    Ok(catalog)
}

fn archive(request: &Request, layer: &str, file: &str) -> Result<Option<Archive>, String> {
    let path = request.layers.get(layer).and_then(|files| files.get(file));
    path.map(|path| Archive::open(path).map_err(|e| format!("{}: {e}", path.display()))).transpose()
}

/// The route facts step. It reads the OSM extract of `planner/osm/bounds`, the source layer, the
/// cell files of `planner/routing`, the GLO-30 tiles of its bounds and, when the request has them,
/// the canopy archive of `planner/trailview-canopy` and `snow-seasons.pmtiles` of `planner/snow`.
/// The options are `bounds`, `areas` and `terrain_attribution`, the credit of GLO-30. The layer
/// `facts/` holds the facts file of each grid cell of [`grid::cells_in`]. Its metrics are `facts::report`, the counts of the places and of the extract, the
/// sizes of the facts and the catalog files, and the stages.
pub fn facts(request: &Request) -> Result<(), String> {
    let guard = start("routes")?;
    let bounds = obc_dem::step::bounds(&request.options)?;
    let areas = obc_dem::step::boxes(&request.options, "areas")?;
    let credit = text(&request.options, "terrain_attribution")?;
    let routing = request.layers.get("planner/routing").ok_or("the step reads no layer planner/routing")?;
    let cells = grid::cells_in(bounds, &areas, grid::ZOOM).into_iter().map(|(id, _)| id);
    let Catalog { routes, cells, bytes: catalog_bytes, hiking, ungraded } = catalog(routing, cells)?;
    Guard::stage("places");
    let pbf = request.layers.get("planner/osm/bounds").and_then(|files| files.get("osm.pbf"));
    let extract = crate::extract::read(
        pbf.ok_or("the step reads no planner/osm/bounds osm.pbf")?,
        &crate::facts::places::wanted,
    )?;
    let terrain = Terrain::open(&obc_dem::step::glo30(request, bounds), &credit, None, bounds)?;
    let mut recent = Recent::default();
    let places = Places::new(&extract, &mut |p| terrain.height(p[1], p[0], &mut recent))?;
    let incomplete = extract.incomplete;
    drop((extract, terrain, recent));
    Guard::stage("shares");
    let osm = Data::open(&folder(request, SOURCE)?)?;
    let roads = Roads::new(&osm);
    let canopy = archive(request, "planner/trailview-canopy", "trailview-canopy.pmtiles")?;
    let snow = archive(request, "planner/snow", "snow-seasons.pmtiles")?;
    let reference = obc_dem::step::reference(request)?;
    let terrain = Terrain::open(&obc_dem::step::glo30(request, bounds), &credit, reference.as_deref(), bounds)?;
    let entries = crate::facts::entries(&routes, &places, &roads, &terrain, [canopy.as_ref(), snow.as_ref()])?;
    Guard::stage("write");
    let output = request.output.join("facts");
    fs::create_dir(&output).map_err(|e| format!("{}: {e}", output.display()))?;
    let mut facts_bytes = Vec::new();
    for (cell, document) in crate::facts::files(&cells, &entries, &places) {
        let bytes = grid::file_bytes(&document);
        facts_bytes.push(bytes.len());
        fs::write(output.join(format!("{cell}.json")), &bytes).map_err(|e| e.to_string())?;
    }
    let sizes = |mut sizes: Vec<usize>| {
        sizes.sort_unstable();
        json!({"max": sizes.last(), "median": sizes.get(sizes.len() / 2), "total": sizes.iter().sum::<usize>()})
    };
    let counts = &places.counts;
    let mut metrics = crate::facts::report(&entries);
    metrics["places"] = json!(counts.kinds);
    metrics["lifts_without_height"] = json!(counts.lifts_without_height);
    metrics["private_lifts"] = json!(counts.private_lifts);
    metrics["area_large_with_capacity"] = json!(counts.area_large_with_capacity);
    metrics["of_them_50_or_more"] = json!(counts.of_them_50_or_more);
    metrics["incomplete_areas"] = json!(incomplete);
    metrics["hiking_records"] = json!(hiking);
    metrics["hiking_without_grade"] = json!(ungraded);
    metrics["facts_bytes"] = sizes(facts_bytes);
    metrics["catalog_bytes"] = sizes(catalog_bytes);
    guard.write(request, metrics)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_facts_read_each_route_of_the_cell_files_once() {
        let dir = std::env::temp_dir().join(format!("obc-facts-catalog-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let line = crate::catalog::encode(&[[8_000_000, 47_000_000], [8_001_000, 47_000_000]]);
        let route = |id: i64| json!({"id": id, "kind": "hiking", "loop": false, "length_m": 76, "line_udeg": line});
        // Record 2 is a long route: it has no line. The far file and the trail record file are no
        // cell files.
        let files = [
            ("routes/9-1-1.json", json!({"format": 1, "routes": [route(1), {"id": 2, "kind": "hiking"}]})),
            ("routes/9-1-2.json", json!({"format": 1, "routes": [route(1)]})),
            ("routes/trails/7-0-0.json", json!({"format": 1, "routes": [route(3)]})),
            ("routes/long/4.json", json!({"format": 1, "routes": [route(4)]})),
        ];
        let mut layer = BTreeMap::new();
        for (i, (path, document)) in files.iter().enumerate() {
            fs::write(dir.join(i.to_string()), document.to_string()).unwrap();
            layer.insert(path.to_string(), dir.join(i.to_string()));
        }
        let catalog = catalog(&layer, ["9-1-1", "9-1-2", "9-1-3"].map(String::from)).unwrap();
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(catalog.routes.iter().map(|route| route.id).collect::<Vec<_>>(), [1]);
        let cells = BTreeMap::from([("9-1-1".into(), vec![1, 2]), ("9-1-2".into(), vec![1]), ("9-1-3".into(), vec![])]);
        assert_eq!(catalog.cells, cells);
        assert_eq!((catalog.bytes.len(), catalog.hiking, catalog.ungraded), (2, 1, 1));
    }
}
