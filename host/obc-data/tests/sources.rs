//! The public source inventory reads its snapshot and request records from the local store.

use std::{fs, process::Command};

use obc_data::store::{FileRecord, Requested, Snapshot, Store};
use serde_json::{json, Value};

#[test]
fn the_inventory_counts_nested_prepared_and_release_versions_and_their_requests() {
    let dir = std::env::temp_dir().join(format!("obc-data-inventory-{}", std::process::id()));
    fs::create_dir_all(dir.join("data/archive")).unwrap();
    fs::write(dir.join("data/sources.toml"), include_str!("../../../data/sources.toml")).unwrap();
    fs::write(dir.join("data/targets.toml"), "").unwrap();
    let store = Store::open_at(dir.join("store")).unwrap();
    let pin = format!("2026-10-01/{}", "a".repeat(64));
    let cases = [("terrain", pin.as_str(), "file", "tile.obct"), ("hansen-gfc", "tags/v1", "tile", "50N")];
    for (id, version, param, value) in cases {
        let file = FileRecord {
            name: value.into(),
            url: format!("https://example.org/{value}"),
            sha256: "b".repeat(64),
            size: 12,
            retrieved: "2026-10-01T08:00:00Z".into(),
            archive: None,
        };
        store.put_snapshot(&Snapshot { source: id.into(), version: version.into(), files: vec![file] }).unwrap();
        let request = Requested {
            params: vec![(param.into(), value.into())],
            version: version.into(),
            files: vec![value.into()],
        };
        store.put_requested(id, &request).unwrap();
    }

    let output = Command::new(env!("CARGO_BIN_EXE_obc-data-plumbing"))
        .args(["--json", "sources"])
        .current_dir(&dir)
        .env("HOME", &dir)
        .env("OBC_DATA_STORE", store.root())
        .env_remove("OBC_DATA_ARCHIVE")
        .output()
        .unwrap();
    fs::remove_dir_all(dir).unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stdout));
    let inventory: Value = serde_json::from_slice(&output.stdout).unwrap();
    for (id, version, param, value) in cases {
        let row = inventory["sources"].as_array().unwrap().iter().find(|row| row["id"] == id).unwrap();
        assert_eq!(row["snapshots"], json!([{"version": version, "bytes": 12}]));
        assert_eq!(
            row["requests"],
            json!([{
                "params": [[param, value]], "version": version, "bytes": 12, "fetched": "2026-10-01T08:00:00Z"
            }])
        );
        assert_eq!(row["held"]["store_versions"], 1);
        assert_eq!(row["held"]["store_requests"], 1);
    }
}
