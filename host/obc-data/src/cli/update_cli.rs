//! `obc data update TARGET`: make a target serve its settings. It reviews what is stale, bakes it,
//! keeps the rest of the serving release by reference, publishes the new release and switches to
//! it.

mod review;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use clap::Args;
use schemars::JsonSchema;
use serde::Serialize;

use super::setup_cli::planner_missing;
use super::{listing, Code, Error};
use crate::collection::{self, Collected};
use crate::engine::changes::{self, Update};
use crate::engine::plan::{outputs, Fetch, Kept};
use crate::engine::runs::{self, Context, Event, Limits, Phase, Run};
use crate::engine::{select_layer, Input, InputKind, Step};
use crate::fetch::http::Http;
use crate::lock::{self, Held};
use crate::prepared::Prepared as Producer;
use crate::product::{Inputs, Product, RequestKey, Wanted};
use crate::ready::{self, Next, Wait};
use crate::regions::{Area, Bbox, Region, Regions};
use crate::release::{self, Fetched, FetchedFile, File, Files, Output, Release, Serving};
use crate::settings::Settings;
use crate::sources::{compare_versions, FetchKind, Registry, Source};
use crate::store::{sorted, Store};
use crate::target::{Tag, Target};
pub use review::{disk_refusal, expect, AfterUpdate, Downloads, MachineCheck, Review};

#[derive(Args)]
pub struct UpdateArgs {
    /// The target, as `data/targets.toml` names it.
    target: String,
    /// A region of `data/regions/`, or Geofabrik paths joined by `,`.
    #[arg(long, conflicts_with = "bbox")]
    region: Option<String>,
    /// A box: west,south,east,north in degrees.
    #[arg(long = "box", allow_hyphen_values = true)]
    bbox: Option<String>,
    /// Include device maps (device), trailview, trailview-canopy (forest), snow, climate, route-facts or route-sources.
    #[arg(long)]
    add: Vec<String>,
    /// Remove an addition. Map, routing and search are always included.
    #[arg(long)]
    remove: Vec<String>,
    /// Read this version of a source in this update: every fetch of it, so every area reads one day.
    #[arg(long, value_name = "SOURCE@VERSION", value_parser = named_version)]
    source: Vec<(String, String)>,
    /// Bake these layers again, also when they are not stale, with the stale layers that they read.
    /// No source that is fetched moves unless `--source` names it: a newer `start` waits, and a new
    /// area reads the newest version that the serving release read of the source.
    #[arg(long, value_delimiter = ',')]
    only: Vec<String>,
    /// Catch up terrain or trailview to the served road data in a normal update.
    #[arg(long, value_name="terrain|trailview", conflicts_with_all=["only","source","region","bbox","add","remove"])]
    refresh: Option<String>,
    /// Make the review in a run: fetch what it reads, write it, and bake nothing.
    #[arg(long)]
    dry_run: bool,
    /// Start only when the review has this id, as `--dry-run` showed it.
    #[arg(long, value_name = "ID", conflicts_with = "dry_run")]
    expect: Option<String>,
}

impl UpdateArgs {
    /// The arguments after `obc data` of the update with these settings.
    fn settings(&self) -> Vec<String> {
        let mut args: Vec<String> = ["update", &self.target].map(String::from).into();
        let mut flag = |name: &str, value: &str| args.extend([format!("--{name}"), value.to_string()]);
        self.region.iter().for_each(|region| flag("region", region));
        self.bbox.iter().for_each(|bbox| flag("box", bbox));
        self.add.iter().for_each(|layer| flag("add", layer));
        self.remove.iter().for_each(|layer| flag("remove", layer));
        self.source.iter().for_each(|(source, version)| flag("source", &format!("{source}@{version}")));
        if !self.only.is_empty() {
            flag("only", &self.only.join(","));
        }
        if let Some(refresh) = &self.refresh {
            flag("refresh", refresh);
        }
        args
    }

    pub(super) fn intent(&self) -> Intent {
        let mut review_args = self.settings();
        review_args.push("--dry-run".into());
        Intent {
            review_args,
            only: self.only.clone(),
            refresh: self.refresh.clone(),
            sources: self.source.clone(),
            planning: self.dry_run,
        }
    }

    /// The arguments after `obc data` that start the update of `review`.
    fn args(&self, review: &Review) -> Vec<String> {
        let mut args = self.settings();
        args.extend(["--expect".into(), review.id.clone()]);
        args
    }

    fn asked(&self) -> Asked {
        Asked {
            sources: self.source.clone(),
            only: self.only.clone(),
            refresh: self.refresh.clone(),
            expect: self.expect.clone(),
        }
    }
}

/// A fresh review replays all edits and pins, never the previous approval.
#[derive(Serialize, JsonSchema)]
pub struct Intent {
    pub review_args: Vec<String>,
    pub only: Vec<String>,
    pub refresh: Option<String>,
    pub sources: Vec<(String, String)>,
    pub planning: bool,
}

pub(super) fn named_version(text: &str) -> Result<(String, String), String> {
    let (source, version) = text.split_once('@').ok_or("give SOURCE@VERSION")?;
    Ok((source.into(), version.into()))
}

/// What the person asks of an update besides its settings.
#[derive(Debug, Default)]
pub(super) struct Asked {
    /// The versions of `--source`.
    pub sources: Vec<(String, String)>,
    pub only: Vec<String>,
    pub refresh: Option<String>,
    pub expect: Option<String>,
}

/// What an update did.
#[derive(Debug)]
pub struct Updated {
    pub target: String,
    /// The id of the review that the update did.
    pub review: String,
    /// The release that the target serves now.
    pub serving: String,
    /// The release that it served before; `null` when it served nothing or the update changed
    /// nothing.
    pub rollback: Option<String>,
    /// The steps that the run baked or found in the store, in dependency order.
    pub baked: Vec<Baked>,
    /// The number of outputs that the release keeps by reference.
    pub kept: usize,
    /// What the collection after the switch did; `null` without a switch.
    pub collection: Option<Collected>,
}

#[derive(Debug)]
pub struct Baked {
    pub step: String,
    pub key: String,
    pub reused: bool,
    /// It kept its output of the serving release.
    pub unchanged: bool,
}

pub fn command(
    root: &Path,
    (products, producers): (&[&dyn Product], &[&dyn Producer]),
    args: UpdateArgs,
    json: bool,
) -> Result<(), Error> {
    let store = Store::open()?;
    let target = crate::target::find(root, &args.target, &store).map_err(|e| Code::Usage.error(e))?;
    if let Target::R2(_) = target {
        return Err(Code::Usage
            .error(format!("`{}` is an R2 bucket: an update bakes only into a folder; nothing changed", args.target))
            .fix(format!(
                "Bake this computer, then publish what it serves: `obc data publish {} --dry-run`.",
                args.target
            )));
    }
    // A step reads a kept output from the target when this store lacks it.
    let store = store.reading(&target);
    let http = Http::new();
    let edit = |settings: &mut Settings| edit(root, products, &args, settings);
    let target = (args.target.as_str(), &target);
    let asked = args.asked();
    let code = (products, producers);
    if args.dry_run {
        let work = |run: &mut Run| plan(root, &store, &http, target, code, edit, &args, run);
        if let Some(done) = super::api::detached(&store, work, review::print) {
            return done;
        }
        return super::api::start(&store, &args.intent().review_args, None, json);
    }
    let work = |run: &mut Run| update(root, &store, &http, target, code, edit, &asked, None, run);
    if let Some(done) = super::api::detached(&store, work, print) {
        return done;
    }
    let mut prepared = prepare(root, &store, &http, target, code, edit, &asked, (None, planner_missing), None)?;
    prepared.review.args = args.args(&prepared.review);
    review::check(&prepared.review, asked.expect.as_deref())?;
    super::api::start(&store, &prepared.review.args, Some(&prepared.review.id), json)
}

/// Plan the update of `target` in `run`: fetch what its listing reads, and write the review to
/// `runs/<id>/review.json`, where `runs RUN` gives it. It takes no lock: it writes nothing to the
/// target, and a download locks its own file in the store. It bakes nothing.
#[allow(clippy::too_many_arguments)]
fn plan(
    root: &Path,
    store: &Store,
    http: &Http,
    target: (&str, &Target),
    code: (&[&dyn Product], &[&dyn Producer]),
    edit: impl FnOnce(&mut Settings) -> Result<(), Error>,
    args: &UpdateArgs,
    run: &mut Run,
) -> Result<Review, Error> {
    let asked = args.asked();
    let mut prepared = prepare(root, store, http, target, code, edit, &asked, (None, planner_missing), Some(run))?;
    prepared.review.args = args.args(&prepared.review);
    let file = store.run(run.id()).join(runs::REVIEW);
    let bytes = serde_json::to_vec(&prepared.review).expect("a review serializes");
    crate::store::write_atomic(&file, &bytes).map_err(|e| Code::Failed.error(e))?;
    Ok(prepared.review)
}

/// What `obc data update --json` writes: the run that it started.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Started {
    pub run: String,
    /// The id of the review that the run does; `null` for `--dry-run`, whose run makes the review.
    pub review: Option<String>,
}

/// Write what an update did.
fn print(updated: &Updated) {
    for baked in &updated.baked {
        let verb = match (baked.unchanged, baked.reused) {
            (true, _) => "unchanged",
            (false, true) => "reused",
            (false, false) => "baked",
        };
        println!("{verb:<9} {}  {}", &baked.key[..12], baked.step);
    }
    match &updated.rollback {
        Some(rollback) => println!(
            "{} serves release {}; rollback {}; {} outputs kept",
            updated.target,
            &updated.serving[..12],
            &rollback[..12],
            updated.kept
        ),
        None => println!("{} serves release {}", updated.target, &updated.serving[..12]),
    }
    println!("review {}", updated.review);
    if let Some(collected) = &updated.collection {
        println!("{}", collected.text());
    }
}

/// What an update reads and decides before it changes anything.
pub(super) struct Prepared {
    pub review: Review,
    base: Option<(Serving, Tag)>,
    serving: Option<Release>,
    /// The lists of the serving release.
    served: Option<Files>,
    settings: Settings,
    sources: Vec<Source>,
    steps: Vec<Step>,
    update: Update,
}

/// Update `target` with the settings of its serving release after `edit`, when the review passes
/// [`review::check`]. The update that started `run` checked the tools of the planner steps.
#[allow(clippy::too_many_arguments)]
pub(super) fn update(
    root: &Path,
    store: &Store,
    http: &Http,
    target: (&str, &Target),
    code: (&[&dyn Product], &[&dyn Producer]),
    edit: impl FnOnce(&mut Settings) -> Result<(), Error>,
    asked: &Asked,
    machine: Option<&MachineCheck>,
    run: &mut Run,
) -> Result<Updated, Error> {
    locked(store, target, run, |run, held| {
        let prepared = prepare(root, store, http, target, code, edit, asked, (machine, Vec::new), Some(run))?;
        if !held.holds()? {
            return Err(lost(&format!("target `{}`", target.0)));
        }
        review::check(&prepared.review, asked.expect.as_deref())?;
        apply(root, store, http, target, code.0, prepared, (run, held))
    })
}

/// Do `work` while the run holds the lock of `target`, which is free again at the end. SIGINT and
/// SIGTERM stop the run, so it frees the lock. A lock that a run of this machine in `store` kept when
/// its process ended, the run takes over.
pub(super) fn locked<T>(
    store: &Store,
    (name, target): (&str, &Target),
    run: &mut Run,
    work: impl FnOnce(&mut Run, &Held) -> Result<T, Error>,
) -> Result<T, Error> {
    locked_as(store, (&format!("target `{name}`"), &format!("obc data unlock {name}")), target, run, work)
}

/// [`locked`] for the lock of `target`, which messages name `label` and `unlock` frees.
pub(super) fn locked_as<T>(
    store: &Store,
    (label, unlock): (&str, &str),
    target: &Target,
    run: &mut Run,
    work: impl FnOnce(&mut Run, &Held) -> Result<T, Error>,
) -> Result<T, Error> {
    crate::engine::runs::stop_on_signals();
    let taken = match Held::take(target, run.id()) {
        Err(lock::Refused::Held(holder)) if runs::died(store, &holder) => {
            Held::take_over(target, run.id(), Some(&holder)).map(|held| (held, Some(holder.run)))
        }
        taken => taken.map(|held| (held, None)),
    };
    let (held, over) = taken.map_err(|refused| match refused {
        lock::Refused::Held(holder) => Code::Blocked
            .error(format!("{label}: {}", lock::held_by(&holder)))
            .fix(format!("Wait for that run to end. When it stopped without freeing the lock, free it: `{unlock}`.")),
        lock::Refused::Failed(e) => Code::Failed
            .error(format!("{label}: {e}"))
            .fix(format!("Read {} of the target: another build of `obc data` can have written it, and a run can hold it. Wait for that run, or use that build.", lock::LOCK)),
    })?;
    if let Some(dead) = over {
        run.line(&format!("{label}: run {dead} ended without freeing the lock; this run took it over"))?;
    }
    let result = work(run, &held);
    let (stays, fix) = match held.release() {
        Ok(()) => return result,
        // The lock is not this run's to free.
        Err(lock::Refused::Held(holder)) => (
            format!("another run took the lock of {label} before this run freed it: {}", lock::held_by(&holder)),
            "Run `obc data` to see the run that holds it.".to_string(),
        ),
        Err(lock::Refused::Failed(e)) => {
            (format!("the lock of {label} stays taken: {e}"), format!("Free it: `{unlock}`."))
        }
    };
    Err(match result {
        Ok(_) => Code::Failed.error(stays).fix(fix),
        Err(mut error) => {
            (error.message, error.fix) = (format!("{}; {stays}", error.message), format!("{} {fix}", error.fix));
            error
        }
    })
}

/// The products whose release the target `name` needs: a target that needs no device catalogue
/// ([`crate::target::needs_device`]) needs no product of that pointer.
pub(super) fn needed<'a>(
    root: &Path,
    name: &str,
    products: &'a [&'a dyn Product],
) -> impl Iterator<Item = &'a dyn Product> + 'a {
    let device = crate::target::needs_device(root, name);
    products.iter().copied().filter(move |product| device || product.pointer().key != release::POINTERS[0])
}

/// Enter `phase`, after a check that nothing stopped the run and that it still holds the lock.
pub(super) fn enter(work: (&mut Run, &Held), name: &str, phase: Phase) -> Result<(), Error> {
    enter_as(work, (&format!("target `{name}`"), &format!("obc data update {name}")), phase)
}

/// [`enter`] for the lock that messages name `label`, of a run that `again` does again.
pub(super) fn enter_as(
    (run, held): (&mut Run, &Held),
    (label, again): (&str, &str),
    phase: Phase,
) -> Result<(), Error> {
    if run.stopping() {
        return Err(Code::Failed
            .error(format!("the run stopped before the phase {phase}; nothing more changed"))
            .fix(format!("Run `{again}` again: it keeps what this run did.")));
    }
    run.record(&Event::Phase { phase })?;
    match held.holds()? {
        true => Ok(()),
        false => Err(lost(label)),
    }
}

/// The error of a run whose lock, which messages name `label`, another run took.
pub(super) fn lost(label: &str) -> Error {
    Code::Failed
        .error(format!("another run took the lock of {label}; this run stopped before it changed more"))
        .fix("Run `obc data` to see the run that holds it.")
}

/// Read the serving release of `target`, apply `edit` to its settings, list the steps and review
/// them. Only the fetches that a step list needs to be listed run, into the store; `run` records
/// them. The review checks `machine`, or else this machine after the listing, and asks
/// `planner_missing` when it bakes planner steps.
#[allow(clippy::too_many_arguments)]
pub(super) fn prepare(
    root: &Path,
    store: &Store,
    http: &Http,
    (name, target): (&str, &Target),
    (products, producers): (&[&dyn Product], &[&dyn Producer]),
    edit: impl FnOnce(&mut Settings) -> Result<(), Error>,
    asked: &Asked,
    (machine, planner_missing): (Option<&MachineCheck>, fn() -> Vec<String>),
    mut run: Option<&mut Run>,
) -> Result<Prepared, Error> {
    let base = release::serving(target)?;
    let serving = base.as_ref().map(|(serving, _)| read(name, target, &serving.serving.id)).transpose()?;
    let mut settings = serving.as_ref().map(|release| release.settings.clone()).unwrap_or_default();
    edit(&mut settings)?;
    let same_region = |release: &Release| {
        release.settings.region == settings.region && release.settings.definitions == settings.definitions
    };
    let same_region = serving.as_ref().is_some_and(same_region);
    if !same_region && (asked.refresh.is_some() || !asked.only.is_empty()) {
        return Err(Code::Usage
            .error("A selective update needs the serving region unchanged.")
            .fix("Run a normal update of the region first."));
    }
    if settings.region.is_empty() {
        return Err(Code::Usage
            .error(format!("target `{name}` has no region"))
            .fix(format!("Name one: `obc data update {name} --region ID` or `--box W,S,E,N`.")));
    }
    let rollback_id = base.as_ref().and_then(|(serving, _)| serving.rollback.as_ref()).map(|role| role.id.as_str());
    let rollback = rollback_id.map(|id| read(name, target, id)).transpose()?;
    let load = |release: &Release| {
        release.load(release::in_store(store)).map_err(|e| Code::Failed.error(format!("target `{name}`: {e}")))
    };
    let served = serving.as_ref().map(load).transpose()?;
    let rollback = rollback.as_ref().map(load).transpose()?;
    let regions = settings.regions().map_err(|e| Code::InvalidData.error(e))?;
    let sources = Registry::load(root).map_err(|e| Code::InvalidData.error(e))?.sources;
    let mut inputs =
        Inputs::new(settings.clone(), serving.as_ref().map(Release::versions).unwrap_or_default(), &sources);
    choose(asked, &sources, &mut inputs)?;

    if let Some(run) = run.as_deref_mut() {
        run.record(&Event::Settings { region: settings.region.clone(), parts: settings.layers.clone() })?;
        run.record(&Event::Phase { phase: Phase::Prepare })?;
    }
    crate::prepared::resolve(http.roots(), (&sources, producers), &mut inputs)?;
    let listed = {
        let mut fetch = listing::fetcher(root, store, http, &sources, run, true);
        // The listing asks for what the store lacks.
        let refetch = |wanted: &Wanted| {
            if let Some(version) = &wanted.version {
                let (source, params) = (wanted.source.clone(), wanted.params.clone());
                let wanted = Fetch { source, version: version.clone(), params, ..Fetch::default() };
                refetchable(store, &wanted, serving.as_ref(), &sources)?;
            }
            let named = asked
                .sources
                .iter()
                .find(|named| Some(&named.1) == wanted.version.as_ref() && named.0 == wanted.source);
            fetch(wanted).map_err(|error| match named {
                // A fetch error can end in a hint after the status.
                Some((source, version)) if error.message.contains("HTTP 404") => Code::Blocked
                    .error(format!("upstream no longer gives {source}@{version}: {}", error.message))
                    .fix(format!("Name a version that upstream still gives: `--source {source}@VERSION`.")),
                _ => error,
            })
        };
        listing::steps(root, products, &mut inputs, &regions, store, false, refetch)?
    };
    crate::prepared::named(&listed.steps, &sources).map_err(|e| {
        Code::Failed.error(e).fix("The code of the product is wrong, not the data: name the files that the step reads.")
    })?;
    if !listed.blocked.is_empty() {
        let reasons: Vec<String> =
            listed.blocked.iter().map(|b| format!("{} ({}): {}", b.layer, b.step, b.reason)).collect();
        return Err(Code::Blocked.error(format!("layers cannot be planned: {}", reasons.join("; "))));
    }
    let unread = asked.sources.iter().find(|(id, _)| !inputs.requests.borrow().iter().any(|(read, _)| read == id));
    if let Some((id, _)) = unread {
        return Err(Code::Usage
            .error(format!("--source: no step of this update reads `{id}`"))
            .fix("Drop the flag, or name a source that the layers of the target read."));
    }
    let release: BTreeMap<&str, &Output> =
        served.iter().flat_map(|files| &files.outputs).map(|output| (output.step.as_str(), output)).collect();
    let mut deferred = if same_region { crate::product::refreshes(products) } else { Vec::new() };
    let refresh = if let Some(name) = &asked.refresh {
        let rule = deferred
            .iter()
            .find(|r| r.name == name && listed.steps.iter().any(|s| s.reads().any(|input| r.applies(s, input))))
            .copied()
            .ok_or_else(|| Code::Usage.error(format!("No refresh `{name}` is available on this target.")))?;
        deferred.retain(|r| r.name != name);
        Some(rule)
    } else {
        None
    };
    let update = changes::update(store, &listed.steps, &release, &asked.only, &deferred)?;
    if let Some(rule) = refresh {
        if !update.kept.contains_key(rule.input) && !update.unheld.contains(rule.input) {
            return Err(Code::Blocked
                .error(format!("The refresh input `{}` changed.", rule.input))
                .fix("Run a normal update first."));
        }
    }
    same_bytes(store, &listed.steps, &update.kept, served.iter().flat_map(|files| &files.sources))?;
    for fetch in &update.plan.fetches {
        refetchable(store, fetch, serving.as_ref(), &sources)?;
    }
    let downloads = downloads(store, &listed.steps, &update);
    let machine = match machine {
        Some(machine) => machine.clone(),
        None => MachineCheck::this(store)?,
    };
    let mut review = review::review(review::Parts {
        target: name,
        base: base.as_ref(),
        serving: serving.as_ref().zip(served.as_ref()),
        rollback: rollback_id.zip(rollback.as_ref()),
        settings: &settings,
        steps: &listed.steps,
        update: &update,
        downloads,
        machine: &machine,
        planner_missing,
    });
    review.notes = listed.notes;
    review.contents = super::choices::contents(products, &settings.layers);
    Ok(Prepared { review, base, serving, served, settings, sources, steps: listed.steps, update })
}

/// Give `inputs` the versions that `asked` names: each `--source`, and under `--only` or `--refresh` the version
/// that the serving release read of each fetch of a source that is not prepared, and for a fetch
/// that it did not read the newest version that it read of the source.
pub(super) fn choose(asked: &Asked, sources: &[Source], inputs: &mut Inputs) -> Result<(), Error> {
    for (id, version) in &asked.sources {
        let flag = format!("--source {id}@{version}");
        let source = sources
            .iter()
            .find(|source| &source.id == id)
            .ok_or_else(|| Code::Usage.error(format!("{flag}: no source `{id}` in data/sources.toml")))?;
        if source.fetch.kind == FetchKind::Prepared {
            return Err(Code::Usage
                .error(format!("{flag}: `{id}` is a prepared source"))
                .fix("An update reads the newest prepared version of the archive: drop the flag."));
        }
        crate::fetch::check_version(source, version).map_err(|e| Code::Usage.error(format!("{flag}: {e}")))?;
        if inputs.chosen.insert(id.clone(), version.clone()).is_some_and(|other| &other != version) {
            return Err(Code::Usage.error(format!("{flag}: another `--source` names another version of `{id}`")));
        }
    }
    if asked.only.is_empty() && asked.refresh.is_none() {
        return Ok(());
    }
    let fetched = |id: &str| sources.iter().any(|s| s.id == id && s.fetch.kind != FetchKind::Prepared);
    for ((id, params), version) in &inputs.serving {
        if !fetched(id) || asked.sources.iter().any(|(named, _)| named == id) {
            continue;
        }
        inputs.resolved.insert((id.clone(), params.clone()), version.clone());
        let newest = inputs.chosen.entry(id.clone()).or_insert_with(|| version.clone());
        if compare_versions(version, newest).is_gt() {
            *newest = version.clone();
        }
    }
    Ok(())
}

/// Refuse a step that bakes and reads other bytes of a fetch in the store than the serving release
/// read: the release of another machine and the one of this machine would not agree.
fn same_bytes<'a>(
    store: &Store,
    steps: &[Step],
    kept: &Kept,
    read: impl Iterator<Item = &'a Fetched>,
) -> Result<(), Error> {
    let read: Vec<&Fetched> = read.collect();
    for input in steps.iter().filter(|step| !kept.contains_key(&step.name)).flat_map(|step| &step.inputs) {
        let Input::Snapshot { source, version, params, .. } = input else { continue };
        let fetch = |fetched: &&&Fetched| {
            (&fetched.source, &fetched.version, &fetched.params) == (source, version, &sorted(params))
        };
        let (Some(fetched), Some(record)) = (read.iter().find(fetch), store.snapshot(source, version)?) else {
            continue;
        };
        for file in &fetched.files {
            let Some(held) = record.files.iter().find(|held| held.name == file.name) else { continue };
            if held.size != file.size || held.sha256 != file.sha256 {
                return Err(Code::VerifyFailed
                    .error(format!(
                        "the store holds other bytes of {} of {source}@{version} than the serving release read; nothing changed",
                        file.name
                    ))
                    .fix(format!(
                        "Upstream gave this machine other bytes for this version than the machine that made the release: \
                         run the update on that machine, or move `{source}` to another version."
                    )));
            }
        }
    }
    Ok(())
}

/// Refuse `fetch`, which the store lacks, when the serving release read its version and a capture
/// cannot give it: this machine cannot get that version again. One version of such a source names
/// all its requests, such as the tiles of a national terrain model, so the params do not count.
fn refetchable(store: &Store, fetch: &Fetch, serving: Option<&Release>, sources: &[Source]) -> Result<(), Error> {
    let Some(source) = sources.iter().find(|source| source.id == fetch.source) else { return Ok(()) };
    let newest_only = source.fetch.kind == FetchKind::Capture;
    let read = |serving: &&Release| {
        serving.sources.iter().any(|read| (&read.source, &read.version) == (&fetch.source, &fetch.version))
    };
    let Some(serving) = serving.filter(|serving| newest_only && read(serving)) else { return Ok(()) };
    if crate::fetch::capture::can_fetch(store, source, &fetch.version)? {
        return Ok(());
    }
    let (id, version) = (&source.id, &fetch.version);
    Err(Code::Blocked
        .error(format!(
            "this machine cannot fetch {id}@{version}, which the serving release read: upstream gives only its \
             newest version; nothing changed"
        ))
        .fix(format!(
            "Run this update on `{}`, whose store has {id}@{version}. Or move `{id}` to the version of today: \
             `--source {id}@{}`.",
            serving.machine,
            crate::date::format(crate::date::today())
        )))
}

/// What this machine downloads from the target: the files of kept steps that a step that bakes
/// reads, and that the store lacks.
fn downloads(store: &Store, steps: &[Step], update: &Update) -> review::Downloads {
    let mut objects: BTreeMap<&str, u64> = BTreeMap::new();
    for step in update.plan.builds().filter_map(|build| steps.iter().find(|step| step.name == build.step)) {
        for input in &step.inputs {
            let Input::Step { name, files } = input else { continue };
            let Some(output) = update.kept.get(name) else { continue };
            objects
                .extend(select_layer(&output.files, files).0.into_iter().map(|file| (file.sha256.as_str(), file.size)));
        }
    }
    objects.retain(|sha256, _| !store.has(sha256));
    review::Downloads { files: objects.len() as u64, bytes: objects.values().sum() }
}

/// Bake, publish and switch as `prepared` says, then collect.
fn apply(
    root: &Path,
    store: &Store,
    http: &Http,
    (name, target): (&str, &Target),
    products: &[&dyn Product],
    prepared: Prepared,
    (run, held): (&mut Run, &Held),
) -> Result<Updated, Error> {
    let Prepared { review, base, serving, served: files, settings, sources, steps, mut update } = prepared;
    enter((run, held), name, Phase::Build)?;
    let served = files.iter().flat_map(|files| &files.outputs).map(|output| (output.step.as_str(), output)).collect();
    let context = Context {
        store,
        root,
        sources: &sources,
        http,
        kept: &update.kept,
        served: &served,
        limits: Limits::machine(),
    };
    // The fetches first: upstream too must give the bytes that the serving release read.
    let _using = store.using()?;
    run.fetch(&context, &update.plan).map_err(|e| Code::RunFailed.error(e))?;
    same_bytes(store, &steps, &update.kept, files.iter().flat_map(|files| &files.sources))?;
    let built = run.build_fetched(&context, &steps, &update.plan).map_err(|e| Code::RunFailed.error(e))?;
    // An unchanged step is kept by reference.
    update.kept.extend(built.iter().filter_map(|built| Some((built.receipt.step.clone(), built.kept.clone()?))));
    let baked = built.into_iter().map(|built| Baked {
        unchanged: built.kept.is_some(),
        step: built.receipt.step,
        key: built.receipt.key,
        reused: built.reused,
    });
    let mut outputs = outputs(store, &steps, &update.kept)?
        .ok_or_else(|| Code::Failed.error("the store lacks the output of a step after the run"))?;
    outputs.sort_by(|a, b| a.step.cmp(&b.step));
    let fetched = reads(store, &outputs, files.as_ref())?;
    // A product that the settings switch off has no pointer and nothing to verify in the release.
    let products: Vec<&dyn Product> = products.iter().copied().filter(|product| product.on(&settings)).collect();
    let next = compose(&products, settings, outputs, fetched)?;
    let mut updated = Updated {
        target: name.into(),
        review: review.id,
        serving: String::new(),
        rollback: None,
        baked: baked.collect(),
        kept: update.kept.len(),
        collection: None,
    };
    if serving.as_ref().is_some_and(|serving| serving.serves_as(&next)) {
        let (current, _) = base.as_ref().expect("a serving release has a base");
        updated.serving = current.serving.id.clone();
        return Ok(updated);
    }

    let again = format!("obc data update {name}");
    let id = deliver(
        (root, store, http),
        (name, target, &again),
        &products,
        (serving.as_ref(), &next, base.as_ref()),
        None,
        (run, held),
    )?;
    // The switch is done: a lock that is lost now stops only the collection.
    let label = format!("target `{name}`");
    let since = base.as_ref().map(|(base, _)| base.serving.since.as_str());
    let holds = || match held.holds()? {
        true => Ok(()),
        false => Err(lost(&label).message),
    };
    let collected = match enter_as((run, held), (&label, &again), Phase::Collect).and_then(|()| Ok(target.now()?)) {
        Ok(now) => collection::collect((target, store), since, now, &holds),
        Err(error) => Collected { stopped: Some(error.message), ..Collected::default() },
    };
    updated.collection = Some(collected);
    updated.rollback = base.map(|(base, _)| base.serving.id);
    updated.serving = id;
    Ok(updated)
}

/// Verify `next` with `products`, give `target` the keys that it lacks, as [`release::publish`]
/// says of `lacks`, and switch it from `base` to `next`: the end of an update and of a publish.
/// The fix of a run that stops names `again`.
pub(super) fn deliver(
    (root, store, http): (&Path, &Store, &Http),
    (name, target, again): (&str, &Target, &str),
    products: &[&dyn Product],
    (serving, next, base): (Option<&Release>, &Release, Option<&(Serving, Tag)>),
    lacks: Option<&BTreeMap<String, u64>>,
    (run, held): (&mut Run, &Held),
) -> Result<String, Error> {
    let label = format!("target `{name}`");
    enter_as((run, held), (&label, again), Phase::Verify)?;
    for product in products {
        let failed =
            |e: String| Code::VerifyFailed.error(format!("product `{}`: {e}; nothing changed", product.name()));
        product.verify(root, serving, next, store).map_err(failed)?;
    }
    enter_as((run, held), (&label, again), Phase::Upload)?;
    let id = release::publish(target, store, next, lacks, products)?;
    let wait = matches!(target, Target::R2(_)).then_some(Wait::RUN);
    switch_to((name, target, again), base, &id, http, wait, (run, held))?;
    Ok(id)
}

/// The error of a switch whose `release.json` another writer changed.
fn changed(name: &str, again: &str) -> Error {
    Code::Failed
        .error(format!("release.json of `{name}` changed during the run; nothing switched"))
        .fix(format!("Run `{again}` again: it keeps what this run did."))
}

/// Switch `target` from `base` to the published release `id`. With `wait`, as for an R2 target:
/// `release.json` names the release as `next` first, and the switch waits until the follower of the
/// target serves its planner release. A wait that ends without that takes `next` out, and the
/// target stays as it was. A target that serves nothing does not wait: no client has a release that
/// the switch could break.
pub(super) fn switch_to(
    (name, target, again): (&str, &Target, &str),
    base: Option<&(Serving, Tag)>,
    id: &str,
    http: &Http,
    wait: Option<Wait>,
    (run, held): (&mut Run, &Held),
) -> Result<(), Error> {
    let next = match (wait, base) {
        (Some(wait), Some(base)) => Some(router_ready((name, target, again), (base, id), http, wait, (run, held))?),
        _ => None,
    };
    enter_as((run, held), (&format!("target `{name}`"), again), Phase::Switch)?;
    let switched = match next {
        Some(next) => next.switch(id)?,
        None => release::switch(target, base, id)?,
    };
    if !switched {
        return Err(changed(name, again));
    }
    run.record(&Event::Switched { release: id.into() })?;
    run.sync()?;
    Ok(())
}

/// Name the release `id` as `next` in `release.json` of `target`, which is the one of `base`, and
/// ask the follower each `wait.every` until it serves the planner release of `id`. The status of the
/// run carries each new answer. A stop of the run, a lost lock or `wait.give_up` ends the wait
/// without a switch.
fn router_ready<'a>(
    (name, target, again): (&str, &'a Target, &str),
    (base, id): (&(Serving, Tag), &str),
    http: &Http,
    wait: Wait,
    (run, held): (&mut Run, &'a Held),
) -> Result<Next<'a>, Error> {
    enter_as((run, held), (&format!("target `{name}`"), again), Phase::RouterReady)?;
    let url = ready::url(target, id).map_err(|e| Code::Failed.error(format!("release {}: {e}", &id[..12])))?;
    let next = Next::name(target, held, base, id)?.ok_or_else(|| changed(name, again))?;
    let since = (wait.now)();
    let mut last = None;
    while let Some(reason) = ready::ask(http, &url) {
        if last.as_ref() != Some(&reason) {
            run.record(&Event::Waiting { reason: reason.clone() })?;
        }
        let ended = if run.stopping() {
            Some("The run stopped while it waited.".to_string())
        // A read that fails waits on; the phase `switch` reads the lock again before the switch.
        } else if held.holds() == Ok(false) {
            Some(format!("Another run took the lock of `{name}`."))
        } else if (wait.now)().saturating_sub(since) >= wait.give_up {
            let hours = wait.give_up.as_secs() / 3600;
            Some(format!("The follower did not serve the planner release in {hours} h: deploy services that read it."))
        } else {
            None
        };
        if let Some(ended) = ended {
            let fix = format!("{ended} Run `{again}` again: it keeps what this run did.");
            return Err(Code::Failed.error(format!("{name} unchanged: {reason}")).fix(fix));
        }
        last = Some(reason);
        (wait.sleep)(wait.every);
    }
    Ok(next)
}

/// The release of `outputs`: the pointer and the named files of each product.
fn compose(
    products: &[&dyn Product],
    settings: Settings,
    outputs: Vec<Output>,
    sources: Vec<Fetched>,
) -> Result<Release, Error> {
    let (mut pointers, mut named) = (Vec::new(), Vec::new());
    for product in products {
        let bug = |message: String| {
            let fix = format!("The code of product `{}` is wrong, not the data: correct it.", product.name());
            Code::Failed.error(message).fix(fix)
        };
        let pointer = product.pointer();
        let output = outputs.iter().find(|output| output.step == pointer.step);
        let file = output.and_then(|output| output.files.iter().find(|file| file.path == pointer.path));
        let file = file.ok_or_else(|| bug(format!("no step makes the file {} of {}", pointer.path, pointer.step)))?;
        pointers.push(File { key: pointer.key.into(), size: file.size, sha256: file.sha256.clone() });
        for files in product.named(&outputs).map_err(bug)? {
            let folder = crate::engine::digest(files.iter().map(|(path, file)| (path.as_str(), file.sha256.as_str())));
            named.extend(files.into_iter().map(|(path, file)| File {
                key: format!("releases/{folder}/{path}"),
                size: file.size,
                sha256: file.sha256,
            }));
        }
    }
    pointers.sort();
    named.sort();
    let files = Files { outputs, sources, named, lists: Vec::new() };
    let time = crate::date::timestamp(crate::date::now());
    let release = Release::new(settings, pointers, &files, crate::machine(), time);
    release
        .check()
        .and_then(|()| files.check(&release))
        .map_err(|e| Code::Failed.error(format!("the new release: {e}")))?;
    Ok(release)
}

/// The release `id` of the target `name`. A manifest that does not parse is `invalid_data`; a failed
/// read stays what it is.
pub(super) fn read(name: &str, target: &Target, id: &str) -> Result<Release, Error> {
    let key = release::manifest_key(id);
    let bytes = target.get(&key)?.ok_or_else(|| Code::Failed.error(format!("target `{name}` has no {key}")))?;
    Release::parse(id, &bytes).map_err(|e| {
        let fix = match target {
            Target::Dir(dir) => format!(
                "An older `obc data` can have written it: move the folder aside with `mv {0} {0}.old`, then run \
                 `obc data update {name} --region ID` again.",
                dir.display()
            ),
            Target::R2(_) => format!(
                "An older `obc data` can have written it. Ask the owner: `obc data rollback {name}` serves the \
                 rollback, when it reads."
            ),
        };
        Code::InvalidData.error(format!("target `{name}`: {e}")).fix(fix)
    })
}

/// The files each output read, keeping serving provenance for the same bytes.
fn reads(store: &Store, outputs: &[Output], serving: Option<&Files>) -> Result<Vec<Fetched>, Error> {
    // The names of the files of each fetch and version.
    let mut names: BTreeMap<(RequestKey, String), BTreeSet<String>> = BTreeMap::new();
    for output in outputs {
        for input in output.inputs.iter().filter(|input| input.kind == InputKind::Snapshot) {
            let read = output.snapshots.get(&input.name).ok_or_else(|| {
                Code::Failed.error(format!("step `{}` reads {} and has no version of it", output.step, input.name))
            })?;
            let fetch = ((input.name.clone(), read.params.clone()), read.version.clone());
            names.entry(fetch).or_default().extend(input.files.iter().cloned());
        }
    }
    let mut fetched = Vec::new();
    for (((source, params), version), names) in names {
        let mut served = serving.into_iter().flat_map(|release| &release.sources);
        let earlier = served.find(|f| (&f.source, &f.version, &f.params) == (&source, &version, &params));
        let recorded = store.snapshot(&source, &version)?;
        let mut files: BTreeMap<String, FetchedFile> = earlier
            .into_iter()
            .flat_map(|f| &f.files)
            .filter(|file| names.contains(&file.name))
            .map(|file| (file.name.clone(), file.clone()))
            .collect();
        let known = recorded.is_some() || earlier.is_some();
        // A kept output read the serving bytes. For rebuilt outputs, same_bytes checked the local copy.
        for file in recorded.into_iter().flat_map(|record| record.files).filter(|file| names.contains(&file.name)) {
            files.entry(file.name.clone()).or_insert_with(|| FetchedFile {
                name: file.name,
                url: file.url,
                size: file.size,
                sha256: file.sha256,
                retrieved: file.retrieved,
            });
        }
        if !known || files.len() != names.len() {
            return Err(Code::Failed
                .error(format!("neither the store nor the serving release has the files of {source}@{version}")));
        }
        let files = files.into_values().collect();
        fetched.push(Fetched { source, version, params, files });
    }
    Ok(fetched)
}

/// Give `settings` the region of `--region` and `--box`.
pub(super) fn select(
    root: &Path,
    (region, bbox): (Option<&str>, Option<&str>),
    settings: &mut Settings,
) -> Result<(), Error> {
    let usage = |message: String| Code::Usage.error(message);
    if let Some(region) = region {
        let presets = Regions::load(root).map_err(|e| Code::InvalidData.error(e))?;
        match presets.get(region) {
            Some(_) => settings.select(&presets, region).map_err(usage)?,
            None => {
                let areas: Vec<String> = region.split(',').map(str::to_string).collect();
                let path = |area: &String| area.split('/').all(crate::is_kebab);
                if let Some(area) = areas.iter().find(|area| !path(area)) {
                    return Err(usage(format!("`{area}` is no region of data/regions/ and no Geofabrik path")));
                }
                let id = if areas.len() == 1 { areas[0].clone() } else { "areas".into() };
                // Geofabrik's index names no country for some areas, such as `europe/dach`: an area
                // takes the countries of the region of data/regions/ that reads only it.
                let preset = |area: &String| {
                    presets.iter().find(|region| region.area == Area::Geofabrik { areas: vec![area.clone()] })
                };
                let mut countries: Vec<String> = Vec::new();
                for code in areas.iter().filter_map(preset).flat_map(|region| &region.countries) {
                    if !countries.contains(code) {
                        countries.push(code.clone());
                    }
                }
                let time_zone = match &areas[..] {
                    [area] => preset(area).and_then(|region| region.time_zone.clone()),
                    _ => None,
                };
                let area = Area::Geofabrik { areas: areas.clone() };
                defined(settings, Region { id, name: areas.join(" + "), area, countries, time_zone })?;
            }
        }
    }
    if let Some(text) = bbox {
        let numbers: Vec<f64> = text
            .split(',')
            .map(|n| n.trim().parse())
            .collect::<Result<_, _>>()
            .map_err(|_| usage(format!("`--box {text}` is not four numbers")))?;
        let corners: [f64; 4] = numbers.try_into().map_err(|_| usage(format!("`--box {text}` is not four numbers")))?;
        let bbox = Bbox::new(corners).map_err(usage)?;
        let name = format!("Box {text}");
        defined(
            settings,
            Region { id: "box".into(), name, area: Area::Box { bbox }, countries: Vec::new(), time_zone: None },
        )?;
    }
    Ok(())
}

/// Apply the flags of `args` to `settings`.
fn edit(root: &Path, products: &[&dyn Product], args: &UpdateArgs, settings: &mut Settings) -> Result<(), Error> {
    select(root, (args.region.as_deref(), args.bbox.as_deref()), settings)?;
    settings.layers = super::choices::resolve(root, &args.target, products, &settings.layers, &args.add, &args.remove)?;
    Ok(())
}

/// Select `region`, a definition that no file of `data/regions/` holds.
fn defined(settings: &mut Settings, region: Region) -> Result<(), Error> {
    let id = region.id.clone();
    let regions = Regions::new(vec![region]).map_err(|e| Code::Usage.error(e))?;
    settings.select(&regions, &id).map_err(|e| Code::Usage.error(e))
}

#[cfg(test)]
pub(super) mod tests {
    use std::time::Duration;

    use super::*;
    use crate::engine::tests::{fixture, pipeline, snapshot, write, Fixture};
    use crate::engine::Function;
    use crate::product::{Pointer, Steps, Unplanned};
    use crate::release::POINTERS;

    /// The test pipeline: `test/upper` reads the version of `head` that the update chose.
    pub(in crate::cli) struct Pipeline;

    impl Product for Pipeline {
        fn refreshes(&self) -> &'static [crate::product::Refresh] {
            &[crate::product::Refresh { name: "trailview", input: "test/upper", layers: &["scenery"] }]
        }

        fn name(&self) -> &'static str {
            "test"
        }

        fn additions(&self) -> &'static [crate::product::Addition] {
            use crate::product::Addition;
            const EXTRA: &[Addition] = &[
                Addition::single("extra"),
                Addition::single("route-facts"),
                Addition { parts: &["features", "rules", "ground", "colour"], ..Addition::single("trailview") },
            ];
            EXTRA
        }

        fn steps(&self, root: &Path, inputs: &Inputs, _: &Regions, store: &Store) -> Result<Steps, Unplanned> {
            let head = crate::product::version(inputs, store, "head", &[]).map_err(Unplanned::Failed)?;
            let head = head.map_err(|wanted| Unplanned::NeedsFetch(vec![wanted]))?;
            // The file `listed` makes the step list read `head` per tile, as the device reads a
            // national terrain model. Its step reads `head` without params.
            let files = crate::engine::snapshot_files(store, "head", &head, &[], &[]).map_err(Unplanned::Failed)?;
            if root.join("listed").exists() && files.is_none() {
                let params = vec![("tile".into(), "0001-0002".into())];
                let wanted = Wanted { source: "head".into(), version: Some(head), params };
                return Err(Unplanned::NeedsFetch(vec![wanted]));
            }
            let mut steps = pipeline();
            if root.join("scenery").exists() {
                static SCENERY: crate::engine::Layer =
                    crate::engine::Layer { name: "scenery", ..crate::engine::tests::TEST };
                steps[1].layer = &SCENERY;
            }
            steps[2].inputs = vec![snapshot("head", &head, &["head.txt"])];
            crate::engine::tests::revise(root, &mut steps);
            // The file `upper-internal` gives `test/upper` no client file.
            if root.join("upper-internal").exists() {
                steps[2].client = crate::engine::Client::None;
            }
            // The file `format-2` gives the layer `test` a new format.
            static FORMAT_2: crate::engine::Layer = crate::engine::Layer { format: 2, ..crate::engine::tests::TEST };
            if root.join("format-2").exists() {
                steps.iter_mut().filter(|step| step.layer.name == "test").for_each(|step| step.layer = &FORMAT_2);
            }
            Ok(steps.into())
        }

        fn pointer(&self) -> Pointer {
            Pointer { key: POINTERS[0], step: "test/join", path: "joined.txt" }
        }
    }

    /// A product whose pointer is the count of the pipeline. The file `earth` gives it a step that
    /// reads `natural-earth`, a source whose versions have no order.
    pub(in crate::cli) struct Counter;

    impl Product for Counter {
        fn name(&self) -> &'static str {
            "counter"
        }

        fn steps(&self, root: &Path, inputs: &Inputs, _: &Regions, store: &Store) -> Result<Steps, Unplanned> {
            if root.join("leaves").exists() {
                return leaves(root, inputs, store);
            }
            if root.join("gate").exists() {
                static GATE: crate::engine::Layer = crate::engine::Layer { name: "gate", ..crate::engine::tests::TEST };
                let mut step = crate::engine::tests::step(
                    "counter/gate",
                    Vec::new(),
                    "gate.txt",
                    crate::engine::Run::Rust(&WAIT_FOR_GATE),
                );
                (step.layer, step.options) =
                    (&GATE, serde_json::json!({ "gate": root.join("gate").display().to_string() }));
                return Ok(vec![step].into());
            }
            if !root.join("earth").exists() {
                return Ok(Vec::new().into());
            }
            let version = crate::product::version(inputs, store, "natural-earth", &[]).map_err(Unplanned::Failed)?;
            let version = version.map_err(|wanted| Unplanned::NeedsFetch(vec![wanted]))?;
            static EARTH: crate::engine::Layer = crate::engine::Layer { name: "earth", ..crate::engine::tests::TEST };
            let read = vec![snapshot("natural-earth", &version, &["earth.zip"])];
            let mut step =
                crate::engine::tests::step("counter/earth", read, "earth.zip", crate::engine::Run::Rust(&COPY_EARTH));
            step.layer = &EARTH;
            Ok(vec![step].into())
        }

        fn pointer(&self) -> Pointer {
            Pointer { key: POINTERS[1], step: "test/count", path: "count/lines.txt" }
        }
    }

    pub(in crate::cli) fn update(
        fixture: &Fixture,
        target: &Target,
        edit: impl FnOnce(&mut Settings) -> Result<(), Error>,
    ) -> Result<Updated, Error> {
        update_with(fixture, target, &Http::new(), edit)
    }

    fn update_with(
        fixture: &Fixture,
        target: &Target,
        http: &Http,
        edit: impl FnOnce(&mut Settings) -> Result<(), Error>,
    ) -> Result<Updated, Error> {
        asked(fixture, target, http, (&Asked::default(), &MachineCheck::default()), edit)
    }

    /// An update with `asked` on `machine`.
    fn asked(
        fixture: &Fixture,
        target: &Target,
        http: &Http,
        (asked, machine): (&Asked, &MachineCheck),
        edit: impl FnOnce(&mut Settings) -> Result<(), Error>,
    ) -> Result<Updated, Error> {
        let mut run = Run::create(&fixture.store, ["update", "local"]).unwrap();
        let (root, products): (_, [&dyn Product; 2]) = (fixture.root(), [&Pipeline, &Counter]);
        let updated = super::update(
            &root,
            &fixture.store,
            http,
            ("local", target),
            (&products, &[]),
            edit,
            asked,
            Some(machine),
            &mut run,
        );
        crate::cli::api::finish_run(run, updated)
    }

    /// A step that writes `waiting` in the folder `gate` of its options, and waits for `open` there.
    pub(in crate::cli) static WAIT_FOR_GATE: Function = Function { name: "test/gate", run: gate };

    fn gate(request: &crate::engine::Request) -> Result<(), String> {
        let gate = Path::new(request.options["gate"].as_str().unwrap());
        write(&gate.join("waiting"), "");
        arrives(&gate.join("open"));
        std::fs::write(request.output.join("gate.txt"), "open").map_err(|e| e.to_string())
    }

    /// Wait until `path` exists, for 30 seconds at most.
    fn arrives(path: &Path) {
        let start = std::time::Instant::now();
        while !path.exists() {
            assert!(start.elapsed().as_secs() < 30, "{} did not come", path.display());
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    /// Writes the file `open` of a gate when dropped, so a test that fails does not wait.
    struct Opens(std::path::PathBuf);

    impl Drop for Opens {
        fn drop(&mut self) {
            let _ = std::fs::write(&self.0, "");
        }
    }

    /// The internal step `counter/split` writes line `n` of `head` as `split/0001-000<n>`, and the
    /// tiled layer `leaves` copies each of the two leaves. The file `split-2` gives the split a new
    /// revision, and the file `one-leaf` drops the second leaf.
    fn leaves(root: &Path, inputs: &Inputs, store: &Store) -> Result<Steps, Unplanned> {
        use crate::engine::{tests::step, Client, Layer, Run, Shape};
        let head = crate::product::version(inputs, store, "head", &[]).map_err(Unplanned::Failed)?;
        let head = head.map_err(|wanted| Unplanned::NeedsFetch(vec![wanted]))?;
        static SPLIT: Layer = Layer { name: "split", readers: &[], ..crate::engine::tests::TEST };
        static SPLIT_2: Layer = Layer { revision: 2, ..SPLIT };
        static LEAVES: Layer = Layer { name: "leaves", shape: Shape::Tiled, ..crate::engine::tests::TEST };
        let mut split =
            step("counter/split", vec![snapshot("head", &head, &["head.txt"])], "split", Run::Rust(&SPLIT_LINES));
        (split.layer, split.client) = (if root.join("split-2").exists() { &SPLIT_2 } else { &SPLIT }, Client::None);
        let leaf = |leaf: &str| {
            let read = Input::Step { name: "counter/split".into(), files: vec![format!("split/{leaf}")] };
            Step {
                layer: &LEAVES,
                ..step(&format!("counter/leaf/{leaf}"), vec![read], "leaf.txt", Run::Rust(&COPY_LEAF))
            }
        };
        let second = (!root.join("one-leaf").exists()).then(|| leaf("0001-0002"));
        Ok([split, leaf("0001-0001")].into_iter().chain(second).collect::<Vec<_>>().into())
    }

    pub(in crate::cli) static SPLIT_LINES: Function = Function { name: "test/counter-split", run: split };

    fn split(request: &crate::engine::Request) -> Result<(), String> {
        let head = std::fs::read_to_string(&request.snapshots["head"]["head.txt"]).map_err(|e| e.to_string())?;
        std::fs::create_dir(request.output.join("split")).map_err(|e| e.to_string())?;
        for n in 1..=2 {
            let line = head.lines().nth(n - 1).unwrap_or_default();
            std::fs::write(request.output.join(format!("split/0001-000{n}")), line).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub(in crate::cli) static COPY_LEAF: Function = Function { name: "test/counter-leaf", run: copy };

    fn copy(request: &crate::engine::Request) -> Result<(), String> {
        let read = request.layers["counter/split"].values().next().ok_or("no leaf")?;
        std::fs::copy(read, request.output.join("leaf.txt")).map(drop).map_err(|e| e.to_string())
    }

    pub(in crate::cli) static COPY_EARTH: Function = Function { name: "test/earth", run: earth };

    fn earth(request: &crate::engine::Request) -> Result<(), String> {
        let copied = std::fs::copy(&request.snapshots["natural-earth"]["earth.zip"], request.output.join("earth.zip"));
        copied.map(|_| ()).map_err(|e| e.to_string())
    }

    fn asked_update(fixture: &Fixture, target: &Target, asked: &Asked) -> Result<Updated, Error> {
        self::asked(fixture, target, &Http::new(), (asked, &MachineCheck::default()), |_| Ok(()))
    }

    /// `head`, which the test steps read, declared so that `--source` can name a version of it.
    pub(in crate::cli) fn head() -> Source {
        Source { id: "head".into(), ..crate::fetch::tests::source("https://example.org/head.txt", "release") }
    }

    /// An update that reads `version` of `head`, as `--source head@VERSION` names it.
    pub(in crate::cli) fn reading(fixture: &Fixture, target: &Target, version: &str) -> Result<Updated, Error> {
        asked_update(fixture, target, &Asked { sources: vec![("head".into(), version.into())], ..Asked::default() })
    }

    /// The review of an update without flags, as `--dry-run` gives it.
    fn review(fixture: &Fixture, target: &Target) -> Review {
        let (root, products): (_, [&dyn Product; 2]) = (fixture.root(), [&Pipeline, &Counter]);
        let machine = MachineCheck::default();
        let prepared = prepare(
            &root,
            &fixture.store,
            &Http::new(),
            ("local", target),
            (&products, &[]),
            |_| Ok(()),
            &Asked::default(),
            (Some(&machine), Vec::new),
            None,
        );
        prepared.unwrap().review
    }

    pub(in crate::cli) fn region(settings: &mut Settings) -> Result<(), Error> {
        let area = Area::Box { bbox: Bbox::new([7.0, 47.0, 8.0, 48.0]).unwrap() };
        defined(settings, Region { id: "box".into(), name: "Box".into(), area, countries: Vec::new(), time_zone: None })
    }

    fn steps(updated: &Updated) -> Vec<&str> {
        updated.baked.iter().map(|baked| baked.step.as_str()).collect()
    }

    #[test]
    fn an_update_bakes_what_is_stale_keeps_the_rest_by_reference_and_remembers_its_settings() {
        let fixture = fixture("update-local");
        fixture.with_sources(&[head()]);
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let refused = update(&fixture, &target, |_| Ok(())).unwrap_err();
        assert_eq!((refused.code, refused.message.as_str()), (Code::Usage, "target `local` has no region"));

        let first = update(&fixture, &target, |settings| {
            settings.layers.push("extra".into());
            region(settings)
        })
        .unwrap();
        assert_eq!((steps(&first), first.rollback.as_ref()), (vec!["test/upper", "test/join", "test/count"], None));
        let release = Release::read(&target, &first.serving).unwrap();
        assert_eq!(
            (release.settings.region.as_str(), release.settings.layers.as_slice()),
            ("box", &["extra".to_string()][..])
        );
        assert!(release::drift(&target, &release).unwrap().is_empty());

        let same = update(&fixture, &target, |_| Ok(())).unwrap();
        assert_eq!((&same.serving, steps(&same), same.kept), (&first.serving, Vec::new(), 3), "nothing is stale");

        write(&fixture.root().join("revised"), "test/join");
        let revised = update(&fixture, &target, |_| Ok(())).unwrap();
        // `test/join` writes the same bytes, so `test/count` keeps its output.
        assert_eq!((steps(&revised), revised.kept), (vec!["test/join", "test/count"], 2));
        assert_eq!(revised.rollback.as_ref(), Some(&first.serving));
        assert_eq!(Release::read(&target, &revised.serving).unwrap().settings, release.settings, "remembered");

        // A version of a source that the update names moves the steps that read it.
        fixture.fetched_version("head", "2", "head.txt", b"newer\n");
        assert_eq!(steps(&update(&fixture, &target, |_| Ok(())).unwrap()), Vec::<String>::new(), "the served version");
        let moved = reading(&fixture, &target, "2").unwrap();
        assert_eq!(steps(&moved), ["test/upper", "test/join", "test/count"]);
        let serving = release::serving(&target).unwrap().unwrap().0;
        assert_eq!(
            (serving.serving.id, serving.rollback.map(|role| role.id)),
            (moved.serving.clone(), Some(revised.serving))
        );

        // An older `obc data` wrote a manifest without `sources`.
        let key = release::manifest_key(&moved.serving);
        let mut older: serde_json::Value = serde_json::from_slice(&target.get(&key).unwrap().unwrap()).unwrap();
        older.as_object_mut().unwrap().remove("sources");
        let bytes = serde_json::to_vec(&older).unwrap();
        let id = crate::store::sha256_hex(&bytes);
        let any = crate::target::Condition::Any;
        target.put(&release::manifest_key(&id), &bytes, &any).unwrap();
        let named = release::Serving {
            serving: release::Role { id, since: "2026-10-12T00:00:00Z".into() },
            rollback: None,
            next: None,
        };
        target.put(release::SERVING, &serde_json::to_vec(&named).unwrap(), &any).unwrap();
        let refused = update(&fixture, &target, |_| Ok(())).unwrap_err();
        assert_eq!(refused.code, Code::InvalidData, "{}", refused.message);
        assert!(refused.fix.contains("local.old"), "{}", refused.fix);
    }

    #[test]
    fn a_dry_run_writes_its_review_and_a_summary_of_what_it_bakes_and_bakes_nothing() {
        let fixture = fixture("update-plan");
        fixture.with_sources(&[]);
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let args = UpdateArgs {
            target: "local".into(),
            region: None,
            bbox: None,
            add: Vec::new(),
            remove: Vec::new(),
            source: Vec::new(),
            only: Vec::new(),
            refresh: None,
            dry_run: true,
            expect: None,
        };
        let mut run = Run::create(&fixture.store, ["update", "local", "--dry-run"]).unwrap();
        let id = run.id().to_string();
        let (root, products): (_, [&dyn Product; 2]) = (fixture.root(), [&Pipeline, &Counter]);
        let planned =
            plan(&root, &fixture.store, &Http::new(), ("local", &target), (&products, &[]), region, &args, &mut run);
        let review = crate::cli::api::finish_run(run, planned).unwrap();
        assert_eq!(review.args, ["update", "local", "--expect", &review.id]);
        let view = runs::view(&fixture.store, &id, true).unwrap();
        assert_eq!(view.review.unwrap()["id"], review.id.as_str());
        assert!(release::serving(&target).unwrap().is_none(), "a plan bakes nothing");
        // The list reads the summary of a run that ended, with what it bakes, and not its status.
        std::fs::remove_file(fixture.store.run(&id).join("status.json")).unwrap();
        let listed = runs::list(&fixture.store).unwrap().remove(0);
        assert_eq!((listed.target.as_deref(), listed.state), (Some("local"), runs::State::Ok));
        assert_eq!((listed.region, listed.parts), (Some(view.status.region.unwrap()), view.status.parts));
    }

    #[test]
    fn a_geofabrik_area_takes_the_countries_of_the_region_that_reads_only_it() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut settings = Settings::default();
        select(&root, (Some("europe/dach"), None), &mut settings).unwrap();
        let regions = settings.regions().unwrap();
        let region = regions.get("europe/dach").unwrap();
        assert_eq!(
            (region.countries.as_slice(), region.time_zone.as_deref()),
            (&["DE", "AT", "CH", "LI"].map(String::from)[..], Some("Europe/Berlin"))
        );
    }

    #[test]
    fn a_source_keeps_its_serving_version_until_the_update_names_another() {
        use crate::fetch::tests::{serve, whole};
        // Upstream gives `head.txt` with the day 2026-10-05.
        let (actual, _) = serve(|_, _| whole(b"newer head\n"));
        let actual = actual.replacen("file.bin", "head.txt", 1);
        let fixture = fixture("update-named");
        let url = actual.replacen("http://", "https://", 1);
        write(
            &fixture.root().join("data/sources.toml"),
            &format!(
                "[[source]]\nid = \"head\"\nkind = \"data\"\nlicence = \"CC0-1.0\"\nattribution = \"Head\"\n\
                 fetch = {{ kind = \"http\", url = \"{url}\" }}\nversion = \"date\"\nkeep = \"store\"\nredistribute = true\n"
            ),
        );
        fixture.fetched_version("head", "2026-01-01", "head.txt", b"head\n");
        let (target, http) = (Target::Dir(fixture.scratch.0.join("local")), Http::loopback(&actual));
        let first = update_with(&fixture, &target, &http, region).unwrap();
        let read = |id: &str| Release::read(&target, id).unwrap().versions()[&("head".to_string(), Vec::new())].clone();
        assert_eq!(read(&first.serving), "2026-01-01");
        let kept = update_with(&fixture, &target, &http, |_| Ok(())).unwrap();
        assert_eq!(read(&kept.serving), "2026-01-01", "upstream has a newer day, and the update reads the served one");
        let named = Asked { sources: vec![("head".into(), "2026-10-05".into())], ..Asked::default() };
        let moved = asked(&fixture, &target, &http, (&named, &MachineCheck::default()), |_| Ok(())).unwrap();
        assert_eq!(steps(&moved), ["test/upper", "test/join", "test/count"]);
        assert_eq!(read(&moved.serving), "2026-10-05", "`--source` names the newer day");
        let only = Asked { only: vec!["test".into()], ..Asked::default() };
        let held = asked(&fixture, &target, &http, (&only, &MachineCheck::default()), |_| Ok(())).unwrap();
        assert_eq!(read(&held.serving), "2026-10-05", "`--only` reads the serving version");
    }

    #[test]
    fn an_only_update_keeps_each_serving_version_and_a_named_source_wins() {
        let fixture = fixture("update-choose");
        let area = |area: &str| vec![("area".to_string(), area.to_string())];
        let mut inputs = Inputs::default();
        inputs.serving.insert(("geofabrik-poly".into(), area("a")), "2026-01-01".into());
        inputs.serving.insert(("geofabrik-poly".into(), area("b")), "2026-03-01".into());
        inputs.serving.insert(("geofabrik-extracts".into(), area("a")), "2026-11-01".into());
        let named = vec![("geofabrik-extracts".to_string(), "2026-12-01".to_string())];
        let asked = Asked { sources: named, only: vec!["map".into()], ..Asked::default() };
        choose(&asked, crate::sources::all(), &mut inputs).unwrap();
        let read = |source: &str, at: &str| {
            crate::product::version(&inputs, &fixture.store, source, &area(at)).unwrap().unwrap()
        };
        assert_eq!([read("geofabrik-poly", "a"), read("geofabrik-poly", "b")], ["2026-01-01", "2026-03-01"]);
        assert_eq!(read("geofabrik-poly", "c"), "2026-03-01", "a new area takes the newest");
        assert_eq!([read("geofabrik-extracts", "a"), read("geofabrik-extracts", "c")], ["2026-12-01", "2026-12-01"]);
    }

    #[test]
    fn an_update_refuses_a_source_that_it_cannot_read_at_the_named_version() {
        let fixture = fixture("update-refusals");
        let embedded = |id: &str| crate::sources::embedded(id).clone();
        fixture.with_sources(&[embedded("geofabrik-poly"), embedded("forest")]);
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let (root, products): (_, [&dyn Product; 2]) = (fixture.root(), [&Pipeline, &Counter]);
        let refused = |named: &[(&str, &str)]| {
            let sources = named.iter().map(|(id, version)| (id.to_string(), version.to_string())).collect();
            let (asked, machine) = (Asked { sources, ..Asked::default() }, MachineCheck::default());
            let code = (&products[..], &[][..]);
            let plan = (Some(&machine), Vec::new as fn() -> Vec<String>);
            let prepared =
                prepare(&root, &fixture.store, &Http::new(), ("local", &target), code, region, &asked, plan, None);
            prepared.err().expect("a refusal").message
        };
        assert!(refused(&[("absent", "2026-01-01")]).contains("no source `absent`"));
        assert!(refused(&[("forest", "2026-01-01")]).contains("is a prepared source"));
        assert!(refused(&[("geofabrik-poly", "1 Dec")]).contains("is not a YYYY-MM-DD date"));
        let two = refused(&[("geofabrik-poly", "2026-01-01"), ("geofabrik-poly", "2026-02-01")]);
        assert!(two.contains("another version"), "{two}");
        assert!(refused(&[("geofabrik-poly", "2026-01-01")]).contains("no step of this update reads"));
    }

    #[test]
    fn a_bundle_and_its_exact_edits_review_the_same_decisions() {
        use clap::Parser;
        let fixture = fixture("update-choices");
        fixture.with_sources(&[head()]);
        let target = Target::Dir(fixture.scratch.0.join("local"));
        update(&fixture, &target, |settings| {
            region(settings)?;
            settings.layers = vec!["features".into(), "route-facts".into()];
            Ok(())
        })
        .unwrap();
        fixture.fetched_version("head", "2", "head.txt", b"newer\n");
        let root = fixture.root();
        let products: [&dyn Product; 2] = [&Pipeline, &Counter];
        let review = |flags: &[&str]| {
            let cli = super::super::Cli::try_parse_from(
                ["data", "update", "local", "--source", "head@2"].iter().chain(flags),
            )
            .unwrap();
            let Some(super::super::Command::Update(args)) = cli.command else { panic!() };
            let plan = prepare(
                &root,
                &fixture.store,
                &Http::new(),
                ("local", &target),
                (&products, &[]),
                |s| edit(&root, &products, &args, s),
                &args.asked(),
                (Some(&MachineCheck::default()), Vec::new),
                None,
            )
            .unwrap();
            (plan.review, args.intent())
        };
        let (partial, _) = review(&[]);
        assert_eq!(partial.contents, ["route-facts", "partial-trailview"]);
        assert!(partial.added.is_empty());
        let (bundle, _) = review(&["--add", "trailview", "--dry-run"]);
        let (exact, _) = review(&["--add", "rules", "--add", "ground", "--add", "colour"]);
        assert_eq!(bundle.added, ["colour", "ground", "rules"]);
        assert_eq!(bundle.contents, ["route-facts", "trailview"]);
        assert_eq!(bundle.id, exact.id);
        assert_ne!(bundle.id, partial.id);
        assert_eq!(review(&["--remove", "trailview"]).0.contents, ["route-facts"]);
        let wider = review(&["--box", "7,47,9,48"]).0.coverage;
        assert!(wider.changed && wider.expansion);
        let smaller = review(&["--box", "7,47,7.5,48"]).0.coverage;
        assert!(smaller.changed && !smaller.expansion);
        let (_, retry) = review(&["--only", "test", "--expect", "old"]);
        assert_eq!(retry.review_args, ["update", "local", "--source", "head@2", "--only", "test", "--dry-run"]);
    }

    #[test]
    fn refresh_uses_the_served_roads_and_is_stable_across_updates() {
        use clap::Parser;
        let parse = |flags: &[&str]| {
            super::super::Cli::try_parse_from(
                ["obc data", "update", "local", "--refresh", "trailview"].iter().chain(flags),
            )
        };
        let Some(super::super::Command::Update(args)) = parse(&[]).unwrap().command else { panic!() };
        assert_eq!(args.settings(), ["update", "local", "--refresh", "trailview"]);
        for flags in [["--source", "head@2"], ["--region", "box"], ["--only", "test"], ["--add", "extra"]] {
            assert!(parse(&flags).is_err());
        }
        let fixture = fixture("update-refresh");
        fixture.with_sources(&[head()]);
        write(&fixture.root().join("scenery"), "");
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let refresh = || asked_update(&fixture, &target, &args.asked());
        assert!(refresh().is_err());
        update(&fixture, &target, region).unwrap();
        fixture.fetched_version("head", "2", "head.txt", b"newer\n");
        let roads = reading(&fixture, &target, "2").unwrap();
        assert_eq!(steps(&roads), ["test/upper"]);
        assert_eq!(review(&fixture, &target).keep[0].layer, "scenery");
        assert_eq!(update(&fixture, &target, |_| Ok(())).unwrap().serving, roads.serving);
        let caught = refresh().unwrap();
        assert_eq!(steps(&caught), ["test/join", "test/count"]);
        assert_eq!(refresh().unwrap().serving, caught.serving);
        assert!(review(&fixture, &target).keep.is_empty());

        // A new region cannot inherit a deferred read, even if a producer's options match.
        fixture.fetched_version("head", "3", "head.txt", b"third\n");
        reading(&fixture, &target, "3").unwrap();
        let wider = |settings: &mut Settings| {
            let area = Area::Box { bbox: Bbox::new([7.0, 47.0, 9.0, 48.0]).unwrap() };
            defined(
                settings,
                Region { id: "box".into(), name: "Box".into(), area, countries: Vec::new(), time_zone: None },
            )
        };
        let forced = Asked { only: vec!["test".into()], ..Asked::default() };
        assert!(asked(&fixture, &target, &Http::new(), (&forced, &MachineCheck::default()), wider).is_err());
        assert_eq!(steps(&update(&fixture, &target, wider).unwrap()), ["test/join", "test/count"]);
    }

    #[test]
    fn a_clean_keeps_what_each_target_serves_and_its_rollback_and_reads_every_target() {
        let fixture = fixture("update-clean");
        fixture.with_sources(&[head()]);
        let dir = fixture.scratch.0.join("local");
        write(
            &fixture.root().join("data/targets.toml"),
            &format!("[local]\nkind = \"dir\"\ndir = \"{}\"\n", dir.display()),
        );
        let target = Target::Dir(dir.clone());
        update(&fixture, &target, region).unwrap();
        fixture.fetched_version("head", "2", "head.txt", b"newer\n");
        reading(&fixture, &target, "2").unwrap();
        let roots = crate::cli::roots(&fixture.root(), &fixture.store).unwrap();
        for version in ["1", "2"] {
            assert_eq!(roots.served[&("head".to_string(), version.to_string())], ["local"], "head {version}");
        }

        std::fs::write(dir.join(release::SERVING), b"not json").unwrap();
        let refused = crate::cli::roots(&fixture.root(), &fixture.store).unwrap_err();
        assert!(refused.message.starts_with("target `local`"), "a clean deletes nothing: {}", refused.message);
    }

    /// An update without flags on another machine: its store has no outputs, and no fetches unless
    /// `fetched`. It takes the files of outputs that it lacks from `target`.
    fn elsewhere(fixture: &Fixture, target: &Target, fetched: bool) -> (Store, Result<Updated, Error>) {
        for file in fixture.store.layers().unwrap().into_iter().flat_map(|receipt| receipt.files) {
            let _ = std::fs::remove_file(fixture.store.object(&file.sha256));
        }
        let dirs: &[&str] = if fetched { &["layers"] } else { &["objects", "snapshots", "requests", "layers"] };
        for dir in dirs {
            let _ = std::fs::remove_dir_all(fixture.store.root().join(dir));
        }
        let store = Store::at(fixture.store.root()).reading(target);
        let mut run = Run::create(&store, ["update", "local"]).unwrap();
        let (root, products): (_, [&dyn Product; 2]) = (fixture.root(), [&Pipeline, &Counter]);
        let (asked, machine) = (Asked::default(), MachineCheck::default());
        let updated = super::update(
            &root,
            &store,
            &Http::new(),
            ("local", target),
            (&products, &[]),
            |_| Ok(()),
            &asked,
            Some(&machine),
            &mut run,
        );
        (store, crate::cli::api::finish_run(run, updated))
    }

    /// Releases A, B and C of `target`, from `head` 1, 2 and 3: C serves, and B is its rollback.
    fn three_releases(fixture: &Fixture, target: &Target) -> (String, String, Updated) {
        fixture.with_sources(&[head()]);
        let a = update(fixture, target, region).unwrap().serving;
        fixture.fetched_version("head", "2", "head.txt", b"2\n");
        let b = reading(fixture, target, "2").unwrap().serving;
        fixture.fetched_version("head", "3", "head.txt", b"3\n");
        (a, b, reading(fixture, target, "3").unwrap())
    }

    fn keys(target: &Target) -> std::collections::BTreeSet<String> {
        target.list().unwrap().into_iter().map(|listed| listed.key).collect()
    }

    /// A collection after the grace of a release that stopped serving now, with `holds`.
    fn after_grace(fixture: &Fixture, target: &Target, holds: &dyn Fn() -> Result<(), String>) -> Collected {
        let now = crate::date::now();
        let late = now + collection::GRACE + 60;
        collection::collect((target, &fixture.store), Some(&crate::date::timestamp(now)), late, holds)
    }

    fn late(fixture: &Fixture, target: &Target) -> Collected {
        after_grace(fixture, target, &|| Ok(()))
    }

    #[test]
    fn a_collection_after_the_grace_deletes_dropped_releases_and_orphans_and_keeps_older_keys() {
        use std::collections::BTreeSet;
        let fixture = fixture("update-collect");
        let dir = fixture.scratch.0.join("local");
        let target = Target::Dir(dir.clone());
        let (a, b, c) = three_releases(&fixture, &target);
        let collected = c.collection.unwrap();
        assert_eq!((collected.deferred, collected.keys), (vec![a.clone()], 0), "a stopped serving just now");

        let files = |id: &str| -> BTreeSet<String> {
            let files =
                Release::read(&target, id).unwrap().load(release::in_store(&fixture.store.reading(&target))).unwrap();
            files.files().into_iter().map(|file| file.key).collect()
        };
        let mut only_a: BTreeSet<String> = &(&files(&a) - &files(&b)) - &files(&c.serving);
        only_a.insert(release::manifest_key(&a));
        // `sources/x/y` is a key that no release names, such as a prepared source.
        let older =
            ["reference/v1/x", "cell-catalog/cells/x", "planner/objects/x", "reference/v1/.x.part", "sources/x/y"];
        let orphans = ["objects/0000", "objects/.1.2.part", ".release.json.1.tmp", "cell-catalog/.catalog.json.1.tmp"];
        for key in older.iter().chain(&orphans) {
            write(&dir.join(key), key);
        }
        let before = keys(&target);

        // A collection that stopped after one file resumes from the manifest.
        let first = only_a.iter().find(|key| key.starts_with("objects/")).unwrap().clone();
        target.remove(&first).unwrap();
        let late = late(&fixture, &target);
        assert_eq!((late.releases, late.stopped), (vec![a], None));
        assert_eq!(late.keys as usize, only_a.len() - 1 + orphans.len());
        let gone: BTreeSet<String> = only_a.into_iter().chain(orphans.map(String::from)).collect();
        assert_eq!(keys(&target), &before - &gone);
    }

    #[test]
    fn a_collection_deletes_the_files_then_the_manifests_then_their_lists_in_batches() {
        use std::cell::RefCell;
        use std::collections::BTreeSet;
        let fixture = fixture("update-collect-lists");
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let (a, b, c) = three_releases(&fixture, &target);
        let store = fixture.store.reading(&target);
        let keys_of = |id: &str| -> (BTreeSet<String>, BTreeSet<String>) {
            let release = Release::read(&target, id).unwrap();
            let files = release.load(release::in_store(&store)).unwrap().files().into_iter().map(|file| file.key);
            (files.collect(), release.lists().into_iter().map(|list| list.key).collect())
        };
        let [(files_a, lists_a), (files_b, lists_b), (files_c, lists_c)] = [&a, &b, &c.serving].map(|id| keys_of(id));
        let kept = &(&files_b | &files_c) | &(&lists_b | &lists_c);
        let only_lists = &lists_a - &kept;
        // Keys that no release names go with the files of a.
        let orphans = ["objects/0000", "objects/0001"];
        for key in orphans {
            write(&fixture.scratch.0.join("local").join(key), key);
        }
        let only_files = &(&(&files_a - &kept) - &only_lists) | &orphans.map(String::from).into();
        let manifest = release::manifest_key(&a);
        // The keys that remain before each batch, and at the end.
        let seen = RefCell::new(Vec::new());
        let batches = |seen: &[BTreeSet<String>]| -> Vec<BTreeSet<String>> {
            seen.windows(2).map(|pair| &pair[0] - &pair[1]).collect()
        };

        // The lock is lost once the files went: the manifest of a and its lists stay.
        let stopped = after_grace(&fixture, &target, &|| {
            let now = keys(&target);
            let done = only_files.is_disjoint(&now);
            seen.borrow_mut().push(now);
            match done {
                true => Err("another run took the lock".into()),
                false => Ok(()),
            }
        });
        assert_eq!((stopped.stopped.as_deref(), stopped.releases.len()), (Some("another run took the lock"), 0));
        let files = batches(&seen.take());
        assert!(files.len() > 1 && files.iter().all(|batch| batch.len() <= 2 && batch.is_subset(&only_files)));
        let held = keys(&target);
        assert!(held.contains(&manifest) && only_lists.is_subset(&held));

        // The next collection loads the manifest of a, then deletes it, then its lists.
        let resumed = after_grace(&fixture, &target, &|| {
            seen.borrow_mut().push(keys(&target));
            Ok(())
        });
        assert_eq!((resumed.releases, resumed.stopped), (vec![a.clone()], None));
        seen.borrow_mut().push(keys(&target));
        let deleted = batches(&seen.take());
        assert_eq!(deleted[0], BTreeSet::from([manifest]), "the manifest first");
        assert!(deleted.len() > 2 && deleted[1..].iter().all(|batch| batch.len() <= 2 && batch.is_subset(&only_lists)));
        assert_eq!(deleted[1..].iter().flatten().cloned().collect::<BTreeSet<_>>(), only_lists);
        assert!(keys(&target).is_superset(&kept));
    }

    #[test]
    fn a_collection_keeps_everything_on_a_bad_catalogue_an_unreadable_manifest_or_a_lost_lock() {
        let fixture = fixture("update-collect-guards");
        let dir = fixture.scratch.0.join("local");
        let target = Target::Dir(dir.clone());
        let (_, _, last) = three_releases(&fixture, &target);
        let before = keys(&target);
        let release = Release::read(&target, &last.serving).unwrap();
        let key = format!("objects/{}", release.pointers[0].sha256);
        let saved = target.get(&key).unwrap().unwrap();
        target.remove(&key).unwrap();
        let missing = late(&fixture, &target);
        assert!(missing.stopped.unwrap().contains(&key));
        assert_eq!(missing.keys, 0);
        target.put(&key, &saved, &crate::target::Condition::Absent).unwrap();
        assert_eq!(keys(&target), before);

        let unreadable = release::manifest_key(&"f".repeat(64));
        write(&dir.join(&unreadable), "not a manifest");
        let unknown = late(&fixture, &target);
        assert!(unknown.stopped.unwrap().starts_with("the files of a release are not known"));
        assert_eq!((unknown.keys, keys(&target).len()), (0, before.len() + 1));

        target.remove(&unreadable).unwrap();
        let lost = after_grace(&fixture, &target, &|| Err("another run took the lock".to_string()));
        assert_eq!(lost.stopped.as_deref(), Some("another run took the lock"));
        assert_eq!((lost.keys, keys(&target)), (0, before));
    }

    #[test]
    fn an_update_starts_only_when_its_review_is_the_one_that_was_read() {
        let fixture = fixture("update-review");
        fixture.with_sources(&[]);
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let first = update(&fixture, &target, region).unwrap();
        let read = review(&fixture, &target);
        assert!(read.layers.is_empty(), "nothing is stale");

        // A new revision of `test/join` comes after the review was read.
        write(&fixture.root().join("revised"), "test/join");
        let expect = |id: &str| Asked { expect: Some(id.into()), ..Asked::default() };
        let refused = asked_update(&fixture, &target, &expect(&read.id)).unwrap_err();
        assert_eq!(refused.code, Code::Usage, "{}", refused.message);
        assert_eq!(release::serving(&target).unwrap().unwrap().0.serving.id, first.serving, "nothing changed");

        let review = review(&fixture, &target);
        assert_ne!(review.id, read.id);
        let updated = asked_update(&fixture, &target, &expect(&review.id)).unwrap();
        assert_eq!((&updated.review, updated.rollback.as_ref()), (&review.id, Some(&first.serving)));
    }

    #[test]
    fn shared_inputs_cost_one_fetch_and_one_build_per_step() {
        use crate::engine::tests::{layered, summary, REVISED};
        let fixture = fixture("update-shared");
        let store = &fixture.store;
        let mut steps = layered();
        steps[0].layer = &REVISED;
        steps[0].inputs.extend([Input::step("test/upper"), snapshot("tail", "2", &["other", "shared"])]);
        steps[1].inputs[1] = snapshot("tail", "2", &["tail.txt", "shared"]);
        fixture.fetched("tail", "shared", b"xx");
        fixture.fetched("tail", "other", b"y");
        let inspect = |steps: &[Step], only: &[String]| {
            let update = changes::update(store, steps, &BTreeMap::new(), only, &[]).unwrap();
            review::review(review::Parts {
                target: "local",
                base: None,
                serving: None,
                rollback: None,
                settings: &Settings::default(),
                steps,
                update: &update,
                downloads: Downloads::default(),
                machine: &MachineCheck::default(),
                planner_missing: Vec::new,
            })
        };
        let cold = inspect(&steps, &[]);
        let names = ["test/upper", "test/join", "test/count"];
        assert_eq!(cold.cost.unknown.estimate, names);
        let reasons: Vec<_> = cold.layers.iter().map(|l| (l.layer.as_str(), l.text.as_str())).collect();
        assert_eq!(reasons, [("upper", "new"), ("test", "new"), ("revised", "new")]);
        assert_eq!(cold.fetches.len(), 1);
        assert_eq!(cold.fetches[0].files, ["other", "shared", "tail.txt"]);
        assert_eq!((cold.fetches[0].bytes, cold.cost.store_bytes), (Some(8), 8));
        assert_eq!(inspect(&steps, &[]).id, cold.id);
        // The union is identical, but the count reads a different selection.
        steps[0].inputs[2] = snapshot("tail", "2", &["other"]);
        let edited = inspect(&steps, &[]);
        assert_eq!(edited.fetches, cold.fetches);
        assert!(review::check(&edited, Some(&cold.id)).is_err());
        steps[0].inputs[2] = snapshot("tail", "2", &["other", "shared"]);
        for file in store.snapshot("tail", "1").unwrap().unwrap().files {
            fixture.fetched_version("tail", "2", &file.name, &std::fs::read(store.object(&file.sha256)).unwrap());
        }
        let first = fixture.build(&steps).unwrap();
        assert_eq!(summary(&first), names.map(|name| (name, false)));
        let outputs = || outputs(store, &steps, &Kept::new()).unwrap().unwrap();
        let initial = outputs();
        let warm = inspect(&steps, &[]);
        assert!(warm.bakes.is_empty() && warm.fetches.is_empty());
        assert_eq!((warm.reused.len(), warm.cost.store_bytes, warm.cost.upload_bytes), (3, 0, 16));
        assert!(fixture.build(&steps).unwrap().is_empty());
        assert_eq!(outputs(), initial);
        let only = ["upper".into()];
        let forced = inspect(&steps, &only);
        assert_eq!((forced.bakes.len(), forced.cost.store_bytes, forced.cost.upload_bytes), (3, 16, 16));
        let update = changes::update(store, &steps, &BTreeMap::new(), &only, &[]).unwrap();
        let built = fixture.run_kept(&steps, &update.plan, &update.kept).unwrap();
        assert_eq!(summary(&built), [("test/upper", false), ("test/join", true), ("test/count", true)]);
        let bytes = |files: Vec<Output>| files.into_iter().map(|o| (o.digest, o.inputs)).collect::<Vec<_>>();
        assert_eq!(bytes(outputs()), bytes(initial));
        assert_eq!(inspect(&steps, &[]).id, warm.id, "a new build time alone changes no decision");
    }

    #[test]
    fn a_review_reuses_the_steps_that_the_store_built_for_another_target_and_uploads_them() {
        let fixture = fixture("update-reuse");
        fixture.with_sources(&[]);
        update(&fixture, &Target::Dir(fixture.scratch.0.join("local")), region).unwrap();
        let other = Target::Dir(fixture.scratch.0.join("other"));
        let (root, products): (_, [&dyn Product; 2]) = (fixture.root(), [&Pipeline, &Counter]);
        let machine = MachineCheck::default();
        let products = (&products[..], &[][..]);
        let prepared = prepare(
            &root,
            &fixture.store,
            &Http::new(),
            ("other", &other),
            products,
            region,
            &Asked::default(),
            (Some(&machine), Vec::new),
            None,
        );
        let review = prepared.unwrap().review;
        let mut reused: Vec<&str> = review.reused.iter().map(|build| build.step.as_str()).collect();
        reused.sort();
        assert_eq!((review.bakes.len(), reused), (0, vec!["test/count", "test/join", "test/upper"]));
        assert!(review.reused.iter().all(|build| build.built.is_some() && build.estimate.is_some()));
        let client: u64 = review.reused.iter().filter_map(|build| build.estimate).map(|e| e.client_bytes).sum();
        assert_eq!(review.cost.upload_bytes, client);
    }

    #[test]
    fn a_format_change_starts_only_with_its_acknowledgement() {
        let fixture = fixture("update-format");
        fixture.with_sources(&[]);
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let first = update(&fixture, &target, region).unwrap();
        write(&fixture.root().join("format-2"), "");
        let format = review(&fixture, &target).layers[0].format.clone().unwrap();
        let effects: Vec<_> =
            format.readers.iter().map(|reader| (reader.reader.as_str(), reader.effect.as_str())).collect();
        assert_eq!((format.from, format.to, &effects[..]), (1, 2, &[("tests", "The tests read it.")][..]));
        // A bake on this computer only notes the change: riders meet it at the publish, which asks.
        assert_eq!(asked_update(&fixture, &target, &Asked::default()).unwrap().rollback, Some(first.serving));
    }

    #[test]
    fn a_machine_with_less_memory_or_disk_than_the_estimates_refuses_the_update() {
        let fixture = fixture("update-machine");
        fixture.with_sources(&[]);
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let (root, products): (_, [&dyn Product; 2]) = (fixture.root(), [&Pipeline, &Counter]);
        let checked = |edit: fn(&mut Settings) -> Result<(), Error>, machine: &MachineCheck| {
            let prepared = prepare(
                &root,
                &fixture.store,
                &Http::new(),
                ("local", &target),
                (&products, &[]),
                edit,
                &Asked::default(),
                (Some(machine), Vec::new),
                None,
            );
            prepared.unwrap().review
        };
        let roomy = MachineCheck { store_free_bytes: Some(u64::MAX / 2), ..MachineCheck::default() };
        let unknown = checked(region, &roomy).cost.unknown;
        assert_eq!(unknown.estimate, ["test/upper", "test/join", "test/count"]);
        let first = update(&fixture, &target, region).unwrap();

        write(&fixture.root().join("revised"), "test/upper");
        let estimated = checked(|_| Ok(()), &roomy);
        assert!(estimated.cost.unknown.peak.iter().any(|name| name == "test/upper"));
        assert!(estimated.cost.unknown.guess.iter().any(|name| name == "test/join"));
        let peak =
            estimated.bakes.iter().find(|bake| bake.step == "test/join").unwrap().estimate.unwrap().peak_rss_bytes;
        let (bytes, peak) = (estimated.cost.store_bytes, peak.unwrap());
        let disk = |free: u64| MachineCheck { store_free_bytes: Some(crate::store::RESERVE + free), ..roomy.clone() };
        assert!(checked(|_| Ok(()), &disk(bytes)).machine.refusals.is_empty(), "room for the estimate");
        let memory = MachineCheck { memory_bytes: Some(peak - 1), ..roomy.clone() };
        assert!(checked(|_| Ok(()), &memory).machine.refusals[0].starts_with("step `test/join` needs about"));

        let layers = fixture.store.layers().unwrap().len();
        let refused = asked(&fixture, &target, &Http::new(), (&Asked::default(), &disk(bytes - 1)), |_| Ok(()));
        let refused = refused.unwrap_err();
        assert_eq!(refused.code, Code::Blocked);
        assert!(
            refused.message.starts_with("this machine cannot do the update: the store gets"),
            "{}",
            refused.message
        );
        assert_eq!(release::serving(&target).unwrap().unwrap().0.serving.id, first.serving);
        assert_eq!(fixture.store.layers().unwrap().len(), layers, "nothing baked");
    }

    #[test]
    fn a_source_whose_versions_have_no_order_moves_only_after_a_refresh() {
        use crate::fetch::tests::{serve, whole};
        use crate::store::sha256_hex;
        let (actual, _) = serve(|_, _| whole(b"earth 2\n"));
        let actual = actual.replacen("file.bin", "earth.zip", 1);
        let fixture = fixture("update-refresh");
        let url = actual.replacen("http://", "https://", 1);
        write(
            &fixture.root().join("data/sources.toml"),
            &format!(
                "[[source]]\nid = \"natural-earth\"\nkind = \"data\"\nlicence = \"CC0-1.0\"\nattribution = \"Earth\"\n\
                 fetch = {{ kind = \"http\", url = \"{url}\" }}\nversion = \"digest\"\nkeep = \"store\"\nredistribute = true\n"
            ),
        );
        write(&fixture.root().join("earth"), "");
        let dir = fixture.scratch.0.join("local");
        write(
            &fixture.root().join("data/targets.toml"),
            &format!("[local]\nkind = \"dir\"\ndir = \"{}\"\n", dir.display()),
        );
        let (one, two) = (sha256_hex(b"earth 1\n"), sha256_hex(b"earth 2\n"));
        fixture.fetched_version("natural-earth", &one, "earth.zip", b"earth 1\n");
        let (target, http) = (Target::Dir(dir), Http::loopback(&actual));
        let first = update_with(&fixture, &target, &http, region).unwrap();

        let registry = crate::sources::Registry::load(&fixture.root()).unwrap();
        let request =
            crate::fetch::Request { refresh: false, source: &registry.sources[0], version: None, params: vec![] };
        assert_eq!(crate::fetch::fetch(&fixture.root(), &fixture.store, &http, &request).unwrap().version, two);
        let same = update_with(&fixture, &target, &http, |_| Ok(())).unwrap();
        assert_eq!((&same.serving, steps(&same)), (&first.serving, Vec::new()), "a newer file in the store");

        let refreshed = crate::cli::source_cli::refresh(&fixture.root(), &fixture.store, &http, "natural-earth");
        let refreshed = refreshed.unwrap();
        assert_eq!((refreshed.from, refreshed.version), (vec![one.clone()], two.clone()), "from what `local` serves");
        let moved = &review(&fixture, &target).sources[0];
        assert_eq!((moved.source.as_str(), moved.from.as_ref(), &moved.to), ("natural-earth", Some(&one), &two));
        assert_eq!(steps(&update_with(&fixture, &target, &http, |_| Ok(())).unwrap()), ["counter/earth"]);
    }

    #[test]
    fn the_review_names_the_leaves_that_no_step_makes_now() {
        let fixture = fixture("update-dropped-leaf");
        fixture.with_sources(&[]);
        write(&fixture.root().join("leaves"), "");
        let target = Target::Dir(fixture.scratch.0.join("local"));
        update(&fixture, &target, region).unwrap();
        write(&fixture.root().join("one-leaf"), "");
        let review = review(&fixture, &target);
        let layer = review.layers.iter().find(|layer| layer.layer == "leaves").unwrap();
        assert_eq!(
            (&layer.drops[..], &layer.dropped_leaves[..]),
            (&["counter/leaf/0001-0002".into()][..], &["0001-0002".into()][..])
        );
    }

    #[test]
    fn a_new_version_bakes_only_the_leaves_whose_input_changed_also_on_another_machine() {
        let fixture = fixture("update-leaves");
        fixture.with_sources(&[head()]);
        write(&fixture.root().join("leaves"), "");
        let target = Target::Dir(fixture.scratch.0.join("local"));
        update(&fixture, &target, region).unwrap();
        let unchanged = |updated: &Updated| -> BTreeMap<String, bool> {
            let leaves = updated.baked.iter().filter(|baked| baked.step.starts_with("counter/leaf/"));
            leaves.map(|baked| (baked.step.clone(), baked.unchanged)).collect()
        };
        let leaves = |store: &Store| {
            let id = runs::list(store).unwrap().remove(0).id;
            let log = std::fs::read_to_string(store.root().join("runs").join(&id).join("log")).unwrap();
            let status = runs::status(store, &id).unwrap();
            let layer = status.layers.into_iter().find(|layer| layer.layer == "leaves").unwrap();
            (layer.leaves_unchanged, log.lines().find(|line| line.contains(" leaves baked")).unwrap()[9..].to_string())
        };

        // Only the second line of `head` changes.
        fixture.fetched_version("head", "2", "head.txt", b"head\nb\n");
        let moved = reading(&fixture, &target, "2").unwrap();
        let expected = |first: bool| {
            BTreeMap::from([("counter/leaf/0001-0001".into(), true), ("counter/leaf/0001-0002".into(), first)])
        };
        assert_eq!(unchanged(&moved), expected(false));
        assert_eq!(
            leaves(&fixture.store),
            (vec!["0001-0001".into()], "leaves: 1 of 2 leaves baked, 1 unchanged".into())
        );

        // Another machine has no layer of the store: a new revision of the split gives the same
        // leaves, which keep the outputs of the serving release.
        write(&fixture.root().join("split-2"), "");
        let (store, elsewhere) = elsewhere(&fixture, &target, true);
        let elsewhere = elsewhere.unwrap();
        assert_eq!(unchanged(&elsewhere), expected(true));
        assert_eq!(leaves(&store).1, "leaves: 0 of 2 leaves baked, 2 unchanged");
        let outputs = |id: &str| -> Vec<Output> {
            let files =
                Release::read(&target, id).unwrap().load(release::in_store(&fixture.store.reading(&target))).unwrap();
            files.outputs.into_iter().filter(|output| output.layer == "leaves").collect()
        };
        assert_eq!(outputs(&elsewhere.serving), outputs(&moved.serving), "kept by reference");
    }

    #[test]
    fn an_unchanged_step_takes_the_versions_and_the_client_of_its_step_now() {
        let fixture = fixture("update-settles");
        fixture.with_sources(&[head()]);
        write(&fixture.root().join("upper-internal"), "");
        let target = Target::Dir(fixture.scratch.0.join("local"));
        update(&fixture, &target, region).unwrap();

        // `head` 2 has the bytes of 1, `test/upper` gets a client file, and the store has no layer.
        fixture.fetched_version("head", "2", "head.txt", b"head\n");
        std::fs::remove_file(fixture.root().join("upper-internal")).unwrap();
        std::fs::remove_dir_all(fixture.store.root().join("layers")).unwrap();
        let moved = reading(&fixture, &target, "2").unwrap();
        assert!(!moved.baked.is_empty() && moved.baked.iter().all(|baked| baked.unchanged), "{:?}", moved.baked);
        let files = Release::read(&target, &moved.serving)
            .unwrap()
            .load(release::in_store(&fixture.store.reading(&target)))
            .unwrap();
        let upper = files.outputs.iter().find(|output| output.step == "test/upper").unwrap();
        assert_eq!((upper.snapshots["head"].version.as_str(), &upper.client), ("2", &crate::engine::Client::All));
        let file = &upper.files[0];
        let object = [(format!("objects/{}", file.sha256), file.size)];
        assert!(target.missing(&object, &BTreeSet::new()).unwrap().is_empty());
        let settled = review(&fixture, &target);
        assert!(settled.layers.is_empty() && settled.bakes.is_empty(), "{:?}", settled.layers);
    }

    #[test]
    fn a_machine_without_the_files_of_the_release_downloads_only_what_its_bakes_read() {
        let fixture = fixture("update-elsewhere");
        fixture.with_sources(&[]);
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let first = update(&fixture, &target, region).unwrap();
        let read = |id: &str| Release::read(&target, id).unwrap();
        let file = |release: &Release, step: &str| {
            let files = release.load(release::in_store(&fixture.store.reading(&target))).unwrap();
            files.outputs.iter().find(|output| output.step == step).unwrap().files[0].sha256.clone()
        };
        let upper = file(&read(&first.serving), "test/upper");

        write(&fixture.root().join("revised"), "test/join");
        let (store, updated) = elsewhere(&fixture, &target, true);
        let updated = updated.unwrap();
        assert_eq!(steps(&updated), ["test/join", "test/count"]);
        let release = read(&updated.serving);
        let fetched =
            ["head", "tail"].map(|source| store.snapshot(source, "1").unwrap().unwrap().files[0].sha256.clone());
        let objects: BTreeSet<String> = [file(&release, "test/join")].into();
        let downloads: BTreeSet<String> = [upper].into();
        let folders = std::fs::read_dir(store.root().join("objects")).unwrap();
        let held: BTreeSet<String> = folders
            .flat_map(|folder| std::fs::read_dir(folder.unwrap().path()).unwrap())
            .map(|object| object.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        // The store also gets the lists of the serving release, and of the new release.
        let lists: BTreeSet<String> =
            [read(&first.serving), release].iter().flat_map(Release::lists).map(|l| l.sha256).collect();
        let read = "test/join reads upper.txt, and test/count keeps its output";
        assert_eq!(held, &(&(&objects | &downloads) | &fetched.into()) | &lists, "{read}");
    }

    #[test]
    fn a_bake_that_reads_a_file_that_no_client_reads_bakes_its_step_again_on_a_machine_without_it() {
        let fixture = fixture("update-unheld");
        fixture.with_sources(&[]);
        write(&fixture.root().join("upper-internal"), "");
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let first = update(&fixture, &target, region).unwrap();
        write(&fixture.root().join("revised"), "test/join");
        let (_, updated) = elsewhere(&fixture, &target, true);
        let updated = updated.unwrap();
        assert_eq!(steps(&updated), ["test/upper", "test/join", "test/count"]);
        assert_eq!(updated.rollback, Some(first.serving));
    }

    #[test]
    fn a_machine_that_cannot_fetch_a_capture_that_the_release_read_refuses_while_it_lists() {
        let fixture = fixture("update-capture");
        let target = captured(&fixture);
        let refused = elsewhere(&fixture, &target, false).1.unwrap_err();
        assert_eq!(refused.code, Code::Blocked, "{}", refused.message);
        assert!(refused.message.starts_with("this machine cannot fetch head@1"), "{}", refused.message);
        assert!(refused.fix.starts_with(&format!("Run this update on `{}`", crate::machine())), "{}", refused.fix);
    }

    #[test]
    fn a_capture_version_that_the_store_started_takes_a_new_tile() {
        let fixture = fixture("update-capture-tile");
        let target = captured(&fixture);
        // The store started head@1, and lacks the file of the tile that the listing asks for.
        let record = fixture.store.snapshot("head", "1").unwrap().unwrap();
        std::fs::remove_file(fixture.store.object(&record.files[0].sha256)).unwrap();
        let error = update(&fixture, &target, |_| Ok(())).unwrap_err();
        assert!(error.message.contains("has no fetcher yet"), "the capture runs: {}", error.message);
    }

    /// A target that serves a release that read `head`, a capture, with a step list that asks
    /// for `head` per tile.
    fn captured(fixture: &Fixture) -> Target {
        let mut head = crate::fetch::tests::source("https://example.org/head.txt", "date");
        (head.id, head.fetch.kind) = ("head".into(), FetchKind::Capture);
        fixture.with_sources(&[head]);
        write(
            &fixture.root().join("data/trailview/ground.json"),
            r#"{"material": {"sources": []}, "lithology": {"sources": []}}"#,
        );
        let target = Target::Dir(fixture.scratch.0.join("local"));
        update(fixture, &target, region).unwrap();
        write(&fixture.root().join("listed"), "");
        target
    }

    #[test]
    fn a_file_that_a_machine_retrieved_again_keeps_its_entry_and_switches_nothing() {
        let fixture = fixture("update-retrieved");
        fixture.with_sources(&[]);
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let first = update(&fixture, &target, region).unwrap();
        let mut record = fixture.store.snapshot("head", "1").unwrap().unwrap();
        record.files[0].retrieved = crate::date::timestamp(0);
        fixture.store.put_snapshot(&record).unwrap();
        assert_eq!(update(&fixture, &target, |_| Ok(())).unwrap().serving, first.serving, "nothing switched");

        write(&fixture.root().join("revised"), "test/upper");
        let revised = update(&fixture, &target, |_| Ok(())).unwrap();
        let head = |id: &str| {
            let files =
                Release::read(&target, id).unwrap().load(release::in_store(&fixture.store.reading(&target))).unwrap();
            files.sources.into_iter().find(|f| f.source == "head")
        };
        assert_eq!(head(&revised.serving).unwrap().files, head(&first.serving).unwrap().files);
    }

    #[test]
    fn expanding_a_snapshot_keeps_serving_provenance_per_file() {
        let fixture = fixture("update-expanded-snapshot");
        let step = pipeline().remove(2);
        let built = fixture.build(std::slice::from_ref(&step)).unwrap().remove(0);
        let mut output = Output::new(&built.receipt, &step);
        let sources = reads(&fixture.store, std::slice::from_ref(&output), None).unwrap();
        let earlier = sources[0].files[0].clone();
        let serving = Files { sources, ..Default::default() };
        let mut other = fixture.store.snapshot("head", "1").unwrap().unwrap();
        other.files[0].sha256 = crate::store::sha256_hex(b"other bytes");
        fixture.store.put_snapshot(&other).unwrap();
        let kept = reads(&fixture.store, std::slice::from_ref(&output), Some(&serving)).unwrap();
        assert_eq!(kept[0].files, serving.sources[0].files);
        other.files[0].sha256 = earlier.sha256.clone();
        fixture.store.put_snapshot(&other).unwrap();
        fixture.fetched_version("head", "1", "extra.txt", b"extra");
        output.inputs[0].files.push("extra.txt".into());
        let mut record = fixture.store.snapshot("head", "1").unwrap().unwrap();
        for local_head in [true, false] {
            if local_head {
                record.files.iter_mut().find(|f| f.name == "head.txt").unwrap().retrieved = crate::date::timestamp(0);
            } else {
                record.files.retain(|f| f.name != "head.txt");
            }
            fixture.store.put_snapshot(&record).unwrap();
            let files = &reads(&fixture.store, std::slice::from_ref(&output), Some(&serving)).unwrap()[0].files;
            assert_eq!(files.len(), 2);
            assert_eq!(files[0].name, "extra.txt");
            assert_eq!(files[1], earlier);
        }
    }

    #[test]
    fn a_store_with_other_bytes_of_a_fetch_than_the_release_read_bakes_nothing() {
        let fixture = fixture("update-bytes");
        fixture.with_sources(&[]);
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let first = update(&fixture, &target, region).unwrap();
        // This store holds other bytes of head@1 than the store of the machine that made the release.
        let mut record = fixture.store.snapshot("head", "1").unwrap().unwrap();
        record.files[0].sha256 = crate::store::sha256_hex(b"other head\n");
        fixture.store.put_snapshot(&record).unwrap();
        write(&fixture.root().join("revised"), "test/upper");
        let layers = fixture.store.layers().unwrap().len();
        let refused = update(&fixture, &target, |_| Ok(())).unwrap_err();
        assert_eq!(refused.code, Code::VerifyFailed);
        assert!(refused.message.contains("head.txt of head@1"), "{}", refused.message);
        assert_eq!(release::serving(&target).unwrap().unwrap().0.serving.id, first.serving);
        assert_eq!(fixture.store.layers().unwrap().len(), layers, "nothing baked");
    }

    #[test]
    fn of_two_updates_at_the_same_time_one_holds_the_lock_and_the_other_stops() {
        let fixture = fixture("update-lock");
        fixture.with_sources(&[]);
        let target = Target::Dir(fixture.scratch.0.join("local"));
        update(&fixture, &target, region).unwrap();
        let gate = fixture.root().join("gate");
        std::fs::create_dir_all(&gate).unwrap();
        std::thread::scope(|scope| {
            let _opens = Opens(gate.join("open"));
            let first = scope.spawn(|| update(&fixture, &target, |_| Ok(())));
            arrives(&gate.join("waiting"));
            let second = update(&fixture, &target, |_| Ok(())).unwrap_err();
            assert_eq!(second.code, Code::Blocked);
            assert!(second.message.ends_with("holds the lock"), "{}", second.message);
            write(&gate.join("open"), "");
            assert_eq!(steps(&first.join().unwrap().unwrap()), ["counter/gate"]);
        });
        assert_eq!(lock::read(&target).unwrap().unwrap().0, lock::LockFile::Free, "the run frees it");
    }

    #[test]
    fn a_run_whose_lock_another_took_does_not_switch() {
        let fixture = fixture("update-takeover");
        fixture.with_sources(&[]);
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let served = update(&fixture, &target, region).unwrap().serving;
        let gate = fixture.root().join("gate");
        std::fs::create_dir_all(&gate).unwrap();
        std::thread::scope(|scope| {
            let _opens = Opens(gate.join("open"));
            let first = scope.spawn(|| update(&fixture, &target, |_| Ok(())));
            arrives(&gate.join("waiting"));
            let Some((lock::LockFile::Held(_), tag)) = lock::read(&target).unwrap() else { panic!("free") };
            lock::free(&target, tag).unwrap();
            let taken = lock::Held::take(&target, "another").unwrap();
            write(&gate.join("open"), "");
            let refused = first.join().unwrap().unwrap_err();
            assert!(refused.message.starts_with("another run took the lock"), "{}", refused.message);
            assert!(!refused.fix.contains("unlock"), "the lock is another run's: {}", refused.fix);
            assert_eq!(lock::holder(&target).unwrap().unwrap().run, "another", "the old run does not free it");
            taken.release().unwrap();
        });
        assert_eq!(release::serving(&target).unwrap().unwrap().0.serving.id, served, "release.json is unchanged");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_update_takes_over_the_lock_that_a_run_of_this_machine_kept_when_its_process_ended() {
        let fixture = fixture("update-died");
        fixture.with_sources(&[]);
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let dead = Run::create(&fixture.store, ["update", "local"]).unwrap();
        // The process ends without freeing the lock, as on an out-of-memory kill, and a program of
        // one of its steps still runs in the session that the run led.
        std::mem::forget(lock::Held::take(&target, dead.id()).unwrap());
        let status_file = dead.status_file();
        drop(dead);
        let mut program = std::process::Command::new("sleep");
        // SAFETY: setsid is async-signal-safe.
        unsafe {
            std::os::unix::process::CommandExt::pre_exec(program.arg("60"), || match libc::setsid() {
                -1 => Err(std::io::Error::last_os_error()),
                _ => Ok(()),
            })
        };
        let mut program = program.spawn().unwrap();
        let mut status: serde_json::Value = serde_json::from_slice(&std::fs::read(&status_file).unwrap()).unwrap();
        status["pid"] = program.id().into();
        std::fs::write(&status_file, serde_json::to_vec(&status).unwrap()).unwrap();
        let Some((lock::LockFile::Held(mut holder), _)) = lock::read(&target).unwrap() else { panic!("free") };

        holder.machine = "elsewhere".into();
        let lock_file = fixture.scratch.0.join("local").join(lock::LOCK);
        std::fs::write(&lock_file, serde_json::to_vec(&lock::LockFile::Held(holder.clone())).unwrap()).unwrap();
        let refused = update(&fixture, &target, region).unwrap_err();
        assert_eq!(refused.code, Code::Blocked, "only this machine knows that the process of its run ended");

        holder.machine = crate::machine();
        std::fs::write(&lock_file, serde_json::to_vec(&lock::LockFile::Held(holder)).unwrap()).unwrap();
        let refused = update(&fixture, &target, region).unwrap_err();
        assert_eq!(refused.code, Code::Blocked, "a program of the run still runs");
        program.kill().unwrap();
        program.wait().unwrap();
        update(&fixture, &target, region).unwrap();
        assert_eq!(lock::read(&target).unwrap().unwrap().0, lock::LockFile::Free, "the run frees it");
    }

    std::thread_local! {
        /// The clock of a wait for the follower: each sleep moves it on.
        static CLOCK: std::cell::Cell<Duration> = const { std::cell::Cell::new(Duration::ZERO) };
    }

    /// A wait for the follower on the clock of the test, which gives up after `give_up`.
    pub(in crate::cli) fn clock(give_up: Duration) -> Wait {
        Wait { give_up, now: || CLOCK.get(), sleep: |every| CLOCK.set(CLOCK.get() + every), ..Wait::RUN }
    }

    /// What `release.json` named, as `next` and as `serving`, at each answer of a follower.
    pub(in crate::cli) type Notes = std::sync::Arc<std::sync::Mutex<Vec<(Option<String>, String)>>>;

    /// A follower of `dir` at the origin that it gives, whose ready answers are `answers` in turn,
    /// then the last one again.
    pub(in crate::cli) fn follower(
        runtime: &tokio::runtime::Runtime,
        dir: &Path,
        answers: &[(u16, &'static str)],
    ) -> (String, Notes) {
        let (asked, answers, dir) = (Notes::default(), answers.to_vec(), dir.to_path_buf());
        let notes = asked.clone();
        let ready = move || {
            let named: Serving = serde_json::from_slice(&std::fs::read(dir.join(release::SERVING)).unwrap()).unwrap();
            let mut notes = notes.lock().unwrap();
            notes.push((named.next.map(|next| next.id), named.serving.id));
            let (status, body) = answers[(notes.len() - 1).min(answers.len() - 1)];
            std::future::ready((axum::http::StatusCode::from_u16(status).unwrap(), body))
        };
        let router = axum::Router::new().route("/planner-api/releases/{id}/ready", axum::routing::get(ready));
        let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let origin = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        runtime.spawn(async move { axum::serve(listener, router).await.unwrap() });
        (origin, asked)
    }

    /// Switch `target` from `base` to the published release `id` as for an R2 target, on the clock
    /// of the test, with a wait that gives up after `give_up`.
    fn switch_after_ready(
        fixture: &Fixture,
        target: &Target,
        (base, id): (Option<&(Serving, Tag)>, &str),
        give_up: Duration,
    ) -> Result<(), Error> {
        let wait = clock(give_up);
        let mut run = Run::create(&fixture.store, ["update", "local"]).unwrap();
        let switched = locked(&fixture.store, ("local", target), &mut run, |run, held| {
            switch_to(("local", target, "obc data update local"), base, id, &Http::new(), Some(wait), (run, held))
        });
        crate::cli::api::finish_run(run, switched)
    }

    #[test]
    fn an_r2_switch_names_the_release_as_next_and_waits_until_the_follower_serves_it() {
        let fixture = fixture("update-router-ready");
        let dir = fixture.scratch.0.join("local");
        let target = Target::Dir(dir.clone());
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let unknown = r#"{"state":"unknown","reason":"no release of the target has the planner release"}"#;
        // A 200 that is no answer of a follower, such as a page of the host, does not switch.
        let page = "<html>OpenBikeComputer</html>";
        let answers = [(503, r#"{"state":"starting"}"#), (404, unknown), (200, page), (200, r#"{"state":"ready"}"#)];
        let (api, asked) = follower(&runtime, &dir, &answers);
        let (a, _) = crate::serve::tests::release_at(&target, "device a", b"routing a", 1, &api);
        switch_after_ready(&fixture, &target, (None, &a), ready::GIVE_UP).unwrap();
        assert!(asked.lock().unwrap().is_empty(), "a target that serves nothing switches without the wait");
        let base = release::serving(&target).unwrap().unwrap();
        let (b, _) = crate::serve::tests::release_at(&target, "device b", b"routing b", 1, &api);

        let stale = (base.0.clone(), Tag("0".repeat(64)));
        let refused = switch_after_ready(&fixture, &target, (Some(&stale), &b), ready::GIVE_UP).unwrap_err();
        assert!(refused.message.ends_with("changed during the run; nothing switched"), "{}", refused.message);
        assert_eq!(release::serving(&target).unwrap().unwrap(), base, "`next` is written on the tag of the base");

        switch_after_ready(&fixture, &target, (Some(&base), &b), ready::GIVE_UP).unwrap();
        let waited = vec![(Some(b.clone()), a.clone()); 4];
        assert_eq!(*asked.lock().unwrap(), waited, "release.json names b as next, and serves a until b is ready");
        // The write of `next` changed the tag of the base, so the switch was on the tag of that write.
        let now = release::serving(&target).unwrap().unwrap().0;
        assert_eq!((now.serving.id, now.rollback.map(|role| role.id), now.next), (b, Some(a), None));
    }

    #[test]
    fn a_follower_that_never_serves_the_release_leaves_the_target_as_it_was() {
        let fixture = fixture("update-router-give-up");
        let dir = fixture.scratch.0.join("local");
        let target = Target::Dir(dir.clone());
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let reason = "not ready: needs a routing service that reads test format 2; it reads 1";
        let failed: &'static str = format!(r#"{{"state":"failed","reason":"{reason}"}}"#).leak();
        let (api, asked) = follower(&runtime, &dir, &[(503, failed)]);
        let (a, _) = crate::serve::tests::release_at(&target, "device a", b"routing a", 1, &api);
        assert!(release::switch(&target, None, &a).unwrap());
        let (b, _) = crate::serve::tests::release_at(&target, "device b", b"routing b", 2, &api);
        let keys = [release::SERVING, POINTERS[0], POINTERS[1]];
        let before = keys.map(|key| target.get(key).unwrap());

        let base = release::serving(&target).unwrap();
        let refused = switch_after_ready(&fixture, &target, (base.as_ref(), &b), Duration::from_secs(60)).unwrap_err();
        assert_eq!(refused.message, format!("local unchanged: {reason}"));
        let waited = vec![(Some(b.clone()), a.clone()); 7];
        assert_eq!(*asked.lock().unwrap(), waited, "an answer each 10 s, from 0 to 60 s, while b is next");
        assert_eq!(
            keys.map(|key| target.get(key).unwrap()),
            before,
            "release.json, without next again, and the pointers"
        );
    }
}
