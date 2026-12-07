use std::collections::{BTreeMap, BTreeSet, HashSet};

use obc_data::engine::{snapshot_files, Client, Input, Layer, Run, Step};
use obc_data::product::{Inputs, Unplanned, Wanted};
use obc_data::sources::attribution;
use obc_data::store::Store;
use obc_dem::reference::TILE_LOG2;
use obc_dem::step::GLO30;
use obc_map_core::grid::CellId;
use planner_router_build::grid::{mercator, tile_bounds};
use serde_json::json;

use super::{snapshot, whole, TERRAIN_OSM};
use crate::device::{invalid, Models};
use crate::readers::{self, WEB_PLANNER};
use crate::region_sources::{Selection, OSM};
use crate::{functions, python};

/// The terrain of the maps and of TrailView: its format is that of the terrain tiles of
/// `specs/planner-release.md`.
pub static PLANNER_TERRAIN: Layer =
    Layer { revision: 5, ..whole("planner/terrain", 2, &[&WEB_PLANNER, &readers::PLANNER_TRAILVIEW_FEATURES]) };

pub(super) fn shapes(
    inputs: &Inputs,
    store: &Store,
    selection: &Selection,
    wanted: &mut Vec<Wanted>,
) -> Result<(Vec<Step>, Option<Input>), Unplanned> {
    // One step per area, so that each area keeps its own version; more than one area merge as
    // `planner/osm` does.
    let mut shapes = Vec::new();
    for source in &selection.sources {
        let extract = snapshot(inputs, store, TERRAIN_OSM, vec![("area".into(), source.id.clone())], wanted)?;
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
    let osm = match shapes.as_slice() {
        [] => None,
        [area] => Some(Input::step(&area.name)),
        _ => {
            let merged = crate::region_sources::combined(&format!("planner/{TERRAIN_OSM}"), &shapes);
            let input = Input::step(&merged.name);
            shapes.push(merged);
            Some(input)
        }
    };
    Ok((shapes, osm))
}

pub(super) fn step(
    coverage: [f64; 4],
    terrain_areas: &[[f64; 4]],
    heights: Vec<Input>,
    reference: Option<&Step>,
    osm: Option<Input>,
) -> Step {
    Step {
        layer: &PLANNER_TERRAIN,
        name: "planner/terrain".into(),
        inputs: heights.into_iter().chain(reference.map(|step| Input::step(&step.name))).chain(osm).collect(),
        options: json!({"bounds": coverage, "areas": terrain_areas, "attribution": attribution(GLO30), "osm_attribution": attribution("osm-planet")}),
        outputs: vec!["terrain.mbtiles".into()],
        run: Run::Rust(&functions::PLANNER_TERRAIN),
        client: Client::All,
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
    use crate::planner::fixtures::{inputs, regions, store, terrain_keys, AREA};
    use crate::planner::Planner;
    use obc_data::product::Product;
    use obc_data::sources::embedded;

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
}
