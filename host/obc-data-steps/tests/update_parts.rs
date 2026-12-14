use std::process::Command;

fn choices(flags: &[&str]) -> serde_json::Value {
    sources(&["--box", "7.79,47.99,7.82,48.02"], flags)
}

fn sources(area: &[&str], flags: &[&str]) -> serde_json::Value {
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_obc-data"))
        .args(["--json", "sources"])
        .args(area)
        .args(flags)
        .env("OBC_DATA_STORE", dir.path().join("store"))
        .env_remove("OBC_DATA_ARCHIVE")
        .output()
        .unwrap();
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn local_starts_with_the_planner_and_only_expands_trailview_on_request() {
    let country = sources(&["--region", "europe"], &[]);
    assert_eq!(country["prerequisite"], "geofabrik-index");
    assert_eq!(country["can_get"], serde_json::json!(["geofabrik-index"]));
    let empty = choices(&[]);
    let form = &empty["choices"];
    assert_eq!(form["included"], serde_json::json!(["map", "routing", "search"]), "{empty}");
    assert_eq!(form["preview"], true);
    let find = |form: &serde_json::Value, id: &str| {
        form["additions"].as_array().unwrap().iter().find(|a| a["name"] == id).unwrap().clone()
    };
    assert_eq!(find(form, "trailview")["missing"], "colour");
    let partial = choices(&["--add", "trailview-features", "--add", "route-facts"]);
    let tv = find(&partial["choices"], "trailview");
    assert_eq!(tv["partial"], true);
    assert_eq!(tv["selected"], serde_json::json!(["trailview-features"]));
    let full = choices(&["--add", "device", "--add", "trailview", "--add", "trailview-canopy"]);
    let form = &full["choices"];
    assert_eq!(form["preview"], false);
    let tv = find(form, "trailview");
    assert_eq!(tv["selected"].as_array().unwrap().len(), 4);
    assert!(tv["remove_blocked"].is_string());
    assert_eq!(find(form, "trailview-canopy")["missing"], "forest");
}

#[test]
fn tune_can_request_exact_parts_and_cannot_remove_the_core() {
    let tune = choices(&[
        "--remove",
        "device",
        "--remove",
        "climate",
        "--remove",
        "route-facts",
        "--remove",
        "route-sources",
        "--add",
        "map",
        "--add",
        "routing",
        "--add",
        "search",
        "--add",
        "trailview-rules",
        "--add",
        "trailview-ground",
        "--add",
        "trailview-features",
        "--add",
        "trailview-colour",
        "--add",
        "trailview-canopy",
    ]);
    assert_eq!(tune["choices"]["preview"], true);
    for flags in [["--remove", "routing"], ["--add", "trailview-canopy"]] {
        assert!(choices(&flags).to_string().contains("usage"));
    }
}
