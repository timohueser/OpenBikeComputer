use std::collections::BTreeMap;

use obc_data::prepared::MANIFEST;
use obc_data::regions::parse_region;

use super::*;
use crate::device::tests::Temp;
use crate::device::tests::{fetched, root};

pub(super) const AREA: &str = "europe/test";
const OPTIONAL_SOURCES: [&str; 10] = [
    "climate",
    "snow",
    "esa-worldcover",
    "corine-land-cover",
    "colour",
    "egdi-geology",
    "igme5000",
    "land-cover-de",
    "geology-de",
    "rpg-fr",
];
pub(super) const OPTIONAL: [&str; 7] =
    ["climate", "snow", "route-facts", "trailview-features", "trailview-rules", "trailview-ground", "trailview-colour"];
/// The day of the version of `wiki` in the store.
pub(super) const DAY: &str = "2026-10-01";

/// The inputs of `region` with `layers` on, whose serving release reads each source without
/// params of the planner at `1`, and the canopy at `v1.11`.
pub(super) fn inputs(region: &str, layers: &[&str]) -> Inputs {
    let read = [GLO30, TILE_LIST, "protomaps-assets", "tangrams-icons", "query-model", "nominatim-country-data"];
    let read = read.into_iter().chain(BASEMAP_SOURCES).map(|source| (source, "1")).chain([("hansen-gfc", "v1.11")]);
    let serving = read.map(|(source, version)| ((source.to_string(), Vec::new()), version.to_string())).collect();
    let layers = REQUIRED_PARTS.iter().chain(layers).map(|layer| layer.to_string()).collect();
    let mut inputs = Inputs {
        settings: Settings { region: region.into(), layers, ..Settings::default() },
        serving,
        ..Inputs::default()
    };
    // The version of `wiki` that [`store`] has.
    inputs.resolved.insert((obc_pack::step::WIKI.into(), Vec::new()), crate::device::tests::wiki(DAY).0);
    inputs
}

/// `inputs` with the version `2026-10-01` for each fetch of the optional layers that the steps
/// ask for.
pub(super) fn resolved(mut inputs: Inputs, regions: &Regions, store: &Store) -> Inputs {
    for _ in 0..3 {
        let Err(Unplanned::NeedsFetch(wanted)) = Planner.steps_with_tool(&root(), &inputs, regions, store, Ok(()))
        else {
            return inputs;
        };
        for wanted in &wanted {
            assert!(OPTIONAL_SOURCES.contains(&wanted.source.as_str()), "{wanted:?}");
            inputs.resolve(wanted, "2026-10-01".into());
        }
    }
    panic!("the steps still ask for a fetch");
}

pub(super) fn regions() -> Regions {
    let region = |id: &str, text: &str| parse_region(id, &format!("name = \"{id}\"\n{text}")).unwrap();
    Regions::new(vec![
        region(
            AREA,
            "kind = \"geofabrik\"\nareas = [\"europe/test\"]\ncountries = [\"DE\"]\ntime_zone = \"Europe/Berlin\"\n",
        ),
        region("no-countries", "kind = \"geofabrik\"\nareas = [\"europe/test\"]\ntime_zone = \"Europe/Berlin\"\n"),
        region("no-time-zone", "kind = \"geofabrik\"\nareas = [\"europe/test\"]\ncountries = [\"DE\"]\n"),
        region("boxed", "kind = \"box\"\nbox = [7.79, 47.99, 7.82, 48.02]\ncountries = [\"DE\"]\n"),
        region(
            "far-apart",
            "kind = \"geofabrik\"\nareas = [\"europe/test\", \"north-america/test\"]\ncountries = [\"DE\", \"US\"]\n",
        ),
    ])
    .unwrap()
}

/// A store with what the step list of `AREA` reads: its `.poly`, a box near Freiburg; the
/// tile list, which names the two squares west of 8°; the land polygons; a version of `wiki`;
/// and the extract of each of `days`, of `geofabrik-extracts` and of `terrain-osm`.
pub(super) fn store(temp: &Temp, days: &[&str]) -> Store {
    let store = Store::at(temp.0.join("store"));
    crate::device::tests::with_index(&store);
    crate::device::tests::wiki_in(&store, DAY);
    let area = [("area".to_string(), AREA.to_string())];
    let poly = "test\n1\n   7.79 47.99\n   7.82 47.99\n   7.82 48.02\n   7.79 48.02\n   7.79 47.99\nEND\nEND\n";
    fetched(&store, "geofabrik-poly", "2026-10-01", &area, &[(format!("{AREA}.poly"), poly.into())]);
    let list = "Copernicus_DSM_COG_10_N47_00_E007_00_DEM\nCopernicus_DSM_COG_10_N48_00_E007_00_DEM\n";
    fetched(&store, TILE_LIST, "1", &[], &[("tileList.txt".into(), list.into())]);
    fetched(&store, obc_bake::step::LAND, "1", &[], &[("land-polygons-split-3857.zip".into(), "land".into())]);
    fetched(&store, "protomaps-basemaps", "1", &[], &[(obc_data::fetch::basemap_jar(), "jar".into())]);
    // The box of the region touches the WorldCover squares N45E006 and N48E006; the second is sea here.
    let grid = r#"{"features": [{"properties": {"ll_tile": "N45E006"}}, {"properties": {"ll_tile": "N45E003"}}]}"#;
    fetched(&store, WORLDCOVER_GRID, "v200", &[], &[("esa_worldcover_grid.geojson".into(), grid.into())]);
    // The climate of the box: the files of block 19, 21; its snow: block 33, 22.
    let climate = climate_manifest(crate::climate_reference::FORMAT, &[(19, 21)], &[]);
    let snow = snow_manifest(crate::snow_reference::FORMAT, &[(33, 22)], &[]);
    // The colour of the box, block 534, 355, and of the Kerry box.
    let blocks = [(534, 355), (484, 337), (484, 338)].into();
    let colour_files = crate::colour_reference::files(&blocks, 2025);
    let colour = prepared_manifest("colour", crate::colour_reference::FORMAT, colour_files);
    for (source, manifest) in [("climate", climate), ("snow", snow), ("colour", colour)] {
        let manifest = String::from_utf8(manifest.canonical()).unwrap();
        fetched(&store, source, "2026-10-01", &[], &[(MANIFEST.into(), manifest)]);
    }
    for day in days {
        crate::device::tests::extracted(&store, day, &area, &format!("{AREA}-{day}.osm.pbf"));
        let pbf = include_bytes!("../../tests/data/planner.osm.pbf").to_vec();
        crate::device::tests::stored(&store, TERRAIN_OSM, day, &area, &[(format!("{AREA}-{day}.osm.pbf"), pbf)]);
    }
    store
}

/// A manifest of `climate` in `format` with the files of `blocks` of the ten years from 2016,
/// except `without`.
pub(super) fn climate_manifest(format: u32, blocks: &[(u32, u32)], without: &[&str]) -> Manifest {
    let paths = crate::climate_reference::files(&blocks.iter().copied().collect(), 2016);
    prepared_manifest("climate", format, paths.into_iter().filter(|path| !without.contains(&path.as_str())))
}

/// A manifest of `snow` in `format` with the files of `blocks` of the seasons 2016 to 2025,
/// except `without`.
pub(super) fn snow_manifest(format: u32, blocks: &[(u32, u32)], without: &[&str]) -> Manifest {
    let paths = crate::snow_reference::files(&blocks.iter().copied().collect(), 2016..=2025);
    prepared_manifest("snow", format, paths.into_iter().filter(|path| !without.contains(&path.as_str())))
}

/// A manifest of `source` of 2026-10-01 in `format` with `paths`.
pub(super) fn prepared_manifest(source: &str, format: u32, paths: impl IntoIterator<Item = String>) -> Manifest {
    let file = |path: String| LayerFile { sha256: obc_data::store::sha256_hex(path.as_bytes()), path, size: 1 };
    Manifest {
        source: source.into(),
        version: "2026-10-01".into(),
        format,
        revision: 1,
        inputs: Vec::new(),
        files: paths.into_iter().map(file).collect(),
        reused: BTreeMap::new(),
        scope: None,
        extends: Vec::new(),
        languages: Vec::new(),
        publish_text: None,
        licence: None,
        attribution: None,
        machine: "test".into(),
        time: "2026-10-01T00:00:00Z".into(),
        cost: obc_data::prepared::Cost { wall_ms: 0, peak_rss_bytes: None },
    }
}

/// The key of each OSM step and of the terrain in a plan of `region`. The store gets the GLO-30
/// tiles of the terrain, and the layers of the `terrain-osm` steps, which the key of the terrain
/// reads.
pub(super) fn terrain_keys(store: &Store, region: &str, regions: &Regions) -> BTreeMap<String, Option<String>> {
    let steps = Planner.steps_with_tool(&root(), &inputs(region, &[]), regions, store, Ok(())).unwrap().steps;
    let terrain = steps.iter().find(|step| step.name == "planner/terrain").unwrap();
    let Input::Snapshot { version, params, .. } = &terrain.inputs[0] else { panic!("the GLO-30 tiles") };
    let tiles: Vec<_> = params.iter().map(|(_, tile)| (format!("{tile}.tif"), tile.clone().into_bytes())).collect();
    crate::device::tests::stored(store, GLO30, version, params, &tiles);
    let read = |name: &str| {
        ["planner/source/", "planner/terrain-osm"].iter().any(|prefix| name.starts_with(prefix))
            || name == "planner/terrain"
    };
    let (mut shapes, rest): (Vec<Step>, Vec<Step>) = steps
        .into_iter()
        .filter(|step| read(&step.name))
        .partition(|step| step.name.starts_with("planner/terrain-osm/"));
    let (root, http, kept) = (root(), obc_data::fetch::http::Http::new(), obc_data::engine::plan::Kept::new());
    let context = obc_data::engine::runs::Context {
        store,
        root: &root,
        sources: &[],
        http: &http,
        kept: &kept,
        served: &Default::default(),
        limits: obc_data::engine::runs::Limits::machine(),
    };
    let mut run = obc_data::engine::runs::Run::create(store, ["build", "test"]).unwrap();
    run.build(&context, &shapes, &obc_data::engine::plan::plan(store, &shapes).unwrap()).unwrap();
    run.finish(None).unwrap();
    shapes.extend(rest);
    let plan = obc_data::engine::plan::plan(store, &shapes).unwrap();
    plan.builds().map(|build| (build.step.clone(), build.key.clone())).collect()
}
