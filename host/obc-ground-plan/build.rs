// Keep the shared tag groups as static slices in the feature bake and in WASM.
use std::{collections::BTreeMap, env, fmt::Write, fs, path::PathBuf};

fn main() {
    const TABLE: &str = "../../data/trailview/road-paint.json";
    println!("cargo:rerun-if-changed={TABLE}");
    let json = fs::read_to_string(TABLE).unwrap();
    let groups: BTreeMap<String, Vec<String>> = serde_json::from_str(&json).unwrap();
    let mut code = String::new();
    for (name, tags) in groups {
        writeln!(code, "pub const {}: &[&str] = &{tags:?};", name.to_ascii_uppercase()).unwrap();
    }
    fs::write(PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("paint.rs"), code).unwrap();
}
