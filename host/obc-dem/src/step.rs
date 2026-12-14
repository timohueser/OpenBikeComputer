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
        let (cell, lift) = published_cell(&mosaic, ci, cj, posting_log2, cell_log2, reference.as_ref())?;
        used.extend(lift.map.iter().flat_map(|map| map.sources().iter().cloned()));
        match cell {
            Some(cell) => write_cell_file(&dir.join(format!("{ci:0width$}/{cj:0width$}.obcd")), &cell.encode())?,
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

/// Render all zooms for a standalone archive, the shared overview for a large
/// release, or one detail square with its share of the overview's source data.
#[cfg(feature = "terrain-rgb")]
pub fn planner_terrain(request: &Request) -> Result<(), String> {
    let bounds = bounds(&request.options)?;
    let text = |name: &str| request.options[name].as_str().ok_or(format!("option `{name}` is not a string"));
    let credit = text("attribution")?;
    use crate::terrain_rgb::Scope;
    let (reference, shapes, scope, read) = if let Some(id) = request.options["square"].as_str() {
        let (x, y) = id.split_once('-').ok_or("expected terrain square x-y")?;
        let number = |v: &str| v.parse::<u32>().map_err(|e| e.to_string());
        let parts = request.layers.get("planner/terrain").ok_or("missing terrain overview")?;
        let part = |file: &str| {
            parts.get(&format!("parts/{id}/{file}")).ok_or_else(|| format!("terrain square {id} lacks {file}"))
        };
        let shapes = read_shapes(part("shapes.json")?)?;
        let reference = if let Some(files) = request.layers.get(REFERENCE) {
            let mut local = files.clone();
            local.insert("reference/index.json".into(), part("index.json")?.clone());
            let view = request.output.with_file_name("view");
            obc_data::engine::view(&local, &view)?;
            Some(view.join("reference"))
        } else {
            None
        };
        (reference, Some(shapes), Scope::Square(number(x)?, number(y)?), crate::planner::sampling_bounds(bounds))
    } else {
        let reference = reference(request)?;
        let osm: Vec<_> = request.layers.iter().filter(|(name, _)| *name != REFERENCE).collect();
        let shapes = match osm[..] {
            [] => None,
            [(_, files)] if files.len() == 1 => {
                let work = tempfile::tempdir().map_err(|e| format!("a work folder: {e}"))?;
                let osmium = obc_osm::OsmiumRunner::default();
                let shapes = crate::shape::read(&osmium, files.values().next().unwrap(), bounds, work.path())?;
                let metrics = serde_json::json!({"osmium": osmium.version()?});
                std::fs::write(&request.metrics, metrics.to_string()).map_err(|e| e.to_string())?;
                Some(shapes)
            }
            _ => return Err("expected one OSM file".into()),
        };
        let scope = if let Some(parts) = request.options.get("parts") {
            let parts = serde_json::from_value(parts.clone()).map_err(|e| e.to_string())?;
            write_parts(&request.output, parts, reference.as_deref(), shapes.as_ref())?;
            Scope::Overview
        } else {
            Scope::Whole
        };
        (reference, shapes, scope, bounds)
    };
    let mut terrain = crate::planner::Terrain::open(&glo30(request, read), credit, reference.as_deref(), bounds)?;
    if let Some(shapes) = shapes {
        terrain = terrain.shaped(shapes, text("osm_attribution")?);
    }
    let text = bounds.map(|value| value.to_string()).join(",");
    let areas = boxes(&request.options, "areas")?;
    crate::terrain_rgb::write_scope(&mut terrain, bounds, &areas, &text, &request.output.join("terrain.mbtiles"), scope)
}

/// Keep the overview's full OSM and archive indexes out of the detail receipts. A line
/// crossing a square can have both endpoints outside it, so select by the line's extent.
#[cfg(feature = "terrain-rgb")]
fn write_parts(
    output: &std::path::Path,
    parts: BTreeMap<String, [f64; 4]>,
    reference: Option<&std::path::Path>,
    shapes: Option<&crate::shape::Features>,
) -> Result<(), String> {
    use serde_json::json;
    let read = |dir: &std::path::Path| -> Result<Value, String> {
        let data = std::fs::read(dir.join("index.json")).map_err(|e| e.to_string())?;
        serde_json::from_slice(&data).map_err(|e| e.to_string())
    };
    let index = reference.map(read).transpose()?;
    let lines: Vec<_> = shapes
        .into_iter()
        .flat_map(|(lines, _)| lines)
        .map(|line| {
            let mut b = [180.0_f64, 90.0_f64, -180.0_f64, -90.0_f64];
            for &[lat, lon] in line {
                b = [b[0].min(lon), b[1].min(lat), b[2].max(lon), b[3].max(lat)];
            }
            (b, line)
        })
        .collect();
    for (id, bounds) in parts {
        let dir = output.join("parts").join(id);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let [w, s, e, n] = crate::shape::padded(bounds);
        let coasts: Vec<_> = lines
            .iter()
            .filter(|(b, _)| b[0] <= e && b[1] <= n && b[2] >= w && b[3] >= s)
            .map(|(_, line)| line)
            .collect();
        let peaks: Vec<_> = shapes
            .into_iter()
            .flat_map(|(_, peaks)| peaks)
            .filter_map(|peak| {
                let [lat, lon] = peak.at;
                (w <= lon && lon <= e && s <= lat && lat <= n).then_some((peak.at, peak.ele))
            })
            .collect();
        let bytes = serde_json::to_vec(&(coasts, peaks)).map_err(|e| e.to_string())?;
        std::fs::write(dir.join("shapes.json"), bytes).map_err(|e| e.to_string())?;
        if let Some(index) = &index {
            let mut local = json!({
                "schema":index["schema"], "step_log2":index["step_log2"], "tile_log2":index["tile_log2"],
                "pool":index.get("pool").cloned().unwrap_or(json!("max")),
                "tiles":{}, "sources":{}, "contributors":{}, "sha256":{}
            });
            for (i, j) in crate::planner::reach(bounds).tiles() {
                let tile = format!("{i:04}/{j:04}");
                let Some(keys) = index["contributors"][&tile].as_array() else { continue };
                for key in keys.iter().filter_map(Value::as_str) {
                    if local["sources"].get(key).is_none() {
                        local["sources"][key] = index["sources"][key].clone();
                    }
                }
                for field in ["tiles", "contributors", "sha256"] {
                    local[field][&tile] = index[field][&tile].clone();
                }
            }
            std::fs::write(dir.join("index.json"), local.to_string()).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[cfg(feature = "terrain-rgb")]
fn read_shapes(path: &std::path::Path) -> Result<crate::shape::Features, String> {
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    let (lines, peaks): (_, Vec<([f64; 2], f64)>) = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    Ok((lines, peaks.into_iter().map(|(at, ele)| crate::shape::Peak { at, ele }).collect()))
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
