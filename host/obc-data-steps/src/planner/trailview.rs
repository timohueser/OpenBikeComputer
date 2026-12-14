use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;

use obc_bake::coverage::Coverage;
use obc_data::engine::{Client, Input, Layer, Run, Step};
use obc_data::ground::GroundSource;
use obc_data::prepared::Manifest;
use obc_data::product::{Inputs, Unplanned, Wanted};
use obc_data::sources::attribution;
use obc_data::store::Store;
use serde_json::json;

use super::grids::map_grid;
use super::{layer_files, prepared, snapshot, survey_dates, whole, TrailView, WORLDCOVER_GRID};
use crate::device::invalid;
use crate::readers::{self, WEB_PLANNER};
use crate::region_sources::MERGED;
use crate::{functions, python};

/// Its format is `features_format` of `specs/trailview-features.md`. Its step `planner/trailview-stamps`
/// holds what the stamp worker makes of the tiles; `stamp_version` of `specs/trailview-tiles.md` says
/// which stamp code made it.
pub static PLANNER_TRAILVIEW_FEATURES: Layer =
    Layer { revision: 53, ..whole("planner/trailview-features", 6, &[&WEB_PLANNER]) };
/// The TrailView ruleset, `rules.json` of `specs/trailview-tiles.md`. Its format is `format` of
/// `rules.json`, `FORMAT` of `tools/trailview/rules.py`.
pub static PLANNER_TRAILVIEW_RULES: Layer =
    whole("planner/trailview-rules", 3, &[&WEB_PLANNER, &readers::PLANNER_TRAILVIEW_GROUND]);
/// The TrailView ground tiles: the material, the lithology and the region in one tile. Its format is
/// `trailview_format` of the ground archive in `specs/trailview-tiles.md`.
pub static PLANNER_TRAILVIEW_GROUND: Layer =
    Layer { revision: 5, ..whole("planner/trailview-ground", 3, &[&WEB_PLANNER]) };
/// The TrailView colour tiles. Its format is `trailview_format` of a colour archive in
/// `specs/trailview-tiles.md`.
pub static PLANNER_TRAILVIEW_COLOUR: Layer = whole("planner/trailview-colour", 2, &[&WEB_PLANNER]);
/// Its format is `canopy_format` of `specs/trailview-tiles.md`.
pub static PLANNER_TRAILVIEW_CANOPY: Layer = whole("planner/trailview-canopy", 1, &[&WEB_PLANNER]);

pub(super) fn features(bounds: [f64; 4], sea: Input) -> Result<Step, Unplanned> {
    let kinds: serde_json::Value = serde_json::from_str(include_str!("../../../../data/trailview/kinds.json"))
        .map_err(|e| Unplanned::Failed(format!("data/trailview/kinds.json: {e}")))?;
    let roads: serde_json::Value = serde_json::from_str(include_str!("../../../../data/trailview/roads.json"))
        .map_err(|e| Unplanned::Failed(format!("data/trailview/roads.json: {e}")))?;
    let waterways: serde_json::Value = serde_json::from_str(include_str!("../../../../data/trailview/waterways.json"))
        .map_err(|e| Unplanned::Failed(format!("data/trailview/waterways.json: {e}")))?;
    let finishes: serde_json::Value = serde_json::from_str(include_str!("../../../../data/trailview/finishes.json"))
        .map_err(|e| Unplanned::Failed(format!("data/trailview/finishes.json: {e}")))?;
    let parts: serde_json::Value = serde_json::from_str(include_str!("../../../../data/trailview/parts.json"))
        .map_err(|e| Unplanned::Failed(format!("data/trailview/parts.json: {e}")))?;
    // The heights of roads, rivers and lakes come from the master terrain, by the class rules of the
    // roads; the sea, which OSM maps only as coastlines, from the water polygons.
    let plan: serde_json::Value = serde_json::from_str(include_str!("../../../../data/trailview/plan.json"))
        .map_err(|e| Unplanned::Failed(format!("data/trailview/plan.json: {e}")))?;
    // The rules of the ground plan's levels that the bake runs, as the solver's rows of the roads.
    let levels = obc_trailview_features::kinds::level_rows(&roads, &waterways, &plan);
    let roads = obc_trailview_features::kinds::solver_rows(&roads);
    let waterways = obc_trailview_features::kinds::waterway_rows(&waterways);
    let finishes = obc_trailview_features::kinds::finish_rows(&finishes);
    let parts = obc_trailview_features::kinds::part_rows(&parts);
    Ok(Step {
        layer: &PLANNER_TRAILVIEW_FEATURES,
        name: "planner/trailview-features".into(),
        inputs: vec![Input::step(MERGED), Input::step("planner/terrain/grid"), sea],
        options: json!({"bounds": bounds, "kinds": kinds, "roads": roads, "finishes": finishes,
                    "waterways": waterways, "levels": levels, "parts": parts,
                    "attribution": attribution("osm-planet")}),
        outputs: vec!["trailview-features.pmtiles".into()],
        run: Run::Rust(&functions::TRAILVIEW_FEATURES),
        client: Client::All,
    })
}

pub(super) fn stamps(root: &Path, bounds: [f64; 4]) -> Result<Step, Unplanned> {
    Ok(Step {
        layer: &PLANNER_TRAILVIEW_FEATURES,
        name: "planner/trailview-stamps".into(),
        inputs: vec![Input::step("planner/trailview-features")],
        // A change of the stamp code stales this step only; the feature tiles stay.
        options: json!({"bounds": bounds, "attribution": attribution("osm-planet"),
                    "cache_bytes": obc_trailview_features::stamps::CACHE_BYTES,
                    "stamp_sources": stamp_sources(root).map_err(Unplanned::Failed)?}),
        outputs: vec!["trailview-stamps.pmtiles".into()],
        run: Run::Rust(&functions::TRAILVIEW_STAMPS),
        client: Client::All,
    })
}

/// The canopy layer of `bounds`: the blocks of `forest` that `outline`, the outline of the region,
/// meets, with the credits of the canopy models of their tiles and of the leaf type. None while the
/// store lacks a manifest; then `wanted` has its fetch. A version that lacks one of those blocks
/// refuses.
fn canopy(
    inputs: &Inputs,
    store: &Store,
    (bounds, outline): ([f64; 4], &Coverage),
    wanted: &mut Vec<Wanted>,
) -> Result<Option<Step>, Unplanned> {
    use crate::forest_reference::{block_models, path, region, FORMAT, ID, LEAF_TYPE};
    let sources = obc_data::sources::all();
    let mut needed: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for block in region(outline).map_err(Unplanned::Failed)? {
        let models = block_models(sources, block).into_values().flatten().map(|(_, model)| model.id.clone());
        let mut models: Vec<String> = models.collect();
        if !models.is_empty() {
            let mut seen = BTreeSet::new();
            models.retain(|model| seen.insert(model.clone()));
            needed.insert(path(block), models);
        }
    }
    let held = |manifest: &Manifest| Ok(manifest.files.iter().map(|file| file.path.clone()).collect());
    let paths = needed.keys().cloned().collect();
    let Some((pinned, files)) = prepared(inputs, store, (ID, FORMAT), &paths, held, wanted)? else {
        return Ok(None);
    };
    let mut credits: Vec<&str> = Vec::new();
    for model in files.iter().flat_map(|path| needed[path].iter().map(String::as_str)).chain([LEAF_TYPE]) {
        let credit = attribution(model);
        if !credits.contains(&credit) {
            credits.push(credit);
        }
    }
    Ok(Some(python(
        &PLANNER_TRAILVIEW_CANOPY,
        "planner/trailview-canopy",
        vec![Input::Snapshot { source: ID.into(), version: pinned, params: Vec::new(), files }],
        json!({"bounds": bounds, "attribution": credits.join("; ")}),
        ("tools.planner_trailview_canopy", Some("planner-snow")),
        &["trailview-canopy.pmtiles"],
    )))
}

/// The version of `colour` that the target reads, and its files of `year` of the blocks that `outline`
/// meets. None while the store lacks the manifest; then `wanted` has its fetch.
fn trailview_colour(
    inputs: &Inputs,
    store: &Store,
    outline: &Coverage,
    year: u16,
    wanted: &mut Vec<Wanted>,
) -> Result<Option<(String, Vec<String>)>, Unplanned> {
    use crate::colour_reference::{files, FORMAT, ID};
    let needed = files(&crate::forest_reference::region(outline).map_err(Unplanned::Failed)?, year);
    let held = |manifest: &Manifest| Ok(manifest.files.iter().map(|file| file.path.clone()).collect());
    prepared(inputs, store, (ID, FORMAT), &needed, held, wanted)
}

/// The TrailView layers of `bounds`, as `specs/trailview-tiles.md` defines them. The ruleset step is the
/// one reader of `data/trailview/`: its option `ruleset` is the digest of the files, and the ground
/// steps read its outputs, so the region ids of the tiles are those of `rules.json`. The material, the
/// lithology and the region bake in their own steps, so a change of the regions does not bake the
/// material again, and `planner/trailview-ground` joins them.
pub(super) fn layers(
    root: &Path,
    inputs: &Inputs,
    store: &Store,
    on: &dyn Fn(&str) -> bool,
    (bounds, outline): ([f64; 4], &Coverage),
    config: &TrailView,
    wanted: &mut Vec<Wanted>,
) -> Result<Vec<Step>, Unplanned> {
    let mut steps = Vec::new();
    let tool = |module| (module, Some("trailview"));
    if on("trailview-ground") && !on("trailview-rules") {
        return Err(invalid("the layer trailview-ground reads trailview-rules: name both".into()));
    }
    if on("trailview-rules") {
        let ruleset = json!({"ruleset": ruleset(root).map_err(Unplanned::Failed)?});
        let outputs = ["rules.json", "regions.json", "materials.json", "ground.json"];
        let rules = python(
            &PLANNER_TRAILVIEW_RULES,
            "planner/trailview-rules",
            Vec::new(),
            ruleset,
            tool("tools.trailview.rules"),
            &outputs,
        );
        steps.push(Step { client: Client::None, ..rules });
        steps.push(Step {
            client: Client::Paths(vec!["objects".into(), "index.json".into()]),
            ..python(
                &PLANNER_TRAILVIEW_RULES,
                "planner/trailview-rules/grid",
                vec![layer_files("planner/trailview-rules", &["rules.json"])],
                json!({"kind": "trailview-rules"}),
                ("tools.planner_grid_pack", None),
                &["objects", "index.json"],
            )
        });
    }
    let bbox = ("bbox".to_string(), bounds.map(|degrees| degrees.to_string()).join(","));
    let year = config.colour_year.to_string();
    let colour = match on("trailview-ground") || on("trailview-colour") {
        true => trailview_colour(inputs, store, outline, config.colour_year, wanted)?,
        false => None,
    };
    let colour_input = || {
        let (version, files) = colour.clone().unwrap_or_default();
        Input::Snapshot { source: crate::colour_reference::ID.into(), version, params: Vec::new(), files }
    };
    let credit = |sources: &[&str]| {
        sources.iter().map(|id| attribution(id).replace("{year}", &year)).collect::<Vec<_>>().join("; ")
    };
    let grid = match on("trailview-ground") {
        true => crate::device::text(inputs, store, WORLDCOVER_GRID, &[], wanted)?,
        false => None,
    };
    if let Some(grid) = grid {
        let rules = |file: &str| layer_files("planner/trailview-rules", &[file]);
        let tiles: Vec<_> =
            worldcover_tiles(bounds, &grid)?.into_iter().map(|tile| ("tile".to_string(), tile)).collect();
        let ground = |layer: &str, reads: Vec<Input>| {
            let output = format!("{layer}.pmtiles");
            let mut options = json!({"layer": layer, "bounds": bounds});
            if layer == "material" {
                options["year"] = json!(config.colour_year);
            }
            python(
                &PLANNER_TRAILVIEW_GROUND,
                &format!("planner/trailview-{layer}"),
                reads,
                options,
                tool("tools.trailview.ground"),
                &[&output],
            )
        };
        let chains = obc_data::ground::Ground::load(root).map_err(Unplanned::Failed)?;
        let mut read = |chain: &[GroundSource], mut reads: Vec<Input>| {
            for step in ground_sources(chain, bounds)? {
                let id = step.source.as_str();
                reads.push(match id {
                    "osm-planet" => layer_files(MERGED, &["osm.pbf"]),
                    "esa-worldcover" => snapshot(inputs, store, id, tiles.clone(), wanted)?,
                    crate::colour_reference::ID => colour_input(),
                    _ if step.per_box() => {
                        let digest = ("ground".to_string(), step.capture_digest());
                        snapshot(inputs, store, id, vec![bbox.clone(), digest], wanted)?
                    }
                    _ => {
                        let parts = step.parts_in(bounds).map(|part| ("part".into(), part.clone())).collect();
                        snapshot(inputs, store, id, parts, wanted)?
                    }
                });
            }
            Ok::<_, Unplanned>(reads)
        };
        let lithology_output = layer_files("planner/trailview-lithology", &["lithology.pmtiles"]);
        let chain_rules = || layer_files("planner/trailview-rules", &["materials.json", "ground.json"]);
        // The heights find the face of a mapped cliff.
        let heights = Input::step("planner/terrain/grid");
        let material = read(&chains.material.sources, vec![chain_rules(), lithology_output, heights])?;
        let lithology = read(&chains.lithology.sources, vec![chain_rules()])?;
        let dates = survey_dates::dates(store, &material, wanted)?;
        let parts = [("material", material), ("lithology", lithology), ("region", vec![rules("regions.json")])];
        let joined = parts
            .iter()
            .map(|(layer, _)| layer_files(&format!("planner/trailview-{layer}"), &[&format!("{layer}.pmtiles")]));
        let mut joined = ground("ground", joined.collect());
        let read = ground_sources(chains.material.sources.iter().chain(&chains.lithology.sources), bounds)?;
        let mut credits: Vec<&str> = read.iter().map(|step| step.source.as_str()).collect();
        credits.extend(["resolve-ecoregions", "natural-earth"]);
        joined.options["attribution"] =
            json!([credit(&credits), dates].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("; "));
        steps.extend(parts.into_iter().map(|(layer, reads)| Step { client: Client::None, ..ground(layer, reads) }));
        steps.push(joined);
    }
    if on("trailview-colour") {
        let archives = ["q1", "q2", "q3", "q4"];
        let outputs = archives.map(|archive| format!("{archive}.pmtiles"));
        let colour = python(
            &PLANNER_TRAILVIEW_COLOUR,
            "planner/trailview-colour",
            vec![colour_input()],
            json!({"bounds": bounds, "year": config.colour_year, "variant": config.colour,
                   "attribution": credit(&["sentinel-2-mosaics"])}),
            tool("tools.trailview.colour"),
            &outputs.iter().map(String::as_str).collect::<Vec<_>>(),
        );
        let grids =
            archives.map(|archive| map_grid(&colour, &format!("trailview-colour-{archive}"), Some(archive), bounds));
        steps.push(Step { client: Client::None, ..colour });
        steps.extend(grids);
    }
    if on("trailview-canopy") {
        steps.extend(canopy(inputs, store, (bounds, outline), wanted)?);
    }
    Ok(steps)
}

/// The digest of the JSON files of `data/trailview/`, by their paths in it, as `digest` of
/// `tools/trailview/rules.py` gives it.
fn ruleset(root: &Path) -> Result<String, String> {
    let base = root.join("data/trailview");
    let mut files = Vec::new();
    walk(&base, &base, &|path| path.extension().is_some_and(|extension| extension == "json"), &mut files)?;
    Ok(obc_data::engine::digest(files.iter().map(|(name, sha256)| (name.as_str(), sha256.as_str()))))
}

const STAMP_PROCESS: &str = "builder/web/scripts/trailview-stamps.mjs";

/// The version of the emitted bake (including the inlined parts bridge by source), plus the files
/// outside that bundle. Plans without Node, npm packages or the bridge use the wider source set.
fn stamp_sources(root: &Path) -> Result<serde_json::Value, String> {
    let version = std::process::Command::new("node")
        .args(["--max-old-space-size=1024", STAMP_PROCESS, "--version"])
        .current_dir(root)
        .output()
        .ok()
        .filter(|result| result.status.success())
        .and_then(|result| String::from_utf8(result.stdout).ok())
        .filter(|version| version.len() == 16 && version.bytes().all(|b| b.is_ascii_hexdigit()));
    stamp_identity(root, version.as_deref())
}

fn stamp_identity(root: &Path, version: Option<&str>) -> Result<serde_json::Value, String> {
    let mut files = Vec::new();
    if version.is_none() {
        possible_stamp_sources(root, &mut files)?;
    }
    for name in ["builder/web/vite/stamp-bundle.ts", STAMP_PROCESS, "builder/web/package-lock.json"] {
        let bytes = std::fs::read(root.join(name)).map_err(|e| format!("{name}: {e}"))?;
        files.push((name.to_string(), obc_data::store::sha256_hex(&bytes)));
    }
    let digest = obc_data::engine::digest(files.iter().map(|(name, hash)| (name.as_str(), hash.as_str())));
    Ok(json!({"version": version, "digest": digest}))
}

fn possible_stamp_sources(root: &Path, files: &mut Vec<(String, String)>) -> Result<(), String> {
    let typescript = |path: &Path| {
        let name = path.to_string_lossy();
        name.ends_with(".ts") && !name.ends_with(".test.ts") && !path.components().any(|part| part.as_os_str() == "pkg")
    };
    walk(&root.join("builder/web/src/lib/trailview"), root, &typescript, files)?;
    walk(&root.join("data/trailview"), root, &|path| path.extension().is_some_and(|e| e == "json"), files)?;
    // The tracked sources of the parts bridge but their Markdown, as `partsSources` of the stamp bundle takes them.
    let listed = std::process::Command::new("git")
        .args(["ls-files", "-z", "--", "host/obc-trailview-parts", "builder/trailview-parts-wasm", ":(exclude)*.md"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("git ls-files: {e}"))?;
    if !listed.status.success() {
        return Err(format!("git ls-files: {}", String::from_utf8_lossy(&listed.stderr)));
    }
    for name in listed.stdout.split(|&b| b == 0).filter(|n| !n.is_empty()) {
        let name = String::from_utf8_lossy(name).into_owned();
        let bytes = std::fs::read(root.join(&name)).map_err(|e| format!("{name}: {e}"))?;
        files.push((name, obc_data::store::sha256_hex(&bytes)));
    }
    Ok(())
}

/// The SHA-256 of each file under `dir` that `keep` takes, by its path from `base`.
fn walk(dir: &Path, base: &Path, keep: &dyn Fn(&Path) -> bool, out: &mut Vec<(String, String)>) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            walk(&path, base, keep, out)?;
        } else if keep(&path) {
            let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let name = path.strip_prefix(base).unwrap().to_string_lossy().replace('\\', "/");
            out.push((name, obc_data::store::sha256_hex(&bytes)));
        }
    }
    Ok(())
}

/// The sources of a ground chain that its step reads over `bounds`, each once: a source with an
/// `extent` only where the extent meets the bounds.
fn ground_sources<'a>(
    chain: impl IntoIterator<Item = &'a GroundSource>,
    bounds: [f64; 4],
) -> Result<Vec<&'a GroundSource>, Unplanned> {
    let mut found: Vec<&GroundSource> = Vec::new();
    for step in chain {
        let Some(source) = obc_data::sources::all().iter().find(|source| source.id == step.source) else {
            return Err(invalid(format!(
                "data/trailview/ground.json reads `{}`, which data/sources.toml lacks",
                step.source
            )));
        };
        if (source.extent.is_none() || source.meets(bounds))
            && (step.parts.is_empty() || step.parts_in(bounds).next().is_some())
            && !found.iter().any(|seen| seen.source == step.source)
        {
            found.push(step);
        }
    }
    Ok(found)
}

/// The 3° WorldCover tiles that `bounds` overlaps and that its grid lists, named by their south-west
/// corner. WorldCover has no tile over open sea.
fn worldcover_tiles(bounds: [f64; 4], grid: &str) -> Result<Vec<String>, Unplanned> {
    let grid: serde_json::Value =
        serde_json::from_str(grid).map_err(|e| Unplanned::Failed(format!("{WORLDCOVER_GRID}: {e}")))?;
    let land: HashSet<&str> = grid["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|feature| feature["properties"]["ll_tile"].as_str())
        .collect();
    Ok(worldcover_squares(bounds).into_iter().filter(|tile| land.contains(tile.as_str())).collect())
}

fn worldcover_squares([west, south, east, north]: [f64; 4]) -> Vec<String> {
    let corner = |degrees: f64| (degrees / 3.0).floor() as i32 * 3;
    let name = |lat: i32, lon: i32| {
        let (ns, ew) = (if lat >= 0 { 'N' } else { 'S' }, if lon >= 0 { 'E' } else { 'W' });
        format!("{ns}{:02}{ew}{:03}", lat.abs(), lon.abs())
    };
    let lats: Vec<i32> = (corner(south)..=corner(north - 1e-9)).step_by(3).collect();
    let lons: Vec<i32> = (corner(west)..=corner(east - 1e-9)).step_by(3).collect();
    lats.iter().flat_map(|&lat| lons.iter().map(move |&lon| name(lat, lon))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::tests::{fetched, root, temp};
    use crate::planner::fixtures::{inputs, prepared_manifest, regions, resolved, store, AREA};
    use crate::planner::Planner;
    use obc_data::engine::LayerFile;
    use obc_data::prepared::MANIFEST;
    use obc_data::product::Product;
    use obc_data::regions::Bbox;

    /// The files of `colour` of the box of `AREA` in 2025: block 534, 355.
    fn colour_files() -> BTreeSet<String> {
        crate::colour_reference::files(&[(534, 355)].into(), 2025)
    }
    #[test]
    fn trailview_features_list_both_the_features_and_stamps_grids() {
        let temp = temp("planner-features");
        let store = store(&temp, &["2026-10-01"]);
        let steps = Planner.steps(&root(), &inputs(AREA, &["trailview-features"]), &regions(), &store).unwrap().steps;
        let features = steps.iter().find(|step| step.name == "planner/trailview-features").unwrap();
        let options = &features.options;
        assert!(options["finishes"]["gravel"]["shoulder_m"].is_number() && options["roads"][0]["half_m"].is_number());
        let stamps = steps.iter().find(|step| step.name == "planner/trailview-stamps").unwrap();
        let sources = &stamps.options["stamp_sources"];
        assert_eq!(sources, &stamp_identity(&root(), sources["version"].as_str()).unwrap());
        assert!(["planner/trailview-features/grid", "planner/trailview-stamps/grid"]
            .iter()
            .all(|name| steps.iter().any(|step| step.name == *name)));
    }

    #[test]
    fn stamp_identity_tracks_the_bundle_and_its_build_inputs_only() {
        let temp = temp("stamp-identity");
        let write = |name: &str, bytes: &str| {
            let path = temp.0.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        };
        let files = ["builder/web/vite/stamp-bundle.ts", STAMP_PROCESS, "builder/web/package-lock.json"];
        for file in files {
            write(file, "initial");
        }
        let identity = |version| stamp_identity(&temp.0, Some(version)).unwrap();
        let first = identity("bundle");
        write("builder/web/src/lib/trailview/viewer.ts", "unrelated");
        assert_eq!(first, identity("bundle"));
        assert_ne!(first, identity("other"));
        for file in files {
            write(file, "changed");
            assert_ne!(first, identity("bundle"));
            write(file, "initial");
        }
        let fallback = stamp_identity(&root(), None).unwrap();
        assert!(fallback["version"].is_null());
        assert_ne!(fallback["digest"], stamp_identity(&root(), Some("bundle")).unwrap()["digest"]);
    }

    /// `prepare` makes only the blocks that the outlines meet, so a bake of a region whose box holds
    /// other blocks finds each block that it reads.
    #[test]
    fn the_colour_reads_the_blocks_of_the_outline_and_not_of_its_box() {
        let temp = temp("planner-colour");
        let store = Store::at(temp.0.join("store"));
        let id = crate::colour_reference::ID;
        let part = |west, east| {
            let bbox = Bbox { west, south: 46.84, east, north: 46.85 };
            Coverage::parse_poly(&crate::device::box_poly(&bbox)).unwrap()
        };
        let (near, far) = (part(8.40, 8.41), part(9.40, 9.41));
        let outline = Coverage::union(&[&near, &far]).unwrap();
        let blocks: BTreeSet<(u32, u32)> =
            [&near, &far].iter().flat_map(|part| crate::forest_reference::region(part).unwrap()).collect();
        let needed = crate::colour_reference::files(&blocks, 2025);
        let manifest = prepared_manifest(id, crate::colour_reference::FORMAT, needed.clone());
        let bytes = manifest.canonical();
        let pinned = format!("2026-10-20/{}", obc_data::store::sha256_hex(&bytes));
        fetched(&store, id, &pinned, &[], &[(MANIFEST.into(), String::from_utf8(bytes).unwrap())]);
        let mut inputs = Inputs::default();
        inputs.resolved.insert((id.into(), Vec::new()), pinned.clone());

        let (version, files) = trailview_colour(&inputs, &store, &outline, 2025, &mut Vec::new()).unwrap().unwrap();
        assert_eq!(version, pinned);
        assert_eq!(files.into_iter().collect::<BTreeSet<_>>(), needed);
    }

    #[test]
    fn the_canopy_reads_the_blocks_of_the_outline_and_refuses_a_version_that_lacks_one() {
        use obc_data::prepared::{Cost, Read};
        use obc_data::store::sha256_hex;

        let temp = temp("planner-canopy");
        let store = Store::at(temp.0.join("store"));
        let id = crate::forest_reference::ID;
        let file = |path: &str| LayerFile { path: path.into(), size: 1, sha256: sha256_hex(path.as_bytes()) };
        let manifest = |files: &[&str]| Manifest {
            source: id.into(),
            version: "2026-10-20".into(),
            format: crate::forest_reference::FORMAT,
            revision: 1,
            inputs: vec![Read { source: "canopy-ch".into(), version: "2026-10-20".into(), digest: "d".into() }],
            files: files.iter().map(|path| file(path)).collect(),
            reused: BTreeMap::new(),
            scope: None,
            extends: Vec::new(),
            languages: Vec::new(),
            publish_text: None,
            licence: None,
            attribution: None,
            machine: "test".into(),
            time: "2026-10-20T00:00:00Z".into(),
            cost: Cost { wall_ms: 0, peak_rss_bytes: None },
        };
        let pin = |inputs: &mut Inputs, manifest: &Manifest| {
            let bytes = manifest.canonical();
            let pinned = format!("2026-10-20/{}", sha256_hex(&bytes));
            inputs.resolved.insert((id.into(), Vec::new()), pinned.clone());
            fetched(&store, id, &pinned, &[], &[(MANIFEST.into(), String::from_utf8(bytes).unwrap())]);
            pinned
        };
        // Engelberg: the outline meets the zoom 10 blocks 535/360 and 536/360.
        let outline = Coverage::parse_poly(&crate::device::box_poly(&Bbox {
            west: 8.40,
            south: 46.84,
            east: 8.45,
            north: 46.90,
        }))
        .unwrap();
        let swiss = ([8.40, 46.84, 8.45, 46.90], &outline);
        let held = ["10/535/359.tif", "10/535/360.tif", "10/536/360.tif"];
        let mut inputs = Inputs::default();
        let mut wanted = Vec::new();
        let first = manifest(&held);
        let pinned = format!("2026-10-20/{}", sha256_hex(&first.canonical()));
        inputs.resolved.insert((id.into(), Vec::new()), pinned.clone());
        assert!(canopy(&inputs, &store, swiss, &mut wanted).unwrap().is_none());
        assert_eq!(wanted, [Wanted { source: id.into(), version: Some(pinned), params: Vec::new() }]);

        let pinned = pin(&mut inputs, &first);
        let step = canopy(&inputs, &store, swiss, &mut Vec::new()).unwrap().unwrap();
        let [Input::Snapshot { source, version, files, .. }] = &step.inputs[..] else { panic!("one snapshot") };
        assert_eq!((source.as_str(), version), (id, &pinned));
        assert_eq!(files, &held[1..]);
        let credits =
            [attribution("canopy-ch"), attribution("canopy-global"), attribution("hrl-dominant-leaf-type")].join("; ");
        assert_eq!(step.options["attribution"], credits);

        // A version that lacks a block of the outline refuses.
        pin(&mut inputs, &manifest(&held[..2]));
        let Err(Unplanned::Invalid(message)) = canopy(&inputs, &store, swiss, &mut Vec::new()) else {
            panic!("a version that lacks a block refuses")
        };
        assert!(message.contains("obc data source prepare forest --region"), "{message}");

        // A version of the format before refuses.
        pin(&mut inputs, &Manifest { format: crate::forest_reference::FORMAT - 1, ..manifest(&held) });
        let Err(Unplanned::Invalid(message)) = canopy(&inputs, &store, swiss, &mut Vec::new()) else {
            panic!("a version of the format before refuses")
        };
        assert!(message.contains("is of format"), "{message}");
    }

    #[test]
    fn trailview_ground_reads_the_ruleset_step_and_each_archive_has_a_grid() {
        let temp = temp("planner-trailview");
        let store = store(&temp, &["2026-10-01"]);
        let steps = |layers: &[&str]| {
            let inputs = resolved(inputs(AREA, layers), &regions(), &store);
            Planner.steps(&root(), &inputs, &regions(), &store).map(|listed| listed.steps)
        };
        let result = steps(&["trailview-ground"]);
        assert!(matches!(result, Err(Unplanned::Invalid(reason)) if reason.contains("reads trailview-rules")));
        let steps = steps(&["trailview-rules", "trailview-ground", "trailview-colour"]).unwrap();
        let get = |name: &str| steps.iter().find(|step| step.name == name).unwrap();
        let rules = get("planner/trailview-rules");
        assert_eq!(rules.options["ruleset"], json!(ruleset(&root()).unwrap()));
        let read = |step: &Step| {
            step.inputs
                .iter()
                .map(|input| match input {
                    Input::Snapshot { source, params, .. } => format!("{source}{params:?}"),
                    Input::Step { name, files } => format!("{name}{files:?}"),
                })
                .collect::<Vec<_>>()
        };
        let ground = obc_data::ground::Ground::load(&root()).unwrap();
        let lbm = ground.material.sources.iter().find(|step| step.source == "land-cover-de").unwrap();
        assert_eq!(
            read(get("planner/trailview-material")),
            [
                r#"planner/trailview-rules["materials.json", "ground.json"]"#,
                r#"planner/trailview-lithology["lithology.pmtiles"]"#,
                "planner/terrain/grid[]",
                r#"esa-worldcover[("tile", "N45E006")]"#,
                "colour[]",
                r#"planner/osm["osm.pbf"]"#,
                "corine-land-cover[]",
                &format!(r#"land-cover-de[("bbox", "7.79,47.99,7.82,48.02"), ("ground", "{}")]"#, lbm.capture_digest()),
                r#"rpg-fr[("part", "RPG_4-0__GPKG_LAMB93_R44_2025-01-01")]"#,
            ]
        );
        assert_eq!(
            read(get("planner/trailview-lithology")),
            [
                r#"planner/trailview-rules["materials.json", "ground.json"]"#,
                "igme5000[]",
                "egdi-geology[]",
                "geology-de[]"
            ]
        );
        assert_eq!(read(get("planner/trailview-region")), [r#"planner/trailview-rules["regions.json"]"#]);
        assert_eq!(
            read(get("planner/trailview-ground")),
            [
                r#"planner/trailview-material["material.pmtiles"]"#,
                r#"planner/trailview-lithology["lithology.pmtiles"]"#,
                r#"planner/trailview-region["region.pmtiles"]"#,
            ]
        );
        assert_eq!(worldcover_squares([7.79, 47.99, 7.82, 48.02]), ["N45E006", "N48E006"]);
        let grids: Vec<(&str, &serde_json::Value)> = steps
            .iter()
            .filter(|step| step.name.starts_with("planner/trailview") && step.name.ends_with("/grid"))
            .map(|step| (step.name.as_str(), &step.options["kind"]))
            .collect();
        assert_eq!(grids.len(), 6, "the ruleset, the ground archive and four colour archives: {grids:?}");
        let colour = get("planner/trailview-colour");
        let [Input::Snapshot { source, files, .. }] = &colour.inputs[..] else { panic!("one snapshot") };
        assert_eq!((source.as_str(), files), ("colour", &colour_files().into_iter().collect::<Vec<_>>()));
        assert_eq!(get("planner/trailview-material").options["year"], 2025);
        let q1 = get("planner/trailview-colour/q1/grid");
        assert_eq!(read(q1), [r#"planner/trailview-colour["q1.pmtiles"]"#]);
        let index = get("planner/index");
        assert!(index
            .inputs
            .iter()
            .any(|input| matches!(input, Input::Step { name, .. } if name == "planner/trailview-colour/q4/grid")));
    }

    #[test]
    fn a_ground_step_reads_each_source_once_and_a_national_map_only_where_its_extent_meets_the_bounds() {
        let chains = obc_data::ground::Ground::load(&root()).unwrap();
        let kerry = [-9.8, 51.9, -9.6, 52.1];
        let ids =
            |chain| ground_sources(chain, kerry).unwrap().iter().map(|step| step.source.clone()).collect::<Vec<_>>();
        assert_eq!(
            ids(&chains.material.sources),
            [
                "esa-worldcover",
                "colour",
                "osm-planet",
                "land-cover-ie",
                "corine-land-cover",
                "geology-ie",
                "habitats-ie-ssco"
            ]
        );
        assert_eq!(ids(&chains.lithology.sources), ["igme5000", "egdi-geology", "geology-ie"]);
        let unknown: obc_data::ground::Ground =
            serde_json::from_str(r#"{"material": {"sources": [{"source": "nowhere"}]}, "lithology": {"sources": []}}"#)
                .unwrap();
        let refused = ground_sources(&unknown.material.sources, kerry).unwrap_err();
        assert!(
            matches!(refused, Unplanned::Invalid(reason) if reason.contains("`nowhere`, which data/sources.toml lacks"))
        );
    }

    #[test]
    fn a_national_map_is_captured_over_the_box_and_corine_is_one_file() {
        let temp = temp("planner-trailview-kerry");
        let store = store(&temp, &[]);
        let (kerry, config) = ([-9.8, 51.9, -9.6, 52.1], TrailView { colour_year: 2025, colour: "test".into() });
        let on = |layer: &str| ["trailview-rules", "trailview-ground"].contains(&layer);
        let mut inputs = inputs(AREA, &[]);
        let mut wanted = Vec::new();
        let [west, south, east, north] = kerry;
        let outline = Coverage::parse_poly(&crate::device::box_poly(&Bbox { west, south, east, north })).unwrap();
        let kerry = (kerry, &outline);
        layers(&root(), &inputs, &store, &on, kerry, &config, &mut wanted).unwrap();
        wanted.iter().for_each(|wanted| inputs.resolve(wanted, "2026-10-01".into()));
        let steps = layers(&root(), &inputs, &store, &on, kerry, &config, &mut Vec::new()).unwrap();
        let material = steps.iter().find(|step| step.name == "planner/trailview-material").unwrap();
        let read = |id: &str| {
            material.inputs.iter().find_map(|input| match input {
                Input::Snapshot { source, params, .. } if source == id => Some(params.clone()),
                _ => None,
            })
        };
        let digest = obc_data::ground::Ground::load(&root()).unwrap().entry("land-cover-ie").unwrap().capture_digest();
        let bbox = ("bbox".to_string(), "-9.8,51.9,-9.6,52.1".to_string());
        assert_eq!(read("land-cover-ie"), Some(vec![bbox, ("ground".to_string(), digest)]));
        assert_eq!(read("corine-land-cover"), Some(Vec::new()));
    }
}
