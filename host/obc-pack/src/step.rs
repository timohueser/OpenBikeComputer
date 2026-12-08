//! Compiled landmark and peak content, and per-cell article artifacts.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use obc_data::engine::Request;

use obc_map_core::config::{Config, CELL_SCHEMA as SCHEMA};
use obc_map_core::grid::CellId;
use obc_map_core::progress::{CancelToken, Progress};

/// The prepared source of the shared Wikimedia content: geographic shards of its facts and photos.
pub const WIKI: &str = "wiki";

/// The compiled landmarks of a region: `landmarks/content.json` and its photos, from the `wiki`
/// shards, the `.poly` and the `.osm.pbf`. The step makes the boundary and the candidates, which
/// are OSM data, from the `.poly` and the `.osm.pbf`. Its metrics count the facts that the version
/// lacks.
pub fn landmark_content(request: &Request) -> Result<(), String> {
    let work = tempfile::tempdir().map_err(|e| format!("a work folder: {e}"))?;
    let (view, boundary, extract) = content_view(request, work.path())?;
    crate::landmarks::discover::discover(&extract, &view.join("candidates.json"))?;
    let candidates: crate::landmarks::discover::Candidates =
        serde_json::from_slice(&std::fs::read(view.join("candidates.json")).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    let wiki = wiki_files(request, work.path())?;
    let absent = crate::landmarks::shared::landmark_view(&wiki, &view, &candidates.qids)?;
    crate::landmarks::compile(&view.join("manifest.json"), &boundary, &request.output.join("landmarks"), false)?;
    metrics(request, &absent)
}

/// The compiled peaks of a region: `peaks/peaks.json` and its photos, as [`landmark_content`]
/// makes the landmarks, with the summits in place of the candidates.
pub fn peak_content(request: &Request) -> Result<(), String> {
    let work = tempfile::tempdir().map_err(|e| format!("a work folder: {e}"))?;
    let (view, boundary, extract) = content_view(request, work.path())?;
    crate::landmarks::peaks::discover(&extract, &boundary, &view.join("summits.json"))?;
    let absent = crate::landmarks::shared::peak_view(&wiki_files(request, work.path())?, &view)?;
    crate::landmarks::peaks::compile(&view.join("manifest.json"), &boundary, &request.output.join("peaks"), false)?;
    metrics(request, &absent)
}

/// An empty view directory in `work`, the boundary from the `.poly` there, and the `.osm.pbf`.
fn content_view(request: &Request, work: &Path) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    let files: Vec<(&String, &PathBuf)> = request.snapshots.values().flat_map(|files| files.iter()).collect();
    let one = |suffix: &str| match files.iter().filter(|(name, _)| name.ends_with(suffix)).collect::<Vec<_>>()[..] {
        [(_, object)] => Ok((*object).clone()),
        ref found => Err(format!("the step reads {} {suffix} files, not one", found.len())),
    };
    let (poly, extract) = (one(".poly")?, one(".osm.pbf")?);
    let view = work.join("view");
    std::fs::create_dir_all(&view).map_err(|e| e.to_string())?;
    let boundary = work.join("boundary.geojson");
    let poly = std::fs::read_to_string(&poly).map_err(|e| format!("{}: {e}", poly.display()))?;
    std::fs::write(&boundary, crate::catalog::boundary::geojson(&poly)?)
        .map_err(|e| format!("{}: {e}", boundary.display()))?;
    Ok((view, boundary, extract))
}

/// The members of the `wiki` shards that the step reads, unpacked in `work`, by name. A fact that
/// two shards hold has the same bytes in both.
fn wiki_files(request: &Request, work: &Path) -> Result<BTreeMap<String, PathBuf>, String> {
    let dir = work.join("wiki");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut files = BTreeMap::new();
    let shards = request.snapshots.get(WIKI).into_iter().flatten();
    for (_, shard) in shards.filter(|(name, _)| name.ends_with(".tar.zst")) {
        let failed = |e: std::io::Error| format!("{}: {e}", shard.display());
        let decoder = zstd::Decoder::new(std::fs::File::open(shard).map_err(failed)?).map_err(failed)?;
        let mut archive = tar::Archive::new(decoder);
        for entry in archive.entries().map_err(failed)? {
            let mut entry = entry.map_err(failed)?;
            let name = entry.path().map_err(failed)?.to_string_lossy().into_owned();
            if !entry.header().entry_type().is_file() {
                continue;
            }
            if !entry.unpack_in(&dir).map_err(failed)? {
                return Err(format!("{}: the member {name} leaves the shard", shard.display()));
            }
            files.insert(name.clone(), dir.join(name));
        }
    }
    Ok(files)
}

/// The facts that the version lacks, as the metrics of the step and a line of the run log.
fn metrics(request: &Request, absent: &crate::landmarks::shared::Absent) -> Result<(), String> {
    if !absent.is_empty() {
        let counts = crate::landmarks::shared::absent_text(absent);
        eprintln!("{}: facts that the `wiki` version lacks, which are no content: {counts}", request.step);
    }
    let metrics = serde_json::json!({ "absent": absent });
    std::fs::write(&request.metrics, metrics.to_string()).map_err(|e| format!("{}: {e}", request.metrics.display()))
}

/// The landmark artifacts of one leaf: `landmarks/<i>/<j>.bin` for each cell of the option `cells`
/// (`[i, j]` on the grid of the option `cell_log2`) that owns a landmark of the compiled content,
/// joined to the OSM objects of the one `.osm.pbf` that name it.
pub fn landmarks(request: &Request) -> Result<(), String> {
    let cells = artifact_cells(request)?;
    let files: BTreeMap<&String, &PathBuf> = request.layers.values().flatten().collect();
    let pbfs: Vec<String> = files
        .iter()
        .filter(|(path, _)| path.ends_with(".osm.pbf"))
        .map(|(_, object)| object.to_string_lossy().into_owned())
        .collect();
    if pbfs.len() != 1 {
        return Err(format!("the step reads {} .osm.pbf files, not one", pbfs.len()));
    }
    let content = content_views(request, "landmarks", crate::landmarks::CONTENT_DOC)?;
    let progress = Progress::new(CancelToken::new(), |_, line| eprintln!("{line}"));
    let places = obc_places::osm::harvest(&pbfs, &Config::parse(SCHEMA)?, &progress)?;
    let artifacts = crate::landmark_map::artifacts(&content, &places.links, &cells)?;
    write_artifacts(request, "landmarks", artifacts)
}

/// The peak artifacts of one leaf: `peaks/<i>/<j>.bin` for each cell of the option `cells` that
/// owns the summit node of an association of the compiled peaks.
pub fn peaks(request: &Request) -> Result<(), String> {
    let cells = artifact_cells(request)?;
    let content = content_views(request, "peaks", "peaks.json")?;
    write_artifacts(request, "peaks", crate::peak_map::artifacts(&content, &cells)?)
}

/// The cells of the options `cell_log2` and `cells`.
fn artifact_cells(request: &Request) -> Result<Vec<CellId>, String> {
    let log2 = request.options["cell_log2"].as_u64().ok_or("option `cell_log2` is not a number")?;
    let log2 = u32::try_from(log2).map_err(|_| "option `cell_log2` is too large")?;
    let cells = request.options["cells"].as_array().ok_or("option `cells` is not a list")?;
    cells
        .iter()
        .map(|cell| match cell.as_array().map(Vec::as_slice) {
            Some([i, j]) => {
                CellId::new(log2, i.as_i64().ok_or("a cell is not [i, j]")?, j.as_i64().ok_or("a cell is not [i, j]")?)
            }
            _ => Err("a cell is not [i, j]".into()),
        })
        .collect()
}

/// The compiled content of the layer files below `dir`, linked into a directory beside the output,
/// and the path of its document `doc` there.
fn content_views(request: &Request, dir: &str, doc: &str) -> Result<Vec<PathBuf>, String> {
    let mut documents = Vec::new();
    for (index, files) in request.layers.values().enumerate() {
        let content: BTreeMap<String, PathBuf> = files
            .iter()
            .filter(|(path, _)| path.starts_with(&format!("{dir}/")))
            .map(|(path, object)| (path.clone(), object.clone()))
            .collect();
        if content.is_empty() {
            continue;
        }
        if !content.contains_key(&format!("{dir}/{doc}")) {
            return Err(format!("content layer has no {dir}/{doc}"));
        }
        let view = request.output.with_file_name("views").join(index.to_string());
        copied_view(&content, &view)?;
        documents.push(view.join(dir).join(doc));
    }
    if documents.is_empty() {
        return Err(format!("the step has no {dir} content inputs"));
    }
    Ok(documents)
}

fn write_artifacts(request: &Request, dir: &str, artifacts: BTreeMap<CellId, Vec<u8>>) -> Result<(), String> {
    std::fs::create_dir_all(request.output.join(dir)).map_err(|e| e.to_string())?;
    for (cell, bytes) in artifacts {
        let width = obc_map_core::grid::id_width(cell.log2);
        let path = request.output.join(format!("{dir}/{:0width$}/{:0width$}.bin", cell.i, cell.j));
        std::fs::create_dir_all(path.parent().expect("an artifact path has a parent"))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

/// Each file of `files` in the new directory `dir`, as a hard link or else a copy: the compiler
/// refuses a symbolic link, which could name a file outside its directory.
fn copied_view(files: &BTreeMap<String, PathBuf>, dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for (path, object) in files {
        if path.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
            return Err(format!("{path} is not a relative path"));
        }
        let file = dir.join(path);
        std::fs::create_dir_all(file.parent().expect("a joined path has a parent"))
            .map_err(|e| format!("{}: {e}", file.display()))?;
        std::fs::hard_link(object, &file)
            .or_else(|_| std::fs::copy(object, &file).map(drop))
            .map_err(|e| format!("{}: {e}", file.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// A `wiki` shard of one fact, as `tools.wiki shards` writes it.
    fn shard(path: &Path, fact: &Value) {
        let bytes = serde_json::to_vec(fact).unwrap();
        let name = format!("content/entity/{}.json", obc_data::store::sha256_hex(&bytes));
        let mut tar = tar::Builder::new(zstd::Encoder::new(std::fs::File::create(path).unwrap(), 3).unwrap());
        let mut header = tar::Header::new_ustar();
        header.set_size(bytes.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, name, bytes.as_slice()).unwrap();
        tar.into_inner().unwrap().finish().unwrap();
    }

    #[test]
    fn regions_without_content_identities_compile_empty_landmarks_and_peaks() {
        let dir = obcm_testkit::scratch::scratch_dir("step", "empty-content");
        let osm = Path::new(env!("CARGO_MANIFEST_DIR")).join("../obc-data-steps/tests/data/planner.osm.pbf");
        let poly = dir.join("area.poly");
        std::fs::write(&poly, "test\n1\n 7.79 47.99\n 7.82 47.99\n 7.82 48.02\n 7.79 48.02\n 7.79 47.99\nEND\nEND\n")
            .unwrap();
        let common = dir.join("common.tar.zst");
        shard(&common, &serde_json::json!({"kind": "entity", "key": "Q5", "status": "missing"}));
        for (collection, compile, document) in [
            ("landmarks", landmark_content as fn(&Request) -> Result<(), String>, "content.json"),
            ("peaks", peak_content, "peaks.json"),
        ] {
            let request = Request {
                step: format!("maps/{collection}-content"),
                snapshots: BTreeMap::from([
                    ("geofabrik-poly".into(), BTreeMap::from([("area.poly".into(), poly.clone())])),
                    ("geofabrik-extracts".into(), BTreeMap::from([("area.osm.pbf".into(), osm.clone())])),
                    (WIKI.into(), BTreeMap::from([("common.tar.zst".into(), common.clone())])),
                ]),
                layers: BTreeMap::new(),
                layer_files: BTreeMap::new(),
                options: serde_json::json!({}),
                output: dir.join(collection).join("output"),
                metrics: dir.join(collection).join("metrics.json"),
                memory_bytes: None,
            };
            compile(&request).unwrap();
            let content: Value =
                serde_json::from_slice(&std::fs::read(request.output.join(collection).join(document)).unwrap())
                    .unwrap();
            assert!(content["records"].as_array().unwrap().is_empty());
            assert_eq!(wiki_files(&request, &dir.join(collection)).unwrap().len(), 1, "{collection}");
            let metrics: Value = serde_json::from_slice(&std::fs::read(&request.metrics).unwrap()).unwrap();
            assert_eq!(metrics, serde_json::json!({"absent": {}}));
        }
    }

    #[test]
    fn area_content_with_the_same_relative_path_preserves_unique_and_overlapping_articles() {
        use obc_formats::io::SliceSource;
        use obc_reader::peaks::Directory;
        let dir = obcm_testkit::scratch::scratch_dir("step", "area-content");
        let article = |id: &str, node: u64| {
            serde_json::json!({
                "schema":1, "collection":"peaks", "input_sha256":"input", "policy_sha256":"policy",
                "languages":["en","de","fr","es"], "source_coverage":{},
                "counts":crate::landmarks::Counts::default(), "omissions":[],
                "records":[{"id":id, "name":id, "default_language":"en", "fallback_sources":[], "photo":null,
                    "variants":[{"language":"en", "text_pages":[id], "attribution":{
                        "source_url":"https://en.wikipedia.org/w/index.php?title=Mountain&oldid=1",
                        "revision":"1", "license_url":"https://creativecommons.org/licenses/by-sa/4.0/",
                        "original_notices":"Authors"}}]}],
                "associations":[{"node_id":node, "article_id":id, "latitude":0, "longitude":0}]
            })
        };
        let mut east = article("Q1", 1);
        let other = article("Q2", 2);
        east["records"].as_array_mut().unwrap().push(other["records"][0].clone());
        east["associations"].as_array_mut().unwrap().push(other["associations"][0].clone());
        let mut layers = BTreeMap::new();
        for (area, content) in [("west", article("Q1", 1)), ("east", east)] {
            let file = dir.join(format!("{area}.json"));
            std::fs::write(&file, content.to_string()).unwrap();
            layers.insert(format!("maps/peak-content/{area}"), BTreeMap::from([("peaks/peaks.json".into(), file)]));
        }
        let cell = CellId::containing(18, 0, 0);
        let request = Request {
            step: "maps/peaks/leaf".into(),
            snapshots: BTreeMap::new(),
            layers,
            layer_files: BTreeMap::new(),
            options: serde_json::json!({"cell_log2":18,"cells":[[cell.i,cell.j]]}),
            output: dir.join("output"),
            metrics: dir.join("metrics"),
            memory_bytes: None,
        };
        peaks(&request).unwrap();
        let bytes = std::fs::read(request.output.join(format!("peaks/{:04}/{:04}.bin", cell.i, cell.j))).unwrap();
        let reader = Directory::read(&SliceSource(&bytes)).unwrap();
        assert_eq!((reader.associations, reader.records), (2, 2));
        let mut empty = article("Q1", 1);
        empty["records"] = serde_json::json!([]);
        empty["associations"] = serde_json::json!([]);
        let file = dir.join("empty.json");
        std::fs::write(&file, empty.to_string()).unwrap();
        let empty = Request {
            layers: BTreeMap::from([(
                "maps/peak-content/empty".into(),
                BTreeMap::from([("peaks/peaks.json".into(), file)]),
            )]),
            output: dir.join("empty").join("output"),
            ..request
        };
        peaks(&empty).unwrap();
        assert!(empty.output.join("peaks").is_dir(), "valid empty content fulfills the declared output");
        assert_eq!(std::fs::read_dir(empty.output.join("peaks")).unwrap().count(), 0, "no placeholder payload");
    }
}
