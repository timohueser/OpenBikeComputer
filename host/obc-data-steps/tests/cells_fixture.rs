//! The map cells of `obc data update` over the captured GLO-30 tile of the Grimsel, a synthetic OSM
//! extract (`tests/data/cells.osm`) and synthetic land polygons: each cell has the bytes that one
//! cut of the whole leaf writes, as the planet bake cuts it, and opens in the reader. A copy stands
//! in for the Osmium crop of `device/osm`. The step cuts every band, and each cell has the bytes of
//! [`GOLDEN`]; fine and network, which read the terrain, are also compared with a cut of the leaf.
//! A compiled landmark and a compiled peak on the summit of the extract stand in for the compile of
//! the `wiki` shards, and give one artifact each.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

use obc_bake::cut::{cut, CutOptions};
use obc_data::engine::plan::{outputs, plan, Kept};
use obc_data::engine::runs::{Context, Limits, Run as RunLog};
use obc_data::engine::{view, Function, LayerFile, Receipt, Request, Run, Step};
use obc_data::fetch::http::Http;
use obc_data::prepared::{Manifest, MANIFEST};
use obc_data::product::{Inputs, Product};
use obc_data::regions::{parse_region, Area, Bbox, Regions};
use obc_data::release::{Files, Release};
use obc_data::settings::Settings;
use obc_data::store::{hash_file, write_atomic, FileRecord, Requested, Snapshot, Store};
use obc_data_steps::device::{box_poly, Device, EXTRACTS, TILE_LIST};
use obc_dem::step::GLO30;
use obc_formats::obcm::landmarks::{LandmarkRecord, RECORD_LEN, SECTION_HEADER_LEN};
use obc_formats::obcm::SourceId;
use obc_map_core::config::Config;
use obc_map_core::grid::{BandTable, CellId};
use obc_map_core::progress::Progress;
use obc_osm::LeafId;
use obc_pack::step::{LANDMARK_LINKS, WIKI};

const STEM: &str = "Copernicus_DSM_COG_10_N46_00_E008_00_DEM";
const VERSION: &str = "2022-05-09";
const AREA: &str = "europe/grimsel-east";
/// The Grimsel east of the leaf edge at 8.388608°: one terrain cell, whose source box lies in the
/// one captured tile.
const REGION: &str = "name = \"Grimsel east\"\nkind = \"box\"\nbox = [8.39, 46.48261, 8.46007, 46.66]\n";
/// The SHA-256 of the one cell of each band in the leaf, as the four band steps write them. Other
/// bytes are other device data: change these only on purpose.
const GOLDEN: [(&str, &str); 4] = [
    ("cells/coarse/0300/0264.obcm", "220aa7b3e97193b2831ae6e39675c7388055128d561eb0d7841f949606acfc7f"),
    ("cells/fine/1201/1056.obcm", "3bf56349b933782d6198b0884f5937162637abf3bad9e425e3ac6f59f1f99638"),
    ("cells/mid/0600/0528.obcm", "7af98d3629dbfa7535b7208827d5906a7084838294ec00becf486c4b6b9d3ec2"),
    ("cells/network/1201/1056.obcm", "094d707d8d18aaed86ac364df3ce078aed7e30ebe1605aa289d3f1a3a898a901"),
];
/// The SHA-256 of the landmark artifact of the summit's network cell.
const LANDMARKS: &str = "1a5a384be0ed96378e9fa431df5f4634882f805518bd091edd6937becb5b91ab";

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Record the file at `path` as `name` of `source@version`, as a fetch with `params` gives it.
fn fetched(store: &Store, source: &str, params: &[(&str, &str)], name: &str, path: &Path) {
    let copy = store.partial("file");
    std::fs::create_dir_all(copy.parent().unwrap()).unwrap();
    std::fs::copy(path, &copy).unwrap();
    let (sha256, size) = hash_file(&copy).unwrap();
    store.insert(&copy, &sha256).unwrap();
    let url = format!("https://example.org/{name}");
    let mut snapshot = store.snapshot(source, VERSION).unwrap().unwrap_or_else(|| Snapshot {
        source: source.into(),
        version: VERSION.into(),
        files: Vec::new(),
    });
    snapshot.files.push(FileRecord { name: name.into(), url, size, sha256, retrieved: String::new(), archive: None });
    store.put_snapshot(&snapshot).unwrap();
    if !params.is_empty() {
        let params = params.iter().map(|(name, value)| (name.to_string(), value.to_string())).collect();
        store.put_requested(source, &Requested { version: VERSION.into(), params, files: vec![name.into()] }).unwrap();
    }
}

/// A version of `wiki` whose one shard, the common one, only the stand-in compiles read: its pin,
/// with its manifest and its shard in the store.
fn wiki(store: &Store, dir: &Path) -> String {
    let common = dir.join("common.tar.zst");
    std::fs::write(&common, b"").unwrap();
    let (sha256, size) = hash_file(&common).unwrap();
    store.insert(&common, &sha256).unwrap();
    let manifest = Manifest {
        source: WIKI.into(),
        version: "2026-10-01".into(),
        format: 1,
        revision: 1,
        inputs: Vec::new(),
        files: vec![LayerFile { path: "common.tar.zst".into(), size, sha256: sha256.clone() }],
        reused: Default::default(),
        extends: Vec::new(),
        scope: None,
        languages: Vec::new(),
        publish_text: None,
        licence: None,
        attribution: None,
        machine: "test".into(),
        time: "2026-10-01T00:00:00Z".into(),
        cost: obc_data::prepared::Cost { wall_ms: 0, peak_rss_bytes: None },
    };
    let bytes = manifest.canonical();
    let manifest_sha256 = obc_data::store::sha256_hex(&bytes);
    let file = store.partial("manifest");
    write_atomic(&file, &bytes).unwrap();
    store.insert(&file, &manifest_sha256).unwrap();
    let record = |name: &str, size, sha256| FileRecord {
        name: name.into(),
        url: format!("https://example.org/{name}"),
        size,
        sha256,
        retrieved: String::new(),
        archive: None,
    };
    let pinned = format!("2026-10-01/{manifest_sha256}");
    let files = vec![record(MANIFEST, bytes.len() as u64, manifest_sha256), record("common.tar.zst", size, sha256)];
    store.put_snapshot(&Snapshot { source: WIKI.into(), version: pinned.clone(), files }).unwrap();
    pinned
}

/// Record the polygon of each area of a national model as a speck at 0° 0°: the store has no
/// national data of the Grimsel, so the terrain reads GLO-30 alone.
fn without_models(store: &Store, dir: &Path) {
    let speck = dir.join("speck.poly");
    std::fs::write(&speck, box_poly(&Bbox { west: 0.0, south: 0.0, east: 0.001, north: 0.001 })).unwrap();
    for area in obc_data::sources::all().iter().flat_map(|source| &source.areas) {
        fetched(store, "geofabrik-poly", &[("area", area)], &format!("{area}.poly"), &speck);
    }
}

/// A zip of `land-polygons-split-3857` whose one polygon is land over the whole of N46 E008.
fn land_zip(path: &Path) {
    let merc = |lon: f64, lat: f64| {
        let r = 6_378_137.0;
        (r * lon.to_radians(), r * (std::f64::consts::FRAC_PI_4 + lat.to_radians() / 2.0).tan().ln())
    };
    let ((x0, y0), (x1, y1)) = (merc(8.0, 46.0), merc(9.0, 47.0));
    let (mut header, mut record) = (vec![0u8; 100], Vec::new());
    header[0..4].copy_from_slice(&9994i32.to_be_bytes());
    header[28..32].copy_from_slice(&1000i32.to_le_bytes());
    header[32..36].copy_from_slice(&5i32.to_le_bytes());
    record.extend(5i32.to_le_bytes());
    [x0, y0, x1, y1].iter().for_each(|v| record.extend(v.to_le_bytes()));
    record.extend(1i32.to_le_bytes());
    record.extend(5i32.to_le_bytes());
    record.extend(0i32.to_le_bytes());
    // An outer ring is clockwise.
    for (x, y) in [(x0, y0), (x0, y1), (x1, y1), (x1, y0), (x0, y0)] {
        record.extend(x.to_le_bytes());
        record.extend(y.to_le_bytes());
    }
    let mut shp = header;
    shp.extend(1i32.to_be_bytes());
    shp.extend((record.len() as i32 / 2).to_be_bytes());
    shp.extend(record);
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("land-polygons-split-3857/land_polygons.shp", options).unwrap();
    zip.write_all(&shp).unwrap();
    zip.finish().unwrap();
}

/// The child process of a Rust step of the test runs it here.
#[test]
fn obc_data_step() {
    let fakes = [&COPY, &LANDMARK_CONTENT, &PEAK_CONTENT, &MALFORMED_NETWORK];
    obc_data::engine::child(&[obc_data_steps::FUNCTIONS, &fakes].concat());
}

static COPY: Function = Function { name: "test/copy", run: copy };
static LANDMARK_CONTENT: Function = Function { name: "test/landmark-content", run: landmark_content };
static PEAK_CONTENT: Function = Function { name: "test/peak-content", run: peak_content };
static MALFORMED_NETWORK: Function = Function { name: "test/malformed-network", run: malformed_network };

/// The OSM of each leaf: the extract as it is.
fn copy(request: &Request) -> Result<(), String> {
    let extract = request.layers.values().flat_map(|files| files.values()).next().ok_or("no extract")?;
    std::fs::create_dir(request.output.join("osm")).map_err(|e| e.to_string())?;
    for leaf in request.options["leaves"].as_array().ok_or("no leaves")? {
        let leaf = LeafId { i: leaf[0].as_i64().unwrap(), j: leaf[1].as_i64().unwrap() };
        std::fs::copy(extract, request.output.join(obc_osm::step::leaf_pbf(leaf))).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[test]
fn a_build_writes_the_cells_of_one_cut_of_the_leaf_and_they_open_in_the_reader() {
    let temp = Temp(std::env::temp_dir().join(format!("obc-data-cells-{}", std::process::id())));
    let _ = std::fs::remove_dir_all(&temp.0);
    std::fs::create_dir_all(&temp.0).unwrap();
    // The cutter unpacks the land polygons below this directory.
    std::env::set_var("OBCM_CACHE_DIR", temp.0.join("cache"));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let pbf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/cells.osm.pbf");

    let store = Store::at(temp.0.join("store"));
    let tile = obc_fixtures::file("assistant-terrain", format!("{STEM}.tif"));
    fetched(&store, GLO30, &[("tile", STEM)], &format!("{STEM}/{STEM}.tif"), &tile);
    let file = |name: &str, bytes: &[u8]| {
        let path = temp.0.join(name);
        write_atomic(&path, bytes).unwrap();
        path
    };
    fetched(&store, TILE_LIST, &[], "tileList.txt", &file("tileList.txt", format!("{STEM}\n").as_bytes()));
    let Area::Box { bbox } = parse_region("grimsel-east", REGION).unwrap().area else { unreachable!() };
    let poly = file("area.poly", box_poly(&bbox).as_bytes());
    let index = serde_json::json!({"type":"FeatureCollection", "features":[{"type":"Feature",
        "properties":{"id":"grimsel-east","name":"Grimsel east","parent":null,"urls":{"pbf":format!("https://download.geofabrik.de/{AREA}-latest.osm.pbf")}},
        "geometry":{"type":"Polygon","coordinates":[[[bbox.west,bbox.south],[bbox.east,bbox.south],[bbox.east,bbox.north],[bbox.west,bbox.north],[bbox.west,bbox.south]]]}}]});
    fetched(&store, "geofabrik-index", &[], "index-v1.json", &file("index.json", &serde_json::to_vec(&index).unwrap()));
    fetched(&store, "geofabrik-poly", &[("area", AREA)], &format!("{AREA}.poly"), &poly);
    fetched(&store, EXTRACTS, &[("area", AREA)], &format!("{AREA}.osm.pbf"), &pbf);
    let zip = temp.0.join("land.zip");
    land_zip(&zip);
    fetched(&store, "land-polygons", &[], "land-polygons-split-3857.zip", &zip);

    let region = parse_region("grimsel-box", REGION).unwrap();
    let regions = Regions::new(vec![region]).unwrap();
    let serving = BTreeMap::from([
        ((GLO30.into(), Vec::new()), VERSION.to_string()),
        ((TILE_LIST.into(), Vec::new()), VERSION.to_string()),
    ]);
    let settings = Settings { region: "grimsel-box".into(), ..Settings::default() };
    let mut inputs = Inputs { settings, serving, ..Inputs::default() };
    inputs.resolved.insert((WIKI.into(), Vec::new()), wiki(&store, &temp.0));
    const BANDS: [&str; 2] = ["fine", "network"];
    without_models(&store, &temp.0);
    let listed = Device.steps_with_tool(&root, &inputs, &regions, &store, Ok(())).unwrap();
    assert!(listed.blocked.is_empty(), "{:?}", listed.blocked);
    let mut steps = listed.steps;

    for step in &mut steps {
        match step.name.as_str() {
            "device/osm" => step.run = Run::Rust(&COPY),
            name if name.starts_with("device/landmark-content/") => step.run = Run::Rust(&LANDMARK_CONTENT),
            name if name.starts_with("device/peak-content/") => step.run = Run::Rust(&PEAK_CONTENT),
            _ => {}
        }
    }
    let planned = plan(&store, &steps).unwrap();
    let mut run = RunLog::create(&store, ["build", "test"]).unwrap();
    let kept = Kept::new();
    let context = Context {
        store: &store,
        root: &root,
        sources: &[],
        http: &Http::new(),
        kept: &kept,
        served: &Default::default(),
        limits: Limits::machine(),
    };
    let built = run.build(&context, &steps, &planned).unwrap();
    run.finish(None).unwrap();
    let layers: BTreeMap<&str, &Receipt> =
        built.iter().map(|built| (built.receipt.step.as_str(), &built.receipt)).collect();
    let objects = |layer: &str| -> BTreeMap<String, PathBuf> {
        layers[layer].files.iter().map(|file| (file.path.clone(), store.object(&file.sha256))).collect()
    };
    let map_cells = layers["device/map/0037-0033"].files.iter().filter(|file| file.path.ends_with(".obcm"));
    let map_cells: BTreeMap<&str, &str> = map_cells.map(|file| (file.path.as_str(), file.sha256.as_str())).collect();
    assert_eq!(map_cells, BTreeMap::from(GOLDEN));
    let stages = layers["device/map/0037-0033"].metrics["stages"].as_array().unwrap();
    let names: Vec<&str> = stages.iter().map(|stage| stage["stage"].as_str().unwrap()).collect();
    assert_eq!((names.first(), names.last()), (Some(&"ingest"), Some(&"cut")), "{names:?}");
    assert!(!cfg!(target_os = "linux") || stages.iter().all(|stage| stage["peak_bytes"].as_u64() > Some(0)));

    let (release, files) = composed(&store, &steps);
    let named: BTreeMap<String, _> = Device.named(&files.outputs).unwrap().into_iter().flatten().collect();
    Device.verify(&root, None, &release, &store).unwrap();
    assert!(named.contains_key("schema.json") && named.contains_key("LICENSE.txt"));
    let pointer = Device.pointer();
    let output = files.outputs.iter().find(|output| output.step == pointer.step).unwrap();
    let file = output.client_files().find(|file| file.path == pointer.path).unwrap();
    let catalog: obc_pack::catalog::Catalog =
        serde_json::from_slice(&std::fs::read(store.object(&file.sha256)).unwrap()).unwrap();
    assert_eq!(catalog.schema.sha256, named["schema.json"].sha256);
    assert_eq!(
        catalog.regions.iter().map(|region| region.id.as_str()).collect::<BTreeSet<_>>(),
        [AREA, "grimsel-box"].into()
    );
    let selected = catalog.regions.iter().find(|region| region.id == inputs.settings.region).unwrap();
    assert!(selected.article_bytes.unwrap() > 0);
    for region in &catalog.regions {
        let named = &named[&format!("regions/{}/cells.json", region.id)];
        assert_eq!((&named.sha256, named.size), (&region.cells_sha256, region.cells_bytes));
        let cells: obc_pack::catalog::RegionCellsDocument =
            serde_json::from_slice(&std::fs::read(store.object(&named.sha256)).unwrap()).unwrap();
        assert_eq!((cells.region_id.as_str(), &cells.schema_sha256), (region.id.as_str(), &catalog.schema.sha256));
        assert_eq!(
            cells.cells.iter().map(|(band, ids)| (band.clone(), ids.len() as u32)).collect::<BTreeMap<_, _>>(),
            region.cell_count
        );
    }
    let source = files.outputs.iter().find(|output| output.step == format!("planner/source/{AREA}")).unwrap();
    assert!(source.client_files().next().is_none());
    for name in [EXTRACTS, "geofabrik-poly"] {
        let read = &source.snapshots[name];
        assert_eq!((read.version.as_str(), read.params.as_slice()), (VERSION, &[("area".into(), AREA.into())][..]));
    }
    for output in &files.outputs {
        let held: BTreeSet<&str> = output.client_files().map(|file| file.path.as_str()).collect();
        let unheld = output.files.iter().map(|file| file.path.as_str()).filter(|path| !held.contains(path));
        match output.step.split('/').nth(1) {
            Some("terrain") => assert_eq!(unheld.count(), 0, "a target holds the metadata, which the catalog reads"),
            Some("map") => {
                assert_eq!(unheld.collect::<Vec<_>>(), [LANDMARK_LINKS], "only the landmarks read the links")
            }
            _ => {}
        }
    }

    // One cut of every band over the leaf, as the planet bake cuts a leaf.
    let leaf = CellId::new(23, 37, 33).unwrap();
    let terrain = temp.0.join("terrain");
    view(&objects("device/terrain/0037-0033"), &terrain).unwrap();
    let map = &steps.iter().find(|step| step.name == "device/map/0037-0033").unwrap().options;
    let bands = BandTable::recommended();
    let mut select = Vec::new();
    for band in bands.bands.iter().filter(|band| BANDS.contains(&band.id.as_str())) {
        let cells = map["cells"][&band.id].as_array().unwrap();
        let cell = |cell: &serde_json::Value| {
            CellId::new(band.cell_log2, cell[0].as_i64().unwrap(), cell[1].as_i64().unwrap())
        };
        select.extend(cells.iter().map(|value| cell(value).unwrap()));
    }
    let config = Config::parse(include_str!("../../../builder/presets/schema.json")).unwrap();
    let opts = CutOptions {
        bands,
        select,
        only_bands: BANDS.map(String::from).to_vec(),
        land: Some(zip),
        terrain: Some(terrain),
        source_extent: Some(leaf.square()),
        ..CutOptions::default()
    };
    let out = temp.0.join("cut");
    let summary = cut(&[pbf.to_string_lossy().into_owned()], &config, &out, &opts, &Progress::silent()).unwrap();
    assert!(summary.cells.iter().any(|cell| cell.band == "network" && cell.nav_edges > 0 && cell.pois > 0));
    assert!(summary.cells.iter().any(|cell| cell.band == "fine" && !cell.empty));

    let mut expected: BTreeMap<String, BTreeSet<String>> =
        BANDS.iter().map(|band| (band.to_string(), BTreeSet::new())).collect();
    let layer = objects("device/map/0037-0033");
    for cell in &summary.cells {
        let partial =
            map["partial_cells"].as_array().unwrap().iter().any(|id| id.as_str() == Some(cell.id.to_string().as_str()));
        if cell.empty && !partial {
            let empty = &layer[&format!("cells/{}/empty.json", cell.band)];
            let empty: Vec<String> = serde_json::from_slice(&std::fs::read(empty).unwrap()).unwrap();
            assert!(empty.contains(&cell.id.to_string()), "{} {}", cell.band, cell.id);
            continue;
        }
        let object = &layer[&cell.path];
        assert!(
            std::fs::read(object).unwrap() == std::fs::read(out.join(&cell.path)).unwrap(),
            "{} differs",
            cell.path
        );
        obc_bake::verify::verify_cell(object, cell.id.square()).unwrap();
        expected.get_mut(&cell.band).unwrap().insert(cell.path.clone());
    }
    for (band, paths) in expected {
        let prefix = format!("cells/{band}/");
        let cells: BTreeSet<String> =
            layer.keys().filter(|path| path.starts_with(&prefix) && path.ends_with(".obcm")).cloned().collect();
        assert_eq!(cells, paths, "the layer has other {band} cells");
    }

    // The summit's network cell owns the landmark, linked to the summit node, and the peak.
    let owner = CellId::containing(18, 46_610_000, 8_440_000);
    let artifact = |layer: &str, class: &str| {
        let path = format!("{class}/{:04}/{:04}.bin", owner.i, owner.j);
        assert_eq!(objects(layer).into_keys().collect::<Vec<_>>(), std::slice::from_ref(&path), "{layer}");
        std::fs::read(&objects(layer)[&path]).unwrap()
    };
    let landmarks = artifact("device/landmarks/0037-0033", "landmarks");
    assert_eq!(obc_data::store::sha256_hex(&landmarks), LANDMARKS, "other bytes are other device data");
    assert_eq!(u32::from_le_bytes(landmarks[..4].try_into().unwrap()), 1);
    let record = &landmarks[SECTION_HEADER_LEN..SECTION_HEADER_LEN + RECORD_LEN];
    let record = LandmarkRecord::decode(record.try_into().unwrap()).unwrap();
    assert_eq!((record.qid, record.osm.map(|osm| osm.source)), (1, Some(SourceId::osm(1, 20))));
    let peaks = artifact("device/peaks/0037-0033", "peaks");
    assert_eq!(u32::from_le_bytes(peaks[4..8].try_into().unwrap()), 1, "one association");
    // Reuse is selected from receipts. An unchanged selection reads no binary payload again.
    let network = layers["device/map/0037-0033"]
        .files
        .iter()
        .find(|file| file.path.starts_with("cells/network/") && file.path.ends_with(".obcm"))
        .unwrap();
    let path = store.object(&network.sha256);
    let backup = temp.0.join("retained-network.obcm");
    std::fs::rename(&path, &backup).unwrap();
    Device.verify(&root, Some(&release), &release, &store).unwrap();
    let refused = Device.verify(&root, None, &release, &store).unwrap_err();
    assert!(refused.contains("artifact"), "{refused}");
    std::fs::rename(backup, path).unwrap();
    let built = objects("device/map/0037-0033");
    for step in &mut steps {
        if step.name == "device/map/0037-0033" {
            step.options["malformed_fixture"] = serde_json::to_value(&built).unwrap();
            step.run = Run::Rust(&MALFORMED_NETWORK);
        }
    }
    let changed = plan(&store, &steps).unwrap();
    let mut run = RunLog::create(&store, ["build", "changed", "fixture"]).unwrap();
    run.build(&context, &steps, &changed).unwrap();
    run.finish(None).unwrap();
    let (next, _) = composed(&store, &steps);
    let error = Device.verify(&root, Some(&release), &next, &store).unwrap_err();
    assert!(error.contains("not a readable OBCM"), "{error}");
}

/// The release of `steps` for the Grimsel box, as an update composes it, without its pointers.
fn composed(store: &Store, steps: &[Step]) -> (Release, Files) {
    let mut outputs = outputs(store, steps, &Kept::new()).unwrap().unwrap();
    outputs.sort_by(|a, b| a.step.cmp(&b.step));
    let files = Files { outputs, ..Files::default() };
    let settings = Settings { region: "grimsel-box".into(), ..Settings::default() };
    (Release::new(settings, Vec::new(), &files, "test".into(), "2026-10-01T00:00:00Z".into()), files)
}

/// The credit of an article of the stand-in compiles.
fn credit() -> serde_json::Value {
    serde_json::json!({"source_url": "https://en.wikipedia.org/w/index.php?title=Testhorn&oldid=1", "revision": "1",
        "license_url": "https://creativecommons.org/licenses/by-sa/4.0/", "original_notices": "Authors"})
}

fn write_content(request: &Request, path: &str, content: serde_json::Value) -> Result<(), String> {
    let path = request.output.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(path, serde_json::to_vec(&content).unwrap()).map_err(|e| e.to_string())
}

/// The compiled landmarks: the summit as a landmark.
fn landmark_content(request: &Request) -> Result<(), String> {
    let counts = serde_json::to_value(obc_pack::landmarks::Counts::default()).unwrap();
    let content = serde_json::json!({"schema": 2, "input_sha256": "input", "policy_sha256": "policy",
        "category_policy_sha256": "categories", "languages": ["en", "de", "fr", "es"], "source_coverage": {},
        "counts": counts, "candidate_qids": [], "omissions": [],
        "records": [{"qid": "Q1", "name": "Testhorn", "category": 1, "latitude": 46.61, "longitude": 8.44,
            "default_language": "en", "fallback_sources": [], "photo": null,
            "variants": [{"language": "en", "text_pages": ["A summit."], "attribution": credit()}]}]});
    write_content(request, "landmarks/content.json", content)
}

/// The compiled peaks: an article of the summit node.
fn peak_content(request: &Request) -> Result<(), String> {
    let counts = serde_json::to_value(obc_pack::landmarks::Counts::default()).unwrap();
    let content = serde_json::json!({"schema": 1, "collection": "peaks", "input_sha256": "input",
        "policy_sha256": "policy", "languages": ["en", "de", "fr", "es"], "source_coverage": {}, "counts": counts,
        "omissions": [],
        "records": [{"id": "Q1", "name": "Testhorn", "default_language": "en", "fallback_sources": [], "photo": null,
            "variants": [{"language": "en", "text_pages": ["A summit."], "attribution": credit()}]}],
        "associations": [{"node_id": 20, "article_id": "Q1", "latitude": 46.61, "longitude": 8.44}]});
    write_content(request, "peaks/peaks.json", content)
}

/// The cells of the first build, with a structurally invalid network payload whose valid header
/// lets metadata generation complete.
fn malformed_network(request: &Request) -> Result<(), String> {
    let built = request.options["malformed_fixture"].as_object().ok_or("no built cells")?;
    for (path, object) in built {
        let bytes = std::fs::read(object.as_str().ok_or("no object path")?).map_err(|e| e.to_string())?;
        write_atomic(&request.output.join(path), &bytes)?;
    }
    let network = built.keys().find(|path| path.starts_with("cells/network/") && path.ends_with(".obcm"));
    std::fs::OpenOptions::new()
        .write(true)
        .open(request.output.join(network.ok_or("no network cell")?))
        .map_err(|e| e.to_string())?
        .set_len(obc_formats::obcm::HEADER_LEN as u64)
        .map_err(|e| e.to_string())
}
