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

/// The files that a planner client finds by name, from the files of each step: the release
/// document and the public files of `planner/index`, and the index of each grid at
/// `indexes/<step>/index.json`. Their digest is the id of the planner release.
pub fn named<'a>(
    outputs: impl IntoIterator<Item = (&'a str, &'a [LayerFile])>,
) -> Result<Vec<(String, LayerFile)>, String> {
    let mut named = Vec::new();
    for (step, files) in outputs {
        if step == INDEX {
            let public = files.iter().filter(|file| file.path == "release.json" || file.path.starts_with("public/"));
            named.extend(public.map(|file| (file.path.clone(), file.clone())));
        } else if step.starts_with("planner/") && step.ends_with("/grid") {
            let file =
                files.iter().find(|file| file.path == "index.json").ok_or(format!("{step} has no index.json"))?;
            named.push((format!("indexes/{step}/index.json"), file.clone()));
        }
    }
    if !named.iter().any(|(path, _)| path == "release.json") {
        return Err(format!("{INDEX} has no release.json"));
    }
    named.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(named)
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

/// Write `catalog.json`: the URLs of the planner release whose id is the digest of the named files.
pub fn pointer(request: &Request) -> Result<(), String> {
    let named = named(request.layer_files.iter().map(|(step, files)| (step.as_str(), files.as_slice())))?;
    let id = obc_data::engine::digest(named.iter().map(|(path, file)| (path.as_str(), file.sha256.as_str())));
    let origins: Origins = serde_json::from_value(request.options["origins"].clone()).map_err(|e| e.to_string())?;
    let path = request.layers.get(INDEX).and_then(|files| files.get("release.json")).ok_or("no release.json")?;
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let document: Value = serde_json::from_slice(&bytes).map_err(|e| format!("release.json: {e}"))?;
    if !document["areas"].is_array() {
        return Err("release.json names no areas".into());
    }
    let tiles = format!("{}/releases/{id}", origins.tiles_origin);
    let files = files(
        &document,
        |_| true,
        |index| {
            let path = request.layers.get(&index.step).and_then(|files| files.get("index.json"));
            let path = path.ok_or_else(|| format!("{} is no input", index.step))?;
            std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
        },
    )?;
    let layers: BTreeMap<_, _> = DATA_LAYERS
        .into_iter()
        .filter(|kind| files.contains_key(&format!("maps/{kind}.json")))
        .map(|kind| (kind, format!("{tiles}/{kind}.json")))
        .collect();
    let mut active = json!({
        "device_catalog": format!("{}/cell-catalog/catalog.json", origins.objects_origin),
        "routing": format!("{}/planner-api/releases/{id}/routing", origins.api_origin),
        "search": format!("{}/planner-api/releases/{id}/search", origins.api_origin),
        "downloads": format!("{}/planner-api/releases/{id}/downloads", origins.api_origin),
        "id": id, "manifest": format!("{}/releases/{id}/release.json", origins.objects_origin),
        "region": document["region"], "name": document["name"], "bounds": document["bounds"],
        "areas": document["areas"],
        "basemap": format!("{tiles}/basemap.json"), "places": format!("{tiles}/places.json"),
        "overlays": format!("{tiles}/overlays.json"), "terrain": format!("{tiles}/terrain/{{z}}/{{x}}/{{y}}.webp"),
        "glyphs": format!("{tiles}/maps/assets/fonts/{{fontstack}}/{{range}}.pbf"),
        "sprites": format!("{tiles}/maps/assets/sprites/v4"), "routes": format!("{tiles}/routes/tiles/{{activity}}/{{cell}}.json"),
        "attribution": document["attribution"], "landcover_attribution": document["landcover_attribution"],
        "terrain_attribution": document["terrain_attribution"], "layers": layers,
    });
    for (kind, extension) in [("shade", "webp"), ("contours", "mvt")] {
        if files.contains_key(&format!("maps/{kind}.json")) {
            active[kind] = json!(format!("{tiles}/{kind}/{{z}}/{{x}}/{{y}}.{extension}"));
        }
    }
    if files.contains_key("trailview/rules.json") {
        active["trailview_rules"] = json!(format!("{tiles}/trailview/rules.json"));
    }
    if files.keys().any(|name| name.starts_with("routes/tiles/facts/")) {
        active["facts"] = json!(format!("{tiles}/routes/tiles/facts/{{cell}}.json"));
    }
    if files.keys().any(|name| name.starts_with("routes/tiles/trails/")) {
        active["trails"] = json!(format!("{tiles}/routes/tiles/trails/{{cell}}.json"));
        active["trail"] = json!(format!("{tiles}/routes/tiles/long/{{id}}.json"));
    }
    let pointer = json!({"format": 1, "origins": origins, "active": active});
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

/// The planner release document of the release of `lists`, and the entry of each of its files:
/// from its step indexes, or from its `files` alone in format 1.
fn descriptor(lists: &Files, store: &Store) -> Result<(Value, BTreeMap<String, Value>), String> {
    let named = named(lists.outputs.iter().map(|output| (output.step.as_str(), output.files.as_slice())))?;
    let read = |path: &str| {
        let file = named.iter().find(|(named, _)| named == path).ok_or_else(|| format!("the planner has no {path}"))?;
        std::fs::read(checked(store, &file.1)?).map_err(|e| e.to_string())
    };
    let document: Value = serde_json::from_slice(&read("release.json")?).map_err(|e| e.to_string())?;
    let files = files(&document, |_| true, |index| read(&format!("indexes/{}/index.json", index.step)))?;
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
    for (path, file) in named(lists.outputs.iter().map(|output| (output.step.as_str(), output.files.as_slice())))? {
        paths.insert(path, checked(store, &file)?);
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
