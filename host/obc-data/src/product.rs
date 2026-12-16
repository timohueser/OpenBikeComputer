//! A product, such as the planner or the device maps: the steps that make its layers for the
//! settings of a target. The steps of a product live in the crate that makes their bytes; the
//! `obc data` binary passes each product to `cli::main`.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::engine::{snapshot_files, LayerFile, Step};
use crate::regions::Regions;
use crate::release::{Output, Release};
use crate::settings::Settings;
use crate::sources::{compare_versions, FetchKind, Source};
use crate::store::{sorted, Store};

/// Changing this input alone need not replace a served layer. A build still reads it.
#[derive(Clone, Copy)]
pub struct Refresh {
    pub name: &'static str,
    pub input: &'static str,
    pub layers: &'static [&'static str],
}

impl Refresh {
    pub(crate) fn applies(&self, step: &Step, input: &str) -> bool {
        self.input == input && self.layers.contains(&step.layer.name)
    }
}

pub fn refreshes(products: &[&dyn Product]) -> Vec<Refresh> {
    products.iter().flat_map(|p| p.refreshes()).copied().collect()
}

/// One operator choice. Individual parts remain valid exact requests for automation.
#[derive(Clone, Copy)]
pub struct Addition {
    pub name: &'static str,
    pub parts: &'static [&'static str],
    /// The required choice and a message for an invalid edit.
    pub requires: Option<(&'static str, &'static str)>,
    pub source: Option<&'static str>,
    pub model_prefix: Option<&'static str>,
}

impl Addition {
    pub const fn single(name: &'static str) -> Self {
        Self { name, parts: &[], requires: None, source: None, model_prefix: None }
    }

    pub fn members(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.parts.iter().copied().chain(self.parts.is_empty().then_some(self.name))
    }
}

pub fn parts(product: &dyn Product) -> impl Iterator<Item = &'static str> {
    product.required().iter().copied().chain(product.additions().iter().flat_map(Addition::members))
}

pub trait Product: Sync {
    fn refreshes(&self) -> &'static [Refresh] {
        &[]
    }

    /// Kebab-case. Each of its step names starts with `<name>/`.
    fn name(&self) -> &'static str;

    fn additions(&self) -> &'static [Addition] {
        &[]
    }

    /// Whether `settings` switch it on, so that it bakes.
    fn on(&self, _settings: &Settings) -> bool {
        true
    }

    /// The parts that a target needs from this product to publish its catalog. A target that needs
    /// no device catalogue ([`crate::target::needs_device`]) needs none of the product of that pointer.
    fn required(&self) -> &'static [&'static str] {
        &[]
    }

    fn missing_parts(&self, settings: &Settings) -> Vec<&'static str> {
        self.required().iter().copied().filter(|part| !settings.layers.iter().any(|name| name == part)).collect()
    }

    /// Its steps for `inputs`, with tool paths relative to `root`. A step list that reads a
    /// snapshot, such as the `.poly` of a region or the Geofabrik index, gives
    /// `Unplanned::NeedsFetch` while the store lacks it.
    fn steps(&self, root: &Path, inputs: &Inputs, regions: &Regions, store: &Store) -> Result<Steps, Unplanned>;

    /// Its steps for a read-only overview, without checks of the tools that the steps run.
    fn status_steps(&self, root: &Path, inputs: &Inputs, regions: &Regions, store: &Store) -> Result<Steps, Unplanned> {
        self.steps(root, inputs, regions, store)
    }

    /// The pointer that its clients read first: one of [`crate::release::POINTERS`].
    fn pointer(&self) -> Pointer;

    /// The sources that its step lists can read, for any region. When a listing stops before its
    /// last step, `obc data sources --region` names the others from it.
    fn reads(&self, _root: &Path) -> Vec<String> {
        Vec::new()
    }

    /// The files that its clients find by name, in folders: each path in its folder, and the client
    /// file of an output that has its bytes. A folder whose files did not change keeps its key.
    fn named(&self, _outputs: &[Output]) -> Result<Vec<Vec<(String, LayerFile)>>, String> {
        Ok(Vec::new())
    }

    /// Whether R2 should Brotli-encode the content-addressed object of this client file.
    fn brotli(&self, _layer: &str, _path: &str) -> bool {
        false
    }

    /// Check the files of `release` in the store before a target serves it. `root` locates the
    /// offline verification tools.
    fn verify(
        &self,
        _root: &Path,
        _previous: Option<&Release>,
        _release: &Release,
        _store: &Store,
    ) -> Result<(), String> {
        Ok(())
    }
}

/// A pointer key, and the client file of a step that a client reads there.
pub struct Pointer {
    pub key: &'static str,
    pub step: &'static str,
    pub path: &'static str,
}

/// Usable steps and the layers whose inputs are unavailable. A blocked layer prevents an update,
/// but does not prevent independent steps from listing.
#[derive(Default)]
pub struct Steps {
    pub steps: Vec<Step>,
    pub blocked: Vec<BlockedLayer>,
    pub notes: Vec<Note>,
}

impl Steps {
    /// Remove steps that read a blocked layer, including their dependents.
    pub fn block_dependents(&mut self) {
        while let Some((at, reason)) = self.steps.iter().enumerate().find_map(|(at, step)| {
            let input = step.reads().find_map(|name| self.blocked.iter().find(|b| b.step == name))?;
            Some((at, format!("reads the blocked step `{}`: {}", input.step, input.reason)))
        }) {
            let step = self.steps.remove(at);
            self.blocked.push(BlockedLayer::new(step.name, step.layer, reason));
        }
    }
}

impl From<Vec<Step>> for Steps {
    fn from(steps: Vec<Step>) -> Self {
        Self { steps, ..Self::default() }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BlockedLayer {
    /// The step that cannot be planned.
    pub step: String,
    /// The layer of the step.
    pub layer: String,
    pub reason: String,
}

impl BlockedLayer {
    pub fn new(step: impl Into<String>, layer: &crate::engine::Layer, reason: impl Into<String>) -> Self {
        BlockedLayer { step: step.into(), layer: layer.name.into(), reason: reason.into() }
    }
}

/// A layer that bakes without a source that it reads where the source has a version, such as a
/// prepared source that no target lists yet. It does not prevent an update.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Note {
    pub layer: String,
    /// What the layer bakes without, and the command that gives it.
    pub text: String,
}

/// Why a product gives no steps.
#[derive(Debug, PartialEq, Eq)]
pub enum Unplanned {
    /// The step list reads these snapshots. `obc data` fetches them and asks once more.
    NeedsFetch(Vec<Wanted>),
    /// The product does not suit the settings, such as a kind of region that it does not read.
    /// `obc data` reports the product as blocked and lists the others.
    Invalid(String),
    /// The store, a file or the data of a fetch failed. The command fails.
    Failed(String),
}

/// A fetch that a step list needs.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Wanted {
    pub source: String,
    /// `None` for the newest version upstream.
    pub version: Option<String>,
    pub params: Vec<(String, String)>,
}

/// A fetch: a source id with its `NAME=VALUE`s, sorted.
pub type RequestKey = (String, Vec<(String, String)>);
/// The version of each fetch.
pub type Versions = BTreeMap<RequestKey, String>;

/// What a step list reads: the settings of a target and the version of each fetch.
#[derive(Debug, Clone, Default)]
pub struct Inputs {
    pub settings: Settings,
    /// The version of each fetch that the serving release of the target read.
    pub serving: Versions,
    /// The versions that this update chose: the version of a prepared source, the version that a
    /// fetch of the newest version gave, and under `--only` the serving version.
    pub resolved: Versions,
    /// The version of each source that the update names (`--source`, and under `--only` the newest
    /// serving version) for every fetch of it that `resolved` lacks. `resolved` never holds another
    /// version of a source that `--source` names.
    pub chosen: BTreeMap<String, String>,
    /// The prepared sources without a version in the format of their producer: a step list asks for
    /// the newest, and the listing blocks the layers that read them.
    pub unprepared: BTreeSet<RequestKey>,
    /// The sources whose fetches move as a whole: a fetch of one of them without a version keeps one
    /// version for all its requests.
    pub whole: BTreeSet<String>,
    /// Every fetch that a step list asked for, also one without files in the store.
    pub requests: RefCell<BTreeSet<RequestKey>>,
    /// The fetches that failed in this listing. A product blocks only the layers that need them.
    pub fetch_failures: Vec<(Wanted, String)>,
}

impl Inputs {
    /// The inputs of a listing of `settings` for a target that serves a release that read `serving`.
    pub fn new(settings: Settings, serving: Versions, sources: &[Source]) -> Inputs {
        // A Geofabrik file of each area has a day of its own.
        let whole = sources.iter().filter(|s| s.fetch.kind != FetchKind::Geofabrik).map(|s| s.id.clone()).collect();
        Inputs { settings, serving, whole, ..Inputs::default() }
    }

    /// The fetch to run for `wanted`. A source of [`Inputs::whole`] moves as a whole: a request
    /// without a version takes the version that the first fetch of the source gave, so the requests
    /// of a source fetched over midnight keep one version.
    pub fn pinned(&self, wanted: &Wanted) -> Wanted {
        let version =
            wanted.version.clone().or_else(|| self.resolved.get(&(wanted.source.clone(), Vec::new())).cloned());
        Wanted { version, ..wanted.clone() }
    }

    /// Record the `version` that a fetch of `wanted` gave. The first of a source of
    /// [`Inputs::whole`] is the version of the source too.
    pub fn resolve(&mut self, wanted: &Wanted, version: String) {
        if self.whole.contains(&wanted.source) {
            self.resolved.entry((wanted.source.clone(), Vec::new())).or_insert_with(|| version.clone());
        }
        self.resolved.insert((wanted.source.clone(), sorted(&wanted.params)), version);
    }
}

/// The version of the fetch of `source` with `params` that a step list reads:
///
/// 1. The version that this update took for the fetch ([`Inputs::resolved`]), else the one that it
///    names for the source ([`Inputs::chosen`]).
/// 2. Otherwise, for a prepared source without a version ([`Inputs::unprepared`]), `Err(Wanted)`.
/// 3. Otherwise the version that the target serves, else the newest version in the store ([`known`]).
/// 4. Otherwise `Err(Wanted)`: the newest version upstream.
///
/// Every step list gets its versions here, and `inputs` records each fetch that it asks for.
pub fn version(
    inputs: &Inputs,
    store: &Store,
    source: &str,
    params: &[(String, String)],
) -> Result<Result<String, Wanted>, String> {
    let key = (source.to_string(), sorted(params));
    inputs.requests.borrow_mut().insert(key.clone());
    let version = match inputs.resolved.get(&key).or_else(|| inputs.chosen.get(source)) {
        Some(version) => Some(version.clone()),
        None if inputs.unprepared.contains(&key) => None,
        None => known(inputs, store, source, params)?,
    };
    Ok(version.ok_or(Wanted { source: source.into(), version: None, params: params.to_vec() }))
}

/// The serving version of the fetch, else the newest of its versions in the store; and the `start`
/// of its source, which `data/sources.toml` declares, when that is newer, by the order of the
/// source's versions. The serving version of any fetch of a source with a `start` is the newest
/// serving version of the source: one version names all its requests, such as the GLO-30 tiles of
/// every region. A fetch with params never serves one without. A `commit` or a `digest` has no
/// order: its `start`, so that a change of `data/sources.toml` moves it; else the version that
/// `obc data source refresh` took, when the target serves a version that it moved from or none;
/// else the serving version; else the one version in the store, when there is one.
fn known(inputs: &Inputs, store: &Store, source: &str, params: &[(String, String)]) -> Result<Option<String>, String> {
    let declared = crate::sources::all().iter().find(|s| s.id == source);
    let start = declared.and_then(|s| s.start.clone());
    let newest = |versions: &mut dyn Iterator<Item = String>| versions.max_by(|a, b| compare_versions(a, b));
    let serving = match inputs.serving.get(&(source.to_string(), sorted(params))) {
        Some(version) => Some(version.clone()),
        None if start.is_some() => {
            newest(&mut inputs.serving.iter().filter(|((id, _), _)| id == source).map(|(_, version)| version.clone()))
        }
        None => None,
    };
    let stored: Vec<String> = match params {
        [] => store.paramless_snapshots(source)?.into_iter().map(|snapshot| snapshot.version).collect(),
        params => store.requests(source, params)?.into_iter().map(|request| request.version).collect(),
    };
    if declared.is_some_and(|source| !source.version.ordered()) {
        let only = <[String; 1]>::try_from(stored).ok().map(|[version]| version);
        // A refresh moves a target that served a version that the refresh moved from, or no version.
        let refreshed =
            store.refreshed(source)?.filter(|refreshed| serving.as_ref().is_none_or(|v| refreshed.from.contains(v)));
        return Ok(start.or(refreshed.map(|refreshed| refreshed.to)).or(serving).or(only));
    }
    let read = match serving {
        Some(serving) => vec![serving],
        None => stored,
    };
    Ok(newest(&mut read.into_iter().chain(start)))
}

/// The files of the fetch of `source` with `params` that a step list reads, at its [`version`].
/// `Err(Wanted)` while the store lacks them.
pub fn read(
    inputs: &Inputs,
    store: &Store,
    source: &str,
    params: &[(String, String)],
) -> Result<Result<BTreeMap<String, PathBuf>, Wanted>, String> {
    let version = match version(inputs, store, source, params)? {
        Ok(version) => version,
        Err(wanted) => return Ok(Err(wanted)),
    };
    let files = snapshot_files(store, source, &version, params, &[])?;
    Ok(files.ok_or(Wanted { source: source.into(), version: Some(version), params: params.to_vec() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tests::fixture;

    #[test]
    fn a_fetch_reads_the_named_version_else_the_served_else_the_stored_else_the_newest_upstream() {
        let fixture = fixture("product-version");
        let area = |area: &str| vec![("area".to_string(), area.to_string())];
        let mut inputs = Inputs::default();
        let version = |inputs: &Inputs, source: &str, params: &[(String, String)]| {
            version(inputs, &fixture.store, source, params).unwrap().map_err(|wanted| wanted.version)
        };
        assert_eq!(version(&inputs, "absent", &[]), Err(None), "the newest upstream");
        fixture.fetched_version("head", "2", "head.txt", b"newer\n");
        assert_eq!(version(&inputs, "head", &[]), Ok("2".into()), "the newest in the store");
        inputs.serving.insert(("head".into(), Vec::new()), "1".into());
        assert_eq!(version(&inputs, "head", &[]), Ok("1".into()), "the serving version, also with a newer one stored");
        inputs.chosen.insert("head".into(), "3".into());
        assert_eq!(version(&inputs, "head", &[]), Ok("3".into()), "the named version");

        // A `start` names every request of its source, and moves the serving version when it is newer.
        inputs.serving.insert(("hansen-gfc".into(), area("a")), "v1.12".into());
        assert_eq!(version(&inputs, "hansen-gfc", &area("b")), Ok("v1.12".into()), "a new request of a `start`");
        assert_eq!(version(&inputs, "copernicus-glo-30", &area("a")), Ok("2022-05-09".into()), "the `start`");
        fixture.fetched_version("query-model", "v3", "model.zip", b"model\n");
        assert_eq!(version(&inputs, "query-model", &[]), Ok("v3".into()), "stored newer than the `start` `v2`");
        inputs.serving.insert(("query-model".into(), Vec::new()), "v1".into());
        assert_eq!(version(&inputs, "query-model", &[]), Ok("v2".into()), "a serving version older than the `start`");
        fixture.fetched_version("nominatim-country-data", "5.10.0", "data.whl", b"data\n");
        assert_eq!(version(&inputs, "nominatim-country-data", &[]), Ok("5.10.0".into()), "by number, not text");
        // A commit has no order: its `start`, else the serving version, else the one in the store.
        let start = crate::sources::embedded("protomaps-assets").start.clone().unwrap();
        inputs.serving.insert(("protomaps-assets".into(), Vec::new()), "a".into());
        fixture.fetched_version("protomaps-assets", "b", "assets.zip", b"assets\n");
        assert_eq!(version(&inputs, "protomaps-assets", &[]), Ok(start.clone()), "a reviewed `start` moves it");
        inputs.serving.insert(("protomaps-assets".into(), Vec::new()), start.clone());
        assert_eq!(version(&inputs, "protomaps-assets", &[]), Ok(start), "the serving version is the `start`");
        fixture.fetched_version("natural-earth", "c", "earth.zip", b"earth\n");
        assert_eq!(version(&inputs, "natural-earth", &[]), Ok("c".into()), "the one digest in the store");
        inputs.serving.insert(("natural-earth".into(), Vec::new()), "d".into());
        fixture.fetched_version("natural-earth", "e", "earth.zip", b"other earth\n");
        assert_eq!(version(&inputs, "natural-earth", &[]), Ok("d".into()), "a digest keeps its serving version");
        let refreshed = |from: &str| crate::store::RefreshedVersion {
            source: "natural-earth".into(),
            from: vec![from.into()],
            to: "e".into(),
        };
        fixture.store.put_refreshed(&refreshed("d")).unwrap();
        assert_eq!(version(&inputs, "natural-earth", &[]), Ok("e".into()), "until a refresh");
        // Another machine refreshed and published `f` since this refresh: the target keeps `f`.
        inputs.serving.insert(("natural-earth".into(), Vec::new()), "f".into());
        assert_eq!(version(&inputs, "natural-earth", &[]), Ok("f".into()), "a refresh from `d` moves no `f`");

        inputs.unprepared.insert(("terrain".into(), Vec::new()));
        assert_eq!(version(&inputs, "terrain", &[]), Err(None), "a prepared source without a version");
        inputs.resolve(&Wanted { source: "head".into(), version: None, params: Vec::new() }, "4".into());
        assert_eq!(version(&inputs, "head", &[]), Ok("4".into()), "the version that this update chose");
    }
}
