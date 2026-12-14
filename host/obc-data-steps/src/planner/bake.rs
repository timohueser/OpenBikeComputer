//! Standalone outputs for local queries and the TrailView viewer.

use std::fs;

use obc_data::cli::Bake;

use super::*;

pub const BAKES: &[Bake] = &[
    Bake {
        name: "routing",
        extras: &[],
        reusable: None,
        prepared: &["terrain"],
        steps: |root, inputs, regions, store| steps(root, inputs, regions, store, Goal::Routing),
        export: routing,
    },
    Bake {
        name: "trailview",
        extras: &[("canopy", "forest"), ("snow", "snow")],
        reusable: Some(reusable),
        prepared: &["terrain", "colour"],
        steps: |root, inputs, regions, store| steps(root, inputs, regions, store, Goal::TrailView),
        export: trailview,
    },
];

fn steps(root: &Path, inputs: &Inputs, regions: &Regions, store: &Store, goal: Goal) -> Result<Steps, Unplanned> {
    let osmium = obc_osm::ShardRunner::check(&obc_osm::OsmiumRunner::default());
    Planner::build(root, inputs, regions, store, osmium, goal)
}

fn output<'a>(outputs: &'a [Output], name: &str) -> Result<&'a Output, String> {
    outputs.iter().find(|o| o.step == name).ok_or_else(|| format!("no output of {name}"))
}

fn file<'a>(output: &'a Output, path: &str) -> Result<&'a LayerFile, String> {
    output.files.iter().find(|f| f.path == path).ok_or_else(|| format!("{} has no {path}", output.step))
}

fn routing(store: &Store, outputs: &[Output], out: &Path) -> Result<(), String> {
    let package = output(outputs, "planner/routing")?;
    let read = |path| fs::read(store.object(&file(package, path)?.sha256)).map_err(|e| format!("{path}: {e}"));
    let directory = read("cells/directory.bin")?;
    let info = read("cells/package.json")?;
    planner_router::install::install(out, (&directory, &info), (None, None), 1, |hash| {
        fs::File::open(store.object(hash))
    })
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub(super) const PREVIEW_FILES: &[(&str, &[&str])] = &[
    ("planner/terrain", &["terrain.mbtiles"]),
    ("planner/trailview-features", &["trailview-features.pmtiles"]),
    ("planner/trailview-rules", &["rules.json"]),
    ("planner/trailview-ground", &["ground.pmtiles"]),
    ("planner/trailview-colour", &["q1.pmtiles", "q2.pmtiles", "q3.pmtiles", "q4.pmtiles"]),
];

const OPTIONAL: &[(&str, &[&str])] =
    &[("planner/trailview-canopy", &["trailview-canopy.pmtiles"]), ("planner/snow", &["snow.pmtiles"])];

#[derive(serde::Serialize)]
struct Scene<'a> {
    bounds: &'a serde_json::Value,
    identity: String,
    files: Vec<&'a LayerFile>,
}

fn scene(outputs: &[Output]) -> Result<Scene<'_>, String> {
    let bounds = &output(outputs, "planner/trailview-features")?.options["bounds"];
    let mut files = Vec::new();
    let extras = OPTIONAL.iter().filter(|(name, _)| outputs.iter().any(|o| o.step == *name));
    for &(step, paths) in PREVIEW_FILES.iter().chain(extras) {
        let layer = output(outputs, step)?;
        for path in paths {
            files.push(file(layer, path)?);
        }
    }
    // A key identifies the selected bytes. Different source versions can supply the same bytes.
    let inputs: Vec<_> = outputs.iter().map(|o| (&o.step, &o.key, &o.digest, &o.snapshots)).collect();
    let identity = obc_data::store::sha256_hex(&serde_json::to_vec(&inputs).map_err(|e| e.to_string())?);
    Ok(Scene { bounds, identity, files })
}

fn reusable(outputs: &[Output], dir: &Path) -> bool {
    let Ok(scene) = scene(outputs) else { return false };
    let Ok(bytes) = fs::read(dir.join("scene.json")) else { return false };
    serde_json::to_vec(&scene).is_ok_and(|expected| bytes == expected)
        && scene
            .files
            .iter()
            .all(|f| obc_data::store::hash_file(&dir.join(&f.path)).is_ok_and(|(hash, _)| hash == f.sha256))
}

fn trailview(store: &Store, outputs: &[Output], out: &Path) -> Result<(), String> {
    let scene = scene(outputs)?;
    for f in &scene.files {
        fs::copy(store.object(&f.sha256), out.join(&f.path)).map_err(|e| format!("{}: {e}", f.path))?;
    }
    // The marker is visible only once all the archives have been copied.
    obc_data::store::write_atomic(&out.join("scene.json"), &serde_json::to_vec(&scene).map_err(|e| e.to_string())?)
}

#[test]
fn retry_checks_completed_bytes_and_all_inputs_even_when_a_version_has_the_same_bytes() {
    use obc_data::release::{Cost, SnapshotRead};
    use obc_data::store::sha256_hex;
    let temp = tempfile::tempdir().unwrap();
    let store = Store::at(temp.path().join("store"));
    let object = store.object(&sha256_hex(b"x"));
    fs::create_dir_all(object.parent().unwrap()).unwrap();
    fs::write(object, b"x").unwrap();
    let mut outputs: Vec<_> = PREVIEW_FILES
        .iter()
        .chain(OPTIONAL)
        .map(|&(step, paths)| Output {
            step: step.into(),
            layer: step.into(),
            format: 1,
            revision: 1,
            client: Client::All,
            options: json!({"bounds":[1,2,3,4]}),
            snapshots: Default::default(),
            inputs: vec![],
            key: step.into(),
            digest: sha256_hex(b"x"),
            files: paths
                .iter()
                .map(|&path| LayerFile { path: path.into(), size: 1, sha256: sha256_hex(b"x") })
                .collect(),
            cost: Cost { wall_ms: 0, peak_rss_bytes: None, bytes_out: 1 },
        })
        .collect();
    let dir = temp.path();
    assert!(!reusable(&outputs, dir));
    trailview(&store, &outputs, dir).unwrap();
    assert!(reusable(&outputs, dir));
    assert!(!reusable(&outputs[..outputs.len() - 1], dir));
    let mut changed = outputs.clone();
    changed[0].key.push('2');
    assert!(!reusable(&changed, dir));
    outputs[0].snapshots.insert("terrain".into(), SnapshotRead { version: "other".into(), params: vec![] });
    assert!(!reusable(&outputs, dir));
    trailview(&store, &outputs, dir).unwrap();
    fs::write(dir.join("snow.pmtiles"), b"y").unwrap();
    assert!(!reusable(&outputs, dir));
}
