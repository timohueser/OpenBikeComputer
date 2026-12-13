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
fn marked_circuit_with_public_approach_and_a_summit_spur_replays_in_the_planner() -> Result<(), String> {
    let folder = crate::work::Folder::create().map_err(|e| e.to_string())?;
    let file = folder.path().join("walk.osm.pbf");
    let start = [8000000, 47000000];
    let peak = [8016000, 47012000];
    let trail = &[("highway", "path"), ("surface", "ground"), ("sac_scale", "mountain_hiking")][..];
    let marked =
        &[("type", "route"), ("route", "hiking"), ("network", "lwn"), ("osmc:symbol", "red:white:red_bar")][..];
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
