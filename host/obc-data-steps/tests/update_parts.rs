use std::process::Command;

/// `local` needs no device catalogue (`device = false`), but every target needs the full planner.
#[test]
fn fresh_targets_require_the_planner_before_review() {
    for (flags, missing) in [
        ("--add device", "--add map --add routing --add search"),
        ("--add map --add routing --add search --remove routing", "--add routing"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_obc-data"))
            .args(["update", "local", "--region", "freiburg", "--dry-run"])
            .args(flags.split_whitespace())
            .env("OBC_DATA_STORE", dir.path().join("store"))
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(4), "{error}");
        assert!(error.contains("Drop any `--remove` flags for the missing parts"), "{error}");
        assert!(error.contains(&format!("`{missing}`")), "{error}");
    }
}
