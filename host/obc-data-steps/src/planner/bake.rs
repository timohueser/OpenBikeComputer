//! Standalone outputs for local queries and the TrailView viewer.

use std::fs;

use obc_data::cli::Bake;

use super::*;

pub const BAKES: &[Bake] = &[
    Bake {
        name: "routing",
        prepared: &["terrain"],
        steps: |root, inputs, regions, store| steps(root, inputs, regions, store, Goal::Routing),
        export: routing,
    },
    Bake {
        name: "trailview",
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

fn trailview(store: &Store, outputs: &[Output], out: &Path) -> Result<(), String> {
    let features = output(outputs, "planner/trailview-features")?;
    for &(step, files) in PREVIEW_FILES {
        let layer = output(outputs, step)?;
        for path in files {
            let from = store.object(&file(layer, path)?.sha256);
            fs::copy(from, out.join(path)).map_err(|e| format!("{path}: {e}"))?;
        }
    }
    fs::write(out.join("bounds.json"), features.options["bounds"].to_string()).map_err(|e| e.to_string())
}
