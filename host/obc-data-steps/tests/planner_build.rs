//! The planner layers of `obc data update` over a road grid of nine junctions near Freiburg, with a
//! village, two places and an address (`data/planner.osm`): the routing package verifies, the
//! overlays derive from it, the search finds the places and the address, a second plan builds
//! nothing, and the pointer names the files that a client finds by name.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use obc_data::engine::plan::{outputs, plan, Kept};
use obc_data::engine::runs::{Context, Limits, Run as RunLog};
use obc_data::engine::{digest, Built, Function, Input, LayerFile, Request, Run, Step};
use obc_data::fetch::http::Http;
use obc_data::prepared::{Cost, Manifest, MANIFEST};
use obc_data::product::{Inputs, Product, Unplanned};
use obc_data::regions::{parse_region, Regions};
use obc_data::release::{Files, Release};
use obc_data::settings::Settings;
use obc_data::sources::embedded;
use obc_data::store::{sha256_hex, write_atomic, FileRecord, Requested, Snapshot, Store};
use obc_data_steps::device::TILE_LIST;
use obc_data_steps::planner::Planner;
use obc_dem::step::GLO30;

const AREA: &str = "europe/test";
const DAY: &str = "2026-10-01";

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A version of `wiki` whose one shard, the common one, holds no fact: the region has no Wikimedia
/// subject. Its pin, with its manifest and its shard in the store.
fn wiki(store: &Store) -> String {
    let record = |name: &str, bytes: &[u8]| {
        let (file, sha256) = (store.partial("file"), sha256_hex(bytes));
        write_atomic(&file, bytes).unwrap();
        store.insert(&file, &sha256).unwrap();
        let (url, size) = (format!("https://example.org/{name}"), bytes.len() as u64);
        FileRecord { name: name.into(), url, size, sha256, retrieved: String::new(), archive: None }
    };
    // An empty tar is two blocks of zeros.
    let common = record("common.tar.zst", &zstd::encode_all(&[0u8; 1024][..], 0).unwrap());
    let manifest = Manifest {
        files: vec![LayerFile { path: common.name.clone(), size: common.size, sha256: common.sha256.clone() }],
        ..wiki_manifest()
    };
    let bytes = manifest.canonical();
    let pinned = format!("{DAY}/{}", sha256_hex(&bytes));
    let files = vec![record(MANIFEST, &bytes), common];
    store.put_snapshot(&Snapshot { source: "wiki".into(), version: pinned.clone(), files }).unwrap();
    pinned
}

/// A manifest of `wiki` of [`DAY`] without files.
fn wiki_manifest() -> Manifest {
    Manifest {
        source: "wiki".into(),
        version: DAY.into(),
        format: 1,
        revision: 1,
        inputs: Vec::new(),
        files: Vec::new(),
        reused: Default::default(),
        extends: Vec::new(),
        scope: None,
        languages: Vec::new(),
        publish_text: None,
        licence: None,
        attribution: None,
        machine: "test".into(),
        time: format!("{DAY}T00:00:00Z"),
        cost: Cost { wall_ms: 0, peak_rss_bytes: None },
    }
}

/// Record `bytes` as the file `name` of `source@version`, as a fetch with `params` gives it.
fn fetched(store: &Store, source: &str, version: &str, params: Vec<(String, String)>, name: &str, bytes: &[u8]) {
    let (file, sha256) = (store.partial("file"), sha256_hex(bytes));
    write_atomic(&file, bytes).unwrap();
    store.insert(&file, &sha256).unwrap();
    let (url, size) = (format!("https://example.org/{name}"), bytes.len() as u64);
    let files = vec![FileRecord { name: name.into(), url, size, sha256, retrieved: String::new(), archive: None }];
    store.put_snapshot(&Snapshot { source: source.into(), version: version.into(), files }).unwrap();
    if !params.is_empty() {
        store.put_requested(source, &Requested { version: version.into(), params, files: vec![name.into()] }).unwrap();
    }
}

fn routing_inputs(store: &Store) {
    let area = || vec![("area".to_string(), AREA.to_string())];
    let poly = "test\n1\n   7.79 47.99\n   7.82 47.99\n   7.82 48.02\n   7.79 48.02\n   7.79 47.99\nEND\nEND\n";
    fetched(store, "geofabrik-poly", DAY, area(), &format!("{AREA}.poly"), poly.as_bytes());
    let index = serde_json::json!({"type":"FeatureCollection", "features":[{"type":"Feature",
        "properties":{"id":"test","name":"Test","parent":null,
            "urls":{"pbf":format!("https://download.geofabrik.de/{AREA}-latest.osm.pbf")}},
        "geometry":{"type":"Polygon","coordinates":[[[7.79,47.99],[7.82,47.99],[7.82,48.02],[7.79,48.02],[7.79,47.99]]]}}]});
    fetched(store, "geofabrik-index", "1", Vec::new(), "index.json", &serde_json::to_vec(&index).unwrap());
    let pbf = include_bytes!("data/planner.osm.pbf");
    fetched(store, "geofabrik-extracts", DAY, area(), &format!("{AREA}-261001.osm.pbf"), pbf);
    // The tile list names no tile: the region is sea to GLO-30, so the layers read no tile.
    fetched(store, TILE_LIST, "1", Vec::new(), "tileList.txt", b"");
}

#[test]
fn routing_bake_is_a_standalone_install_without_a_release() {
    use planner_router::{Control, Request, Router};
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    let store = Store::open_at(dir.join("store")).unwrap();
    routing_inputs(&store);
    let bake = |name| {
        Command::new(env!("CARGO_BIN_EXE_obc-data"))
            .args(["--json", "bake", "routing", "--box", "7.79,47.99,7.82,48.02", "--out"])
            .arg(dir.join(name))
            .env("OBC_DATA_STORE", store.root())
            .env_remove("OBC_DATA_WORK")
            .env_remove("OBC_DATA_ARCHIVE")
            .output()
            .unwrap()
    };
    for name in ["one", "two"] {
        let result = bake(name);
        assert!(result.status.success(), "{}", String::from_utf8_lossy(&result.stderr));
        let baked: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        let status = obc_data::engine::runs::status(&store, baked["run"].as_str().unwrap()).unwrap();
        let built: Vec<_> = status.steps.iter().filter(|s| !s.reused).collect();
        if name == "one" {
            assert!(built.iter().any(|s| s.step == "planner/routing"));
        } else {
            assert!(built.is_empty());
        }
    }
    assert!(!bake("one").status.success());
    assert!(!dir.join("local").exists());
    std::fs::rename(store.root(), dir.join("offline")).unwrap();
    let install = dir.join("moved");
    std::fs::rename(dir.join("one"), &install).unwrap();
    let region = planner_router::open(&install, true).unwrap();
    let request: Request = serde_json::from_str(r#"{"points":[[7.8,48.0],[7.81,48.01]],"profile":"touring"}"#).unwrap();
    Router::new(region).route(&request, &Control::default()).unwrap();
}

/// The child process of a Rust step of the test runs it here.
#[test]
fn obc_data_step() {
    obc_data::engine::child(&[obc_data_steps::FUNCTIONS, &[&LOCAL_FILES]].concat());
}

#[test]
fn a_build_makes_the_routing_package_and_its_overlays_and_a_second_plan_builds_nothing() {
    let temp = Temp(std::env::temp_dir().join(format!("obc-data-planner-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&temp.0);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let store = Store::at(temp.0.join("store"));
    let pbf = include_bytes!("data/planner.osm.pbf");
    routing_inputs(&store);

    // At its `start`: a version older than the `start` is not the newest that the machine knows.
    let nominatim = embedded("nominatim-country-data").start.clone().unwrap();
    fetched(
        &store,
        "nominatim-country-data",
        &nominatim,
        Vec::new(),
        "nominatim_db-1-py3-none-any.whl",
        &country_data(),
    );

    let text = r#"name = "Test"
kind = "box"
box = [7.79,47.99,7.82,48.02]
countries = ["DE"]
time_zone = "Europe/Berlin"
"#;

    let regions = Regions::new(vec![parse_region(AREA, text).unwrap()]).unwrap();
    let read = [
        GLO30,
        TILE_LIST,
        "protomaps-assets",
        "tangrams-icons",
        "query-model",
        "nominatim-country-data",
        "protomaps-basemaps",
        "natural-earth",
        "water-polygons",
        "land-polygons",
        "daylight-landcover",
        "qrank",
        "pgf-encoding",
    ];
    let version = |id: &str| if id == "nominatim-country-data" { nominatim.clone() } else { "1".into() };
    let serving = read.map(|id| ((id.to_string(), Vec::new()), version(id)));
    let layers = ["map", "routing", "search"].map(String::from).into();
    let settings = Settings { region: AREA.into(), layers, ..Settings::default() };
    let mut inputs = Inputs { settings, serving: BTreeMap::from(serving), ..Inputs::default() };
    inputs.resolved.insert(("wiki".into(), Vec::new()), wiki(&store));
    // Reuse the real places archive for basemap tiles; small local files replace external assets and the model.
    let steps = |python: bool, inputs: &Inputs| {
        let planned = Planner.steps(&root, inputs, &regions, &store).unwrap();
        assert!(planned.blocked.is_empty());
        let mut steps = planned.steps;
        let rust = [
            "planner/source/europe/test",
            "planner/osm",
            "planner/osm/bounds",
            "planner/terrain",
            "planner/routing-source",
            "planner/routing-roads",
            "planner/routing-costs",
            "planner/routing",
        ];
        steps.retain(|step| python || rust.contains(&step.name.as_str()));
        for step in &mut steps {
            if step.name == "planner/basemap" {
                step.inputs = vec![Input::step("planner/places")];
                step.options = serde_json::json!({"kind": "planner/basemap"});
                step.run = Run::Rust(&LOCAL_FILES);
            } else if ["planner/assets", "planner/model"].contains(&step.name.as_str()) {
                step.inputs.clear();
                step.options = serde_json::json!({"kind": step.name});
                step.run = Run::Rust(&LOCAL_FILES);
            }
        }
        steps
    };
    let (http, kept) = (Http::new(), Kept::new());
    let context = Context {
        store: &store,
        root: &root,
        sources: &[],
        http: &http,
        kept: &kept,
        served: &Default::default(),
        limits: Limits::machine(),
    };
    let build = |steps: &[Step]| -> Vec<Built> {
        let mut run = RunLog::create(&store, ["build", "test"]).unwrap();
        let built = run.build(&context, steps, &plan(&store, steps).unwrap()).unwrap();
        run.finish(None).unwrap();
        built
    };

    let built = build(&steps(false, &inputs));
    let names: Vec<&str> = built.iter().map(|built| built.receipt.step.as_str()).collect();
    assert_eq!(names.len(), 8);
    for name in ["planner/osm", "planner/osm/bounds", "planner/terrain", "planner/routing"] {
        assert!(names.contains(&name), "{name} is not built");
    }
    let osm = &built.iter().find(|built| built.receipt.step == "planner/osm").unwrap().receipt;
    assert_eq!(osm.files[0].sha256, sha256_hex(pbf), "the layer is the extract");
    // The search and the routing read the cut of the extract: the release names its digest.
    let cut =
        built.iter().find(|built| built.receipt.step == "planner/osm/bounds").unwrap().receipt.files[0].sha256.clone();

    let routing = &built.iter().find(|built| built.receipt.step == "planner/routing").unwrap().receipt;
    let paths: Vec<&str> = routing.files.iter().map(|file| file.path.as_str()).collect();
    for path in
        ["cells/directory.bin", "cells/package.json", "routes/hiking/9-267-177.json", "routing/route-catalog.json"]
    {
        assert!(paths.contains(&path), "{path} is not in the layer");
    }
    let stages = routing.metrics["stages"].as_array().unwrap();
    assert_eq!(stages[0]["stage"], "open", "{stages:?}");
    assert!(!cfg!(target_os = "linux") || stages.iter().all(|stage| stage["peak_bytes"].as_u64() > Some(0)));
    assert!(paths
        .iter()
        .all(|path| path.starts_with("cells/") || path.starts_with("routes/") || path.starts_with("routing/")));
    let read = |path: &str| {
        let file = routing.files.iter().find(|file| file.path == path).unwrap();
        std::fs::read(store.object(&file.sha256)).unwrap()
    };
    let fetch = |sha256: &str| std::fs::File::open(store.object(sha256));
    planner_router::install::check(&read("cells/directory.bin"), &read("cells/package.json"), 1, fetch).unwrap();

    if Command::new("uv").arg("--version").output().is_err() {
        // CI installs uv, so there a missing uv is a failure, not a skip.
        assert!(std::env::var_os("CI").is_none(), "uv is absent: CI must test the Python steps");
        eprintln!("uv is absent: the Python steps are not tested");
        return;
    }
    // Machine setup, which a set-up machine has done: the step itself runs offline.
    let sync = Command::new("uv")
        .args(["sync", "--locked", "--inexact", "--group", "planner-relief", "--group", "planner-search"])
        .current_dir(&root)
        .status();
    assert!(sync.unwrap().success(), "uv sync of the planner groups");
    let built = build(&steps(true, &inputs));
    let metrics = |step: &str| &built.iter().find(|built| built.receipt.step == step).unwrap().receipt.metrics;
    let dump = metrics("planner/search/dump");
    assert!(dump["way_refs"].as_u64().unwrap() > 0);
    assert!(dump["index"]["stored_contexts"].as_u64().unwrap() > 0);
    let storage = &dump["storage"];
    assert!(storage["charged_bytes"].as_u64().unwrap() <= storage["budget_bytes"].as_u64().unwrap());
    assert!(storage["resident"].as_u64().unwrap() > 0 || storage["spill_bytes"].as_u64().unwrap() > 0);
    let stages: Vec<_> = dump["stages"].as_array().unwrap().iter().map(|s| s["stage"].as_str().unwrap()).collect();
    assert!(stages.windows(3).any(|s| s == ["node-join", "reference-order", "geometry"]));
    assert_eq!(
        (&metrics("planner/search/records")["pois"], &metrics("planner/search/records")["addresses"]),
        (&3.into(), &4.into())
    );
    let database = |step: &str| {
        let receipt = &built.iter().find(|built| built.receipt.step == step).unwrap().receipt;
        assert!(receipt.metrics["sqlite"].is_string(), "{step} names the SQLite version");
        assert!(receipt.metrics["contexts"].as_u64().unwrap() > 0);
        assert!(receipt.metrics["finish_ms"].is_u64());
        rusqlite::Connection::open(store.object(&receipt.files[0].sha256)).unwrap()
    };
    let bakery: (String, String) = database("planner/search/pois")
        .query_row("SELECT kind, source FROM places WHERE name = 'Bäckerei'", [], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap();
    assert_eq!(bakery, ("bakery".to_string(), "n10".to_string()));
    let house: (String, String) = database("planner/search/addresses")
        .query_row("SELECT house, source FROM addresses", [], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap();
    assert_eq!(house, ("3".to_string(), "n13".to_string()));
    // The bakery and the drinking water; the village is no rider place.
    assert_eq!(metrics("planner/places")["places"], 2);
    let overlays = &built.iter().find(|built| built.receipt.step == "planner/overlays").unwrap().receipt;
    let archive = std::fs::read(store.object(&overlays.files[0].sha256)).unwrap();
    assert_eq!((&archive[..7], archive[7]), (&b"PMTiles"[..], 3), "overlays.pmtiles is a PMTiles v3 archive");
    assert!(overlays.metrics["tiles"].as_u64().unwrap() > 0, "the cycle route draws tiles");
    for kind in ["places", "overlays", "terrain", "ways", "shade", "contours"] {
        let prefix = if matches!(kind, "shade" | "contours") { "planner/relief" } else { "planner" };
        let name = format!("{prefix}/{kind}/grid");
        let receipt = &built.iter().find(|built| built.receipt.step == name).unwrap().receipt;
        let index = receipt.files.iter().find(|file| file.path == "index.json").unwrap();
        let index: serde_json::Value =
            serde_json::from_slice(&std::fs::read(store.object(&index.sha256)).unwrap()).unwrap();
        assert_eq!(index["kind"], kind);
        assert!(index["files"][format!("maps/{kind}.json")].is_object());
        for entry in index["files"].as_object().unwrap().values() {
            let hash = entry["transport"]["sha256"].as_str().unwrap();
            assert!(receipt.files.iter().any(|file| file.path == format!("objects/{hash}")));
        }
    }
    let fonts = &built.iter().find(|built| built.receipt.step == "planner/fonts/grid").unwrap().receipt;
    let index = fonts.files.iter().find(|file| file.path == "index.json").unwrap();
    let index: serde_json::Value =
        serde_json::from_slice(&std::fs::read(store.object(&index.sha256)).unwrap()).unwrap();
    // The labels of the grids use range 0, so the joined stack is the fixture range file.
    let joined = &index["files"]["offline/fonts/Noto Sans Regular.pbf"]["bytes"];
    assert_eq!(*joined, b"fixture glyph range".len());

    let verification = temp.0.join("verified");
    for receipt in built
        .iter()
        .map(|built| &built.receipt)
        .filter(|receipt| receipt.step.ends_with("/grid") || receipt.step == "planner/index")
    {
        for file in &receipt.files {
            if receipt.step.ends_with("/grid") && file.path == "index.json" {
                let path = verification.join("indexes").join(&receipt.step).join("index.json");
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::hard_link(store.object(&file.sha256), path).unwrap();
            }
            if file.path.starts_with("objects/") || receipt.step == "planner/index" && file.path == "release.json" {
                let path = verification.join(&file.path);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                if !path.exists() {
                    std::fs::hard_link(store.object(&file.sha256), path).unwrap();
                }
            }
        }
    }
    let check = Command::new("uv")
        .args([
            "run",
            "--locked",
            "--offline",
            "python",
            "-c",
            r#"
import copy, hashlib, json, pathlib, sqlite3, sys
from tools import planner_offline as offline, planner_downloads as downloads, planner_grid_index as grid_index
source = pathlib.Path(sys.argv[1])
document = json.loads((source / 'release.json').read_bytes())
assert document['osm_sha256'] == sys.argv[2]
indexes = {index['kind']: index for path in (source / 'indexes').rglob('index.json')
    for index in [json.loads(path.read_bytes())]}
options = {key: document[key] for key in grid_index.RELEASE_OPTIONS}
for kind, field, value in [('places', 'osm_sha256', '0' * 64), ('addresses', 'bounds', [0, 0, 1, 1])]:
    wrong = copy.deepcopy(indexes)
    wrong[kind]['metadata'][field] = value
    try:
        grid_index.compose(wrong, options)
    except ValueError:
        pass
    else:
        raise AssertionError('an inconsistent source or coverage is rejected')
files = {name: entry for path in (source / 'indexes').rglob('index.json')
    for name, entry in json.loads(path.read_bytes())['files'].items()} | document['files']
offline.materialize(source, source / 'runtime', {'files': files}, ('offline/', 'routing/', 'search/', 'maps/overlays.json'))
package = hashlib.sha256((source / 'runtime/routing/directory.bin').read_bytes()).hexdigest()
assert document['routing_package'] == package
assert json.loads((source / 'runtime/maps/overlays.json').read_bytes())['routing_package'] == package
catalog = json.loads((source / 'runtime/offline/catalog.json').read_bytes())
cells = [json.loads((source / f'runtime/offline/cells/{cell}.json').read_bytes()) for cell in catalog['cells']]
assert cells and not any(name.startswith('maps/tiles/terrain/') for cell in cells for name in cell['packs'])
assert catalog['release']['terrain_bounds'] == document['terrain_bounds']
assert catalog['release']['osm_sha256'] == document['osm_sha256']
components = ('pois', 'addresses')
search = [(f"search/{component}/{document['region']}.sqlite", document['bounds']) for component in components]
search += [(name, cell['bounds']) for component in components for cell in indexes[component]['cells'] for name in cell['files']]
for name, bounds in search:
    with sqlite3.connect(f'{(source / "runtime" / name).as_uri()}?mode=ro', uri=True) as db:
        assert db.execute('PRAGMA quick_check').fetchone() == ('ok',)
        metadata = {key: json.loads(value) for key, value in db.execute('SELECT key,value FROM metadata')}
        assert metadata['osm_sha256'] == document['osm_sha256'] and metadata['bounds'] == bounds
        if metadata['component'] == 'pois':
            assert db.execute("SELECT source FROM places WHERE name='Bäckerei'").fetchone() == ('n10',)
        else:
            assert db.execute('SELECT house,source FROM addresses').fetchone() == ('3', 'n13')
public = 'https://api.example/planner-api/services/' + 'a' * 64 + '/downloads'
service = downloads.Downloads(source / 'runtime/offline', source / 'selections', 1000000, 'https://example.org/objects', public)
selection = service.prepare({'bounds': document['bounds']})
assert selection['source'] == public + '/bundles/' + selection['id']
bundle = json.loads((source / 'selections' / selection['id'] / 'bundle.json').read_bytes())
assert any(name.startswith('search/tiles/pois/') for name in bundle['files'])
assert any(name.startswith('search/tiles/addresses/') for name in bundle['files'])
assert {'routing/package.json', 'routing/directory.bin'} <= bundle['files'].keys()
assert not any(name.startswith('routing/packs/') for name in bundle['files'])
for entries in [catalog['assets'], *(cell[key] for cell in cells for key in ('files', 'packs'))]:
    for entry in entries.values():
        offline.verify(source / 'objects' / entry['transport']['sha256'], entry['transport'])
"#,
        ])
        .arg(&verification)
        .arg(&cut)
        .current_dir(&root)
        .status()
        .unwrap();
    assert!(check.success(), "real grid objects and empty terrain form a verified offline selection");

    let mut climate = inputs.clone();
    climate.settings.layers.push("climate".into());
    let Err(Unplanned::NeedsFetch(wanted)) = Planner.steps(&root, &climate, &regions, &store) else {
        panic!("the store has no climate data")
    };
    wanted.iter().for_each(|wanted| climate.resolve(wanted, DAY.into()));
    // A version of `climate` with the blocks around Freiburg.
    let blocks = (18..=20).flat_map(|x| (20..=22).map(move |y| (x, y))).collect();
    let paths =
        obc_data_steps::climate_reference::files(&blocks, obc_data_steps::planner::climate_first_year().unwrap());
    let files =
        paths.into_iter().map(|path| LayerFile { sha256: sha256_hex(path.as_bytes()), path, size: 1 }).collect();
    let format = obc_data_steps::climate_reference::FORMAT;
    let manifest = Manifest { source: "climate".into(), format, files, ..wiki_manifest() };
    fetched(&store, "climate", DAY, Vec::new(), MANIFEST, &manifest.canonical());
    let climate = plan(&store, &steps(true, &climate)).unwrap();
    let builds: std::collections::BTreeSet<&str> = climate.builds().map(|build| build.step.as_str()).collect();
    let expected = ["planner/catalog", "planner/climate", "planner/climate/grid", "planner/index"];
    assert_eq!(builds, expected.into(), "optional climate reuses every other layer");

    let steps = steps(true, &inputs);
    assert_eq!(plan(&store, &steps).unwrap().builds().count(), 0);
    let outputs = outputs(&store, &steps, &Kept::new()).unwrap().expect("the store has every layer");
    let named = Planner.named(&outputs).unwrap();
    let paths = || named.iter().flatten().map(|(path, _)| path.as_str());
    assert!(!paths().any(|path| path.starts_with("public/") || path.starts_with("indexes/")));
    eprintln!("planner named files: {} in {} folders", paths().count(), named.len());
    // The URL of the folder that holds a path which starts with `start`.
    let folder = |start: &str| {
        let folder = named.iter().find(|folder| folder.iter().any(|(path, _)| path.starts_with(start))).unwrap();
        let key = digest(folder.iter().map(|(path, file)| (path.as_str(), file.sha256.as_str())));
        (format!("https://maps.openbikecomputer.com/releases/{key}"), folder)
    };
    let (planner, document) = folder("release.json");
    assert_eq!(document.len(), 1, "the planner release is the folder of its document alone");
    let id = planner.rsplit('/').next().unwrap();
    let catalog = outputs.iter().find(|output| output.step == "planner/catalog").unwrap();
    let pointer: serde_json::Value =
        serde_json::from_slice(&std::fs::read(store.object(&catalog.files[0].sha256)).unwrap()).unwrap();
    assert_eq!(pointer["format"], 2);
    assert_eq!(pointer["active"]["id"], id);
    assert_eq!(pointer["active"]["name"], "Test");
    // A compact region is one area: its bounds.
    assert_eq!(pointer["active"]["areas"], serde_json::json!([pointer["active"]["bounds"]]));
    assert_eq!(pointer["active"]["device_catalog"], "https://maps.openbikecomputer.com/cell-catalog/catalog.json");
    assert_eq!(pointer["active"]["manifest"], format!("{planner}/release.json"));
    // Each URL lies in the folder of the step that writes its file, beside the block indexes of the step.
    let (basemap, files) = folder("maps/basemap.json");
    assert_eq!(pointer["active"]["basemap"], format!("{basemap}/maps/basemap.json"));
    assert!(files.iter().any(|(path, _)| path.starts_with("maps/tiles/basemap/")), "the block indexes of the basemap");
    let tilejson = files.iter().find(|(path, _)| path == "maps/basemap.json").unwrap();
    let tilejson: serde_json::Value =
        serde_json::from_slice(&std::fs::read(store.object(&tilejson.1.sha256)).unwrap()).unwrap();
    assert_eq!(tilejson["tilejson"], "3.0.0", "a plain file holds its decoded bytes");
    let assets = folder("maps/assets/").0;
    assert_eq!(pointer["active"]["glyphs"], format!("{assets}/maps/assets/fonts/{{fontstack}}/{{range}}.pbf"));
    let routes = folder("routes/tiles/trails/").0;
    assert_eq!(pointer["active"]["routes"], format!("{routes}/routes/tiles/{{activity}}/{{cell}}.json"));
    assert_eq!(pointer["active"]["trails"], format!("{routes}/routes/tiles/trails/{{cell}}.json"));
    assert_eq!(pointer["active"]["trail"], format!("{routes}/routes/tiles/long/{{id}}.json"));
    let ways = format!("{}/maps/ways.json", folder("maps/ways.json").0);
    for kind in ["shade", "contours"] {
        let relief = folder(&format!("maps/{kind}.json")).0;
        assert_eq!(pointer["active"][kind], format!("{relief}/maps/{kind}.json"));
    }
    assert_eq!(pointer["active"]["layers"], serde_json::json!({"ways": ways}), "the roads draw a ways archive");
    let settings = Settings { region: AREA.into(), ..Settings::default() };
    let files = Files { outputs, ..Files::default() };
    let time = "2026-10-01T00:00:00Z".to_string();
    let release = Release::new(settings.clone(), Vec::new(), &files, "test".into(), time.clone());
    Planner.verify(&root, None, &release, &store).unwrap();
    // A fresh machine restores only the client files, not producer bytes.
    let restored = Store::at(temp.0.join("restored"));
    for sha256 in files.objects().into_keys() {
        let path = restored.partial("restore");
        write_atomic(&path, &std::fs::read(store.object(sha256)).unwrap()).unwrap();
        restored.insert(&path, sha256).unwrap();
    }
    assert!(!restored.object(&osm.files[0].sha256).exists());
    Planner.verify(&root, None, &release, &restored).unwrap();
    let output = |step: &str| files.outputs.iter().find(|output| output.step == step).unwrap();
    let private = output("planner/routing").files.iter().find(|file| file.path == "routing/overlays.sqlite").unwrap();
    assert!(!restored.object(&private.sha256).exists());
    let basemap = output("planner/basemap/grid").files.iter().find(|file| file.path == "index.json").unwrap();
    let basemap: serde_json::Value =
        serde_json::from_slice(&std::fs::read(store.object(&basemap.sha256)).unwrap()).unwrap();
    let archive = basemap["files"].as_object().unwrap().iter().find(|(name, _)| name.ends_with(".pmtiles")).unwrap().1;
    let archive_sha = archive["transport"]["sha256"].as_str().unwrap();
    std::fs::remove_file(restored.object(archive_sha)).unwrap();
    Planner.verify(&root, Some(&release), &release, &restored).unwrap();
    assert!(Planner.verify(&root, None, &release, &restored).unwrap_err().contains(archive_sha));
    let mut invalid = files.clone();
    invalid.outputs.iter_mut().find(|output| output.step == "planner/routing/grid").unwrap().client =
        obc_data::engine::Client::None;
    let invalid = Release::new(settings, Vec::new(), &invalid, "test".into(), time);
    assert!(Planner.verify(&root, None, &invalid, &store).unwrap_err().contains("client object"));
}

static LOCAL_FILES: Function = Function { name: "test/local-files", run: local_files };

fn local_files(request: &Request) -> Result<(), String> {
    if request.options["kind"] == "planner/basemap" {
        let source = &request.layers["planner/places"]["places.pmtiles"];
        return std::fs::hard_link(source, request.output.join("basemap.pmtiles")).map_err(|e| e.to_string());
    }
    let files: &[(&str, &[u8])] = match request.options["kind"].as_str() {
        Some("planner/assets") => &[
            ("assets/fonts/Noto Sans Regular/0-255.pbf", b"fixture glyph range"),
            ("assets/fonts/OFL.txt", b"fixture font credit"),
            ("assets/sprites/v4.json", b"{}"),
            ("assets/sprites/LICENSE.txt", b"fixture sprite credit"),
        ],
        Some("planner/model") => &[("model/model.int8.onnx", b"fixture model"), ("model/labels.json", b"[]")],
        _ => return Err("unknown fixture producer".into()),
    };
    for (name, bytes) in files {
        let path = request.output.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(path, bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// A stand-in for the Nominatim archive: the settings of Germany, and a country grid in which the
/// square from 7° to 9° east and 47° to 49° north is Germany.
fn country_data() -> Vec<u8> {
    let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let mut add = |name: &str, bytes: &[u8]| {
        archive.start_file(format!("nominatim_db/resources/{name}"), zip::write::SimpleFileOptions::default()).unwrap();
        archive.write_all(bytes).unwrap();
    };
    let settings = "de:\n  names:\n    name:\n      default: Deutschland\n  postcode:\n    pattern: ddddd\n";
    add("settings/country_settings.yaml", settings.as_bytes());
    let levels = r#"[{"tags": {"place": {"village": [19, 16]}, "highway": {"": 26}}}]"#;
    add("settings/address-levels.json", levels.as_bytes());
    // A row is the country, the area and the polygon as hexadecimal little-endian WKB.
    let mut wkb = vec![1, 3, 0, 0, 0, 1, 0, 0, 0, 5, 0, 0, 0];
    for (x, y) in [(7.0, 47.0), (9.0, 47.0), (9.0, 49.0), (7.0, 49.0), (7.0, 47.0)] {
        wkb.extend([f64::to_le_bytes(x), f64::to_le_bytes(y)].concat());
    }
    let hex: String = wkb.iter().map(|byte| format!("{byte:02x}")).collect();
    let mut grid = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    grid.write_all(format!("de\t4\t{hex}\n").as_bytes()).unwrap();
    add("country_osm_grid.sql.gz", &grid.finish().unwrap());
    archive.finish().unwrap().into_inner()
}
