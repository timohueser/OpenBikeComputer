use super::*;
use crate::extract::tests::pbf;

#[test]
fn same_circuit_despite_rotation_reversal_or_an_extra_vertex() {
    let (a, b, c, d) = ([0, 0], [10000, 0], [10000, 10000], [0, 10000]);
    let first = Trace::new(vec![a, b, c, d, a]);
    assert!(first.same(&Trace::new(vec![c, b, [5000, 0], a, d, c])));
    assert!(!first.same(&Trace::new(vec![b, a, [0, -10000], [10000, -10000], b])));
    assert_eq!(identity(&[1, 2, 3, 4, 1]), identity(&[3, 2, 1, 4, 3]));
}

#[test]
fn rail_start_uses_a_public_platform_exit_connected_to_the_trail() -> Result<(), String> {
    let folder = crate::work::Folder::create().map_err(|e| e.to_string())?;
    let file = folder.path().join("station.osm.pbf");
    let platform = &[("railway", "platform"), ("train", "yes")][..];
    pbf(
        &file,
        &[
            (1, [8000000, 47000000], &[("railway", "station")]),
            (2, [8000100, 47000000], &[]),
            (3, [8000100, 47000100], &[]),
            (4, [8000100, 47000200], &[]),
            (5, [8000500, 47000200], &[]),
            (6, [8001000, 47000200], &[]),
        ],
        &[
            (10, &[1, 2], platform),
            (11, &[2, 3], platform),
            (12, &[5, 6], &[("railway", "platform"), ("train", "yes"), ("foot", "private")]),
            (13, &[3, 4], &[("highway", "footway")]),
            (14, &[4, 5, 6], &[("highway", "path")]),
        ],
        &[(91, &[(11, "platform")], &[("public_transport", "stop_area"), ("name", "Tal")])],
    );
    let osm = crate::osm::source(std::slice::from_ref(&file), [7.99, 46.99, 8.03, 47.02])?.osm;
    let (_, _, starts) = network::inputs(&file, &mut |_| Ok(None))?;
    let (_, starts) = Graph::build(&osm, &HashMap::from([(14, vec![92])]), starts);
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0].id, Id::Way(11));
    assert_eq!(starts[0].label, "Railway station · Tal");
    assert_eq!(starts[0].path, [3, 4]);
    Ok(())
}

#[test]
fn valley_station_needs_public_parking_and_uses_the_lower_end() -> Result<(), String> {
    let folder = crate::work::Folder::create().map_err(|e| e.to_string())?;
    let file = folder.path().join("lifts.osm.pbf");
    let lift = &[("aerialway", "gondola")][..];
    pbf(
        &file,
        &[
            (1, [8000000, 47010000], &[]),
            (2, [8000000, 47000000], &[]),
            (3, [8000100, 47000000], &[("amenity", "parking"), ("access", "yes")]),
            (4, [8010000, 47000000], &[]),
            (5, [8010000, 47010000], &[]),
            (6, [8010100, 47000000], &[("amenity", "parking")]),
        ],
        &[(10, &[1, 2], lift), (11, &[4, 5], lift)],
        &[],
    );
    let (_, _, starts) = network::inputs(&file, &mut |p| Ok(Some(p[1] as f64)))?;
    let by_access = |kind| starts.iter().filter(|s| s.access == kind).map(|s| s.path[0]).collect::<Vec<_>>();
    assert_eq!(by_access(Access::Lift), [1, 5]);
    assert_eq!(by_access(Access::Valley), [2]);
    Ok(())
}

#[test]
fn marked_circuit_with_public_approach_and_a_summit_spur_replays_in_the_planner() -> Result<(), String> {
    let folder = crate::work::Folder::create().map_err(|e| e.to_string())?;
    let file = folder.path().join("walk.osm.pbf");
    let start = [8000000, 47000000];
    let peak = [8016000, 47012000];
    let trail = &[("highway", "path"), ("surface", "ground"), ("sac_scale", "mountain_hiking")][..];
    let marked = &[
        ("type", "route"),
        ("route", "hiking"),
        ("network", "lwn"),
        ("network:type", "node_network"),
        ("name", "Trailhead - Pass"),
        ("operator", "Schwarzwaldverein"),
        ("osmc:symbol", "yellow:white:yellow_diamond"),
    ][..];
    assert!(selected(&Tags::from_pairs(marked.iter().copied())).is_none());
    pbf(
        &file,
        &[
            (1, start, &[("amenity", "parking"), ("fee", "yes"), ("access", "yes")]),
            (2, [8000700, 47000000], &[]),
            (3, [8016000, 47000000], &[]),
            (4, [8016000, 47010000], &[]),
            (5, [8000700, 47010000], &[]),
            (6, peak, &[("natural", "peak"), ("name", "Test summit")]),
            (7, [8000700, 47000100], &[("amenity", "parking"), ("access", "private")]),
            (8, [8000700, 46999990], &[("highway", "bus_stop")]),
        ],
        &[
            (10, &[1, 2], trail),
            (11, &[2, 3, 4], trail),
            (12, &[4, 5, 2], trail),
            (13, &[4, 6], trail),
            (14, &[7, 2], trail),
            (15, &[8, 2], &[("highway", "path"), ("access", "private")]),
        ],
        &[(91, &[(11, ""), (13, "")], marked), (92, &[(12, "")], marked)],
    );
    let height = |p: P| Ok(Some((p[1] - 47000000) as f64 / 20.));
    let heights = || -> crate::terrain::Height<'_> { Box::new(|p| height([p.lon, p.lat])) };
    let bounds = [7.99, 46.99, 8.03, 47.02];
    let graph = crate::osm::import(std::slice::from_ref(&file), bounds, &[4, 16], Some(&heights))?;
    let profiles: Vec<_> = Profile::presets().into_iter().filter(|p| p.name.starts_with("hiking")).collect();
    let region = crate::cells::memory(&graph, &profiles, bounds)?;
    let build = || candidates(&graph.osm, &file, None, height);
    let walks = build()?;
    assert_eq!(walks.walks.len(), 1);
    let mut records = vec![];
    let mut report = Report::default();
    select(&region, walks, &mut records, &mut report)?;
    assert_eq!(records.len(), 1, "{}", report.generated);
    let r = &records[0];
    assert_eq!(r["made"]["relations"], json!([91, 92]));
    assert_eq!(r["made"]["start"], "Paid parking");
    assert_eq!(r["made"]["access"], "n1");
    assert_eq!(r["made"]["graded"], 100);
    assert_eq!(r["loop"], true);
    let line = decode(&r["line_udeg"]);
    assert_eq!(line[0], start);
    assert_eq!(line.last(), Some(&start));
    let via: Vec<usize> = serde_json::from_value(r["via"].clone()).unwrap();
    let turns: Vec<usize> = serde_json::from_value(r["turnarounds"].clone()).unwrap();
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0], 0);
    assert_eq!(line[turns[1]], peak);
    let tip = via.iter().position(|&i| i == turns[1]).unwrap() + 1;
    let points: Vec<_> = std::iter::once(start).chain(via.iter().map(|&i| line[i])).chain([start]).collect();
    let route =
        Router::new(region.fork()).route(&shape::request("hiking", &points, vec![tip]), &Control::default()).unwrap();
    assert_eq!(route.totals().distance_m, r["length_m"].as_u64().unwrap());
    assert!(shape::vertices(&route).contains(&peak));
    let original = json!({"id":-1000000000100i64,"kind":"foot","line_udeg":r["line_udeg"]});
    let mut official = vec![original.clone()];
    select(&region, build()?, &mut official, &mut report)?;
    assert_eq!(official, vec![original]);
    assert_eq!(report.generated["existing"], 1);
    assert!(candidates(&graph.osm, &file, None, |_| Ok(Some(0.)))?.walks.is_empty());
    Ok(())
}
