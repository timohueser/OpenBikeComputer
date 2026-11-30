//! The terrain steps of `obc data`: the published terrain cells of one leaf, from the GLO-30 tiles
//! of its request and the reference archive of the leaf, which `obc-bake terrain --reference`
//! writes the same; and the terrain of the planner maps.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use obc_data::engine::Request;
use serde_json::Value;

use crate::bake::{published_cell, write_cell_file};
use crate::fetch::TileId;
use crate::geotiff::{DemMosaic, DemTile};
use crate::reference::ReferenceArchive;

/// The source whose tiles the step reads.
pub const GLO30: &str = "copernicus-glo-30";

/// The options name the pairing, `posting_log2` and `cell_log2`, and the cells, as `[ci, cj]`.
/// The layer input, when the request has one, is the reference archive of the leaf below
/// `reference/`. The layer is `terrain/<i>/<j>.obcd` for each cell with a height,
/// `metadata/empty.json`: the ids of the cells without one, so a leaf at sea is a layer too, and,
/// when a cell reads a national model, `metadata/credits.json`: the credit of each such model.
pub fn terrain(request: &Request) -> Result<(), String> {
    let options = &request.options;
    let log2 = |name: &str| {
        options[name]
            .as_u64()
            .and_then(|value| u8::try_from(value).ok())
            .ok_or(format!("option `{name}` is not a log2"))
    };
    let (posting_log2, cell_log2) = (log2("posting_log2")?, log2("cell_log2")?);
    let index = |value: &Value| value.as_u64().and_then(|value| u32::try_from(value).ok());
    let cells = options["cells"].as_array().ok_or("option `cells` is not a list")?.iter().map(|cell| match cell {
        Value::Array(pair) if pair.len() == 2 => Some((index(&pair[0])?, index(&pair[1])?)),
        _ => None,
    });
    let cells = cells.collect::<Option<Vec<_>>>().ok_or("a cell is not [ci, cj]")?;

    // A leaf at sea reads no tile.
    let mut mosaic = DemMosaic::default();
    for tile in request.snapshots.get(GLO30).into_iter().flat_map(|tiles| tiles.values()) {
        mosaic.push(DemTile::open(tile)?);
    }
    let reference = match request.layers.values().collect::<Vec<_>>()[..] {
        [] => None,
        [files] => {
            let view = request.output.with_file_name("view");
            obc_data::engine::view(files, &view)?;
            Some(ReferenceArchive::open(&view.join("reference"))?)
        }
        _ => return Err("the request reads more than one layer: a leaf has one reference archive".into()),
    };

    let dir = request.output.join("terrain");
    let width = obc_elevation::grid::id_width(cell_log2);
    let (mut empty, mut used) = (Vec::new(), BTreeSet::new());
    for (ci, cj) in cells {
        let (block, lift) = published_cell(&mosaic, ci, cj, posting_log2, cell_log2, reference.as_ref())?;
        used.extend(lift.map.iter().flat_map(|map| map.sources().iter().cloned()));
        match block {
            Some(block) => {
                let path = dir.join(format!("{ci:0width$}/{cj:0width$}.obcd"));
                write_cell_file(&path, posting_log2, cell_log2, ci, cj, &block)?;
            }
            None => empty.push(format!("{cell_log2}/{ci:0width$}/{cj:0width$}")),
        }
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let metadata = request.output.join("metadata");
    std::fs::create_dir_all(&metadata).map_err(|e| e.to_string())?;
    let write = |name: &str, value: Value| {
        let path = metadata.join(name);
        std::fs::write(&path, value.to_string()).map_err(|e| format!("{}: {e}", path.display()))
    };
    write("empty.json", empty.into())?;
    let credits = reference.iter().flat_map(|archive| archive.credits()).filter(|credit| used.contains(&credit.key));
    let credits: Vec<Value> = credits
        .map(|credit| {
            let crate::reference::SourceCredit { key, product, attribution, licence } = credit;
            serde_json::json!({"key": key, "product": product, "attribution": attribution, "licence": licence})
        })
        .collect();
    match credits.is_empty() {
        true => Ok(()),
        false => write("credits.json", credits.into()),
    }
}

/// The terrain of the planner maps. The option `bounds` is `[west, south, east, north]` in
/// degrees, `attribution` the credit of GLO-30 and `osm_attribution` that of OSM. The layer
/// `planner/reference`, when the request has it, is the mean archive of the national models below
/// `reference/`; another layer, when the request has one, is one OSM PBF, whose coastlines and
/// summits correct GLO-30. The layer is `terrain.mbtiles`: the bytes that `planner-dem` writes from the same GLO-30 tiles,
/// archive and OSM. With OSM, the metrics name the Osmium version.
#[cfg(feature = "terrarium")]
pub fn planner_terrain(request: &Request) -> Result<(), String> {
    let bounds = bounds(&request.options)?;
    let text = |name: &str| request.options[name].as_str().ok_or(format!("option `{name}` is not a string"));
    let credit = text("attribution")?;
    let reference = reference(request)?;
    let mut terrain = crate::planner::Terrain::open(&glo30(request, bounds), credit, reference.as_deref(), bounds)?;
    let osm: Vec<_> = request.layers.iter().filter(|(name, _)| *name != REFERENCE).collect();
    let pbf = match osm[..] {
        [] => None,
        [(name, files)] => match files.values().collect::<Vec<_>>()[..] {
            [pbf] => Some(pbf),
            _ => return Err(format!("`{name}` is not one OSM file")),
        },
        _ => return Err("the request reads more than one OSM layer".into()),
    };
    if let Some(pbf) = pbf {
        let work = request.output.with_file_name("shapes");
        std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
        let osmium = obc_osm::OsmiumRunner::default();
        terrain = terrain.shaped(crate::shape::read(&osmium, pbf, bounds, &work)?, text("osm_attribution")?);
        let metrics = serde_json::json!({"osmium": osmium.version()?});
        std::fs::write(&request.metrics, metrics.to_string())
            .map_err(|e| format!("{}: {e}", request.metrics.display()))?;
    }
    let text = bounds.map(|value| value.to_string()).join(",");
    let areas = boxes(&request.options, "areas")?;
    crate::terrarium::write(&mut terrain, bounds, &areas, &text, &request.output.join("terrain.mbtiles"))
}

/// The step of the mean archive of the national models that the planner reads.
pub const REFERENCE: &str = "planner/reference";

/// The archive of the layer [`REFERENCE`] of the request, when it has the layer.
pub fn reference(request: &Request) -> Result<Option<PathBuf>, String> {
    let Some(files) = request.layers.get(REFERENCE) else { return Ok(None) };
    let view = request.output.with_file_name("view");
    obc_data::engine::view(files, &view)?;
    Ok(Some(view.join("reference")))
}

/// The option `bounds`: `[west, south, east, north]` in degrees.
pub fn bounds(options: &Value) -> Result<[f64; 4], String> {
    let error = || "option `bounds` is not [west, south, east, north]".to_string();
    corners(&options["bounds"]).ok_or_else(error)
}

/// The option `name`: a list of boxes, each `[west, south, east, north]` in degrees.
pub fn boxes(options: &Value, name: &str) -> Result<Vec<[f64; 4]>, String> {
    let list = options[name].as_array().map(|list| list.iter().map(corners).collect::<Option<Vec<_>>>());
    list.flatten().ok_or_else(|| format!("option `{name}` is not a list of [west, south, east, north]"))
}

fn corners(value: &Value) -> Option<[f64; 4]> {
    let values = value.as_array()?.iter().map(Value::as_f64).collect::<Option<Vec<_>>>()?;
    values.try_into().ok()
}

/// The GLO-30 files of the request, in the order of [`crate::planner::tiles`] of `bounds`.
pub fn glo30(request: &Request, bounds: [f64; 4]) -> Vec<(TileId, PathBuf)> {
    let files = request.snapshots.get(GLO30).into_iter().flatten();
    let files: BTreeMap<&str, &PathBuf> =
        files.map(|(name, path)| (name.rsplit('/').next().unwrap_or(name), path)).collect();
    let tiles = crate::planner::tiles(bounds).into_iter();
    tiles.filter_map(|tile| files.get(tile.file_name().as_str()).map(|path| (tile, path.to_path_buf()))).collect()
}
