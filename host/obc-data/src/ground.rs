//! The ground sources of TrailView, `data/trailview/ground.json`, as `specs/trailview-tiles.md`
//! defines them. `obc data` reads which source each ground layer reads, and the keys that decide
//! what a capture of a source fetches.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
use serde_json::{json, Value};

/// The keys of an entry that change what its capture fetches, besides the part of its legend.
const CAPTURE_KEYS: [&str; 4] = ["protocol", "layer", "field", "datetime"];

#[derive(Debug, Deserialize)]
pub struct Ground {
    pub material: Layer,
    pub lithology: Layer,
}

#[derive(Debug, Deserialize)]
pub struct Layer {
    pub sources: Vec<GroundSource>,
}

/// One step of a layer's chain: the id of its row in `data/sources.toml` and the other keys of its
/// entry.
#[derive(Debug, Deserialize)]
pub struct GroundSource {
    pub source: String,
    #[serde(default)]
    pub parts: BTreeMap<String, [f64; 4]>,
    #[serde(flatten)]
    pub keys: BTreeMap<String, Value>,
}

impl Ground {
    /// The ground sources of the repository at `root`.
    pub fn load(root: &Path) -> Result<Self, String> {
        let path = root.join("data/trailview/ground.json");
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Every entry, the material's first. A capture names its entry by the position in this order.
    pub fn entries(&self) -> impl Iterator<Item = &GroundSource> {
        self.material.sources.iter().chain(&self.lithology.sources)
    }

    /// The first entry of the source `id`.
    pub fn entry(&self, id: &str) -> Option<&GroundSource> {
        self.entries().find(|step| step.source == id)
    }
}

impl GroundSource {
    /// Named files whose bounds overlap the requested box, in snapshot parameter order.
    pub fn parts_in(&self, [w, s, e, n]: [f64; 4]) -> impl Iterator<Item = &String> {
        self.parts.iter().filter(move |(_, b)| w < b[2] && b[0] < e && s < b[3] && b[1] < n).map(|(part, _)| part)
    }

    /// Whether a capture fetches the source over each box: it reads a service or an archived national map.
    pub fn per_box(&self) -> bool {
        matches!(self.source.as_str(), "bare-ground-ax" | "cadastre-hr" | "mires-by" | "glc-fcs30d-by")
            || matches!(self.protocol(), Some("arcgis-features" | "asig-kml" | "bgt-features" | "archive-features"))
    }

    /// Whether its capture reads the zip of the `fetch.url` of its source in the archive.
    pub fn archived(&self) -> bool {
        self.protocol() == Some("archive-features")
    }

    fn protocol(&self) -> Option<&str> {
        self.keys.get("protocol").and_then(Value::as_str)
    }

    /// The first 12 hex digits of the SHA-256 of the keys that decide what a capture fetches. A
    /// capture request names it, so a stored capture with other keys is not read again. Of the
    /// legend, only what decides the kept features counts: a class that a tune names anew keeps
    /// every stored capture.
    pub fn capture_digest(&self) -> String {
        let mut keys: serde_json::Map<String, Value> = self
            .keys
            .iter()
            .filter(|(key, _)| CAPTURE_KEYS.contains(&key.as_str()))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        if let Some(legend) = self.keys.get("legend") {
            let classes = legend["classes"].as_array().into_iter().flatten();
            let mut natives: Vec<String> = classes.map(|class| class[0].to_string()).collect();
            natives.sort();
            natives.dedup();
            let kept = json!({"match": legend["match"], "natives": natives, "qualifier": legend["qualifier"]["word"]});
            keys.insert("legend".into(), kept);
        }
        // Nested objects keep their order where a build enables `serde_json/preserve_order`.
        let text = serde_json::to_string(&crate::engine::sorted(Value::Object(keys))).expect("JSON values serialize");
        crate::store::sha256_hex(text.as_bytes())[..12].to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_parts_include_both_sides_of_a_boundary_and_leave_gaps_empty() {
        let source: GroundSource = serde_json::from_value(json!({
            "source": "survey", "parts": {"west": [0,0,1,1], "east": [1,0,2,1], "island": [3,0,4,1]}
        }))
        .unwrap();
        let parts = |bounds| source.parts_in(bounds).map(String::as_str).collect::<Vec<_>>();
        assert_eq!(parts([0.9, 0.0, 1.1, 1.0]), ["east", "west"]);
        assert!(parts([2.0, 0.0, 3.0, 1.0]).is_empty());
    }

    #[test]
    fn the_capture_digest_follows_what_the_capture_fetches_and_not_how_the_layer_combines() {
        let entry = |json: &str| serde_json::from_str::<GroundSource>(json).unwrap().capture_digest();
        let base = entry(r#"{"source": "x", "protocol": "arcgis-features", "field": "F", "combine": "authority"}"#);
        assert_eq!(base, entry(r#"{"source": "x", "protocol": "arcgis-features", "field": "F", "combine": "refine"}"#));
        assert_ne!(
            base,
            entry(r#"{"source": "x", "protocol": "arcgis-features", "field": "G", "combine": "authority"}"#)
        );
        assert_eq!(
            entry(r#"{"source": "x", "protocol": "arcgis-features", "legend": {"match": "word", "classes": []}}"#),
            entry(r#"{"source": "x", "protocol": "arcgis-features", "legend": {"classes": [], "match": "word"}}"#),
            "the order of a legend's keys does not change the digest"
        );
        let legend = |classes: &str| {
            let legend = format!(r#"{{"match": "prefix", "classes": {classes}}}"#);
            entry(&format!(r#"{{"source": "x", "protocol": "archive-features", "legend": {legend}}}"#))
        };
        let heath = legend(r#"[["F4", "heath"], ["D1", "bog"]]"#);
        assert_eq!(heath, legend(r#"[["D1", "bog"], ["F4", "moor"]]"#), "a new name or order keeps the captured set");
        assert_ne!(heath, legend(r#"[["F4", "heath"]]"#), "a native class less captures less");
    }
}
