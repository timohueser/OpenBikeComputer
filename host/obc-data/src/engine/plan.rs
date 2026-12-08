//! The plan: what a run would fetch and build, in groups that do not depend on each other.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{order, prepare, recipe, reusable, select, selection, Input, Receipt, Selection, Step};
use crate::release::Output;
use crate::store::{sorted, FileRecord, Store};

/// The outputs of a release that an update keeps by reference, by step: a step that reads one of
/// them reads its files in the release, never the store's layer of the same key.
pub type Kept = BTreeMap<String, Output>;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub groups: Vec<Group>,
}

/// One change, and the fetches and builds that it needs: one layer that changes against the
/// release. Two groups can need the same build or the same fetch. `--only` gives one group of the
/// named layers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PlanGroup")]
pub struct Group {
    /// It names the group only in the plan that it comes from.
    pub id: String,
    /// Why the group changes its layer; `None` without a release.
    pub cause: Option<Cause>,
    /// The layers that the group changes, in dependency order, each with its recipe and key as in
    /// `builds`.
    pub layers: Vec<Build>,
    /// The steps of the release that no step makes now.
    pub drops: Vec<String>,
    pub fetches: Vec<Fetch>,
    /// In dependency order.
    pub builds: Vec<Build>,
}

/// Why a group changes a release.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
#[schemars(rename = "PlanCause")]
pub enum Cause {
    /// The layer is stale.
    Stale { cause: super::state::Cause },
    /// `--only` names the layer: its steps build again.
    Named,
    /// The release has the layer, and no step makes it now.
    Off,
    /// A step that bakes reads files of the layer that no client reads, so the target does not hold
    /// them, and the store of this machine lacks them.
    Unheld,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PlanFetch")]
pub struct Fetch {
    pub source: String,
    pub version: String,
    pub params: Vec<(String, String)>,
    /// The names of the files that the store lacks, or none when the store cannot name them: then
    /// the fetch gets every file that it gives.
    pub files: Vec<String>,
    /// The size of these files in a snapshot record of the source, or `None`.
    pub bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(rename = "PlanBuild")]
pub struct Build {
    pub step: String,
    /// The key of the step without the digests of its inputs.
    pub recipe: String,
    /// `None` until the layers and snapshots that it reads are in the store.
    pub key: Option<String>,
    pub estimate: Option<Estimate>,
    /// Whether the step builds also when the store has the layer of its key.
    pub again: bool,
    /// When the store has the layer of `key`: the time of its build, `YYYY-MM-DDTHH:MM:SSZ`. The
    /// update reuses that layer unless `again`.
    pub built: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Estimate {
    pub wall_ms: u64,
    pub bytes_out: u64,
    /// The highest size on disk of the work files of the step, from a receipt; 0 when none tells.
    #[serde(default)]
    pub work_bytes: u64,
    /// The size of the files that a client reads: what a target gets.
    pub client_bytes: u64,
    /// The highest anonymous memory of the step with all its processes, from a receipt; 512 MiB for
    /// a run that ended before the first sample of its memory.
    pub peak_rss_bytes: Option<u64>,
    /// It comes from a build of the step with other options, such as another region, scaled to the
    /// input size of the step.
    pub guess: bool,
}

/// What estimates a build: the receipts in the store, and the outputs of the release by step.
pub(super) struct Costs<'a> {
    pub receipts: Vec<Receipt>,
    pub release: &'a BTreeMap<&'a str, &'a Output>,
}

/// A step in dependency order, with what the store has for it.
pub(super) struct Walked<'a> {
    pub step: &'a Step,
    /// The snapshot inputs whose files the store lacks.
    pub fetches: Vec<Fetch>,
    /// `None` until the store has every snapshot and layer that the step reads.
    pub key: Option<String>,
    /// The input bytes of the step: known as its key is.
    pub bytes_in: Option<u64>,
    /// The output of `key`: kept by reference, or else the store's layer with all of its objects.
    pub stored: Option<Output>,
    /// The time of the build of the store's layer; `None` for a kept step.
    pub built: Option<String>,
}

/// Each step in dependency order, with its key and its output. A kept step has the output of the
/// release.
pub(super) fn walk<'a>(store: &Store, steps: &'a [Step], kept: &Kept) -> Result<Vec<Walked<'a>>, String> {
    let mut reused: HashMap<&str, Output> = HashMap::new();
    let mut walked = Vec::new();
    for step in order(steps)? {
        if let Some(output) = kept.get(&step.name) {
            reused.insert(&step.name, output.clone());
            let (key, stored) = (Some(output.key.clone()), Some(output.clone()));
            walked.push(Walked { step, fetches: Vec::new(), key, bytes_in: None, stored, built: None });
            continue;
        }
        let named = |e: String| format!("step `{}`: {e}", step.name);
        let fetches = missing(store, step)?;
        let (mut key, mut bytes_in, mut stored, mut built) = (None, None, None, None);
        if fetches.is_empty() && step.reads().all(|name| reused.contains_key(name)) {
            let (receipt, _) = prepare(store, step, &reused).map_err(named)?;
            stored = reusable(store, &receipt.key)?.map(|mut stored| {
                stored.inputs = receipt.inputs;
                built = Some(stored.built.clone());
                Output::new(&stored, step)
            });
            if let Some(stored) = &stored {
                reused.insert(&step.name, stored.clone());
            }
            (key, bytes_in) = (Some(receipt.key), Some(receipt.bytes_in));
        }
        walked.push(Walked { step, fetches, key, bytes_in, stored, built });
    }
    Ok(walked)
}

/// The build of a walked step, when the store lacks its layer.
pub(super) fn build(walked: &Walked, costs: &Costs) -> Option<Build> {
    walked.stored.is_none().then(|| build_of(walked, costs))
}

/// The build of a walked step, whatever the store has.
pub(super) fn build_of(walked: &Walked, costs: &Costs) -> Build {
    Build {
        step: walked.step.name.clone(),
        recipe: recipe(walked.step),
        key: walked.key.clone(),
        estimate: estimate(costs, walked.step, walked.bytes_in),
        again: false,
        built: walked.built.clone(),
    }
}

/// The plan of `steps` against a release that has none of them: what a first update bakes.
pub fn plan(store: &Store, steps: &[Step]) -> Result<Plan, String> {
    Ok(super::changes::update(store, steps, &BTreeMap::new(), &super::state::Newer::new(), &[], &[])?.plan)
}

/// The output of each step, in dependency order: kept by reference, or else the store's layer of
/// its key. `None` while the store lacks one.
pub fn outputs(store: &Store, steps: &[Step], kept: &Kept) -> Result<Option<Vec<Output>>, String> {
    Ok(walk(store, steps, kept)?.into_iter().map(|walked| walked.stored).collect())
}

/// `group` with the fetches and the builds, as `build` gives them, of the layers `names` and of
/// the layers that they read at any depth.
pub(super) fn needs<'a>(
    walked: &'a [Walked],
    mut group: Group,
    names: &BTreeSet<&'a str>,
    mut build: impl FnMut(&Walked) -> Option<Build>,
) -> Group {
    let mut needed = names.clone();
    for Walked { step, .. } in walked.iter().rev() {
        if needed.contains(step.name.as_str()) {
            needed.extend(step.reads());
        }
    }
    for walked in walked.iter().filter(|walked| needed.contains(walked.step.name.as_str())) {
        if let Some(build) = build(walked) {
            group.builds.push(build);
            walked.fetches.iter().for_each(|fetch| add_fetch(&mut group.fetches, fetch));
        }
    }
    group
}

/// The plan of `groups`, with the size of each fetch.
pub(super) fn sized(store: &Store, mut groups: Vec<Group>) -> Result<Plan, String> {
    for fetch in groups.iter_mut().flat_map(|group| &mut group.fetches) {
        fetch.bytes = fetch_bytes(store, fetch, false)?;
    }
    Ok(Plan { groups })
}

impl Group {
    pub(super) fn new(id: String, cause: Option<Cause>) -> Group {
        Group { id, cause, layers: Vec::new(), drops: Vec::new(), fetches: Vec::new(), builds: Vec::new() }
    }
}

impl Plan {
    pub fn builds(&self) -> impl Iterator<Item = &Build> {
        self.groups.iter().flat_map(|group| &group.builds)
    }

    /// One fetch per version and params, with the files of every group that needs it.
    pub fn fetches(&self) -> Vec<Fetch> {
        let mut fetches = Vec::new();
        for fetch in self.groups.iter().flat_map(|group| &group.fetches) {
            add_fetch(&mut fetches, fetch);
        }
        fetches
    }
}

/// From the newest receipt of the step with the same options, else from the cost of its output in
/// the release with the same options, else from the newest receipt of the step, else from that
/// cost. A peak comes only from a receipt of a step that ran in a process of its own: the cost in a
/// release does not tell. An estimate from other options is a guess: it scales by the input size of
/// the step, but its peak does not scale: a step that works by chunks keeps its peak at any size,
/// so it is a lower bound.
fn estimate<'c>(costs: &'c Costs, step: &Step, bytes_in: Option<u64>) -> Option<Estimate> {
    let newest = |same_options: bool| {
        let receipts = costs.receipts.iter();
        let receipts = receipts.filter(|r| r.step == step.name && (!same_options || r.options == step.options));
        receipts.max_by(|a, b| a.built.cmp(&b.built))
    };
    let of_receipt = |receipt: &'c Receipt| {
        let estimate = Estimate {
            wall_ms: receipt.wall_ms,
            bytes_out: receipt.bytes_out,
            work_bytes: receipt.work_bytes.unwrap_or(0),
            client_bytes: receipt
                .files
                .iter()
                .filter(|file| step.client.includes(&file.path))
                .map(|file| file.size)
                .sum(),
            peak_rss_bytes: peak(receipt),
            guess: false,
        };
        (estimate, &receipt.options, Some(receipt.bytes_in))
    };
    let served = costs.release.get(step.name.as_str()).map(|output| {
        let estimate = Estimate {
            wall_ms: output.cost.wall_ms,
            bytes_out: output.cost.bytes_out,
            work_bytes: 0,
            client_bytes: output.client_files().map(|file| file.size).sum(),
            peak_rss_bytes: None,
            guess: false,
        };
        (estimate, &output.options, None)
    });
    let same = served.filter(|(_, options, _)| **options == step.options);
    let (estimate, options, then) =
        newest(true).map(of_receipt).or(same).or_else(|| newest(false).map(of_receipt)).or(served)?;
    if *options == step.options {
        return Some(estimate);
    }
    let ratio = match (bytes_in, then.filter(|then| *then > 0)) {
        (Some(now), Some(then)) => now as f64 / then as f64,
        _ => area(&step.options).zip(area(options)).map_or(1.0, |(now, then)| now / then),
    };
    let scaled = |value: u64| (value as f64 * ratio).round() as u64;
    Some(Estimate {
        wall_ms: scaled(estimate.wall_ms),
        bytes_out: scaled(estimate.bytes_out),
        work_bytes: scaled(estimate.work_bytes),
        client_bytes: scaled(estimate.client_bytes),
        guess: true,
        ..estimate
    })
}

/// The peak of a receipt of a step that ran in a process of its own. A run that ended before the
/// first sample of its memory gets the part that an unmeasured step reserves for its process: it
/// cannot hold more for longer than that run. `wall_ms` counts also the start and the end of the
/// process, so a run up to 100 ms past the first sample can have ended before it.
fn peak(receipt: &Receipt) -> Option<u64> {
    let short = receipt.wall_ms < super::process::SAMPLE.as_millis() as u64 + 100;
    receipt.peak_rss_bytes.or(short.then_some(super::runs::UNMEASURED.0)).filter(|_| receipt.own_process)
}

/// The area of the option `bounds`, `[west, south, east, north]` in degrees, on a sphere of radius 1.
fn area(options: &serde_json::Value) -> Option<f64> {
    let bounds: Option<Vec<f64>> = options.get("bounds")?.as_array()?.iter().map(serde_json::Value::as_f64).collect();
    let [west, south, east, north] = bounds?[..] else { return None };
    let area = (east - west).to_radians() * (north.to_radians().sin() - south.to_radians().sin());
    (area > 0.0).then_some(area)
}

/// The snapshot inputs of `step` whose files the store lacks.
fn missing(store: &Store, step: &Step) -> Result<Vec<Fetch>, String> {
    let mut fetches = Vec::new();
    for input in &step.inputs {
        let Input::Snapshot { source, version, params, files } = input else { continue };
        if let Selection::Lacks(files) = selection(store, source, version, params, files)? {
            let (source, version, params) = (source.clone(), version.clone(), params.clone());
            fetches.push(Fetch { source, version, params, files, bytes: None });
        }
    }
    Ok(fetches)
}

/// Add `fetch` to `fetches`, joined with a fetch of the same version and params. A join that
/// adds files has no known size.
pub(super) fn add_fetch(fetches: &mut Vec<Fetch>, fetch: &Fetch) {
    let same = |known: &&mut Fetch| {
        (&known.source, &known.version, sorted(&known.params)) == (&fetch.source, &fetch.version, sorted(&fetch.params))
    };
    let Some(known) = fetches.iter_mut().find(same) else {
        fetches.push(fetch.clone());
        return;
    };
    let before = known.files.clone();
    if known.files.is_empty() || fetch.files.is_empty() {
        known.files.clear();
    } else {
        let names: BTreeSet<String> = known.files.drain(..).chain(fetch.files.iter().cloned()).collect();
        known.files = names.into_iter().collect();
    }
    if known.files != before || known.files != fetch.files {
        known.bytes = None;
    }
}

/// The size of the files of `fetch` in the record of its version, or else in the record of the
/// last other version in byte order that has them all. Without names, the files are those of a
/// fetch with the same params, or every file. With `growth`, without the files that the store links.
pub(crate) fn fetch_bytes(store: &Store, fetch: &Fetch, growth: bool) -> Result<Option<u64>, String> {
    let mut candidates: Vec<(String, Vec<String>)> = if fetch.params.is_empty() || !fetch.files.is_empty() {
        let versions = store.snapshots(&fetch.source)?.into_iter().map(|snapshot| snapshot.version);
        versions.map(|version| (version, fetch.files.clone())).collect()
    } else {
        let requests = store.requests(&fetch.source, &fetch.params)?;
        // A fetch that gave no file sizes nothing.
        let requests = requests.into_iter().filter(|request| !request.files.is_empty());
        requests.map(|request| (request.version, request.files)).collect()
    };
    candidates.sort_by(|a, b| (a.0 == fetch.version, &a.0).cmp(&(b.0 == fetch.version, &b.0)));
    for (version, names) in candidates.iter().rev() {
        let Some(snapshot) = store.snapshot(&fetch.source, version)? else { continue };
        let (files, missing) = select(&snapshot, names);
        if missing.is_empty() && !files.is_empty() {
            return Ok(Some(files.iter().filter(|file| !growth || !linked(file)).map(|file| file.size).sum()));
        }
    }
    Ok(None)
}

/// Whether the store links the file of `file` instead of copying it: a prepared file, or a file that
/// the archive gave. A capture (`#` in its URL) names the archive file that its program read.
fn linked(file: &FileRecord) -> bool {
    file.url.starts_with("prepared/") || (file.archive.is_some() && !file.url.contains('#'))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::engine::runs::Limits;
    use crate::engine::tests::{fixture, pipeline, snapshot, step};
    use crate::engine::{Function, Request, Run};

    pub(crate) static LOWER: Function = Function { name: "test/lower", run: lower };

    fn lower(request: &Request) -> Result<(), String> {
        let text = std::fs::read_to_string(&request.snapshots["head"]["head.txt"]).map_err(|e| e.to_string())?;
        std::fs::write(request.output.join("lower.txt"), text.to_lowercase()).map_err(|e| e.to_string())
    }

    /// The test pipeline, and `test/lower`, which reads `head@{version}`.
    fn steps(version: &str) -> Vec<Step> {
        let mut steps = pipeline();
        let head = vec![snapshot("head", version, &["head.txt"])];
        steps.push(step("test/lower", head, "lower.txt", Run::Rust(&LOWER)));
        steps
    }

    #[test]
    fn a_plan_names_each_fetch_once_with_its_size_and_estimates_each_build() {
        let fixture = fixture("plan-fetches");
        let plan = fixture.plan(&steps("1")).unwrap();
        let keys: BTreeMap<&str, bool> =
            plan.builds().map(|build| (build.step.as_str(), build.key.is_some())).collect();
        let waits = [("test/count", false), ("test/join", false), ("test/lower", true), ("test/upper", true)];
        assert_eq!(keys, waits.into(), "a key waits for the layers that it reads");
        fixture.run(&steps("1"), &plan, Limits::machine()).unwrap();
        assert_eq!(fixture.plan(&steps("1")).unwrap().builds().count(), 0, "the store has every layer");

        // A version that the store lacks, which two steps read: one fetch, sized from the version that
        // the store has, and builds that the earlier receipts estimate.
        let mut both = steps("2");
        both[2].inputs = vec![snapshot("head", "2", &["head.txt"])];
        let plan = fixture.plan(&both).unwrap();
        let fetch = Fetch {
            source: "head".into(),
            version: "2".into(),
            params: Vec::new(),
            files: vec!["head.txt".into()],
            bytes: Some(5),
        };
        assert_eq!(plan.fetches(), [fetch], "a run fetches it once");
        let mut head = fixture.store.snapshot("head", "1").unwrap().unwrap();
        head.files[0].archive = Some("head.txt".into());
        fixture.store.put_snapshot(&head).unwrap();
        let growth = |store: &Store| fetch_bytes(store, &plan.fetches()[0], true).unwrap();
        assert_eq!(growth(&fixture.store), Some(0), "the store links an archive file");
        head.files[0].url += "#capture";
        fixture.store.put_snapshot(&head).unwrap();
        assert_eq!(growth(&fixture.store), Some(5), "a capture's file is its program's output");
        let lower = plan.builds().find(|build| build.step == "test/lower").unwrap();
        assert_eq!((&lower.key, lower.estimate.map(|estimate| estimate.bytes_out)), (&None, Some(5)));
    }

    #[test]
    fn an_estimate_comes_from_the_newest_receipt_with_the_same_options_else_it_is_a_scaled_guess() {
        let fixture = fixture("plan-estimate");
        let built = fixture.build(&steps("1")).unwrap();
        let lower = built.into_iter().find(|built| built.receipt.step == "test/lower").unwrap().receipt;
        let receipt = |size: u64, built: &str, wall_ms| Receipt {
            options: serde_json::json!({ "size": size }),
            built: built.into(),
            wall_ms,
            ..lower.clone()
        };
        let receipts = vec![receipt(1, "2026-10-01T00:00:00Z", 1000), receipt(2, "2026-10-02T00:00:00Z", 2000)];
        let mut step = steps("1").remove(3);
        let served = Output {
            cost: crate::release::Cost { wall_ms: 3000, ..Output::new(&lower, &step).cost },
            ..Output::new(&lower, &step)
        };
        let (none, release) = (BTreeMap::new(), BTreeMap::from([("test/lower", &served)]));
        let wall_ms = |release: &BTreeMap<&str, &Output>, step: &Step| {
            let estimate = estimate(&Costs { receipts: receipts.clone(), release }, step, None);
            estimate.map(|estimate| (estimate.wall_ms, estimate.guess))
        };
        step.options = serde_json::json!({ "size": 1 });
        assert_eq!(wall_ms(&release, &step), Some((1000, false)), "the same options, though older");
        step.options = served.options.clone();
        assert_eq!(wall_ms(&release, &step), Some((3000, false)), "else the cost in the release");
        step.options = serde_json::json!({ "size": 3 });
        assert_eq!(wall_ms(&release, &step), Some((2000, true)), "else the newest of the step");
        let only_served = estimate(&Costs { receipts: Vec::new(), release: &release }, &step, None);
        assert_eq!(only_served.map(|estimate| (estimate.wall_ms, estimate.guess)), Some((3000, true)), "else the cost");

        // A peak comes only from a step that ran in a process of its own, with the same options.
        let peak = |receipts: Vec<Receipt>, release: &BTreeMap<&str, &Output>, step: &Step| {
            estimate(&Costs { receipts, release }, step, None).and_then(|estimate| estimate.peak_rss_bytes)
        };
        let measured = Receipt { peak_rss_bytes: Some(1 << 30), ..receipts[1].clone() };
        step.options = measured.options.clone();
        assert_eq!(peak(vec![measured.clone()], &none, &step), Some(1 << 30));
        let engine = Receipt { own_process: false, ..measured.clone() };
        assert_eq!(peak(vec![engine], &none, &step), None, "the peak of an engine");
        let short = Receipt { peak_rss_bytes: None, wall_ms: 1099, ..measured.clone() };
        assert_eq!(peak(vec![short.clone()], &none, &step), Some(512 << 20), "it ended before the first sample");
        assert_eq!(peak(vec![Receipt { wall_ms: 1100, ..short }], &none, &step), None, "no sample could read it");
        step.options = served.options.clone();
        assert_eq!(peak(Vec::new(), &release, &step), None, "a release does not tell");

        // A guess scales by the input bytes when the store has the inputs, else by the area.
        let bounds = serde_json::json!({ "bounds": [7, 46, 9, 47] });
        let wide = Receipt { options: bounds, bytes_in: 1000, work_bytes: Some(4000), ..measured };
        step.options = serde_json::json!({ "bounds": [7, 46, 8, 47] });
        let costs = Costs { receipts: vec![wide], release: &none };
        let scaled = |bytes_in| {
            let estimate = estimate(&costs, &step, bytes_in).unwrap();
            (estimate.wall_ms, estimate.work_bytes, estimate.peak_rss_bytes)
        };
        assert_eq!(scaled(Some(250)), (500, 1000, Some(1 << 30)), "a quarter of the input bytes; the same peak");
        assert_eq!(scaled(None), (1000, 2000, Some(1 << 30)), "half of the area");
        assert_eq!(scaled(Some(3000)), (6000, 12000, Some(1 << 30)), "three times the input bytes; the same peak");
    }
}
