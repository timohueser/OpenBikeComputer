//! One decision per selected step, in dependency order.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{order, prepare, recipe, reusable, select, selection, Input, Receipt, Selection, Step};
use crate::release::Output;
use crate::store::{sorted, FileRecord, Store};

/// The outputs of a release that an update keeps by reference, by step: a step that reads one of
/// them reads its files in the release, never the store's layer of the same key.
pub type Kept = BTreeMap<String, Output>;

#[derive(Debug, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// Each selected step once, including store hits. Retained outputs live in `Kept`.
    pub work: Vec<Build>,
    pub changes: Vec<Change>,
    pub fetches: Vec<Fetch>,
    /// Known bytes added to the store, excluding files linked in place.
    pub fetch_growth: u64,
}

#[derive(Debug, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub layer: String,
    pub cause: Cause,
    pub steps: Vec<String>,
    pub partitions: Vec<String>,
    pub drops: Vec<String>,
}

/// Why a layer changes.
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

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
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
    /// The output bytes approved for reuse. A forced build can replace them under the same key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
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
    /// The layer version, options or input byte count differ or could not be compared.
    pub guess: bool,
}

/// What estimates a build: the receipts in the store, and the outputs of the release by step.
struct Costs<'a> {
    receipts: Vec<Receipt>,
    release: &'a BTreeMap<&'a str, &'a Output>,
}

impl Build {
    pub fn reused(&self) -> bool {
        self.digest.is_some()
    }
}

impl Plan {
    /// Steps that run or still need input bytes to resolve their key.
    pub fn builds(&self) -> impl Iterator<Item = &Build> {
        self.work.iter().filter(|build| !build.reused())
    }
}

/// The plan of `steps` against a release that has none of them: what a first update bakes.
pub fn plan(store: &Store, steps: &[Step]) -> Result<Plan, String> {
    Ok(super::changes::update(store, steps, &BTreeMap::new(), &[], &[])?.plan)
}

pub(super) fn worklist(
    store: &Store,
    ordered: &[&Step],
    kept: &Kept,
    named: &BTreeSet<&str>,
    release: &BTreeMap<&str, &Output>,
) -> Result<Plan, String> {
    let costs = Costs { receipts: store.layers()?, release };
    let mut plan = Plan::default();
    let mut known = HashMap::new();
    for &step in ordered {
        if kept.contains_key(&step.name) {
            continue;
        }
        let again = named.contains(step.name.as_str());
        let fetches = missing(store, step)?;
        let mut build = Build {
            step: step.name.clone(),
            recipe: recipe(step),
            key: None,
            estimate: None,
            again,
            built: None,
            digest: None,
        };
        let mut bytes_in = None;
        if fetches.is_empty() && step.reads().all(|name| kept.contains_key(name) || known.contains_key(name)) {
            let (receipt, stored) = resolve(store, step, &known, kept)?;
            build.key = Some(receipt.key);
            bytes_in = Some(receipt.bytes_in);
            if let Some(stored) = stored {
                // A forced build can replace the bytes under the same key. Its readers must wait.
                if !again {
                    known.insert(step.name.as_str(), Output::new(&stored, step));
                    build.digest = Some(stored.digest);
                }
                build.built = Some(stored.built);
            }
        }
        build.estimate = estimate(&costs, step, bytes_in);
        plan.work.push(build);
        for fetch in fetches {
            add_fetch(&mut plan.fetches, fetch);
        }
    }
    for fetch in &mut plan.fetches {
        fetch.files.sort();
        fetch.files.dedup();
        if let Some((bytes, growth)) = fetch_size(store, fetch)? {
            fetch.bytes = Some(bytes);
            plan.fetch_growth += growth;
        }
    }
    Ok(plan)
}

pub(super) fn resolve(
    store: &Store,
    step: &Step,
    known: &HashMap<&str, Output>,
    kept: &Kept,
) -> Result<(Receipt, Option<Receipt>), String> {
    let (receipt, _) = prepare(store, step, known, kept).map_err(|e| format!("step `{}`: {e}", step.name))?;
    let stored = reusable(store, &receipt)?;
    Ok((receipt, stored))
}

/// The output of each step, in dependency order: kept by reference, or else the store's layer of
/// its key. `None` while the store lacks one.
pub fn outputs(store: &Store, steps: &[Step], kept: &Kept) -> Result<Option<Vec<Output>>, String> {
    let ordered = order(steps)?;
    let mut known = HashMap::new();
    for &step in &ordered {
        if kept.contains_key(&step.name) {
            continue;
        }
        if !missing(store, step)?.is_empty() {
            return Ok(None);
        }
        let Some(stored) = resolve(store, step, &known, kept)?.1 else { return Ok(None) };
        known.insert(step.name.as_str(), Output::new(&stored, step));
    }
    Ok(ordered
        .into_iter()
        .map(|step| kept.get(&step.name).cloned().or_else(|| known.remove(step.name.as_str())))
        .collect())
}

/// Only a comparable receipt can bypass the scheduler's input-based reservation. A release
/// cost lacks input bytes. A guessed peak stays unscaled since a step may work in chunks.
fn estimate<'c>(costs: &'c Costs, step: &Step, bytes_in: Option<u64>) -> Option<Estimate> {
    let current =
        |r: &Receipt| r.layer == step.layer.name && r.format == step.layer.format && r.revision == step.layer.revision;
    let newest = |same_options: bool| {
        let receipts = costs.receipts.iter();
        let receipts = receipts.filter(|r| r.step == step.name && (!same_options || r.options == step.options));
        receipts.max_by_key(|r| (current(r), bytes_in == Some(r.bytes_in), &r.built))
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
            peak_rss_bytes: if current(receipt) { peak(receipt) } else { None },
            guess: !current(receipt) || bytes_in != Some(receipt.bytes_in) || receipt.options != step.options,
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
            guess: true,
        };
        (estimate, &output.options, None)
    });
    let same = served.filter(|(_, options, _)| **options == step.options);
    let (estimate, options, then) =
        newest(true).map(of_receipt).or(same).or_else(|| newest(false).map(of_receipt)).or(served)?;
    if !estimate.guess {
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
        ..estimate
    })
}

/// The peak of a receipt of a step that ran in a process of its own. A run that ended before the
/// first sample of its memory gets the part that an unmeasured step reserves for its process: it
/// cannot hold more for longer than that run. `wall_ms` counts also the start and the end of the
/// process, so a run up to 100 ms past the first sample can have ended before it.
pub(super) fn peak(receipt: &Receipt) -> Option<u64> {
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
            let (source, version, params) = (source.clone(), version.clone(), sorted(params));
            fetches.push(Fetch { source, version, params, files, bytes: None });
        }
    }
    Ok(fetches)
}

/// An unnamed request includes every file, including those requested by name.
fn add_fetch(fetches: &mut Vec<Fetch>, fetch: Fetch) {
    let same = |known: &&mut Fetch| {
        (&known.source, &known.version, &known.params) == (&fetch.source, &fetch.version, &fetch.params)
    };
    let Some(known) = fetches.iter_mut().find(same) else {
        fetches.push(fetch);
        return;
    };
    if known.files.is_empty() || fetch.files.is_empty() {
        known.files.clear();
    } else {
        known.files.extend(fetch.files);
    }
}

/// Total bytes and store growth from the same matching record, preferring the requested version.
pub(crate) fn fetch_size(store: &Store, fetch: &Fetch) -> Result<Option<(u64, u64)>, String> {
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
            let bytes = files.iter().map(|file| file.size).sum();
            let growth = files.iter().filter(|file| !linked(file)).map(|file| file.size).sum();
            return Ok(Some((bytes, growth)));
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
        assert_eq!(plan.fetches, [fetch], "a run fetches it once");
        let mut head = fixture.store.snapshot("head", "1").unwrap().unwrap();
        head.files[0].archive = Some("head.txt".into());
        fixture.store.put_snapshot(&head).unwrap();
        let growth = |store: &Store| fetch_size(store, &plan.fetches[0]).unwrap().map(|(_, growth)| growth);
        assert_eq!(growth(&fixture.store), Some(0), "the store links an archive file");
        head.files[0].url += "#capture";
        fixture.store.put_snapshot(&head).unwrap();
        assert_eq!(growth(&fixture.store), Some(5), "a capture's file is its program's output");
        let lower = plan.builds().find(|build| build.step == "test/lower").unwrap();
        assert_eq!((&lower.key, lower.estimate.map(|estimate| estimate.bytes_out)), (&None, Some(5)));
    }

    #[test]
    fn only_equal_requests_share_a_download() {
        let fixture = fixture("plan-requests");
        let tile = |version: &str, tile: &str| Input::Snapshot {
            source: "land".into(),
            version: version.into(),
            params: vec![("tile".into(), tile.into()), ("area".into(), "west".into())],
            files: Vec::new(),
        };
        let mut same = tile("1", "a");
        if let Input::Snapshot { params, .. } = &mut same {
            params.reverse();
        }
        let inputs = [
            tile("1", "a"),
            same,
            tile("2", "a"),
            tile("1", "b"),
            snapshot("land", "1", &["x"]),
            snapshot("land", "1", &[]),
        ];
        let steps: Vec<_> = inputs
            .into_iter()
            .enumerate()
            .map(|(i, input)| step(&format!("test/{i}"), vec![input], "lower.txt", Run::Rust(&LOWER)))
            .collect();
        let plan = fixture.plan(&steps).unwrap();
        assert_eq!(plan.fetches.len(), 4);
        assert!(plan.fetches.iter().all(|f| f.files.is_empty() && f.bytes.is_none()));
    }

    #[test]
    fn estimates_prefer_matching_options_and_scale_guesses() {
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
            let estimate = estimate(&Costs { receipts: receipts.clone(), release }, step, Some(lower.bytes_in));
            estimate.map(|estimate| (estimate.wall_ms, estimate.guess))
        };
        step.options = serde_json::json!({ "size": 1 });
        assert_eq!(wall_ms(&release, &step), Some((1000, false)), "the same options, though older");
        step.options = served.options.clone();
        assert_eq!(wall_ms(&release, &step), Some((3000, true)), "a release lacks the input size");
        step.options = serde_json::json!({ "size": 3 });
        assert_eq!(wall_ms(&release, &step), Some((2000, true)), "else the newest of the step");
        let only_served = estimate(&Costs { receipts: Vec::new(), release: &release }, &step, None);
        assert_eq!(only_served.map(|estimate| (estimate.wall_ms, estimate.guess)), Some((3000, true)), "else the cost");

        // A peak comes only from a step that ran in a process of its own.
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

    #[test]
    fn only_a_matching_version_and_known_input_size_can_supply_an_exact_peak() {
        let fixture = fixture("plan-peak");
        let step = steps("1").remove(3);
        let mut r = fixture.build(std::slice::from_ref(&step)).unwrap().remove(0).receipt;
        r.peak_rss_bytes = Some(100);
        r.wall_ms = 25;
        let check = |receipts, bytes| estimate(&Costs { receipts, release: &BTreeMap::new() }, &step, bytes).unwrap();
        assert!(check(vec![r.clone()], None).guess);
        let larger = check(vec![r.clone()], Some(10 * r.bytes_in));
        assert!(larger.guess);
        assert_eq!((larger.wall_ms, larger.peak_rss_bytes), (250, Some(100)));
        for stale in [Receipt { revision: r.revision + 1, ..r.clone() }, Receipt { format: r.format + 1, ..r.clone() }]
        {
            let old = check(vec![stale], Some(r.bytes_in));
            assert!(old.guess);
            assert_eq!(old.peak_rss_bytes, None);
        }
        let newer = Receipt { bytes_in: r.bytes_in + 1, peak_rss_bytes: Some(200), ..r.clone() };
        let matched = check(vec![r.clone(), newer], Some(r.bytes_in));
        assert!(!matched.guess);
        assert_eq!(matched.peak_rss_bytes, Some(100));
    }
}
