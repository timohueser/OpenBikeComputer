//! `data/sources.toml`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// What a source is to the steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// An input that steps read.
    Data,
    /// A file that ships to users as it is.
    Asset,
    /// Code that steps run; nothing of it ships.
    Tool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum FetchKind {
    Http,
    Geofabrik,
    Glo30,
    Dtm,
    Capture,
    Github,
    /// A person orders or downloads the files.
    ByHand,
    /// A person installs it, or another source's build brings it.
    Installed,
    /// `obc data source prepare` makes its versions in the archive.
    Prepared,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fetch {
    pub kind: FetchKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The most programs of a prepare that ask the source at the same time, 4 when it is not set:
    /// what its provider allows, or fewer for a service that answers slower under many requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_once: Option<std::num::NonZeroU32>,
}

/// How upstream names a version, and so what a version of the source looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum VersionScheme {
    /// `YYYY-MM-DD`: the only scheme that gives a version an age.
    Date,
    Release,
    Commit,
    /// The SHA-256 of the file.
    Digest,
}

impl VersionScheme {
    /// Whether a version of the scheme is newer than another by its name: a date or a release. A
    /// commit and a digest have no order.
    pub fn ordered(self) -> bool {
        matches!(self, VersionScheme::Date | VersionScheme::Release)
    }
}

/// The order of two versions by their parts: a run of digits by its number, any other run as
/// text. So `v1.9` comes before `v1.11`, and a date is in the order of its days.
pub fn compare_versions(a: &str, b: &str) -> std::cmp::Ordering {
    fn parts(text: &str) -> Vec<&str> {
        let mut parts = Vec::new();
        let mut start = 0;
        for (at, char) in text.char_indices().skip(1) {
            let before = text[..at].chars().next_back().expect("a char before `at`");
            if before.is_ascii_digit() != char.is_ascii_digit() {
                parts.push(&text[start..at]);
                start = at;
            }
        }
        parts.push(&text[start..]);
        parts
    }
    fn number(part: &str) -> Option<&str> {
        part.bytes().all(|byte| byte.is_ascii_digit()).then(|| part.trim_start_matches('0'))
    }
    for (x, y) in parts(a).into_iter().zip(parts(b)) {
        let order = match (number(x), number(y)) {
            (Some(x), Some(y)) => x.len().cmp(&y.len()).then_with(|| x.cmp(y)),
            _ => x.cmp(y),
        };
        if order.is_ne() {
            return order;
        }
    }
    // Equal numbers with other zeros, such as `v1.0` and `v1.00`, still have one order.
    parts(a).len().cmp(&parts(b).len()).then_with(|| a.cmp(b))
}

/// Where the copy of a source that a bake reads stays, so that no outage stops a bake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Keep {
    /// The archive (`OBC_DATA_ARCHIVE`) holds the whole dataset: a fetch reads it there first.
    Archive,
    /// The store keeps what each fetch took.
    Store,
    /// We keep what we make: the archive keeps a prepared source and a source that only a prepare
    /// reads, and R2 keeps our own asset.
    Prepared,
}

/// What a fetch needs before upstream answers: environment variables, or a file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Credential {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub env: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Where a person gets the credential.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub register: Option<String>,
    /// What to copy there, in one line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

impl Credential {
    /// Whether this machine has it: every variable set and not empty, and the file present.
    pub fn present(&self) -> bool {
        self.env.iter().all(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()))
            && self.file.as_deref().is_none_or(|file| expand_home(file).is_file())
    }

    pub fn describe(&self) -> String {
        self.env.iter().cloned().chain(self.file.clone()).collect::<Vec<_>>().join(" and ")
    }
}

/// `path` with a leading `~/` replaced by the home directory.
pub(crate) fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => Path::new(&home).join(rest),
        _ => PathBuf::from(path),
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub id: String,
    pub kind: Kind,
    /// The heading under which the operator page lists a source that is not prepared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// What reads the source: the products `device` and `planner`, or the `search` and `trailview`
    /// layers of `planner`. `tools/check_data_sources.py` checks the names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub used_by: Vec<String>,
    /// What `used_by` reads the source for, in one line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#use: Option<String>,
    /// An SPDX id or `LicenseRef-…`. Unset blocks a data source or an asset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub licence_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub obligations: Option<String>,
    pub fetch: Fetch,
    /// The box outside which the source has no data: west, south, east and north in degrees.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extent: Option<[f64; 4]>,
    /// The Geofabrik areas (`geofabrik-poly`) whose polygons hold the data inside `extent`. None
    /// means all of `extent`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<String>,
    /// Hosts the fetch reaches besides the host of `fetch.url`. `*.example.org` is any subdomain.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
    pub version: VersionScheme,
    /// The version that a step list reads while no serving release reads the source. Without it,
    /// the first fetch takes the newest version upstream.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    pub keep: Keep,
    pub redistribute: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credential: Option<Credential>,
    /// A prepared source of article text publishes the text in its versions, unless this is
    /// `false`: then the text stays on the machine that prepares.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publish_text: Option<bool>,
}

/// The Wikimedia sources that only the producer of `wiki` reads, on the machine that prepares.
pub const WIKI_INPUTS: [&str; 3] = ["wikidata", "wikipedia", "commons"];

impl Source {
    /// Whether it needs a credential that this machine lacks.
    pub fn credential_missing(&self) -> bool {
        self.credential.as_ref().is_some_and(|credential| !credential.present())
    }

    /// Whether the source can have data in `[west, south, east, north]`: it has an `extent`, and
    /// the two boxes overlap. Boxes that only touch do not: their overlap has no area.
    pub fn meets(&self, [west, south, east, north]: [f64; 4]) -> bool {
        self.extent.is_some_and(|[w, s, e, n]| west < e && w < east && south < n && s < north)
    }

    fn validate(&self) -> Result<(), String> {
        let fail = |why: &str| Err(format!("source `{}`: {why}", self.id));
        let prepared = self.fetch.kind == FetchKind::Prepared;
        if !crate::is_kebab(&self.id) {
            return fail("the id is not lowercase kebab-case");
        }
        if prepared && (!self.redistribute || self.version != VersionScheme::Date) {
            return fail("a prepared source has `redistribute = true` and `version = \"date\"`");
        }
        if prepared && self.keep != Keep::Prepared {
            return fail("a prepared source has `keep = \"prepared\"`");
        }
        if self.publish_text.is_some() && !prepared {
            return fail("only a prepared source has `publish_text`");
        }
        if let Some(licence) = &self.licence {
            if !is_licence_expression(licence) {
                return fail("`licence` is an SPDX expression: ids or `LicenseRef-…` with AND, OR, WITH and ( )");
            }
        }
        match (&self.fetch.url, self.fetch.kind) {
            (None, FetchKind::Installed | FetchKind::Prepared) => {}
            (Some(_), FetchKind::Installed | FetchKind::Prepared) => {
                return fail("an `installed` or `prepared` fetch has no `url`")
            }
            (None, _) => return fail("`fetch.url` is missing"),
            (Some(url), _) if !url.starts_with("https://") => return fail("`fetch.url` is not https"),
            _ => {}
        }
        let host = |h: &str| {
            !h.is_empty() && h.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || ".-".contains(c))
        };
        if let Some(bad) = self.hosts.iter().find(|h| !host(h.strip_prefix("*.").unwrap_or(h))) {
            return fail(&format!("`{bad}` in `hosts` is not a host name"));
        }
        if let Some([west, south, east, north]) = self.extent {
            let (lon, lat) = (-180.0..=180.0, -90.0..=90.0);
            let inside = lon.contains(&west) && lon.contains(&east) && lat.contains(&south) && lat.contains(&north);
            if !(inside && west < east && south < north) {
                return fail("`extent` is [west, south, east, north] in degrees, west < east, south < north");
            }
        }
        if let Some(start) = &self.start {
            crate::fetch::check_version(self, start)?;
        }
        if !self.areas.is_empty() && self.extent.is_none() {
            return fail("`areas` narrow an `extent`");
        }
        if let Some(credential) = &self.credential {
            if credential.env.is_empty() == credential.file.is_none() {
                return fail("a credential is `env` or `file`");
            }
            if !crate::credentials::known(credential) {
                return fail(&format!("`credential.file` is one of {}", crate::credentials::files()));
            }
            if credential.register.as_ref().is_some_and(|url| !url.starts_with("https://")) {
                return fail("`credential.register` is not https");
            }
        }
        Ok(())
    }
}

/// The SPDX expression grammar: `id [WITH id]`, `( expr )`, joined by `AND` or `OR`.
fn is_licence_expression(text: &str) -> bool {
    let spaced = text.replace('(', " ( ").replace(')', " ) ");
    let tokens: Vec<&str> = spaced.split_whitespace().collect();
    let mut at = 0;
    expression(&tokens, &mut at) && at == tokens.len()
}

fn expression(tokens: &[&str], at: &mut usize) -> bool {
    loop {
        if !term(tokens, at) {
            return false;
        }
        match tokens.get(*at) {
            Some(&("AND" | "OR")) => *at += 1,
            _ => return true,
        }
    }
}

fn term(tokens: &[&str], at: &mut usize) -> bool {
    let id = |token: Option<&&str>| {
        token.is_some_and(|t| {
            !["AND", "OR", "WITH", "(", ")"].contains(t)
                && t.chars().all(|c| c.is_ascii_alphanumeric() || "-.+".contains(c))
        })
    };
    if tokens.get(*at) == Some(&"(") {
        *at += 1;
        let inner = expression(tokens, at) && tokens.get(*at) == Some(&")");
        *at += 1;
        return inner;
    }
    if !id(tokens.get(*at)) {
        return false;
    }
    *at += 1;
    if tokens.get(*at) == Some(&"WITH") {
        *at += 1;
        if !id(tokens.get(*at)) {
            return false;
        }
        *at += 1;
    }
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SourcesFile {
    source: Vec<Source>,
}

/// Parse and validate `data/sources.toml`.
pub fn parse_sources(text: &str) -> Result<Vec<Source>, String> {
    let file: SourcesFile = toml::from_str(text).map_err(|e| format!("data/sources.toml: {e}"))?;
    let mut seen = BTreeSet::new();
    for source in &file.source {
        source.validate()?;
        if !seen.insert(source.id.as_str()) {
            return Err(format!("source `{}` is listed twice", source.id));
        }
    }
    Ok(file.source)
}

/// The sources of the repository at `root`.
pub struct Registry {
    pub sources: Vec<Source>,
}

impl Registry {
    pub fn load(root: &Path) -> Result<Self, String> {
        let read = |path: &Path| std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()));
        Ok(Self { sources: parse_sources(&read(&root.join("data/sources.toml"))?)? })
    }
}

/// A source of the `data/sources.toml` that this build embeds. A product that carries a credit
/// takes it here, so the text has one home. Ids are constants in code: an unknown id panics.
pub fn embedded(id: &str) -> &'static Source {
    all().iter().find(|s| s.id == id).unwrap_or_else(|| panic!("no source `{id}` in data/sources.toml"))
}

/// Every source of the `data/sources.toml` that this build embeds.
pub fn all() -> &'static [Source] {
    static SOURCES: LazyLock<Vec<Source>> = LazyLock::new(|| {
        parse_sources(include_str!("../../../data/sources.toml")).expect("data/sources.toml is valid")
    });
    &SOURCES
}

/// The credit of an embedded source, as the product must show it.
pub fn attribution(id: &str) -> &'static str {
    embedded(id).attribution.as_deref().unwrap_or_else(|| panic!("source `{id}` has no attribution"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OSM: &str = r#"
        [[source]]
        id = "osm"
        kind = "data"
        licence = "ODbL-1.0"
        fetch = { kind = "http", url = "https://planet.openstreetmap.org/pbf/planet-{yymmdd}.osm.pbf" }
        version = "date"
        keep = "store"
        redistribute = true
    "#;

    fn osm() -> Source {
        parse_sources(OSM).unwrap().remove(0)
    }

    #[test]
    fn an_unknown_field_is_rejected() {
        let err = parse_sources(&format!("{OSM}licence_text = \"x\"\n")).unwrap_err();
        assert!(err.contains("licence_text"), "{err}");
    }

    #[test]
    fn at_once_is_one_or_more() {
        let osm = "planet-{yymmdd}.osm.pbf\" }";
        let limited = |n: &str| OSM.replace(osm, &format!("planet-{{yymmdd}}.osm.pbf\", at_once = {n} }}"));
        parse_sources(&limited("2")).unwrap();
        assert!(parse_sources(&limited("0")).is_err());
    }

    #[test]
    fn a_prepared_source_gives_its_bytes_to_others() {
        let url = "fetch = { kind = \"http\", url = \"https://planet.openstreetmap.org/pbf/planet-{yymmdd}.osm.pbf\" }";
        let stored = OSM.replace("id = \"osm\"", "id = \"terrain\"").replace(url, "fetch = { kind = \"prepared\" }");
        assert!(parse_sources(&stored).unwrap_err().contains("`keep = \"prepared\"`"));
        let prepared = stored.replace("keep = \"store\"", "keep = \"prepared\"");
        parse_sources(&prepared).unwrap();
        assert!(parse_sources(&OSM.replace("id = \"osm\"", "id = \"osm/x\"")).unwrap_err().contains("kebab-case"));
        let private = prepared.replace("redistribute = true", "redistribute = false");
        assert!(parse_sources(&private).unwrap_err().contains("`redistribute = true`"));
    }

    #[test]
    fn a_version_is_newer_by_the_numbers_of_its_parts() {
        use std::cmp::Ordering::Less;
        let pairs = [
            ("v1.9", "v1.11"),
            ("5.3.2", "5.10.0"),
            ("2026-09-30", "2026-10-01"),
            ("1", "1.1"),
            ("v1.0", "v1.00"),
            ("01", "1"),
        ];
        for (older, newer) in pairs {
            assert_eq!(compare_versions(older, newer), Less, "{older} < {newer}");
            assert_eq!(compare_versions(newer, older), Less.reverse(), "{newer} > {older}");
        }
    }

    #[test]
    fn a_licence_is_an_spdx_expression() {
        for good in [
            "MIT",
            "OFL-1.1 AND MIT",
            "(MIT OR Apache-2.0) AND LicenseRef-x",
            "GPL-2.0-only WITH Classpath-exception-2.0",
        ] {
            assert!(is_licence_expression(good), "{good}");
        }
        for bad in ["", "Open data", "MIT AND", "(MIT", "MIT)", "MIT WITH", "AND MIT", "MIT OR OR GPL-3.0-only"] {
            assert!(!is_licence_expression(bad), "{bad}");
        }
    }

    #[test]
    fn a_source_meets_a_box_that_overlaps_its_extent() {
        let source = embedded("hr-wsi");
        assert!(source.meets([7.5, 47.5, 10.5, 49.8]));
        assert!(source.meets([40.0, 20.0, 50.0, 30.0]), "a box that overlaps a corner");
        assert!(!source.meets([-110.0, 37.0, -104.0, 41.0]));
        assert!(!source.meets([46.0, 40.0, 50.0, 42.0]), "a box that only touches the edge");
        assert!(!osm().meets([7.5, 47.5, 10.5, 49.8]), "a source without an extent meets no box");
    }

    #[test]
    fn the_checked_in_registry_loads() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let registry = Registry::load(&root).unwrap();
        assert!(registry.sources.iter().any(|s| s.id == "osm-planet"));
        assert_eq!(embedded("osm-planet"), registry.sources.iter().find(|s| s.id == "osm-planet").unwrap());
    }
}
