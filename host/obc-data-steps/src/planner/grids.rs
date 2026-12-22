use obc_data::engine::{Client, Input, Layer, Run, Step};
use obc_data::regions::Region;
use obc_data::sources::attribution;
use serde_json::json;

use super::{catalog, layer_files, whole, PLANNER_ROUTING};
use crate::readers::{DOWNLOADS_SERVICE, IOS, WEB_PLANNER};
use crate::{functions, python};

/// The offline catalog with its cell files, the release document, the joined fonts of every planner
/// layer and the pointer. Its format is that of the offline files, which the downloads service
/// checks: a change of their format changes it, and `INDEX_FORMAT` of `tools/planner_runtime.py`.
pub static PLANNER_INDEX: Layer =
    Layer { revision: 5, ..whole("planner/index", 5, &[&WEB_PLANNER, &IOS, &DOWNLOADS_SERVICE]) };

/// How `tools/planner_grid_maps.py` and `tools/planner_grid_pack.py` pack and name their files, as an
/// option of each step that they run. A change of either raises it, so the grids pack again without the
/// producers of their layers. A step that reads a grid runs again: the TrailView features and materials
/// read the terrain grid.
pub(super) const PACKING: u32 = 2;
/// How `lossless` of `tools/planner_map_archive.py` encodes the terrain tiles of the packs, as an option of
/// the terrain grids. A change of it raises it, so the packs bake again without the heights under them.
const TERRAIN_CODING: u32 = 2;

/// A grid step of a Python tool, which writes with `write_index` of `tools/planner_offline.py`: its
/// transport objects and its small index ship, and below `named/` the files that a client finds by name.
pub(super) fn grid(
    layer: &'static Layer,
    name: &str,
    inputs: Vec<Input>,
    options: serde_json::Value,
    tool: (&str, Option<&str>),
) -> Step {
    const OUTPUTS: [&str; 3] = ["objects", "index.json", "named"];
    let mut options = options;
    if matches!(tool.0, "tools.planner_grid_maps" | "tools.planner_grid_pack") {
        options["packing"] = PACKING.into();
        if options["kind"] == "terrain" {
            options["coding"] = TERRAIN_CODING.into();
        }
    }
    Step {
        client: Client::Paths(OUTPUTS.map(String::from).into()),
        ..python(layer, name, inputs, options, tool, &OUTPUTS)
    }
}

/// The grid of a map; its index is input to the offline catalog too.
/// With `archive`, the grid reads only `<archive>.pmtiles` of a step that writes more than one.
pub(super) fn map_grid(source: &Step, kind: &str, archive: Option<&str>, bounds: [f64; 4]) -> Step {
    let bounds = source.options.get("bounds").cloned().unwrap_or_else(|| json!(bounds));
    let (name, input, options) = match archive {
        None => {
            let options = json!({"kind": kind, "bounds": bounds});
            (format!("{}/grid", source.name), Input::step(source.name.clone()), options)
        }
        Some(archive) => (
            format!("{}/{archive}/grid", source.name),
            layer_files(&source.name, &[&format!("{archive}.pmtiles")]),
            json!({"kind": kind, "bounds": bounds, "step": source.name}),
        ),
    };
    grid(source.layer, &name, vec![input], options, ("tools.planner_grid_maps", Some("planner-maps")))
}

pub(super) fn finish(
    steps: &mut Vec<Step>,
    region: &Region,
    name: Option<&str>,
    bounds: [f64; 4],
    areas: &[[f64; 4]],
    origins: catalog::Origins,
) {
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
            if !maps.contains(&kind) || step.options.get("parts").is_some() && kind == "terrain" {
                return None;
            }
            step.client = Client::None;
            Some(map_grid(step, kind, None, bounds))
        })
        .collect::<Vec<_>>();
    steps.extend(grids);
    super::relief::append(steps, bounds, areas);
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
        steps.push(grid(layer, &format!("{source}/grid"), vec![Input::step(source)], options, (module, group)));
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
    steps.push(grid(
        &PLANNER_INDEX,
        "planner/fonts/grid",
        ["basemap", "places", "overlays", "assets"].map(|kind| Input::step(format!("planner/{kind}/grid"))).into(),
        json!({"kind": "fonts"}),
        ("tools.planner_grid_fonts", Some("planner-maps")),
    ));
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
    steps.push(grid(
        &PLANNER_INDEX,
        "planner/offline/grid",
        offline_grids.into_iter().map(grid_index).collect(),
        release.clone(),
        ("tools.planner_grid_offline", None),
    ));
    let grids: Vec<String> =
        steps.iter().filter(|step| step.name.ends_with("/grid")).map(|step| step.name.clone()).collect();
    // The pointer names the folder of each grid step by the digest of its named files.
    let named = |step: &&Step| step.name.ends_with("/grid") && step.outputs.iter().any(|output| output == "named");
    let folders: Vec<Input> = steps.iter().filter(named).map(|step| layer_files(&step.name, &["named/"])).collect();
    steps.push(python(
        &PLANNER_INDEX,
        "planner/index",
        grids.iter().map(String::as_str).map(grid_index).collect(),
        release,
        ("tools.planner_grid_index", None),
        &["release.json"],
    ));
    steps.push(Step {
        layer: &PLANNER_INDEX,
        name: catalog::STEP.into(),
        inputs: std::iter::once(Input::step("planner/index")).chain(folders).collect(),
        options: json!({"origins": origins}),
        outputs: vec!["catalog.json".into()],
        run: Run::Rust(&functions::PLANNER_CATALOG),
        client: Client::All,
    });
}
