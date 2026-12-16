use std::collections::{BTreeMap, BTreeSet, HashSet};

use obc_data::engine::{snapshot_files, Client, Input, Layer, Run, Step};
use obc_data::product::{Inputs, Unplanned, Wanted};
use obc_data::sources::attribution;
use obc_data::store::Store;
use obc_dem::reference::TILE_LOG2;
use obc_dem::step::GLO30;
use obc_map_core::grid::CellId;
use planner_router_build::grid::{cells_in, mercator, tile_bounds};
use serde_json::json;

use super::whole;
use crate::device::{invalid, TerrainBlocks};
use crate::readers::{self, IOS, WEB_PLANNER};
use crate::{functions, python};

/// The terrain of the maps and of TrailView: its format is that of the terrain tiles of
/// `specs/planner-release.md`.
pub static PLANNER_TERRAIN: Layer = Layer {
    revision: 5,
    ..whole(
        "planner/terrain",
        3,
        &[&WEB_PLANNER, &IOS, &readers::PLANNER_TRAILVIEW_FEATURES, &readers::PLANNER_TRAILVIEW_GROUND],
    )
};

pub(super) fn step(
    coverage: [f64; 4],
    terrain_areas: &[[f64; 4]],
    heights: Vec<Input>,
    reference: Option<&Step>,
) -> Step {
    Step {
        layer: &PLANNER_TERRAIN,
        name: "planner/terrain".into(),
        inputs: heights
            .into_iter()
            .chain(reference.map(|step| Input::step(&step.name)))
            .chain([Input::step(crate::region_sources::MERGED)])
            .collect(),
        options: json!({"bounds": coverage, "areas": terrain_areas, "attribution": attribution(GLO30), "osm_attribution": attribution("osm-planet")}),
        outputs: vec!["terrain.mbtiles".into()],
        run: Run::Rust(&functions::PLANNER_TERRAIN),
        client: Client::All,
    }
}

/// A zoom 7 square owns complete terrain packs, including their zoom 9 descendants.
/// Only the overview reads the whole cut and OSM. Its local files key the detailed renders.
pub(super) fn split(mut overview: Step, bounds: [f64; 4], areas: &[[f64; 4]], reference: Option<&Step>) -> Vec<Step> {
    let squares = cells_in(bounds, areas, obc_dem::terrain_rgb::DETAIL);
    if squares.len() < 2 {
        return vec![overview];
    }
    let parts: BTreeMap<_, _> =
        squares.into_iter().map(|(name, b)| (name.split_once('-').unwrap().1.to_string(), b)).collect();
    let held: HashSet<_> = reference
        .into_iter()
        .flat_map(|step| step.options["tiles"].as_array().unwrap())
        .filter_map(|s| s.as_str())
        .collect();
    overview.options["parts"] = json!(parts);
    overview.outputs.push("parts".into());
    overview.client = Client::None;
    let mut steps = Vec::new();
    let mut packs = Vec::new();
    for (id, b) in parts {
        let local: Vec<_> =
            areas.iter().filter(|a| a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1]).copied().collect();
        let wanted: HashSet<_> =
            obc_dem::planner::tiles(obc_dem::planner::sampling_bounds(b)).iter().map(|tile| tile.stem()).collect();
        let mut inputs = Vec::new();
        if let Some(Input::Snapshot { source, version, params, .. }) = overview.inputs.first() {
            let params: Vec<_> = params.iter().filter(|(_, name)| wanted.contains(name)).cloned().collect();
            if !params.is_empty() {
                inputs.push(Input::Snapshot {
                    source: source.clone(),
                    version: version.clone(),
                    params,
                    files: Vec::new(),
                });
            }
        }
        let files: Vec<_> = obc_dem::planner::reach(b)
            .tiles()
            .map(|(i, j)| format!("{i:04}/{j:04}"))
            .filter(|tile| held.contains(tile.as_str()))
            .map(|tile| format!("reference/{TILE_LOG2}/{tile}.tif"))
            .collect();
        if !files.is_empty() {
            inputs.push(Input::Step { name: obc_dem::step::REFERENCE.into(), files });
        }
        inputs.push(Input::Step { name: overview.name.clone(), files: vec![format!("parts/{id}/")] });
        let detail = Step {
            layer: &PLANNER_TERRAIN,
            name: format!("planner/terrain/detail/{id}"),
            inputs,
            options: json!({"square":id,"bounds":b,"areas":local,"attribution":attribution(GLO30),"osm_attribution":attribution("osm-planet")}),
            outputs: vec!["terrain.mbtiles".into()],
            run: Run::Rust(&functions::PLANNER_TERRAIN),
            client: Client::None,
        };
        packs.push(pack(&detail, &id));
        steps.push(detail);
    }
    packs.push(pack(&overview, "overview"));
    let grid = python(
        &PLANNER_TERRAIN,
        "planner/terrain/grid",
        packs.iter().map(|p| Input::step(&p.name)).collect(),
        json!({"kind":"terrain","bounds":bounds,"join":true}),
        ("tools.planner_grid_maps", Some("planner-maps")),
        &["objects", "index.json"],
    );
    steps.insert(0, overview);
    steps.extend(packs);
    steps.push(grid);
    steps
}

fn pack(render: &Step, id: &str) -> Step {
    let name = &render.name;
    Step {
        client: Client::None,
        ..python(
            &PLANNER_TERRAIN,
            &format!("planner/terrain/packs/{id}"),
            vec![super::layer_files(name, &["terrain.mbtiles"])],
            json!({"kind":"terrain","bounds":render.options["bounds"],"step":name,"packing":super::grids::PACKING}),
            ("tools.planner_grid_maps", Some("planner-maps")),
            &["objects", "index.json"],
        )
    }
}

/// The mean tiles of `terrain` that the heights in `areas` read, as one archive: the step
/// `planner/reference`. `None` when the version has no tile there.
pub(super) fn reference(
    inputs: &Inputs,
    store: &Store,
    areas: &[[f64; 4]],
    wanted: &mut Vec<Wanted>,
) -> Result<Option<Step>, Unplanned> {
    let Some(blocks) = TerrainBlocks::load(inputs, store, "mean/", wanted)? else { return Ok(None) };
    let tile = |(ti, tj): (u32, u32)| CellId::new(TILE_LOG2.into(), ti.into(), tj.into()).expect("a tile is a cell");
    let reach = areas.iter().flat_map(|area| obc_dem::planner::reach(*area).tiles());
    let tiles: BTreeSet<CellId> = reach.map(tile).collect();
    let Some(read) = blocks.input(&tiles) else { return Ok(None) };
    let version = &blocks.version;
    let Some(index) = model_index(store, version, wanted)? else { return Ok(None) };
    let names: Vec<_> = tiles
        .iter()
        .filter(|tile| blocks.block(tile).is_some())
        .map(|tile| format!("{:04}/{:04}", tile.i, tile.j))
        .filter(|tile| index["contributors"].get(tile).is_some())
        .collect();
    let mut models = names.iter().filter_map(|tile| index["contributors"][tile][0].as_str());
    if let Some(key) = models.find(|key| !index["sources"][*key]["glo30_bias_m"].is_number()) {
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
    Ok(Some(Step {
        client: Client::None,
        ..python(
            &PLANNER_TERRAIN,
            "planner/reference",
            vec![read],
            json!({"source": crate::terrain_reference::ID, "tiles": names, "pool": "mean"}),
            ("host/obc-dem/reference/merge.py", Some("terrain-reference")),
            &["reference"],
        )
    }))
}

/// A block can cover the edge of a model with no tile on this side of it.
fn model_index(store: &Store, version: &str, wanted: &mut Vec<Wanted>) -> Result<Option<serde_json::Value>, Unplanned> {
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
    Ok(Some(index))
}

/// The GLO-30 tiles of `areas` that the tile list names, as an input. A square that it does not
/// name is sea, and `areas` at sea read no snapshot.
pub(super) fn tiles(areas: &[[f64; 4]], land: &HashSet<&str>, glo30: &str) -> Vec<Input> {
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

/// The terrain of the maps around `bounds`: the zoom 10 tiles that it touches and their
/// neighbours, because the contours of a tile read a 3 × 3 tile neighbourhood.
pub(super) fn zoom_10_neighbourhood([west, south, east, north]: [f64; 4]) -> [f64; 4] {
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
    use super::*;
    use crate::device::tests::{root, temp};
    use crate::planner::fixtures::{inputs, regions, store, AREA};
    use crate::planner::Planner;
    use obc_data::product::Product;

    #[test]
    fn an_edge_edit_invalidates_both_detail_packs_but_not_the_distant_one() {
        use obc_data::engine::{plan::plan, LayerFile, Receipt};
        use obc_data::store::sha256_hex;
        let temp = temp("terrain-packs");
        let store = Store::at(temp.0.join("store"));
        let areas = [[8.43, 46.49, 8.44, 46.51], [14.5, 46.49, 14.6, 46.51]];
        let bounds = [8.43, 46.49, 14.6, 46.51];
        let mut steps = split(step(bounds, &areas, vec![], None), bounds, &areas, None);
        super::super::relief::append(&mut steps, bounds, &areas);
        // Supply the overview's files as fixture bytes. The engine computes the real step keys.
        steps[0].inputs.clear();
        let file = |path: String, bytes: &[u8]| {
            store.put_object(bytes).unwrap();
            LayerFile { path, size: bytes.len() as u64, sha256: sha256_hex(bytes) }
        };
        let build = |steps: &[Step], edge: &[u8]| {
            let mut work = Vec::new();
            for step in steps {
                let plan = plan(&store, steps).unwrap();
                let Some(build) = plan.builds().find(|b| b.step == step.name) else { continue };
                work.push(step.name.clone());
                let key = build.key.clone().unwrap();
                let mut files = if step.name.ends_with("/grid") {
                    vec![file("index.json".into(), key.as_bytes())]
                } else if step.name.starts_with("planner/relief/packs/") {
                    step.outputs.iter().map(|kind| file(format!("{kind}/index.json"), key.as_bytes())).collect()
                } else {
                    vec![file(step.outputs[0].clone(), key.as_bytes())]
                };
                if step.name == "planner/terrain" {
                    for id in ["66-45", "67-45", "69-45"] {
                        let data = if id == "69-45" { b"east".as_slice() } else { edge };
                        files.push(file(format!("parts/{id}/index.json"), data));
                    }
                }
                store
                    .put_layer(&Receipt {
                        step: step.name.clone(),
                        layer: step.layer.name.into(),
                        key,
                        files,
                        ..Default::default()
                    })
                    .unwrap();
            }
            work
        };
        assert_eq!(build(&steps, b"old").len(), steps.len());
        assert!(build(&steps, b"old").is_empty());
        steps[0].options["edit"] = json!("edge");
        assert_eq!(
            build(&steps, b"new"),
            [
                "planner/terrain",
                "planner/terrain/detail/66-45",
                "planner/terrain/detail/67-45",
                "planner/terrain/packs/66-45",
                "planner/terrain/packs/67-45",
                "planner/terrain/packs/overview",
                "planner/terrain/grid",
                "planner/relief/packs/66-45",
                "planner/relief/packs/67-45",
                "planner/relief/shade/grid",
                "planner/relief/contours/grid"
            ]
        );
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
}
