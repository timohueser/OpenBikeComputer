use std::process::Command;

#[test]
fn fresh_targets_require_both_catalogs_before_review() {
    for (parts, missing) in
        [(&["device"][..], "--add map --add routing --add search"), (&["map", "routing", "search"][..], "--add device")]
    {
        let dir = tempfile::tempdir().unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_obc-data"))
            .args(["update", "local", "--region", "freiburg", "--dry-run"])
            .args(parts.iter().flat_map(|part| ["--add", *part]))
            .env("OBC_DATA_STORE", dir.path().join("store"))
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success());
        assert!(error.contains(&format!("`{missing}`")), "{error}");
    }
}
