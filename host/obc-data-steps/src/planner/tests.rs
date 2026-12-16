use obc_data::regions::parse_region;
use planner_router_build::step;

use super::*;
use crate::device::tests::{fetched, root, temp};
use crate::device::{Device, EXTRACTS};
use crate::planner::fixtures::{inputs, regions, resolved, store, AREA, OPTIONAL};

fn tiles(input: &Input) -> Vec<&str> {
    let Input::Snapshot { params, .. } = input else { panic!("not a snapshot") };
    params.iter().map(|(_, tile)| &tile["Copernicus_DSM_COG_10_".len()..][..11]).collect()
}

#[test]
fn a_saved_single_area_id_reads_the_selected_upstream_path() {
    let temp = temp("planner-saved-source");
    let store = store(&temp, &["2026-10-01"]);
    let region = parse_region("ride/freiburg", "name = \"My ride\"\nkind = \"geofabrik\"\nareas = [\"europe/test\"]\ncountries = [\"DE\"]\ntime_zone = \"Europe/Berlin\"\n").unwrap();
    let regions = Regions::new(vec![region]).unwrap();
    let listed = Planner.steps(&root(), &inputs("ride/freiburg", &[]), &regions, &store).unwrap();
    let osm = listed.steps.iter().find(|step| step.name == "planner/source/europe/test").unwrap();
    let Input::Snapshot { params, .. } = &osm.inputs[0] else {
        panic!("OSM snapshot");
    };
    assert_eq!(params, &[("area".into(), AREA.into())]);
}

#[test]
fn multiple_areas_keep_each_request_and_use_the_union_bounds() {
    let temporary = temp("planner-multi-source");
    let store = store(&temporary, &["2026-10-01"]);
    let area = [("area".into(), "europe/second".into())];
    let shape = "second\n1\n 7.82 47.99\n 7.85 47.99\n 7.85 48.02\n 7.82 48.02\n 7.82 47.99\nEND\nEND\n";
    fetched(&store, "geofabrik-poly", "2026-10-02", &area, &[("europe/second.poly".into(), shape.into())]);
    let bytes = include_bytes!("../../tests/data/planner.osm.pbf");
    let sha256 = obc_data::store::sha256_hex(bytes);
    let file = store.partial("file");
    obc_data::store::write_atomic(&file, bytes).unwrap();
    store.insert(&file, &sha256).unwrap();
    let name = "europe/second.osm.pbf";
    let files = vec![obc_data::store::FileRecord {
        name: name.into(),
        url: format!("https://example.org/{name}"),
        size: bytes.len() as u64,
        sha256,
        retrieved: String::new(),
        archive: None,
    }];
    store
        .put_snapshot(&obc_data::store::Snapshot { source: EXTRACTS.into(), version: "2026-10-02".into(), files })
        .unwrap();
    store
        .put_requested(
            EXTRACTS,
            &obc_data::store::Requested {
                version: "2026-10-02".into(),
                params: area.to_vec(),
                files: vec![name.into()],
            },
        )
        .unwrap();
    let region = parse_region("ride", "name='Ride'\nkind='geofabrik'\nareas=['europe/test','europe/second']\ncountries=['DE']\ntime_zone='Europe/Berlin'\n").unwrap();
    let (inputs, regions) = (inputs("ride", &[]), Regions::new(vec![region]).unwrap());
    let steps = Planner.steps_with_tool(&root(), &inputs, &regions, &store, Ok(())).unwrap().steps;
    let versions = steps
        .iter()
        .filter(|step| step.name.starts_with("planner/source/"))
        .map(|step| {
            let Input::Snapshot { version, params, .. } = &step.inputs[0] else { panic!("area request") };
            (params[0].1.as_str(), version.as_str())
        })
        .collect::<Vec<_>>();
    assert_eq!(versions, [("europe/second", "2026-10-02"), ("europe/test", "2026-10-01")]);
    let osm = steps.iter().find(|step| step.name == "planner/osm").unwrap();
    assert_eq!(osm.inputs.len(), 2);
    // The device maps merge nothing of their own: they list the same `planner/osm`, which the
    // engine lists once, and `device/osm` reads it as `planner/osm/bounds` does.
    crate::device::tests::with_model_areas(&store);
    let device = Device.steps_with_tool(&root(), &inputs, &regions, &store, Ok(())).unwrap().steps;
    let merge =
        |step: &&Step| matches!(&step.run, Run::Python(argv) if argv.iter().any(|arg| arg == "tools.region_osm"));
    assert_eq!(device.iter().filter(merge).map(|step| step.name.as_str()).collect::<Vec<_>>(), ["planner/osm"]);
    let merged = device.iter().find(|step| step.name == "planner/osm").unwrap();
    assert_eq!(obc_data::engine::recipe(merged), obc_data::engine::recipe(osm));
    for (steps, reader) in [(&device, "device/osm"), (&steps, "planner/osm/bounds")] {
        let reader = steps.iter().find(|step| step.name == reader).unwrap();
        assert!(matches!(&reader.inputs[..], [Input::Step { name, .. }] if name == "planner/osm"));
    }
    let routing = steps.iter().find(|step| step.name == "planner/routing").unwrap();
    assert_eq!(routing.options["bounds"], json!([7.79, 47.99, 7.85, 48.02]));
    assert_eq!(inputs.requests.borrow().iter().filter(|(source, _)| source == EXTRACTS).count(), 2);
    // The terrain reads the road data of the maps.
    let terrain = steps.iter().find(|step| step.name == "planner/terrain").unwrap();
    let reads = terrain.inputs.iter().filter_map(|input| match input {
        Input::Step { name, .. } => Some(name.as_str()),
        Input::Snapshot { .. } => None,
    });
    assert_eq!(reads.collect::<Vec<_>>(), ["planner/osm"]);
}

#[test]
fn a_geofabrik_region_reads_its_newest_extract_and_the_tiles_of_its_bounds() {
    let temp = temp("planner-steps");
    let Err(Unplanned::NeedsFetch(wanted)) = Planner.steps(&root(), &inputs(AREA, &[]), &regions(), &store(&temp, &[]))
    else {
        panic!("the store has no extract");
    };
    let area = vec![("area".to_string(), AREA.to_string())];
    assert_eq!(wanted, [Wanted { source: EXTRACTS.into(), version: None, params: area.clone() }]);

    let steps = Planner
        .steps(&root(), &inputs(AREA, &[]), &regions(), &store(&temp, &["2026-10-01", "2026-10-02"]))
        .unwrap()
        .steps;
    let names: Vec<&str> = steps.iter().map(|step| step.name.as_str()).collect();
    let layers = [
        "source/europe/test",
        "osm",
        "osm/bounds",
        "terrain",
        "routing-source",
        "routing-roads",
        "routing-costs",
        "routing",
        "overlays",
        "assets",
        "model",
        "search/policy",
        "search/dump",
        "search/records",
        "search/pois",
        "search/addresses",
        "places",
        "basemap",
        "routing-ways",
        "ways",
        "terrain/grid",
        "overlays/grid",
        "places/grid",
        "basemap/grid",
        "ways/grid",
        "relief/packs/whole",
        "relief/shade/grid",
        "relief/contours/grid",
        "routing/grid",
        "assets/grid",
        "model/grid",
        "search/pois/grid",
        "search/addresses/grid",
        "routing/cells/grid",
        "fonts/grid",
        "offline/grid",
        "index",
        "catalog",
    ];
    let mut expected = layers.map(|layer| format!("planner/{layer}")).to_vec();
    expected.splice(2..2, ["device/landmark-content".into(), "device/peak-content".into()]);
    assert_eq!(names, expected, "content uses the same producers as device maps");
    let intermediate: Vec<&str> =
        steps.iter().filter(|step| step.client.is_none()).map(|step| step.name.as_str()).collect();
    assert_eq!(
        intermediate,
        [
            "planner/source/europe/test",
            "planner/osm",
            "device/landmark-content",
            "device/peak-content",
            "planner/osm/bounds",
            "planner/terrain",
            "planner/routing-source",
            "planner/routing-roads",
            "planner/routing-costs",
            "planner/routing",
            "planner/overlays",
            "planner/assets",
            "planner/model",
            "planner/search/policy",
            "planner/search/dump",
            "planner/search/records",
            "planner/search/pois",
            "planner/search/addresses",
            "planner/places",
            "planner/basemap",
            "planner/routing-ways",
            "planner/ways",
            "planner/relief/packs/whole"
        ]
    );
    let get = |name: &str| steps.iter().find(|step| step.name == name).unwrap();
    let (source, osm, terrain, routing) =
        (get("planner/source/europe/test"), get("planner/osm"), get("planner/terrain"), get("planner/routing"));
    assert!(
        matches!(&osm.inputs[0], Input::Step { name, files } if name == "planner/source/europe/test" && files == &["source.osm.pbf"])
    );
    let pois = steps.iter().find(|step| step.name == "planner/search/pois").unwrap();
    for name in ["device/landmark-content", "device/peak-content"] {
        assert!(pois.inputs.iter().any(|input| matches!(input,Input::Step {name:found,..} if found == name)));
    }
    let Input::Snapshot { source, version, params, .. } = &source.inputs[0] else { panic!("not a snapshot") };
    assert_eq!((source.as_str(), version.as_str(), params), (EXTRACTS, "2026-10-02", &area));
    // The terrain covers the zoom 10 tiles of the region and their neighbours.
    let bounds: [f64; 4] = serde_json::from_value(terrain.options["bounds"].clone()).unwrap();
    let expected = [7.3828125_f64, 47.754097979680026, 8.4375, 48.45835188280866];
    for (coordinate, want) in bounds.into_iter().zip(expected) {
        // The inverse Mercator projection can round to a neighbouring float across platforms.
        assert!((want.next_down()..=want.next_up()).contains(&coordinate), "{coordinate} differs from {want}");
    }
    assert_eq!(tiles(&terrain.inputs[0]), ["N47_00_E007", "N48_00_E007"], "the tile list names no square east of 8°");
    // The basemap, the routing and the search read `planner/osm/bounds`. A region without a box
    // passes its extract on.
    let cut = get("planner/osm/bounds");
    assert!(matches!(&cut.inputs[..], [Input::Step { name, files }] if name == "planner/osm" && files.is_empty()));
    assert!(matches!(cut.run, Run::Rust(function) if function.name == obc_data::engine::PASS.name));
    for reader in ["planner/routing-source", "planner/basemap", "planner/search/dump"] {
        assert!(get(reader)
            .inputs
            .iter()
            .any(|input| matches!(input, Input::Step { name, .. } if name == "planner/osm/bounds")));
    }
    assert_eq!(tiles(&get("planner/routing-roads").inputs[1]), ["N47_00_E007", "N48_00_E007"]);
    assert_eq!(routing.options["bounds"], json!([7.79, 47.99, 7.82, 48.02]));
    assert_eq!(routing.options["region"], json!("test"));
    assert_eq!(
        (&pois.options["bounds"], &pois.options["time_zone"]),
        (&routing.options["bounds"], &json!("Europe/Berlin"))
    );
    let basemap = steps.iter().find(|step| step.name == "planner/basemap").unwrap();
    let sources: Vec<&str> = basemap
        .inputs
        .iter()
        .filter_map(|input| match input {
            Input::Snapshot { source, .. } => Some(source.as_str()),
            Input::Step { .. } => None,
        })
        .collect();
    assert_eq!(sources, BASEMAP_SOURCES);
    assert!(matches!(&basemap.inputs[1], Input::Snapshot { files, .. } if files == &[obc_data::fetch::basemap_jar()]));
    assert!(basemap.options["attribution"].as_str().unwrap().contains("Natural Earth"));

    let store = store(&temp, &["2026-10-01"]);
    let result = Planner.steps(&root(), &inputs("no-countries", &[]), &regions(), &store);
    assert!(matches!(result, Err(Unplanned::Invalid(reason)) if reason.contains("no country")));
    // A newer index names the country of the area.
    let index = serde_json::json!({"type":"FeatureCollection", "features":[{"type":"Feature",
        "properties":{"id":"test","name":"Test","parent":null,"iso3166-1:alpha2":["DE"],
            "urls":{"pbf":"https://download.geofabrik.de/europe/test-latest.osm.pbf"}},
        "geometry":{"type":"Polygon","coordinates":[[[7.79,47.99],[7.82,47.99],[7.82,48.02],[7.79,48.02],[7.79,47.99]]]}}]});
    fetched(&store, crate::device::catalog::INDEX, "2", &[], &[("index-v1.json".into(), index.to_string())]);
    let steps = Planner.steps(&root(), &inputs("no-countries", &[]), &regions(), &store).unwrap().steps;
    let dump = steps.iter().find(|step| step.name == "planner/search/dump").unwrap();
    assert_eq!(dump.options["country"], json!("de"));
    let steps = Planner.steps(&root(), &inputs("no-time-zone", &[]), &regions(), &store).unwrap().steps;
    let pois = steps.iter().find(|step| step.name == "planner/search/pois").unwrap();
    assert_eq!(pois.options["time_zone"], "UTC");
}

#[test]
fn road_updates_follow_navigation_while_scenery_can_catch_up_independently() {
    use obc_data::engine::state::{state, Verdict};
    let temp = temp("release-roads");
    let store = store(&temp, &["2026-10-01"]);
    let inputs = resolved(
        inputs(AREA, &["trailview-features", "trailview-ground", "trailview-rules", "trailview-colour"]),
        &regions(),
        &store,
    );
    let steps = Planner.steps_with_tool(&root(), &inputs, &regions(), &store, Ok(())).unwrap().steps;
    let mut served: std::collections::BTreeMap<_, _> =
        steps.iter().map(|s| (s.name.clone(), crate::device::tests::declared(s, s.layer.format))).collect();
    let empty = Store::at(temp.0.join("empty"));
    let rules = Planner.refreshes();
    let check = |states: &[obc_data::engine::state::LayerState], name: &str, expected, refresh: Option<&str>| {
        let layer = states.iter().find(|s| s.layer == name).unwrap();
        assert_eq!((layer.state, layer.refresh.as_deref()), (expected, refresh), "{name}: {:?}", layer.text);
    };
    let mut previous = served.clone();
    for output in previous.values_mut() {
        if let Some(read) = output.snapshots.get_mut(EXTRACTS) {
            read.version = "2026-09-01".into();
        }
    }
    let roads = state(&empty, &steps, &previous, rules).unwrap();
    let release = previous.iter().map(|(name, output)| (name.as_str(), output)).collect();
    let update = obc_data::engine::changes::update(&empty, &steps, &release, &[], rules).unwrap();
    assert_eq!(update.plan.work.iter().filter(|b| b.step == "planner/osm/bounds").count(), 1);
    for step in &steps {
        if rules.iter().any(|rule| rule.layers.contains(&step.layer.name)) {
            assert!(update.kept.contains_key(&step.name), "roads alone should keep {}", step.name);
        }
    }
    for name in ["planner/basemap", "planner/routing", "planner/search", "planner/places", "planner/index"] {
        check(&roads, name, Verdict::Stale, None);
    }
    check(&roads, "planner/terrain", Verdict::Ok, Some("terrain"));
    for name in ["planner/trailview-features", "planner/trailview-ground"] {
        check(&roads, name, Verdict::Ok, Some("trailview"));
    }

    // The release now has new roads, but its retained outputs still record the older input.
    for rule in rules {
        for output in served.values_mut().filter(|o| rule.layers.contains(&o.layer.as_str())) {
            for input in output.inputs.iter_mut().filter(|i| i.name == rule.input) {
                input.digest = "a".repeat(64);
            }
        }
    }
    assert!(state(&empty, &steps, &served, rules).unwrap().iter().all(|l| l.state == Verdict::Ok));
    let terrain: Vec<_> = rules.iter().copied().filter(|r| r.name == "terrain").collect();
    let refresh = state(&empty, &steps, &served, &terrain).unwrap();
    check(&refresh, "planner/terrain", Verdict::Ok, Some("terrain"));
    check(&refresh, "planner/routing", Verdict::Ok, None);
    check(&refresh, "planner/trailview-features", Verdict::Stale, None);
    check(&refresh, "planner/trailview-ground", Verdict::Stale, None);
}

#[test]
fn each_step_belongs_to_the_layer_of_its_producer() {
    let temp = temp("planner-layers");
    let store = store(&temp, &["2026-10-01"]);
    let inputs = resolved(inputs(AREA, &OPTIONAL), &regions(), &store);
    crate::device::tests::with_model_areas(&store);
    let mut steps = Planner.steps(&root(), &inputs, &regions(), &store).unwrap().steps;
    let routing = steps.iter().find(|step| step.name == "planner/routing").unwrap();
    assert!(routing.inputs.iter().any(|i| matches!(i, Input::Step { name, .. } if name == "planner/osm/bounds")));
    assert!(routing.inputs.iter().any(|i| matches!(i, Input::Snapshot { source, .. } if source == GLO30)));
    steps.extend(Device.steps_with_tool(&root(), &inputs, &regions(), &store, Ok(())).unwrap().steps);
    let layer = |name: &str| {
        let parts: Vec<&str> = name.split('/').collect();
        match parts[..] {
            ["planner", "source" | "osm", ..] | ["device", "osm"] => "osm",
            ["device", "reference" | "terrain", _] => "device/terrain",
            ["device", "map", _] => "device/map",
            ["device", "landmark-content" | "peak-content", ..] | ["device", "landmarks" | "peaks", _] => {
                "device/landmarks"
            }
            ["device", "catalog"] => "device/catalog",
            ["planner", "basemap" | "assets", ..] => "planner/basemap",
            ["planner", "relief", ..] => "planner/relief",
            ["planner", "terrain", ..] => "planner/terrain",
            ["planner", "routing-source"] => "planner/routing-source",
            ["planner", "routing-roads"] => "planner/routing-roads",
            ["planner", "routing-costs"] => "planner/routing-costs",
            ["planner", "routing-ways"] => "planner/routing-ways",
            ["planner", "ways", ..] => "planner/ways",
            ["planner", "routing" | "overlays", ..] => "planner/routing",
            ["planner", "route-facts", ..] => "planner/route-facts",
            ["planner", "search" | "model", ..] => "planner/search",
            ["planner", "places", ..] => "planner/places",
            ["planner", "climate", ..] => "planner/climate",
            ["planner", "snow", ..] => "planner/snow",
            ["planner", "trailview-features" | "trailview-stamps", ..] => "planner/trailview-features",
            ["planner", "trailview-rules", ..] => "planner/trailview-rules",
            ["planner", "trailview-material" | "trailview-lithology" | "trailview-region" | "trailview-ground", ..] => {
                "planner/trailview-ground"
            }
            ["planner", "trailview-colour", ..] => "planner/trailview-colour",
            ["planner", "fonts" | "offline" | "index" | "catalog", ..] => "planner/index",
            _ => panic!("{name} has no layer"),
        }
    };
    for step in &steps {
        assert_eq!(step.layer.name, layer(&step.name), "{}", step.name);
    }
    let named: BTreeSet<&str> = steps.iter().map(|step| step.layer.name).collect();
    assert_eq!(
        named.len(),
        24,
        "nineteen operator layers, the OSM of the region and the work layers of the routing: {named:?}"
    );

    // A target holds only client files: a step reads only those of a step of another layer that
    // a program reads, so another machine can bake it without baking that step again. A read of
    // an internal layer is exempt: a machine without it makes it from its sources, as the map
    // leaves split `device/osm` again. A read of the own layer is exempt: a new version of the
    // layer bakes both steps. The reads below bake their step again on such a machine: the
    // basemap grid holds the basemap whose roads the overlays follow in another form, and a new
    // OSM bakes both; the POI database is large, and its grid holds it in another form; the
    // landmark and peak content is compiled again from the `wiki` shards, which the target
    // holds; the TrailView ruleset step reads only the repository; the routing grid holds the
    // catalog cells of the route facts in another form, and the snow grid the snow archive of
    // the route facts; the landmark links come out of the ingest of the map of the leaf, and a
    // new OSM bakes that map and its landmarks together, so only new landmark content alone
    // bakes the map again.
    let mut unheld = Vec::new();
    for step in &steps {
        for input in &step.inputs {
            let Input::Step { name, files } = input else { continue };
            let read = steps.iter().find(|other| &other.name == name).unwrap();
            if read.layer.readers.is_empty() || read.layer.name == step.layer.name {
                continue;
            }
            let paths = if files.is_empty() { &read.outputs } else { files };
            if !paths.iter().all(|path| read.client.includes(path)) {
                unheld.push((step.name.as_str(), name.as_str()));
            }
        }
    }
    let exempt = [
        ("planner/overlays", "planner/basemap"),
        ("planner/search/pois", "device/landmark-content"),
        ("planner/search/pois", "device/peak-content"),
        ("planner/places", "planner/search/pois"),
        ("planner/trailview-material", "planner/trailview-rules"),
        ("planner/trailview-lithology", "planner/trailview-rules"),
        ("planner/trailview-region", "planner/trailview-rules"),
        ("planner/route-facts", "planner/routing"),
        ("planner/route-facts", "planner/snow"),
        // Relief reads the local terrain blocks before their lossless repack.
        ("planner/relief/packs/whole", "planner/terrain"),
        ("device/landmarks/0037-0032", "device/map/0037-0032"),
    ];
    assert_eq!(unheld, exempt, "a step reads files of another layer that no client reads");
}

#[test]
fn a_grid_step_whose_named_files_did_not_change_keeps_its_folder() {
    let file = |path: &str, bytes: &str| LayerFile { path: path.into(), size: 1, sha256: bytes.repeat(64) };
    let release = |roads: &str| {
        let outputs = [
            ("planner/index", vec![file("release.json", roads)]),
            (
                "planner/basemap/grid",
                ["index.json", "objects/a", "named/maps/basemap.json"].map(|path| file(path, roads)).into(),
            ),
            (
                "planner/terrain/grid",
                ["index.json", "objects/b", "named/maps/terrain.json"].map(|path| file(path, "t")).into(),
            ),
            // A part of the terrain is no grid of the release, and a search grid names no file.
            ("planner/terrain/packs/overview", vec![file("named/maps/terrain.json", roads)]),
            ("planner/search/pois/grid", vec![file("index.json", roads)]),
        ];
        catalog::folders(outputs.iter().map(|(step, files)| (*step, files.as_slice()))).unwrap()
    };
    let (monday, tuesday) = (release("a"), release("b"));
    let steps = ["planner/basemap/grid", "planner/index", "planner/terrain/grid"];
    assert_eq!(monday.keys().collect::<Vec<_>>(), steps);
    assert_eq!(
        monday["planner/basemap/grid"],
        [("maps/basemap.json".to_string(), file("named/maps/basemap.json", "a"))]
    );
    let changed = |step: &str| catalog::digest(&monday[step]) != catalog::digest(&tuesday[step]);
    assert_eq!(steps.map(changed), [true, true, false], "new road data moves the basemap and the planner release");
}

#[test]
fn each_step_of_a_packing_tool_has_the_packing_in_its_key() {
    let temp = temp("planner-packing");
    let store = store(&temp, &["2026-10-01"]);
    let inputs = resolved(inputs(AREA, &OPTIONAL), &regions(), &store);
    crate::device::tests::with_model_areas(&store);
    let steps = Planner.steps(&root(), &inputs, &regions(), &store).unwrap().steps;
    let tools = ["tools.planner_grid_maps", "tools.planner_grid_pack", "tools.planner_relief"];
    let packs =
        |step: &&Step| matches!(&step.run, Run::Python(argv) if argv.iter().any(|arg| tools.contains(&arg.as_str())));
    let packing: Vec<_> = steps.iter().filter(packs).collect();
    let without: Vec<_> = packing.iter().filter(|step| step.options["packing"].is_null()).map(|s| &s.name).collect();
    assert!(packing.len() > 10 && without.is_empty(), "{} steps pack, without the option: {without:?}", packing.len());
}

#[test]
fn a_box_and_trailview_features_need_osmium_in_the_plan() {
    let temp = temp("planner-osmium");
    let store = store(&temp, &["2026-10-01"]);
    let plan = |region: &str, layers: &[&str]| {
        Planner.steps_with_tool(&root(), &inputs(region, layers), &regions(), &store, Err("no osmium".into()))
    };
    assert!(plan(AREA, &[]).is_ok(), "one source area needs no Osmium");
    for plan in [plan(AREA, &["trailview-features"]), plan("boxed", &[])] {
        assert!(matches!(plan, Err(Unplanned::Invalid(reason)) if reason == "no osmium"));
    }
}

/// The corners of each polygon of the GeoJSON multipolygon `polygon`: west, south, east, north.
fn corners(polygon: &serde_json::Value) -> Vec<[f64; 4]> {
    let polygons = polygon["coordinates"].as_array().unwrap();
    let ring = |polygon: &serde_json::Value| polygon[0].as_array().unwrap().clone();
    let corners = polygons.iter().map(|polygon| {
        ring(polygon).iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |[w, s, e, n], point| {
            let (lon, lat) = (point[0].as_f64().unwrap(), point[1].as_f64().unwrap());
            [w.min(lon), s.min(lat), e.max(lon), n.max(lat)]
        })
    });
    corners.collect()
}

/// A box cuts its OSM to the bounds and 15 km around them, within ±180° and ±90°.
#[test]
fn a_box_cuts_its_osm_to_the_bounds_and_a_margin() {
    let temp = temp("planner-cut");
    let store = store(&temp, &["2026-10-01"]);
    let steps = Planner.steps(&root(), &inputs("boxed", &[]), &regions(), &store).unwrap().steps;
    let cut = steps.iter().find(|step| step.name == "planner/osm/bounds").unwrap();
    assert!(matches!(cut.run, Run::Rust(function) if function.name == functions::CUT.name));
    assert_eq!(corners(&cut.options["polygon"]), [[7.586129, 47.853636, 8.023871, 48.156364]]);
    let [west, south, east, north] = around([179.95, 89.8, 180., 89.95], 15_000.);
    assert_eq!((east, north), (180., 90.));
    assert!((-180.0..179.95).contains(&west) && (-90.0..89.8).contains(&south));
}

/// A release of an area near Freiburg and one near Boulder: its terrain and its roads read the
/// GLO-30 squares near them, not the land between them.
#[test]
fn a_release_of_two_areas_far_apart_reads_only_their_ground() {
    let temp = temp("planner-far-apart");
    let store = store(&temp, &["2026-10-01"]);
    let far = [("area".to_string(), "north-america/test".to_string())];
    let poly = "test\n1\n -105.3 39.9\n -105.2 39.9\n -105.2 40.0\n -105.3 40.0\n -105.3 39.9\nEND\nEND\n";
    fetched(&store, "geofabrik-poly", "2026-10-01", &far, &[("north-america/test.poly".into(), poly.into())]);
    crate::device::tests::extracted(&store, "2026-10-01", &far, "north-america/test-2026-10-01.osm.pbf");
    // The tile list also names a square in the Atlantic, between the two.
    let squares = ["N47_00_E007", "N39_00_W106", "N45_00_W030"];
    let list: String = squares.iter().map(|square| format!("Copernicus_DSM_COG_10_{square}_00_DEM\n")).collect();
    fetched(&store, TILE_LIST, "2", &[], &[("tileList.txt".into(), list)]);
    let mut inputs = inputs("far-apart", &["route-facts"]);
    inputs.serving.insert((TILE_LIST.into(), Vec::new()), "2".into());

    let steps = Planner.steps_with_tool(&root(), &inputs, &regions(), &store, Ok(())).unwrap().steps;
    let step = |name: &str| steps.iter().find(|step| step.name == name).unwrap();
    for name in ["planner/terrain", "planner/routing-roads"] {
        let glo30 = |input: &&Input| matches!(input, Input::Snapshot { source, .. } if source == GLO30);
        let read: Vec<&str> = step(name).inputs.iter().filter(glo30).flat_map(tiles).collect();
        assert_eq!(read, ["N39_00_W106", "N47_00_E007"], "{name}");
    }
    // The basemap, the route files and the search shards of the cells near them, the release and the
    // pointer name the reach.
    let reach = step("planner/routing").options["areas"].clone();
    let readers =
        [step::FACTS, "planner/basemap", "planner/search/pois/grid", "planner/search/addresses/grid", "planner/index"];
    for name in readers {
        assert_eq!(step(name).options["areas"], reach, "{name}");
    }
    let areas: Vec<[f64; 4]> = serde_json::from_value(reach).unwrap();
    let terrain: Vec<[f64; 4]> = serde_json::from_value(step("planner/terrain").options["areas"].clone()).unwrap();
    assert_eq!(terrain, areas.iter().map(|area| terrain::zoom_10_neighbourhood(*area)).collect::<Vec<_>>());
    let (west, east): (Vec<&[f64; 4]>, Vec<&[f64; 4]>) = areas.iter().partition(|area| area[2] < -100.0);
    assert!(!west.is_empty() && east.iter().all(|area| area[0] > 6.0), "{areas:?}");
}

/// Two areas far apart: the release reads, bakes and cuts only their ground and its margin,
/// not the box between them.
#[test]
fn two_areas_far_apart_read_and_cut_only_their_ground() {
    let outline = |[w, s, e, n]: [f64; 4]| {
        Coverage::parse_poly(&format!("a\n1\n {w} {s}\n {e} {s}\n {e} {n}\n {w} {n}\n {w} {s}\nEND\nEND\n")).unwrap()
    };
    let (freiburg, boulder) = ([7.79, 47.99, 7.82, 48.02], [-105.3, 39.9, -105.2, 40.0]);
    let outlines = [outline(freiburg), outline(boulder)];
    let bounds = [-105.3, 39.9, 7.82, 48.02];
    let areas = reach(&outlines, bounds, 15_000.);
    let near = |area: &[f64; 4], [w, s, e, n]: [f64; 4]| {
        area[0] >= w - 0.7 && area[2] <= e + 0.7 && area[1] >= s - 0.5 && area[3] <= n + 0.5
    };
    assert!(areas.iter().all(|area| near(area, freiburg) || near(area, boulder)), "{areas:?}");
    assert!(areas.iter().any(|area| near(area, freiburg)) && areas.iter().any(|area| near(area, boulder)));

    // The tile list names land between the two; the release reads none of it.
    let stem = |square: &str| format!("Copernicus_DSM_COG_10_{square}_00_DEM");
    let land = ["N47_00_E007", "N48_00_E007", "N39_00_W106", "N40_00_W106", "N45_00_W050", "N46_00_E000"];
    let land: Vec<String> = land.iter().map(|square| stem(square)).collect();
    let land: HashSet<&str> = land.iter().map(String::as_str).collect();
    let [Input::Snapshot { params, .. }] = &terrain::tiles(&areas, &land, "1")[..] else { panic!("one GLO-30 input") };
    let read: Vec<&str> = params.iter().map(|(_, tile)| tile.trim_start_matches("Copernicus_DSM_COG_10_")).collect();
    assert_eq!(read, ["N39_00_W106_00_DEM", "N40_00_W106_00_DEM", "N47_00_E007_00_DEM", "N48_00_E007_00_DEM"]);

    let cut = boxes_polygon(&outlines, 15_000.).unwrap();
    let cut = corners(&cut);
    assert_eq!(cut.len(), 2, "one box around each area: {cut:?}");
    assert!(cut.iter().all(|area| near(area, freiburg) || near(area, boulder)));

    // An island across the antimeridian is two rings, one at each edge of the map.
    let poly = "a\n1\n 179.5 51\n 180 51\n 180 52\n 179.5 52\n 179.5 51\nEND\n2\n -180 51\n -179.5 51\n -179.5 52\n -180 52\n -180 51\nEND\nEND\n";
    let areas = reach(&[Coverage::parse_poly(poly).unwrap()], [-180., 51., 180., 52.], 15_000.);
    assert!(areas.iter().all(|area| area[2] <= -179.0 || area[0] >= 179.0), "{areas:?}");
}

#[test]
fn trailview_bake_uses_the_release_producers_without_the_other_products() {
    let dir = temp("trailview-bake");
    let store = store(&dir, &["2026-10-01"]);
    let mut inputs = resolved(
        inputs(AREA, &["trailview-features", "trailview-ground", "trailview-rules", "trailview-colour"]),
        &regions(),
        &store,
    );
    inputs.requests.borrow_mut().clear();
    let plain = Planner::build(&root(), &inputs, &regions(), &store, Ok(()), Goal::TrailView).unwrap();
    assert!(!inputs
        .requests
        .borrow()
        .iter()
        .any(|(s, _)| matches!(s.as_str(), "forest" | "snow" | "wiki" | "query-model" | "protomaps-basemaps")));
    assert!(!plain.steps.iter().any(|s| matches!(s.name.as_str(), "planner/snow" | "planner/trailview-canopy")));

    let forest = fixtures::prepared_manifest(
        "forest",
        crate::forest_reference::FORMAT,
        [crate::forest_reference::path((534, 355))],
    );
    fetched(
        &store,
        "forest",
        fixtures::DAY,
        &[],
        &[(obc_data::prepared::MANIFEST.into(), String::from_utf8(forest.canonical()).unwrap())],
    );
    inputs.settings.layers.extend(["trailview-canopy".into(), "snow".into()]);
    let release = Planner.steps_with_tool(&root(), &inputs, &regions(), &store, Ok(())).unwrap();
    inputs.settings.layers = vec!["canopy".into(), "snow".into()];
    let mut preview = Planner::build(&root(), &inputs, &regions(), &store, Ok(()), Goal::TrailView).unwrap();
    assert_eq!(preview.steps.len(), plain.steps.len() + 2);
    for name in ["planner/snow", "planner/trailview-canopy"] {
        assert!(preview.steps.iter().any(|s| s.name == name));
    }
    for &(name, files) in bake::PREVIEW_FILES {
        let step = preview.steps.iter().find(|step| step.name == name).unwrap();
        assert!(files.iter().all(|file| step.outputs.iter().any(|out| out == file)), "{name}");
    }
    for step in &mut preview.steps {
        let name = step.name.as_str();
        assert!(!name.starts_with("planner/routing") && !name.starts_with("planner/search"));
        assert!(!name.ends_with("/grid") || name == "planner/terrain/grid");
        let same = release.steps.iter().find(|s| s.name == name).unwrap();
        // The release publishes grids rather than their source archives.
        step.client = same.client.clone();
        assert_eq!(obc_data::engine::recipe(same), obc_data::engine::recipe(step), "{name}");
    }
    obc_data::engine::plan::plan(&store, &preview.steps).unwrap();
}
