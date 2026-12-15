//! The review of an update: what it bakes and drops and why, which sources move, what this machine
//! fetches and bakes, what that costs, whether this machine can do it, and what the target serves
//! after it. Its id names the decisions, so `--expect ID` starts an update only when they are the
//! ones that a person read.

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::Serialize;

use crate::cli::{print_table, Code, Error};
use crate::engine::changes::Update;
use crate::engine::plan::{Build, Cause, Fetch};
use crate::engine::{leaf, Input, Reader, Shape, Step};
use crate::product::{Note, RequestKey, Versions};
use crate::release::{Files, Release, Serving};
use crate::settings::Settings;
use crate::store::{sha256_hex, sorted, Store, RESERVE};
use crate::target::Tag;

/// The review of an update.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Review {
    /// The first 12 hex digits of the SHA-256 of the canonical update decisions, including
    /// recipes, source selections and outputs approved for reuse. Costs and times are excluded.
    pub id: String,
    pub target: String,
    /// The release that the target serves; `null` while it serves nothing.
    pub base: Option<String>,
    pub settings: Settings,
    /// Each layer that the update bakes or drops, in dependency order. A layer that only other
    /// layers read is not listed: the layers that read it are.
    pub layers: Vec<LayerChange>,
    /// Each fetch that a baked step reads at another version than the serving release.
    pub sources: Vec<SourceMove>,
    /// Each layer kept despite a changed build input.
    pub keep: Vec<KeptLayer>,
    /// The number of outputs that the release keeps by reference.
    pub kept: usize,
    /// Layers with outputs kept by reference, including partially rebuilt layers.
    pub retained: BTreeSet<String>,
    /// What this machine fetches into its store.
    pub fetches: Vec<Fetch>,
    /// The steps that this machine builds. A step whose output is in the store already is not here.
    pub bakes: Vec<Build>,
    /// The steps whose output the store has from an earlier build: the update uses it and does not
    /// build it. Each has `built`.
    pub reused: Vec<Build>,
    /// What this machine downloads from the target: files of kept steps that a step that bakes reads.
    pub downloads: Downloads,
    pub cost: ReviewCost,
    pub machine: MachineCheck,
    pub after: AfterUpdate,
    /// The arguments after `obc data` that start the update of this review.
    pub args: Vec<String>,
    pub contents: Vec<String>,
    pub coverage: Coverage,
    /// Parts added to the serving release, including a bundle's missing members.
    pub added: Vec<String>,
    /// What layers bake without, such as a prepared source that no target lists yet.
    pub notes: Vec<Note>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Coverage {
    pub from: Option<String>,
    pub to: String,
    /// The selection demonstrably contains the old area and extends it.
    pub expansion: bool,
    pub changed: bool,
}

fn coverage(previous: Option<&Release>, settings: &Settings) -> Coverage {
    use crate::regions::Area;
    let extracts = |settings: &Settings| {
        let regions = settings.regions().ok()?;
        let mut paths = BTreeSet::new();
        for leaf in regions.leaves(&settings.region).ok()? {
            let Area::Geofabrik { areas } = &regions.get(leaf)?.area else { return None };
            paths.extend(areas.iter().cloned());
        }
        Some(paths)
    };
    let before = previous.map(|r| &r.settings);
    let changed = before.is_some_and(|s| s.region != settings.region || s.definitions != settings.definitions);
    let bounds = |s: &Settings| {
        let Area::Box { bbox } = s.regions().ok()?.get(&s.region)?.area else { return None };
        Some(bbox)
    };
    let expansion = before.and_then(bounds).zip(bounds(settings)).is_some_and(|(old, new)| {
        old != new && new.west <= old.west && new.east >= old.east && new.north >= old.north && new.south <= old.south
    }) || before
        .and_then(extracts)
        .zip(extracts(settings))
        .is_some_and(|(old, new)| old.len() < new.len() && old.is_subset(&new));
    let to = settings
        .regions()
        .ok()
        .and_then(|r| Some(r.get(&settings.region)?.name.clone()))
        .unwrap_or_else(|| settings.region.clone());
    Coverage { from: previous.map(super::super::overview::area_name), to, changed, expansion }
}

/// A layer that the update changes.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LayerChange {
    pub layer: String,
    pub cause: Cause,
    pub text: String,
    /// The steps that bake.
    pub steps: Vec<String>,
    /// The grid leaves whose steps bake, as `<i>-<j>`: the last part of the name of each step of a
    /// tiled layer that has that form.
    pub leaves: Vec<String>,
    /// The partitions of a partitioned layer whose steps bake.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub partitions: Vec<String>,
    /// The steps of the serving release that no step makes now.
    pub drops: Vec<String>,
    /// The grid leaves of `drops` of a tiled layer, as `leaves` names them.
    pub dropped_leaves: Vec<String>,
    /// The programs that read the layer.
    pub readers: Vec<String>,
    /// The format of the serving release and of the steps, when it changes. Old readers keep what
    /// they have and get no new data until they update.
    pub format: Option<FormatChange>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct FormatChange {
    pub from: u32,
    pub to: u32,
    /// What the new format means for each reader of the layer.
    pub readers: Vec<FormatReader>,
}

#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct FormatReader {
    pub reader: String,
    pub effect: String,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SourceMove {
    pub source: String,
    pub params: Vec<(String, String)>,
    /// `null` when the serving release does not read the fetch.
    pub from: Option<String>,
    pub to: String,
}

/// A layer kept until an explicit refresh.
#[derive(Debug, Serialize, JsonSchema)]
pub struct KeptLayer {
    pub layer: String,
    /// `stays as baked`, with the first change that the layer does not take.
    pub text: String,
}

#[derive(Debug, Default, Clone, Copy, Serialize, JsonSchema)]
pub struct Downloads {
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct ReviewCost {
    /// The estimated times of the bakes, added as if one ran after another.
    pub wall_ms: u64,
    /// The highest estimated peak of one bake.
    pub peak_rss_bytes: Option<u64>,
    /// What the fetches, the downloads and the bakes write into the store.
    pub store_bytes: u64,
    /// What goes to the target: the files of the bakes and of the reused steps that a client reads.
    pub upload_bytes: u64,
    /// What the figures lack.
    pub unknown: Unknown,
}

#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct Unknown {
    /// The bakes without an estimate.
    pub estimate: Vec<String>,
    /// The bakes whose estimate has no peak.
    pub peak: Vec<String>,
    /// The bakes whose estimate is a guess from a build with other options.
    pub guess: Vec<String>,
    /// The fetches whose size is not known, as `SOURCE@VERSION`.
    pub size: Vec<String>,
}

/// This machine against the cost.
#[derive(Debug, Clone, Default, Serialize, JsonSchema)]
pub struct MachineCheck {
    /// `null` where the system does not tell.
    pub memory_bytes: Option<u64>,
    /// The free bytes of the disk of the store; `null` where the system does not tell.
    pub store_free_bytes: Option<u64>,
    /// Why this machine cannot do the update; empty when it can, or cannot tell.
    pub refusals: Vec<String>,
}

impl MachineCheck {
    /// This machine: its memory, and the free bytes of the disk of `store`.
    pub fn this(store: &Store) -> Result<Self, String> {
        let free = crate::store::free_bytes(store.root())?.map(|(_, free)| free);
        Ok(MachineCheck { memory_bytes: crate::engine::runs::memory(), store_free_bytes: free, refusals: Vec::new() })
    }

    /// The refusal of `what` on a machine that cannot do it.
    pub fn refuse(&self, what: &str, fix: &str) -> Result<(), Error> {
        if self.refusals.is_empty() {
            return Ok(());
        }
        let refusals = self.refusals.join("; ");
        Err(Code::Blocked.error(format!("this machine cannot do the {what}: {refusals}; nothing changed")).fix(fix))
    }

    /// The row of a review.
    pub fn text(&self) -> String {
        match self.refusals.as_slice() {
            [] => "this machine can do it".to_string(),
            refusals => format!("this machine cannot do it: {}", refusals.join("; ")),
        }
    }
}

#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct AfterUpdate {
    /// The release that becomes the rollback; `null` when the update changes no layer or the target
    /// serves nothing.
    pub rollback: Option<String>,
    /// The rollback of now, which the collection after the switch drops.
    pub collects: Option<Collects>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Collects {
    pub release: String,
    /// The keys of the release that the serving release does not name, and their size: what the
    /// collection deletes at most.
    pub keys: u64,
    pub bytes: u64,
}

/// What the collection after a switch deletes at most of the rollback `id`: its files that no
/// release of `kept` names, and its manifest.
fn collects(id: &str, rollback: &Files, kept: &[&Files]) -> Collects {
    let named: BTreeSet<String> = kept.iter().flat_map(|files| files.files()).map(|file| file.key).collect();
    let only_rollback = rollback.files().into_iter().filter(|file| !named.contains(&file.key));
    // The manifest is a key too; its size is not counted.
    let (keys, bytes) = only_rollback.fold((1, 0), |(keys, bytes), file| (keys + 1, bytes + file.size));
    Collects { release: id.into(), keys, bytes }
}

/// What [`review`] reads.
pub struct Parts<'a> {
    pub target: &'a str,
    pub base: Option<&'a (Serving, Tag)>,
    /// The serving release and its lists.
    pub serving: Option<(&'a Release, &'a Files)>,
    /// The id and the lists of the rollback release of the base.
    pub rollback: Option<(&'a str, &'a Files)>,
    pub settings: &'a Settings,
    pub steps: &'a [Step],
    pub update: &'a Update,
    pub downloads: Downloads,
    pub machine: &'a MachineCheck,
    /// The tools that the planner steps need and the machine lacks, as `obc data setup` names them.
    /// The review asks only when it bakes planner steps: the probe starts each tool.
    pub planner_missing: fn() -> Vec<String>,
}

/// The review of an update from `parts`.
pub fn review(parts: Parts) -> Review {
    let Parts { target, base, serving, rollback, settings, steps, update, downloads, machine, planner_missing } = parts;
    let plan = &update.plan;
    let by_name: BTreeMap<_, _> = steps.iter().map(|step| (step.name.as_str(), step)).collect();
    let keep = update
        .deferred
        .iter()
        .map(|(layer, name)| KeptLayer {
            layer: layer.clone(),
            text: format!("keeps its previous input until --refresh {name}"),
        })
        .collect();
    let mut changes = Vec::new();
    for change in &plan.changes {
        let layer = steps.iter().find(|s| s.layer.name == change.layer).map(|s| s.layer);
        let readers = layer.map_or(&[][..], |layer| layer.readers);
        let format = layer.filter(|_| !change.steps.is_empty()).and_then(|layer| {
            let from = serving?.0.outputs.iter().find(|o| o.layer == change.layer)?.format;
            let effect =
                |reader: &&Reader| FormatReader { reader: reader.name.into(), effect: reader.on_new_format.into() };
            (from != layer.format).then(|| FormatChange {
                from,
                to: layer.format,
                readers: readers.iter().map(effect).collect(),
            })
        });
        let leaves = |steps: &[String]| {
            let tiled = layer.is_some_and(|layer| layer.shape == Shape::Tiled);
            let names: BTreeSet<_> =
                steps.iter().filter(|_| tiled).filter_map(|s| leaf(s)).map(str::to_string).collect();
            names.into_iter().collect()
        };
        changes.push(LayerChange {
            layer: change.layer.clone(),
            text: text(&change.cause),
            cause: change.cause.clone(),
            steps: change.steps.clone(),
            leaves: leaves(&change.steps),
            partitions: change.partitions.clone(),
            dropped_leaves: leaves(&change.drops),
            drops: change.drops.clone(),
            readers: readers.iter().map(|reader| reader.name.to_string()).collect(),
            format,
        });
    }
    // Each fetch that a baked step reads, with its version.
    let reads: BTreeSet<(RequestKey, &str)> = plan
        .work
        .iter()
        .flat_map(|build| &by_name[build.step.as_str()].inputs)
        .filter_map(|input| match input {
            Input::Snapshot { source, version, params, .. } => {
                Some(((source.clone(), sorted(params)), version.as_str()))
            }
            Input::Step { .. } => None,
        })
        .collect();
    let versions: Versions = serving.map(|(release, _)| release.versions()).unwrap_or_default();
    let sources = reads
        .iter()
        .filter(|(key, version)| versions.get(key).map(String::as_str) != Some(*version))
        .map(|((source, params), version)| SourceMove {
            source: source.clone(),
            params: params.clone(),
            from: versions.get(&(source.clone(), params.clone())).cloned(),
            to: version.to_string(),
        })
        .collect();
    let decisions = serde_json::json!({
        "target": target,
        "base": base.map(|(base, _)| base.reviewed()),
        "settings": settings,
        "layers": &changes,
        "work": plan.work.iter().map(|b| (&b.step, &b.recipe, &b.key, b.again, &b.digest)).collect::<Vec<_>>(),
        "fetches": plan.fetches.iter().map(|f| (&f.source, &f.version, &f.params, &f.files)).collect::<Vec<_>>(),
        "reads": reads,
    });
    let canonical = serde_json::to_vec(&crate::engine::sorted(decisions)).expect("the decisions are JSON");
    let id = sha256_hex(&canonical)[..12].to_string();

    let (reused, bakes): (Vec<Build>, Vec<Build>) = plan.work.iter().cloned().partition(Build::reused);
    let mut cost = ReviewCost { store_bytes: downloads.bytes + plan.fetch_growth, ..ReviewCost::default() };
    for fetch in &plan.fetches {
        if fetch.bytes.is_none() {
            cost.unknown.size.push(format!("{}@{}", fetch.source, fetch.version));
        }
    }
    cost.upload_bytes +=
        reused.iter().filter_map(|build| build.estimate).map(|estimate| estimate.client_bytes).sum::<u64>();
    for build in &bakes {
        let Some(estimate) = build.estimate else {
            cost.unknown.estimate.push(build.step.clone());
            continue;
        };
        cost.wall_ms += estimate.wall_ms;
        cost.store_bytes += estimate.bytes_out;
        cost.upload_bytes += estimate.client_bytes;
        if estimate.guess {
            cost.unknown.guess.push(build.step.clone());
        }
        match estimate.peak_rss_bytes {
            Some(bytes) => cost.peak_rss_bytes = cost.peak_rss_bytes.max(Some(bytes)),
            None => cost.unknown.peak.push(build.step.clone()),
        }
    }
    let mut machine = machine.clone();
    let planner = bakes_planner(&bakes, &by_name);
    machine.refusals = refusals(&machine, (&bakes, planner.then(planner_missing)), cost.store_bytes);

    let changes_settings = serving.is_some_and(|(serving, _)| serving.settings != *settings);
    let switches = !changes.is_empty() || changes_settings;
    let after = AfterUpdate {
        rollback: base.filter(|_| switches).map(|(base, _)| base.serving.id.clone()),
        collects: rollback
            .filter(|_| switches)
            .map(|(id, rollback)| collects(id, rollback, &serving.iter().map(|(_, files)| *files).collect::<Vec<_>>())),
    };
    Review {
        id,
        target: target.into(),
        base: base.map(|(base, _)| base.serving.id.clone()),
        settings: settings.clone(),
        layers: changes,
        sources,
        keep,
        kept: update.kept.len(),
        retained: serving
            .iter()
            .flat_map(|(r, _)| &r.outputs)
            .filter(|o| update.kept.contains_key(&o.step))
            .map(|o| o.layer.clone())
            .collect(),
        fetches: plan.fetches.clone(),
        bakes,
        reused,
        downloads,
        cost,
        machine,
        after,
        args: Vec::new(),
        contents: Vec::new(),
        coverage: coverage(serving.map(|(r, _)| r), settings),
        added: settings
            .layers
            .iter()
            .filter(|p| !serving.is_some_and(|(r, _)| r.settings.layers.contains(p)))
            .cloned()
            .collect(),
        notes: Vec::new(),
    }
}

/// Device maps also bake `planner/osm`, which belongs to the `osm` layer.
fn bakes_planner(bakes: &[Build], steps: &BTreeMap<&str, &Step>) -> bool {
    bakes.iter().any(|build| steps[build.step.as_str()].layer.name.starts_with("planner/"))
}

/// Why `machine` cannot bake `bakes` and write `store_bytes`; with `planner_missing`, the tools
/// that it lacks for planner steps, also bake those.
fn refusals(
    machine: &MachineCheck,
    (bakes, planner_missing): (&[Build], Option<Vec<String>>),
    store_bytes: u64,
) -> Vec<String> {
    let mut refusals = Vec::new();
    if let Some(missing) = planner_missing.filter(|missing| !missing.is_empty()) {
        refusals
            .push(format!("the planner steps need {}; `obc data setup` shows how to install them", missing.join(", ")));
    }
    if let Some(memory) = machine.memory_bytes {
        for (build, estimate) in bakes.iter().filter_map(|build| Some(build).zip(build.estimate)) {
            if let Some(peak) = estimate.peak_rss_bytes.filter(|peak| *peak > memory) {
                refusals.push(format!(
                    "step `{}` needs about {} of memory{}, and this machine has {}",
                    build.step,
                    size(peak),
                    if estimate.guess { ", a guess from other options" } else { "" },
                    size(memory)
                ));
            }
        }
    }
    refusals.extend(disk_refusal(machine, store_bytes));
    refusals
}

/// Why the disk of the store of `machine` cannot take `store_bytes` more.
pub fn disk_refusal(machine: &MachineCheck, store_bytes: u64) -> Option<String> {
    let free = machine.store_free_bytes.filter(|free| *free < store_bytes.saturating_add(RESERVE))?;
    Some(format!(
        "the store gets about {}, and its disk has {} free and keeps {} free",
        size(store_bytes),
        size(free),
        size(RESERVE)
    ))
}

/// Refuse a run of `what` whose review `id` is not `expect`.
pub fn expect(what: &str, id: &str, expect: Option<&str>) -> Result<(), Error> {
    match expect.filter(|expect| *expect != id) {
        Some(expect) => Err(Code::Usage
            .error(format!("the review of `{what}` is {id}, not {expect}: it changed; nothing changed"))
            .fix("Read the review again: run the same command with `--dry-run` and without `--expect`.")),
        None => Ok(()),
    }
}

/// Refuse an update whose review is not `expect`, or that this machine cannot do. A format change
/// is the publish's to accept: riders meet the format there.
pub fn check(review: &Review, expect: Option<&str>) -> Result<(), Error> {
    self::expect(&review.target, &review.id, expect)?;
    review.machine.refuse("update", "Free space with `obc data clean`, or bake a smaller area.")
}

/// Write `review` to standard output.
pub fn print(review: &Review) {
    let short = |id: &str| id[..12].to_string();
    println!("review {} of {}", review.id, review.target);
    println!("{} · {}", review.coverage.to, review.contents.join(", "));
    if review.coverage.changed {
        let verb = if review.coverage.expansion { "expands" } else { "replaces" };
        println!(
            "{} {verb} {}. Only the selected area will be served.",
            review.coverage.to,
            review.coverage.from.as_deref().unwrap_or_default()
        );
    }
    let cost = &review.cost;
    let fetched: u64 = review.fetches.iter().filter_map(|fetch| fetch.bytes).sum();
    // A planned step can end unchanged and not build, so the counts are upper bounds.
    let summary = format!(
        "build at most {} steps (about {} min), reuse {} from earlier bakes, download {}, {} to {}",
        review.bakes.len(),
        cost.wall_ms.div_ceil(60_000),
        review.reused.len(),
        size(fetched + review.downloads.bytes),
        size(cost.upload_bytes),
        review.target
    );
    let mut rows = vec![vec!["  summary".into(), summary]];
    for layer in &review.layers {
        let reused: Vec<&Build> = review.reused.iter().filter(|build| layer.steps.contains(&build.step)).collect();
        let newest = reused.iter().filter_map(|build| build.built.as_deref()).max().map(|built| &built[..10]);
        let (verb, mut text) = match newest {
            _ if layer.steps.is_empty() => ("drop", layer.text.clone()),
            Some(date) if reused.len() == layer.steps.len() => ("reuse", format!("built {date}; {}", layer.text)),
            Some(date) => ("build", format!("{}; reuses {} steps built {date}", layer.text, reused.len())),
            None => ("build", layer.text.clone()),
        };
        if !layer.leaves.is_empty() {
            text += &format!("; at most {} leaves", layer.leaves.len());
        }
        if !layer.partitions.is_empty() {
            text += &format!("; at most the partitions {}", layer.partitions.join(", "));
        }
        if !layer.readers.is_empty() {
            text += &format!("; read by {}", layer.readers.join(", "));
        }
        rows.push(vec![format!("  {verb}"), layer.layer.clone(), text]);
    }
    for source in &review.sources {
        let params: Vec<String> = source.params.iter().map(|(name, value)| format!("{name}={value}")).collect();
        let from = source.from.as_deref().map_or("new".into(), crate::prepared::show);
        rows.push(vec![
            "  source".into(),
            format!("{} {}", source.source, params.join(" ")).trim().into(),
            format!("{from} → {}", crate::prepared::show(&source.to)),
        ]);
    }
    for kept in &review.keep {
        rows.push(vec!["  keep".into(), kept.layer.clone(), kept.text.clone()]);
    }
    for note in &review.notes {
        rows.push(vec!["  note".into(), note.layer.clone(), note.text.clone()]);
    }
    rows.push(vec!["  keep".into(), format!("{} outputs by reference", review.kept)]);
    let mut text = format!(
        "{} fetches, {} downloads, {} into the store",
        review.fetches.len(),
        review.downloads.files,
        size(cost.store_bytes)
    );
    if let Some(peak) = cost.peak_rss_bytes {
        // The peak of a guess is copied from its build, not scaled: the true peak can be higher.
        let about = if cost.unknown.guess.is_empty() { "" } else { "about " };
        text += &format!(", peak {about}{} memory", size(peak));
    }
    let Unknown { estimate, peak, guess, size: sizes } = &cost.unknown;
    let unknown: Vec<String> = [
        (estimate.len(), "builds without an estimate"),
        (guess.len(), "builds guessed from other options"),
        (peak.len(), "builds without a RAM estimate"),
        (sizes.len(), "fetches of unknown size"),
    ]
    .into_iter()
    .filter(|(count, _)| *count > 0)
    .map(|(count, what)| format!("{count} {what}"))
    .collect();
    if !unknown.is_empty() {
        text += &format!("; {}", unknown.join(", "));
    }
    rows.push(vec!["  cost".into(), text]);
    let machine = review.machine.text();
    rows.push(vec!["  machine".into(), machine]);
    let mut after = match &review.after.rollback {
        Some(rollback) => format!("a new release; rollback {}", short(rollback)),
        None if review.layers.is_empty() && review.base.is_some() => "the serving release".into(),
        None => "a new release".into(),
    };
    if let Some(collects) = &review.after.collects {
        after += &format!(
            "; the collection drops {}: up to {} keys, {}",
            short(&collects.release),
            collects.keys,
            size(collects.bytes)
        );
    }
    rows.push(vec!["  after".into(), after]);
    rows.push(vec!["  start".into(), format!("obc data {}", review.args.join(" "))]);
    print_table(&rows);
}

fn text(cause: &Cause) -> String {
    match cause {
        Cause::Stale { cause } => cause.text(),
        Cause::Named => "named by --only".into(),
        Cause::Off => "no step makes it".into(),
        Cause::Unheld => "a bake reads files of it that only a store holds".into(),
    }
}

/// `bytes` in GiB or MiB.
fn size(bytes: u64) -> String {
    match bytes {
        bytes if bytes >= 1 << 30 => format!("{:.1} GiB", bytes as f64 / (1u64 << 30) as f64),
        bytes => format!("{:.1} MiB", bytes as f64 / (1u64 << 20) as f64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_without_a_planner_tool_cannot_bake_planner_steps() {
        let machine = MachineCheck::default();
        let refused = refusals(&machine, (&[], Some(vec!["Java 21+".into(), "Maven".into()])), 0);
        assert_eq!(refused, ["the planner steps need Java 21+, Maven; `obc data setup` shows how to install them"]);
        assert!(refusals(&machine, (&[], None), 0).is_empty(), "an update without planner steps");
    }

    #[test]
    fn a_device_update_that_bakes_planner_osm_needs_no_planner_tool() {
        use crate::engine::tests::{step, TEST};
        use crate::engine::{Layer, Run, PASS};
        static OSM: Layer = Layer { name: "osm", ..TEST };
        let osm = Step { layer: &OSM, ..step("planner/osm", Vec::new(), "osm.pbf", Run::Rust(&PASS)) };
        let build = |step: &str| Build {
            step: step.into(),
            recipe: String::new(),
            key: None,
            estimate: None,
            again: false,
            built: None,
            digest: None,
        };
        assert!(!bakes_planner(&[build("planner/osm")], &BTreeMap::from([("planner/osm", &osm)])));
    }
}
