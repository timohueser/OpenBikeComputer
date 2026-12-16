//! The pointer of the planner, the files that its clients find by name, and the check of a
//! release before a target serves it.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

use obc_data::engine::{LayerFile, Request};
use obc_data::release::{in_store, Files, Release};
use obc_data::serve::services::files;
use obc_data::store::{hash_file, Store};
use serde::Deserialize;
use serde_json::{json, Value};

const INDEX: &str = "planner/index";
/// The step that writes the pointer.
pub const STEP: &str = "planner/catalog";

pub(super) use obc_data::runtime::Origins;

/// The origins of `data/planner-runtime.toml` that the pointer names.
pub(super) fn publication(root: &Path) -> Result<Origins, String> {
    Ok(obc_data::runtime::load(root)?.publication)
}

/// The files of one folder `releases/<digest>/`: each path in it and its file.
pub type Folder = Vec<(String, LayerFile)>;

/// The folders of files that a planner client finds by name, by the step that writes each: the
/// release document of `planner/index`, whose folder has the id of the planner release, and the
/// files below `named/` of each grid step.
pub fn folders<'a>(
    outputs: impl IntoIterator<Item = (&'a str, &'a [LayerFile])>,
) -> Result<BTreeMap<String, Folder>, String> {
    let mut folders = BTreeMap::new();
    for (step, files) in outputs {
        let named = |file: &LayerFile| match step == INDEX {
            true => (file.path == "release.json").then(|| file.path.clone()),
            false => file.path.strip_prefix("named/").map(String::from),
        };
        let folder: Folder = files.iter().filter_map(|file| Some((named(file)?, file.clone()))).collect();
        if step == INDEX || step.starts_with("planner/") && step.ends_with("/grid") && !folder.is_empty() {
            folders.insert(step.to_string(), folder);
        }
    }
    match folders.get(INDEX).is_some_and(|folder| !folder.is_empty()) {
        true => Ok(folders),
        false => Err(format!("{INDEX} has no release.json")),
    }
}

/// The digest of a folder, which is its name on a target.
pub(super) fn digest(folder: &Folder) -> String {
    obc_data::engine::digest(folder.iter().map(|(path, file)| (path.as_str(), file.sha256.as_str())))
}

/// The data layers of a release, as `DATA_LAYERS` of `tools/planner_runtime.py`, that `layers` of the
/// catalogue lists where the release has their TileJSON.
const DATA_LAYERS: [&str; 13] = [
    "snow",
    "snow-levels",
    "snow-seasons",
    "climate",
    "trailview-features",
    "trailview-stamps",
    "trailview-canopy",
    "trailview-ground",
    "trailview-colour-q1",
    "trailview-colour-q2",
    "trailview-colour-q3",
    "trailview-colour-q4",
    "ways",
];

/// Write `catalog.json`: the URLs of the planner release, each into the folder of the step that
/// writes its file.
pub fn pointer(request: &Request) -> Result<(), String> {
    let folders = folders(request.layer_files.iter().map(|(step, files)| (step.as_str(), files.as_slice())))?;
    let id = digest(&folders[INDEX]);
    let origins: Origins = serde_json::from_value(request.options["origins"].clone()).map_err(|e| e.to_string())?;
    let path = request.layers.get(INDEX).and_then(|files| files.get("release.json")).ok_or("no release.json")?;
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let document: Value = serde_json::from_slice(&bytes).map_err(|e| format!("release.json: {e}"))?;
    if !document["areas"].is_array() {
        return Err("release.json names no areas".into());
    }
    // The URL of the folder that holds a path which `holds` accepts.
    let folder = |holds: &dyn Fn(&str) -> bool| {
        let folder = folders.values().find(|folder| folder.iter().any(|(path, _)| holds(path)))?;
        Some(format!("{}/releases/{}", origins.objects_origin, digest(folder)))
    };
    let file = |path: &str| folder(&|held| held == path).map(|folder| format!("{folder}/{path}"));
    // The URL template of the grid cell files of `directory`, whose block indexes lie in it.
    let cells = |directory: &str| {
        let folder = folder(&|held| held.rsplit_once('/').is_some_and(|(parent, _)| parent == directory))?;
        Some(format!("{folder}/{directory}/{{cell}}.json"))
    };
    // Each activity has its route files, and their block indexes, in a folder of its own.
    let routes = cells("routes/tiles/hiking").map(|hiking| hiking.replace("/hiking/", "/{activity}/"));
    let required = |url: Option<String>, what: &str| url.ok_or_else(|| format!("no grid step has {what}"));
    let tilejson = |kind: &str| required(file(&format!("maps/{kind}.json")), &format!("maps/{kind}.json"));
    let assets = required(folder(&|held| held.starts_with("maps/assets/")), "maps/assets/")?;
    let layers: BTreeMap<_, _> =
        DATA_LAYERS.into_iter().filter_map(|kind| Some((kind, file(&format!("maps/{kind}.json"))?))).collect();
    let mut active = json!({
        "device_catalog": format!("{}/cell-catalog/catalog.json", origins.objects_origin),
        "routing": format!("{}/planner-api/releases/{id}/routing", origins.api_origin),
        "search": format!("{}/planner-api/releases/{id}/search", origins.api_origin),
        "downloads": format!("{}/planner-api/releases/{id}/downloads", origins.api_origin),
        "id": id, "manifest": format!("{}/releases/{id}/release.json", origins.objects_origin),
        "region": document["region"], "name": document["name"], "bounds": document["bounds"],
        "areas": document["areas"],
        "basemap": tilejson("basemap")?, "places": tilejson("places")?,
        "overlays": tilejson("overlays")?, "terrain": tilejson("terrain")?,
        "glyphs": format!("{assets}/maps/assets/fonts/{{fontstack}}/{{range}}.pbf"),
        "sprites": format!("{assets}/maps/assets/sprites/v4"),
        "routes": required(routes, "routes/tiles/hiking/")?,
        "attribution": document["attribution"], "landcover_attribution": document["landcover_attribution"],
        "terrain_attribution": document["terrain_attribution"], "layers": layers,
    });
    for (key, url) in [
        ("shade", file("maps/shade.json")),
        ("contours", file("maps/contours.json")),
        ("trailview_rules", file("trailview/rules.json")),
        ("facts", cells("routes/tiles/facts")),
        ("trails", cells("routes/tiles/trails")),
        // The trail record files lie beside the far files, which name them.
        ("trail", cells("routes/tiles/trails").map(|trails| trails.replace("trails/{cell}", "long/{id}"))),
    ] {
        if let Some(url) = url {
            active[key] = json!(url);
        }
    }
    let pointer = json!({"format": 2, "origins": origins, "active": active});
    let body = serde_json::to_vec(&pointer).map_err(|e| e.to_string())?;
    std::fs::write(request.output.join("catalog.json"), body).map_err(|e| e.to_string())
}

fn checked(store: &Store, file: &LayerFile) -> Result<std::path::PathBuf, String> {
    let path = store.ensure(&file.sha256)?;
    if hash_file(&path)? != (file.sha256.clone(), file.size) {
        return Err(format!("planner artifact `{}` differs from its receipt", file.path));
    }
    Ok(path)
}

/// The file `path` of the step `step` of the release of `lists`.
fn output<'a>(lists: &'a Files, step: &str, path: &str) -> Result<&'a LayerFile, String> {
    let output = lists.outputs.iter().find(|output| output.step == step);
    let file = output.and_then(|output| output.files.iter().find(|file| file.path == path));
    file.ok_or_else(|| format!("the planner has no {path} of {step}"))
}

/// The planner release document of the release of `lists`, and the entry of each of its files:
/// from its step indexes, or from its `files` alone in format 1.
fn descriptor(lists: &Files, store: &Store) -> Result<(Value, BTreeMap<String, Value>), String> {
    let read =
        |step: &str, path: &str| std::fs::read(checked(store, output(lists, step, path)?)?).map_err(|e| e.to_string());
    let document: Value = serde_json::from_slice(&read(INDEX, "release.json")?).map_err(|e| e.to_string())?;
    let files = files(&document, |_| true, |index| read(&index.step, "index.json"))?;
    Ok((document, files))
}

#[derive(Deserialize)]
struct Stored {
    bytes: u64,
    sha256: String,
}

#[derive(Deserialize)]
struct File {
    transport: Stored,
}

pub fn verify(root: &Path, previous: Option<&Release>, release: &Release, store: &Store) -> Result<(), String> {
    let lists = release.load(in_store(store))?;
    let (document, files) = descriptor(&lists, store)?;
    if document["region"] != release.settings.region.rsplit('/').next().unwrap_or("")
        || document["format"] != 2
        || document["grid"] != json!({"format": 3, "zoom": 9})
    {
        return Err("planner region or grid format differs".into());
    }
    let previous = previous.map(|release| release.load(in_store(store)).and_then(|lists| descriptor(&lists, store)));
    let previous = previous.transpose()?.map(|(_, files)| files);
    let changed = |name: &str| previous.as_ref().is_none_or(|old| old.get(name) != files.get(name));
    let owned = lists.objects();
    let mut paths = BTreeMap::new();
    for (name, file) in &files {
        let file: File = serde_json::from_value(file.clone()).map_err(|e| format!("{name}: {e}"))?;
        let stored = file.transport;
        if stored.sha256.len() != 64
            || !stored.sha256.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            || owned.get(stored.sha256.as_str()) != Some(&stored.bytes)
        {
            return Err(format!("planner file `{name}` is not a client object of this release"));
        }
        if changed(name) || name.ends_with(".json") {
            let file =
                LayerFile { path: format!("objects/{}", stored.sha256), size: stored.bytes, sha256: stored.sha256 };
            paths.insert(file.path.clone(), checked(store, &file)?);
        }
    }
    // The verifier reads the index of each grid step at `indexes/<step>/` and its folder at `named/<step>/`.
    for (step, folder) in folders(lists.outputs.iter().map(|output| (output.step.as_str(), output.files.as_slice())))? {
        if step == INDEX {
            paths.insert("release.json".into(), checked(store, &folder[0].1)?);
            continue;
        }
        for (path, file) in folder {
            paths.insert(format!("named/{step}/{path}"), checked(store, &file)?);
        }
    }
    for step in document["indexes"].as_object().into_iter().flat_map(|indexes| indexes.keys()) {
        paths.insert(format!("indexes/{step}/index.json"), checked(store, output(&lists, step, "index.json")?)?);
    }
    let scratch = tempfile::tempdir_in(store.root()).map_err(|e| e.to_string())?;
    let source = scratch.path().join("source");
    for (name, path) in paths {
        let target = source.join(name);
        std::fs::create_dir_all(target.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::hard_link(path, target).map_err(|e| e.to_string())?;
    }
    if let Some(previous) = &previous {
        let previous = serde_json::to_vec(&json!({"files": previous})).map_err(|e| e.to_string())?;
        std::fs::write(source.join("previous.json"), previous).map_err(|e| e.to_string())?;
    }
    let ready = Command::new("uv")
        .args([
            "sync",
            "--locked",
            "--offline",
            "--check",
            "--inexact",
            "--no-default-groups",
            "--no-python-downloads",
            "--group",
            "planner-maps",
        ])
        .current_dir(root)
        .output()
        .map_err(|e| format!("planner verification needs the offline uv tooling: {e}"))?;
    if !ready.status.success() {
        return Err(format!(
            "prepare the locked planner-maps tooling before verification: {}",
            String::from_utf8_lossy(&ready.stderr).trim()
        ));
    }
    let output = Command::new("uv")
        .args([
            "run",
            "--locked",
            "--offline",
            "--no-sync",
            "--no-default-groups",
            "--no-python-downloads",
            "--group",
            "planner-maps",
            "python",
            "-m",
            "tools.planner_verify",
        ])
        .arg(&source)
        .current_dir(root)
        .output()
        .map_err(|e| format!("planner verification needs the offline uv tooling: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "planner stored-artifact verification failed; prepare the locked planner-maps tooling first: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let cells = |name: &str| {
        name == "routing/directory.bin" || name == "routing/package.json" || name.starts_with("routing/objects/")
    };
    if files.keys().any(|name| cells(name) && changed(name)) {
        let read = |name: &str| {
            let file = files.get(name).ok_or(format!("the planner has no {name}"))?;
            let file: File = serde_json::from_value(file.clone()).map_err(|e| format!("{name}: {e}"))?;
            std::fs::read(store.ensure(&file.transport.sha256)?).map_err(|e| format!("{name}: {e}"))
        };
        let (directory, info) = (read("routing/directory.bin")?, read("routing/package.json")?);
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        planner_router::install::check(&directory, &info, threads, |sha256| {
            std::fs::File::open(store.ensure(sha256).map_err(std::io::Error::other)?)
        })
        .map_err(|e| format!("the routing cells: {e}"))?;
    }
    Ok(())
}
