//! Runs: a run fetches and builds a plan, as many steps at a time as the machine allows. It keeps
//! its status in `runs/<id>/status.json` of the store, the summary of it that the list of runs
//! reads in `runs/<id>/summary.json`, and its log in `runs/<id>/log`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::plan::{Build, Estimate, Plan};
use super::{build_step, order, panicked, prepare, reusable, Built, Receipt, Shape, Step};
use crate::date;
use crate::fetch::{self, http::Http};
use crate::release::Output;
use crate::sources::Source;
use crate::store::{Lock, Store, RESERVE};

/// How many steps run at a time.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub jobs: usize,
    /// The sum of the estimated peaks of the steps that run together, or `None` for no limit.
    pub memory_bytes: Option<u64>,
}

impl Limits {
    /// One step per core that the process can use, and three quarters of the smaller of the
    /// physical memory and the least `memory.max` of its cgroups: the rest is for the engine, the
    /// page cache and the other programs, which the cgroup limit counts too.
    pub fn machine() -> Self {
        // `available_parallelism` already honours the affinity mask and the cgroup `cpu.max`.
        let jobs = std::thread::available_parallelism().map_or(1, |n| n.get());
        let cgroup = super::cgroup::limit();
        let memory = memory().into_iter().chain(cgroup).min();
        Self { jobs, memory_bytes: memory.map(|memory| memory - memory / 4) }
    }
}

/// The physical memory of the machine.
#[cfg(unix)]
pub fn memory() -> Option<u64> {
    // SAFETY: sysconf reads a system value.
    let (pages, size) = unsafe { (libc::sysconf(libc::_SC_PHYS_PAGES), libc::sysconf(libc::_SC_PAGESIZE)) };
    (pages > 0 && size > 0).then(|| pages as u64 * size as u64)
}

#[cfg(not(unix))]
pub fn memory() -> Option<u64> {
    None
}

/// What a run uses besides its steps and its plan.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub store: &'a Store,
    /// The repository root: a command starts in it.
    pub root: &'a Path,
    /// The sources of `data/sources.toml`: a fetch finds its source here.
    pub sources: &'a [Source],
    pub http: &'a Http,
    /// The outputs that the update keeps: a step that reads one reads its files in the release.
    pub kept: &'a super::plan::Kept,
    /// The outputs of the serving release, by step: a planned step whose key is the key of its
    /// output there keeps its files, and does not bake.
    pub served: &'a BTreeMap<&'a str, &'a Output>,
    pub limits: Limits,
}
/// What a run records: its log gets a line, and its status changes.
#[derive(Debug, Clone)]
pub enum Event {
    Phase {
        phase: Phase,
    },
    /// The region and the parts of the settings that an update bakes.
    Settings {
        region: String,
        parts: Vec<String>,
    },
    /// The switch of the target to `release`.
    Switched {
        release: String,
    },
    /// Why the phase waits, such as the answer of the follower in `router-ready`.
    Waiting {
        reason: String,
    },
    FetchStarted {
        source: String,
        version: String,
        params: Vec<(String, String)>,
    },
    FetchFinished {
        source: String,
        version: String,
        params: Vec<(String, String)>,
        resolved: String,
        /// The size of the files that the fetch gave, downloaded or found in the store.
        bytes: u64,
        wall_ms: u64,
    },
    FetchFailed {
        source: String,
        version: String,
        params: Vec<(String, String)>,
        error: String,
    },
    StepStarted {
        step: String,
    },
    StepFinished {
        step: String,
        reused: bool,
        /// It kept its output of the serving release.
        unchanged: bool,
        receipt: Box<Receipt>,
    },
    StepFailed {
        step: String,
        error: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Phase {
    Prepare,
    Build,
    Verify,
    Upload,
    // An R2 target only: the run waits until the follower of the target serves the planner release
    // of the new release.
    RouterReady,
    Switch,
    Collect,
}

impl std::fmt::Display for Phase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = serde_json::to_value(self).map_err(|_| std::fmt::Error)?;
        f.write_str(name.as_str().unwrap_or_default())
    }
}

/// The status file and the log file of a run.
const STATUS: &str = "status.json";
/// The [`Summary`] of the status, which the list of runs reads in place of the status.
const SUMMARY: &str = "summary.json";
const LOG: &str = "log";
/// The review that a run of `update --dry-run` wrote.
pub const REVIEW: &str = "review.json";
/// The file whose presence stops a run: `obc data runs RUN --stop` writes it.
const STOP: &str = "stop";

/// How often a run writes its status at most while events come.
const SAVE: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, PartialEq, Eq)]
enum LeafStep {
    Pending,
    Baking,
    Done { unchanged: bool },
}

/// A run that this process runs. The process that holds the lock `run-<id>` is the process of the
/// run, so a reader knows that a run whose status says `running` still runs. Its store stays in
/// use until finish or drop.
pub struct Run {
    dir: PathBuf,
    status: Status,
    log: File,
    start: Instant,
    /// When the run wrote its status last, and whether it changed since.
    saved: Instant,
    unsaved: bool,
    /// The index in `status.layers` and the leaf of each step that the plan bakes.
    planned: HashMap<String, (usize, Option<String>)>,
    leaf_steps: HashMap<(usize, String), HashMap<String, LeafStep>>,
    /// Whether another process reserved the run, and this one runs it without a terminal.
    detached: bool,
    _lock: Lock,
    /// The shared store lock; `None` after [`Run::release_store`].
    using: Option<Lock>,
}

/// Reserve a run of the command `args`, the arguments after `obc data`: its id is its start time
/// `YYYY-MM-DD-HHMMSS`, with a suffix `-N` when another run has it. The folder `runs/<id>/`
/// reserves it, and its status says `starting` until a process takes the run.
pub fn reserve(store: &Store, args: &[String]) -> Result<String, String> {
    let started = date::timestamp(date::now());
    let base = format!("{}-{}", &started[..10], started[11..19].replace(':', ""));
    crate::store::durable_directory(&store.root().join("runs"))?;
    for n in 1.. {
        let id = if n == 1 { base.clone() } else { format!("{base}-{n}") };
        let dir = store.run(&id);
        match fs::create_dir(&dir) {
            Ok(()) => {
                let pid = std::process::id();
                let status = Status { id: id.clone(), args: args.to_vec(), pid, started, ..Status::default() };
                write_status(&dir, &status)?;
                return Ok(id);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", dir.display())),
        }
    }
    unreachable!("the ids never run out")
}

/// Write `status` and its summary into the folder `dir` of its run, each with one rename.
fn write_status(dir: &Path, status: &Status) -> Result<(), String> {
    write_file(dir, STATUS, serde_json::to_vec_pretty(status).map_err(|e| e.to_string())?)?;
    write_summary(dir, &Summary::of(status))
}

fn write_summary(dir: &Path, summary: &Summary) -> Result<(), String> {
    write_file(dir, SUMMARY, serde_json::to_vec(summary).map_err(|e| e.to_string())?)
}

/// Write the file `name` of the folder `dir` of a run with one rename.
fn write_file(dir: &Path, name: &str, bytes: Vec<u8>) -> Result<(), String> {
    let (path, part) = (dir.join(name), dir.join(format!(".{name}.part")));
    fs::write(&part, bytes).and_then(|()| fs::rename(&part, &path)).map_err(|e| format!("{}: {e}", path.display()))
}

impl Run {
    /// Start a run of the command `args`, the arguments after `obc data`, in this process.
    pub fn create(store: &Store, args: impl IntoIterator<Item = impl Into<String>>) -> Result<Run, String> {
        let args: Vec<String> = args.into_iter().map(Into::into).collect();
        let id = reserve(store, &args)?;
        Run::start(store, &id, false)
    }

    /// Start the run `id` that another process reserved, in this process.
    pub fn attach(store: &Store, id: &str) -> Result<Run, String> {
        Run::start(store, id, true)
    }

    fn start(store: &Store, id: &str, detached: bool) -> Result<Run, String> {
        check_id(id)?;
        let using = store.using()?;
        let lock = store.lock(&format!("run-{id}"))?;
        let dir = store.run(id);
        let reserved = status(store, id)?;
        if reserved.state != State::Starting {
            return Err(format!("run {id} started before"));
        }
        let log = OpenOptions::new().create(true).append(true).open(dir.join(LOG));
        let log = log.map_err(|e| format!("{}: {e}", dir.join(LOG).display()))?;
        let status = Status { pid: std::process::id(), state: State::Running, ..reserved };
        let now = Instant::now();
        let mut run = Run {
            dir,
            status,
            log,
            start: now,
            saved: now,
            unsaved: false,
            planned: HashMap::new(),
            leaf_steps: HashMap::new(),
            detached,
            _lock: lock,
            using: Some(using),
        };
        run.line(&format!("started `obc data {}`", run.status.args.join(" ")))?;
        run.save()?;
        Ok(run)
    }

    pub fn id(&self) -> &str {
        &self.status.id
    }

    /// Whether another process reserved the run: its standard error is the log of the run.
    pub fn detached(&self) -> bool {
        self.detached
    }

    /// Free the shared store lock, for a run that changes nothing in the store, such as `serve`:
    /// a collection does not refuse while it runs.
    pub fn release_store(&mut self) {
        self.using = None;
    }

    /// Record `event`: a line in the log, and the status, which the run writes at most each second
    /// while events come.
    pub fn record(&mut self, event: &Event) -> Result<(), String> {
        let line = self.apply(event);
        self.line(&line)?;
        self.unsaved = true;
        // A fetch can take long: its status shows that it runs, and that it ended, also when no
        // event follows for long, such as the tiles of a prepare.
        let now = matches!(
            event,
            Event::Phase { .. }
                | Event::Switched { .. }
                | Event::FetchStarted { .. }
                | Event::FetchFinished { .. }
                | Event::FetchFailed { .. }
                | Event::Waiting { .. }
        );
        if now || self.saved.elapsed() >= SAVE {
            self.save()?;
        }
        Ok(())
    }

    /// Write the status when it changed since the run wrote it.
    pub fn flush(&mut self) -> Result<(), String> {
        match self.unsaved {
            true => self.save(),
            false => Ok(()),
        }
    }

    fn save(&mut self) -> Result<(), String> {
        write_status(&self.dir, &self.status)?;
        (self.saved, self.unsaved) = (Instant::now(), false);
        Ok(())
    }

    /// The status file of the run.
    pub fn status_file(&self) -> PathBuf {
        self.dir.join(STATUS)
    }

    pub(crate) fn line(&mut self, text: &str) -> Result<(), String> {
        let at = date::timestamp(date::now());
        let line = format!("{} {text}\n", &at[11..19]);
        self.log.write_all(line.as_bytes()).map_err(|e| format!("run {}: {e}", self.status.id))
    }

    fn set_leaf_step(&mut self, step: &str, state: LeafStep) {
        let Some((at, Some(leaf))) = self.planned.get(step) else { return };
        let steps = self.leaf_steps.get_mut(&(*at, leaf.clone())).expect("planned leaf");
        let was_baking = steps.values().any(|s| *s == LeafStep::Baking);
        *steps.get_mut(step).expect("planned leaf step") = state;
        let layer = &mut self.status.layers[*at];
        let baking = steps.values().any(|s| *s == LeafStep::Baking);
        if baking && !was_baking {
            layer.leaves_baking.push(leaf.clone());
        } else if was_baking && !baking {
            layer.leaves_baking.retain(|name| name != leaf);
        }
        if steps.values().all(|s| matches!(s, LeafStep::Done { .. })) {
            layer.leaves_done.push(leaf.clone());
            if steps.values().all(|s| *s == (LeafStep::Done { unchanged: true })) {
                layer.leaves_unchanged.push(leaf.clone());
            }
        }
    }

    /// Apply `event` to the status, and give its line of the log.
    fn apply(&mut self, event: &Event) -> String {
        let at = Some(self.start.elapsed().as_millis() as u64);
        let status = &mut self.status;
        match event.clone() {
            Event::Phase { phase } => {
                if let Some(last) = status.phases.last_mut() {
                    (last.state, last.waiting) = (State::Ok, None);
                }
                let started = date::timestamp(date::now());
                status.phases.push(PhaseState { phase, state: State::Running, started, waiting: None });
                format!("phase {phase}")
            }
            Event::Settings { region, parts } => {
                let line = format!("settings: region {region}, parts {}", parts.join(","));
                (status.region, status.parts) = (Some(region), parts);
                line
            }
            Event::Waiting { reason } => {
                let line = format!("waiting: {reason}");
                if let Some(last) = status.phases.last_mut() {
                    last.waiting = Some(reason);
                }
                line
            }
            Event::Switched { release } => {
                let line = format!("switched to release {release}");
                status.switched.push(release);
                line
            }
            Event::FetchStarted { source, version, params } => {
                let line = format!("{} fetch started", fetched(&source, &version, &params));
                status.fetch(source, version, params).start_ms = at;
                line
            }
            Event::FetchFinished { source, version, params, resolved, bytes: size, wall_ms } => {
                let line = format!(
                    "{} fetched {resolved} in {}, {}",
                    fetched(&source, &version, &params),
                    duration(wall_ms),
                    bytes(size)
                );
                status.bytes_fetched += size;
                let fetch = status.fetch(source, version, params);
                (fetch.bytes, fetch.wall_ms, fetch.resolved) = (Some(size), Some(wall_ms), Some(resolved));
                fetch.end_ms = at;
                line
            }
            Event::FetchFailed { source, version, params, error } => {
                let line = format!("{} fetch failed: {error}", fetched(&source, &version, &params));
                let fetch = status.fetch(source, version, params);
                (fetch.error, fetch.end_ms) = (Some(error), at);
                line
            }
            Event::StepStarted { step } => {
                let line = format!("{step} started");
                if let Some((layer, _)) = self.planned.get(&step) {
                    let layer = &mut status.layers[*layer];
                    layer.started.get_or_insert_with(|| date::timestamp(date::now()));
                }
                // A tiled producer tries a failed step once more, and a step that starts again has no error yet.
                let started = status.step(&step);
                (started.start_ms, started.end_ms, started.error) = (at, None, None);
                self.set_leaf_step(&step, LeafStep::Baking);
                line
            }
            Event::StepFinished { step, reused, unchanged, receipt } => {
                let line = match (unchanged, reused) {
                    (true, _) => format!("{step} unchanged"),
                    (false, true) => format!("{step} reused"),
                    (false, false) => {
                        format!("{step} built in {}, {}", duration(receipt.wall_ms), bytes(receipt.bytes_out))
                    }
                };
                if !reused {
                    status.bytes_built += receipt.bytes_out;
                }
                if let Some((layer, _)) = self.planned.get(&step) {
                    status.layers[*layer].done += 1;
                }
                let run_step = status.step(&step);
                run_step.layer = receipt.layer.clone();
                (run_step.reused, run_step.unchanged) = (reused, unchanged);
                (run_step.wall_ms, run_step.cpu_ms, run_step.bytes_out) = if unchanged {
                    (None, None, None)
                } else {
                    (Some(receipt.wall_ms), receipt.cpu_ms, Some(receipt.bytes_out))
                };
                run_step.peak_rss_bytes = receipt.peak_rss_bytes;
                run_step.end_ms = at;
                run_step.reads = receipt.inputs.iter().map(|input| input.name.clone()).collect();
                self.set_leaf_step(&step, LeafStep::Done { unchanged });
                line
            }
            Event::StepFailed { step, error } => {
                let line = format!("{step} failed: {error}");
                let failed = status.step(&step);
                (failed.error, failed.end_ms) = (Some(error), at);
                self.set_leaf_step(&step, LeafStep::Pending);
                line
            }
        }
    }

    /// Log how many leaves of each tiled layer baked, and how many kept their output.
    fn count_leaves(&mut self) -> Result<(), String> {
        let built = self.status.steps.iter().filter(|step| !step.reused && step.wall_ms.is_some());
        let built: Vec<&(usize, Option<String>)> = built.filter_map(|step| self.planned.get(&step.step)).collect();
        let mut lines = Vec::new();
        for (at, layer) in self.status.layers.iter().enumerate() {
            let leaves = |steps: &mut dyn Iterator<Item = &(usize, Option<String>)>| -> BTreeSet<String> {
                steps.filter(|(layer, _)| *layer == at).filter_map(|(_, leaf)| leaf.clone()).collect()
            };
            let (total, baked) = (leaves(&mut self.planned.values()).len(), leaves(&mut built.iter().copied()).len());
            if total > 0 {
                let unchanged = layer.leaves_unchanged.len();
                lines.push(format!("{}: {baked} of {total} leaves baked, {unchanged} unchanged", layer.layer));
            }
        }
        lines.iter().try_for_each(|line| self.line(line))
    }

    /// The layers of the steps that `plan` bakes, with the leaves of a tiled layer.
    fn plan_layers(&mut self, plan: &Plan, steps: &[&Step]) -> Result<(), String> {
        let by_name: HashMap<&str, &Step> = steps.iter().map(|step| (step.name.as_str(), *step)).collect();
        for build in plan.builds() {
            let Some(&step) = by_name.get(build.step.as_str()) else { continue };
            if self.planned.contains_key(&step.name) {
                continue;
            }
            let layers = &mut self.status.layers;
            let at = layers.iter().position(|layer| layer.layer == step.layer.name).unwrap_or_else(|| {
                layers.push(LayerProgress { layer: step.layer.name.into(), ..LayerProgress::default() });
                layers.len() - 1
            });
            layers[at].total += 1;
            let leaf = super::leaf(&step.name).filter(|_| step.layer.shape == Shape::Tiled).map(str::to_string);
            if let Some(leaf) = &leaf {
                self.leaf_steps.entry((at, leaf.clone())).or_default().insert(step.name.clone(), LeafStep::Pending);
                layers[at].leaves_done.retain(|name| name != leaf);
                layers[at].leaves_unchanged.retain(|name| name != leaf);
            }
            self.planned.insert(step.name.clone(), (at, leaf));
        }
        self.save()
    }

    /// Count `steps` as the steps of `layer`, for a job that makes them itself, such as the tiles of
    /// a prepare: the status shows their progress as it shows that of the steps of a plan.
    pub fn plan_work(&mut self, layer: &str, steps: &[String]) -> Result<(), String> {
        let layers = &mut self.status.layers;
        let at = layers.iter().position(|progress| progress.layer == layer).unwrap_or_else(|| {
            layers.push(LayerProgress { layer: layer.into(), ..LayerProgress::default() });
            layers.len() - 1
        });
        for step in steps {
            if self.planned.insert(step.clone(), (at, None)).is_none() {
                self.status.layers[at].total += 1;
            }
        }
        self.save()
    }

    pub fn check_stop(&self, store: &Store) -> Result<(), String> {
        self.check_stopped()?;
        crate::store::check_free(store.root(), 0)
    }

    fn check_stopped(&self) -> Result<(), String> {
        if self.stopping() {
            return Err("the run stopped on a signal or `obc data runs RUN --stop`; it keeps what it baked".into());
        }
        Ok(())
    }

    /// Whether a signal or `obc data runs RUN --stop` stops the run.
    pub fn stopping(&self) -> bool {
        signalled() || self.dir.join(STOP).exists()
    }

    /// Write the status and flush the log.
    pub fn sync(&mut self) -> Result<(), String> {
        self.save()?;
        self.log.sync_all().map_err(|e| format!("run {}: {e}", self.status.id))
    }

    /// Fetch the fetches of `plan` one after another, then build its builds and reuse the layers
    /// that they read. After a fetch or a step fails, no other step starts; the steps that run
    /// finish. A later run reuses every layer that this one built.
    pub fn build(&mut self, context: &Context, steps: &[Step], plan: &Plan) -> Result<Vec<Built>, String> {
        let Context { store, root, limits, .. } = *context;
        self.check_stop(store)?;
        let _using = store.using()?;
        if limits.jobs == 0 {
            return Err("the limit of jobs is 0; it must be 1 or more".into());
        }
        let ordered = order(steps)?;
        let position: HashMap<&str, usize> =
            ordered.iter().enumerate().map(|(i, step)| (step.name.as_str(), i)).collect();
        if let Some(build) = plan.builds().find(|build| !position.contains_key(build.step.as_str())) {
            return Err(format!("the plan builds `{}`, which no step makes", build.step));
        }
        self.plan_layers(plan, &ordered)?;
        self.fetch(context, plan)?;
        let memory = limits.memory_bytes.map_or("no limit".into(), bytes);
        self.line(&format!("limits: {} jobs, {memory} of memory", limits.jobs))?;

        let planned: HashMap<&str, &Build> = plan.builds().map(|build| (build.step.as_str(), build)).collect();
        let exact = |build: &Build| build.estimate.filter(|estimate| !estimate.guess)?.peak_rss_bytes;
        let mut measured = HashMap::new();
        if limits.memory_bytes.is_some() && planned.values().any(|build| exact(build).is_none()) {
            store.layers()?.iter().for_each(|receipt| learn(&mut measured, receipt));
        }
        // The planned steps and the layers that they read, in dependency order.
        let mut needed: HashSet<&str> = planned.keys().copied().collect();
        for step in ordered.iter().rev() {
            if needed.contains(step.name.as_str()) {
                needed.extend(step.reads());
            }
        }
        let mut pending: Vec<&Step> = ordered.into_iter().filter(|step| needed.contains(step.name.as_str())).collect();
        longest_first(&mut pending, &planned);
        let outdated = "the plan is outdated; plan again";
        let mut done: HashMap<&str, Output> = HashMap::new();
        let mut ready = HashMap::new();
        let mut built = Vec::new();
        let mut failure: Option<String> = None;
        let (mut running, mut reserved) = (0, 0);
        let (disks, mut taken) = (Disks::of(store), [0, 0]);
        let (sender, receiver) = mpsc::channel();
        // Set when the run stops: the process group of each step that runs gets SIGTERM.
        let steps_stop = AtomicBool::new(false);
        std::thread::scope(|scope| loop {
            // A disk that cannot tell its free bytes fails the run: no step starts.
            let free = match pending.is_empty() {
                true => [0, 0],
                false => disks.free().unwrap_or_else(|error| {
                    failure.get_or_insert(error);
                    [0, 0]
                }),
            };
            let (mut i, mut held) = (0, false);
            while failure.is_none() && i < pending.len() {
                let step = pending[i];
                // A prepared step that cannot start waits without another look.
                if (running >= limits.jobs || held) && ready.contains_key(step.name.as_str()) {
                    i += 1;
                    continue;
                }
                if !step.reads().all(|name| done.contains_key(name)) {
                    i += 1;
                    continue;
                }
                let Some(&build) = planned.get(step.name.as_str()) else {
                    // A layer that a planned step reads: the release keeps it, or the store has it,
                    // unless the plan is old.
                    pending.remove(i);
                    if let Some(output) = context.kept.get(&step.name) {
                        done.insert(&step.name, output.clone());
                        continue;
                    }
                    let reused = prepare(store, step, &done)
                        .and_then(|(receipt, _)| {
                            reusable(store, &receipt.key).map(|stored| {
                                stored.map(|mut stored| {
                                    stored.inputs = receipt.inputs;
                                    stored
                                })
                            })
                        })
                        .and_then(|stored| stored.ok_or(outdated.into()));
                    match reused {
                        Ok(receipt) => {
                            done.insert(&step.name, Output::new(&receipt, step));
                        }
                        Err(e) => failure = Some(format!("step `{}`: {e}", step.name)),
                    }
                    continue;
                };
                let (key, again) = (build.key.as_deref(), build.again);
                // A step prepares once, also while it waits for a slot, and an unchanged step takes
                // none.
                let prepared = match ready.remove(step.name.as_str()) {
                    Some(prepared) => prepared,
                    None => {
                        let prepared = prepare(store, step, &done).and_then(|(receipt, request)| match key {
                            Some(key) if key != receipt.key => Err(outdated.to_string()),
                            _ => Ok((receipt, request)),
                        });
                        let served = context.served.get(step.name.as_str()).filter(|_| !again);
                        let unchanged = prepared.as_ref().ok().zip(served);
                        if let Some(((receipt, _), served)) =
                            unchanged.filter(|((receipt, _), served)| keeps(store, served, &receipt.key))
                        {
                            pending.remove(i);
                            // The files of the serving release, with the versions and the client of the
                            // step now.
                            let (files, digest) = (served.files.clone(), served.digest.clone());
                            let output = Output { files, digest, cost: served.cost, ..Output::new(receipt, step) };
                            let receipt = Receipt {
                                files: output.files.clone(),
                                digest: output.digest.clone(),
                                ..receipt.clone()
                            };
                            let event = Event::StepFinished {
                                step: step.name.clone(),
                                reused: true,
                                unchanged: true,
                                receipt: Box::new(receipt.clone()),
                            };
                            if let Err(e) = self.record(&event) {
                                failure.get_or_insert(e);
                            }
                            done.insert(&step.name, output.clone());
                            built.push(Built { receipt, reused: true, kept: Some(output) });
                            continue;
                        }
                        prepared
                    }
                };
                // A step that reserves more than the memory runs alone, as one that reserves all.
                let cost = match (&prepared, limits.memory_bytes) {
                    (Ok((receipt, _)), Some(memory)) => {
                        reservation(build.estimate, measured.get(kind(&receipt.step)), receipt.bytes_in).min(memory)
                    }
                    _ => 0,
                };
                let over = limits.memory_bytes.is_some_and(|memory| reserved + cost > memory);
                let mut need = disks.need(build.estimate);
                let short = Disks::short(free, taken, need);
                if let Some(disk) = short.filter(|_| running == 0) {
                    self.failed(step, disks.lacks(disk, free, need), &mut failure);
                    break;
                }
                // A step that does not fit holds back the steps after it, so that it starts first.
                held |= running > 0 && (over || short.is_some());
                if running >= limits.jobs || held {
                    ready.insert(step.name.as_str(), prepared);
                    i += 1;
                    continue;
                }
                // `Disks::short` checked the disks.
                if let Err(error) = self.check_stopped() {
                    failure = Some(error);
                    break;
                }
                pending.remove(i);
                // Optional cache space comes after the other steps' output and scratch estimates.
                let cache = step.options.get("cache_bytes").and_then(|n| n.as_u64()).is_some_and(|bytes| {
                    let disk = usize::from(disks.work.is_some());
                    let later = pending
                        .iter()
                        .filter_map(|s| planned.get(s.name.as_str()))
                        .map(|b| disks.need(b.estimate)[disk])
                        .fold(0u64, u64::saturating_add);
                    Disks::reserve_cache(free[disk], taken[disk], &mut need[disk], later, bytes)
                });
                // The files of the steps that it reads; a kept step's come from the target. A step
                // reads a symbolic-link object through its archive file.
                let prepared = prepared.and_then(|(receipt, mut request)| {
                    for file in request.layer_files.values().flatten() {
                        store.ensure(&file.sha256)?;
                    }
                    let inputs = request.snapshots.values_mut().chain(request.layers.values_mut());
                    for path in inputs.flat_map(BTreeMap::values_mut) {
                        *path = crate::store::readable(path)?;
                    }
                    Ok((receipt, request))
                });
                let started = self.record(&Event::StepStarted { step: step.name.clone() });
                match prepared.and_then(|prepared| started.map(|()| prepared)) {
                    Ok((receipt, mut request)) => {
                        request.memory_bytes = limits.memory_bytes.map(|memory| memory.saturating_sub(reserved));
                        let (sender, stop) = (sender.clone(), &steps_stop);
                        scope.spawn(move || {
                            // The loop waits for every step that it started, also one that panics.
                            let result = panic::catch_unwind(AssertUnwindSafe(|| {
                                build_step(store, root, step, (receipt, request), cache, again, stop)
                            }));
                            let result = result.unwrap_or_else(|payload| Err(panicked(payload)));
                            let _ = sender.send((step, (cost, need), result));
                        });
                        running += 1;
                        reserved += cost;
                        taken = [taken[0] + need[0], taken[1] + need[1]];
                    }
                    Err(e) => self.failed(step, e, &mut failure),
                }
            }
            if running == 0 {
                break;
            }
            let (step, (cost, need), result) = loop {
                let received = receiver.recv_timeout(SAVE);
                if self.stopping() {
                    steps_stop.store(true, Ordering::Relaxed);
                }
                match received {
                    Ok(received) => break received,
                    // The status shows the steps that started while a long step runs.
                    Err(_) => {
                        if let Err(e) = self.flush() {
                            failure.get_or_insert(e);
                        }
                    }
                }
            };
            running -= 1;
            reserved -= cost;
            taken = [taken[0] - need[0], taken[1] - need[1]];
            match result {
                Ok(result) => {
                    learn(&mut measured, &result.receipt);
                    let receipt = Box::new(result.receipt.clone());
                    let event = Event::StepFinished {
                        step: step.name.clone(),
                        reused: result.reused,
                        unchanged: false,
                        receipt,
                    };
                    if let Err(e) = self.record(&event) {
                        failure.get_or_insert(e);
                    }
                    done.insert(&step.name, Output::new(&result.receipt, step));
                    built.push(result);
                }
                Err(e) => self.failed(step, e, &mut failure),
            }
        });
        if let Some(failure) = failure {
            return Err(failure);
        }
        if let Some(step) = pending.first() {
            return Err(format!("step `{}` reads a layer that the run did not build; plan again", step.name));
        }
        // A collection keeps the layer of a cache step that a run used last, also when the run
        // reused an older one.
        let used = crate::date::timestamp(crate::date::now());
        for output in steps.iter().filter(|step| step.layer.cache).filter_map(|step| done.get(step.name.as_str())) {
            let _lock = store.lock(&format!("layer-{}", output.key))?;
            if let Some(mut receipt) = store.layer(&output.key)? {
                receipt.used = Some(used.clone());
                store.put_layer(&receipt)?;
            }
        }
        self.count_leaves()?;
        built.sort_by_key(|built| position[built.receipt.step.as_str()]);
        Ok(built)
    }

    /// Fetch what `plan` fetches.
    pub fn fetch(&mut self, context: &Context, plan: &Plan) -> Result<(), String> {
        for planned in plan.fetches() {
            self.check_stop(context.store)?;
            let source = context.sources.iter().find(|known| known.id == planned.source).ok_or_else(|| {
                format!(
                    "fetch {}@{}: no source `{}` in data/sources.toml",
                    planned.source, planned.version, planned.source
                )
            })?;
            let request = fetch::Request {
                refresh: false,
                source,
                version: Some(planned.version.clone()),
                params: planned.params.clone(),
            };
            self.fetch_request(context.root, context.store, context.http, &request, &planned.files)?;
        }
        Ok(())
    }

    /// Fetch `request`, and record it. `names` names the files of a prepared version that a step
    /// reads.
    pub fn fetch_request(
        &mut self,
        root: &Path,
        store: &Store,
        http: &Http,
        request: &fetch::Request<'_>,
        names: &[String],
    ) -> Result<crate::store::Snapshot, String> {
        self.check_stop(store)?;
        let (source, version, params) = (
            request.source.id.clone(),
            request.version.clone().unwrap_or_else(|| "newest".into()),
            request.params.clone(),
        );
        self.record(&Event::FetchStarted { source: source.clone(), version: version.clone(), params: params.clone() })?;
        let start = Instant::now();
        match fetch::fetch_recorded(root, store, http, request, names) {
            Ok(snapshot) => {
                let bytes = snapshot.files.iter().map(|file| file.size).sum();
                let wall_ms = start.elapsed().as_millis() as u64;
                self.record(&Event::FetchFinished {
                    source,
                    version,
                    params,
                    resolved: snapshot.version.clone(),
                    bytes,
                    wall_ms,
                })?;
                Ok(snapshot)
            }
            Err(error) => {
                let mut failed = format!("fetch {source}@{version}: {error}");
                if let Err(journal) = self.record(&Event::FetchFailed { source, version, params, error }) {
                    failed += &format!("; the run could not record the failure: {journal}");
                }
                Err(failed)
            }
        }
    }

    fn failed(&mut self, step: &Step, error: String, failure: &mut Option<String>) {
        let recorded = self.record(&Event::StepFailed { step: step.name.clone(), error: error.clone() });
        failure.get_or_insert(format!("step `{}`: {error}", step.name));
        if let Err(e) = recorded {
            failure.get_or_insert(e);
        }
    }

    /// End the run: `ok` without `error`, else `stopped` when a signal or `--stop` stopped it, or
    /// `failed`.
    pub fn finish(mut self, error: Option<RunError>) -> Result<(), String> {
        let state = match &error {
            None => State::Ok,
            Some(_) if self.stopping() => State::Stopped,
            Some(_) => State::Failed,
        };
        let status = &mut self.status;
        if let Some(last) = status.phases.last_mut() {
            last.state = state;
        }
        let wall_ms = self.start.elapsed().as_millis() as u64;
        (status.state, status.wall_ms) = (state, Some(wall_ms));
        status.error = error.map(|mut error| {
            let built = status.steps.iter().filter(|step| !step.reused && step.wall_ms.is_some());
            error.kept = built.map(|step| step.step.clone()).collect();
            error
        });
        let line = match &status.error {
            None => format!("finished in {}", duration(wall_ms)),
            Some(error) => format!("{}: {}", if state == State::Stopped { "stopped" } else { "failed" }, error.message),
        };
        self.line(&line)?;
        self.sync()
    }
}

/// Order `pending`, a dependency order, so that the step with the longest chain of planned steps
/// from it to the end of the run comes first: its estimated time and that of the longest chain of
/// the steps that read it. A step without an estimate counts as the longest. A step comes before
/// each step that reads it, so the order stays a dependency order.
fn longest_first(pending: &mut [&Step], planned: &HashMap<&str, &Build>) {
    let mut readers: HashMap<&str, Vec<&str>> = HashMap::new();
    for step in pending.iter() {
        step.reads().for_each(|name| readers.entry(name).or_default().push(&step.name));
    }
    let mut chain: HashMap<&str, u64> = HashMap::new();
    for step in pending.iter().rev() {
        let wall = planned.get(step.name.as_str()).map_or(0, |build| build.estimate.map_or(u64::MAX, |e| e.wall_ms));
        let after = readers.get(step.name.as_str()).into_iter().flatten().map(|reader| chain[reader]).max();
        chain.insert(&step.name, wall.saturating_add(after.unwrap_or(0)));
    }
    pending.sort_by_key(|step| std::cmp::Reverse(chain[step.name.as_str()]));
}

/// What the measured runs of a step tell of its memory: the smallest peak, and the input bytes and
/// the peak of the run that read the most. A run of a step in another region, or of another leaf of
/// a tiled step, counts. Another step of the same layer does not: a copy and a parse of one extract
/// differ greatly in memory.
struct Measured {
    smallest: u64,
    largest: (u64, u64),
}

/// What an unmeasured step reserves: a part for its process, and a part per input byte. A step that
/// parses OSM data can peak at 15 times the bytes that it reads.
pub(super) const UNMEASURED: (u64, u64) = (512 << 20, 16);

/// The memory that a step that reads `bytes_in` reserves: the peak of its estimate. For a guess, or
/// an estimate without a peak, the larger of that peak and what the measured runs of the step tell:
/// their smallest peak or, when that is more, its input bytes times the peak per input byte of the
/// run that read the most. The per-byte peak of a run that read little is mostly the fixed memory of
/// a process. Else [`UNMEASURED`].
fn reservation(estimate: Option<Estimate>, measured: Option<&Measured>, bytes_in: u64) -> u64 {
    let peak = estimate.and_then(|estimate| estimate.peak_rss_bytes);
    if let Some(peak) = peak.filter(|_| estimate.is_some_and(|estimate| !estimate.guess)) {
        return peak;
    }
    let learned = measured.map(|&Measured { smallest, largest: (read, most) }| {
        smallest.max((bytes_in as f64 * most as f64 / read as f64).ceil() as u64)
    });
    peak.max(learned).unwrap_or_else(|| UNMEASURED.0.saturating_add(bytes_in.saturating_mul(UNMEASURED.1)))
}

/// The disks that steps write: that of the store, which takes their output, and that of the work
/// folder, which takes their work files, when it is another.
struct Disks<'a> {
    store: &'a Path,
    work: Option<&'a Path>,
}

impl<'a> Disks<'a> {
    fn of(store: &'a Store) -> Self {
        Self { store: store.root(), work: Some(store.work_folder()).filter(|work| !same_disk(store.root(), work)) }
    }

    /// The bytes that a step with `estimate` writes on each disk.
    fn need(&self, estimate: Option<Estimate>) -> [u64; 2] {
        let Some(Estimate { bytes_out, work_bytes, .. }) = estimate else { return [0, 0] };
        if self.work.is_some() {
            [bytes_out, work_bytes]
        } else {
            [bytes_out.saturating_add(work_bytes), 0]
        }
    }

    /// The free bytes of each disk; `u64::MAX` where the system does not tell.
    fn free(&self) -> Result<[u64; 2], String> {
        let free =
            |folder: &Path| Ok::<_, String>(crate::store::free_bytes(folder)?.map_or(u64::MAX, |(_, free)| free));
        Ok([free(self.store)?, self.work.map_or(Ok(u64::MAX), free)?])
    }

    /// The disk whose `free` bytes cannot take `need` beside `taken` and keep [`RESERVE`] free.
    fn short(free: [u64; 2], taken: [u64; 2], need: [u64; 2]) -> Option<usize> {
        (0..2).find(|&disk| taken[disk].saturating_add(need[disk]).saturating_add(RESERVE) > free[disk])
    }

    fn reserve_cache(free: u64, taken: u64, need: &mut u64, later: u64, bytes: u64) -> bool {
        let spare = free.saturating_sub(RESERVE).saturating_sub(taken).saturating_sub(*need).saturating_sub(later);
        if free == u64::MAX || bytes == 0 || bytes > spare {
            return false;
        }
        *need += bytes;
        true
    }

    /// Why a step that needs `need` does not fit on `disk` alone.
    fn lacks(&self, disk: usize, free: [u64; 2], need: [u64; 2]) -> String {
        let folder = if disk == 0 { self.store } else { self.work.unwrap_or(self.store) };
        crate::store::short_of(folder, free[disk], need[disk])
    }
}

/// Whether `a` and `b`, or their nearest existing folders, are on one file system.
#[cfg(unix)]
fn same_disk(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let device = |path: &Path| path.ancestors().find_map(|path| fs::metadata(path).ok()).map(|found| found.dev());
    device(a) == device(b)
}

#[cfg(not(unix))]
fn same_disk(_: &Path, _: &Path) -> bool {
    true
}

/// The step without its leaf: the leaves of a tiled step run one program.
fn kind(step: &str) -> &str {
    super::leaf(step).map_or(step, |leaf| &step[..step.len() - leaf.len() - 1])
}

/// Add the peak of `receipt` to what the measured runs of its step tell.
fn learn(measured: &mut HashMap<String, Measured>, receipt: &Receipt) {
    let Some(peak) = receipt.peak_rss_bytes.filter(|_| receipt.own_process && receipt.bytes_in > 0) else {
        return;
    };
    let read = (receipt.bytes_in, peak);
    let step = measured.entry(kind(&receipt.step).into()).or_insert(Measured { smallest: peak, largest: read });
    step.smallest = step.smallest.min(peak);
    step.largest = step.largest.max(read);
}

/// Whether a step with `key` keeps `output` of the serving release: the keys are the same, and the
/// store has each file that no client reads, so a step that reads it finds every file.
fn keeps(store: &Store, output: &Output, key: &str) -> bool {
    output.key == key && output.files.iter().all(|file| output.client.includes(&file.path) || store.has(&file.sha256))
}

/// Set by SIGINT or SIGTERM.
static SIGNALLED: AtomicBool = AtomicBool::new(false);

/// Whether SIGINT or SIGTERM came: the run of this process stops before its next fetch, step or
/// phase, and the steps that run get SIGTERM.
pub fn signalled() -> bool {
    SIGNALLED.load(Ordering::Relaxed)
}

/// As SIGINT: [`signalled`] holds from now on in this process.
#[cfg(test)]
pub(crate) fn signal() {
    SIGNALLED.store(true, Ordering::Relaxed);
}

/// Stop the run of this process on SIGINT or SIGTERM, so that it ends as a failed run and frees
/// what it holds. A second signal ends the process at once.
pub fn stop_on_signals() {
    #[cfg(unix)]
    // SAFETY: the handler only stores atomics, and calls signal and raise, which are
    // async-signal-safe.
    unsafe {
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
    }
}

#[cfg(unix)]
extern "C" fn on_signal(signal: libc::c_int) {
    if SIGNALLED.swap(true, Ordering::Relaxed) {
        // SAFETY: see `stop_on_signals`.
        unsafe {
            libc::signal(signal, libc::SIG_DFL);
            libc::raise(signal);
        }
    }
    crate::fetch::http::stop();
}

/// Whether `id` has the form of a run id: `YYYY-MM-DD-HHMMSS`, and `-N` for a later run in the
/// same second.
pub fn check_id(id: &str) -> Result<(), String> {
    let (time, suffix) = id.split_at(id.len().min(17));
    let time_ok = time.len() == 17
        && time.bytes().enumerate().all(|(i, b)| if [4, 7, 10].contains(&i) { b == b'-' } else { b.is_ascii_digit() });
    let digits = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    if time_ok && (suffix.is_empty() || suffix.strip_prefix('-').is_some_and(digits)) {
        return Ok(());
    }
    Err(format!("`{id}` is not a run id: YYYY-MM-DD-HHMMSS"))
}

/// `runs/<id>/status.json`: a run as far as it went. The process of the run writes it. A reader
/// takes fields that it does not know, and gives a missing one its default, so a status of another
/// build of `obc data` reads.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct Status {
    pub id: String,
    /// The arguments after `obc data` that started the run.
    pub args: Vec<String>,
    /// The process of the run: while it starts, the process that reserved it, and then the
    /// process that it starts.
    pub pid: u32,
    pub state: State,
    /// `YYYY-MM-DDTHH:MM:SSZ`
    pub started: String,
    /// `null` until it ends.
    pub wall_ms: Option<u64>,
    /// Each phase that it entered, in order.
    pub phases: Vec<PhaseState>,
    /// Each layer whose steps it bakes, in the order of the plan.
    pub layers: Vec<LayerProgress>,
    pub fetches: Vec<RunFetch>,
    /// In the order they started.
    pub steps: Vec<RunStep>,
    /// The releases that the run switched the target to.
    pub switched: Vec<String>,
    /// The region and the parts that an update bakes; `null` and empty for another run, and until
    /// it has its settings.
    pub region: Option<String>,
    pub parts: Vec<String>,
    /// The size of the files of its fetches.
    pub bytes_fetched: u64,
    /// The size of the layers that it built; a reused layer is not counted.
    pub bytes_built: u64,
    /// `null` unless it failed or stopped.
    pub error: Option<RunError>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Reserved: no process took it yet.
    #[default]
    Starting,
    Running,
    Ok,
    /// It failed, or its process ended before it finished.
    Failed,
    /// A signal or `obc data runs RUN --stop` stopped it.
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct PhaseState {
    pub phase: Phase,
    pub state: State,
    /// When it began, `YYYY-MM-DDTHH:MM:SSZ`.
    pub started: String,
    /// Why it waits: in `router-ready`, the last answer of the follower of the target; in `prepare`,
    /// the run that prepares in the store.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waiting: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct LayerProgress {
    pub layer: String,
    /// The steps of the layer that the run bakes, and those that finished.
    pub total: usize,
    pub done: usize,
    /// The leaves `<i>-<j>` of a tiled layer whose steps finished, and those whose steps bake now.
    pub leaves_done: Vec<String>,
    pub leaves_baking: Vec<String>,
    /// The finished leaves whose steps all kept their output of the serving release.
    pub leaves_unchanged: Vec<String>,
    /// When its first step started, `YYYY-MM-DDTHH:MM:SSZ`; `null` before.
    pub started: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct RunError {
    /// The code of the [error](#errors).
    pub code: String,
    pub message: String,
    pub fix: String,
    /// The steps whose layers the run built: the store keeps them, and the next update reuses
    /// them.
    #[serde(default)]
    pub kept: Vec<String>,
}

impl RunError {
    pub fn new(code: impl Into<String>, message: impl Into<String>, fix: impl Into<String>) -> Self {
        RunError { code: code.into(), message: message.into(), fix: fix.into(), kept: Vec::new() }
    }
}

/// The code of a run that failed without an error of its command.
pub(crate) const RUN_FAILED: &str = "run_failed";

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct RunFetch {
    pub source: String,
    pub version: String,
    pub resolved: Option<String>,
    pub params: Vec<(String, String)>,
    /// When it started and when it ended, in milliseconds after the start of the run; `null` before.
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    /// `None` while it runs, and when it failed.
    pub bytes: Option<u64>,
    pub wall_ms: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(default)]
pub struct RunStep {
    pub step: String,
    /// Empty until it finishes.
    pub layer: String,
    pub reused: bool,
    /// It kept its output of the serving release: its key is the key of that output.
    pub unchanged: bool,
    /// When it started and when it finished or failed, in milliseconds after the start of the run;
    /// `null` before. An unchanged step does not start.
    pub start_ms: Option<u64>,
    pub end_ms: Option<u64>,
    /// `null` while it runs, when it failed, and when it is unchanged.
    pub wall_ms: Option<u64>,
    /// User plus system CPU time; `null` as `wall_ms` is, and when the system does not report it.
    pub cpu_ms: Option<u64>,
    /// The highest anonymous memory of the step with all its processes, as in its receipt; `null`
    /// when it ended before the first sample. A block of a prepare run has the peak resident set of
    /// its largest process.
    pub peak_rss_bytes: Option<u64>,
    pub bytes_out: Option<u64>,
    /// The inputs that it read.
    pub reads: Vec<String>,
    pub error: Option<String>,
    /// The steps of this run that read it. `runs RUN` gives it; the status file has none.
    pub users: Vec<String>,
    /// Its wall time in the newest earlier run that built it. Only the text of `obc data runs RUN`
    /// gives it: it reads the status of each earlier run.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_wall_ms: Option<u64>,
}

impl Status {
    /// The fetch of `source@version` with `params`: a version fetched with two sets of params is
    /// two fetches.
    fn fetch(&mut self, source: String, version: String, params: Vec<(String, String)>) -> &mut RunFetch {
        let same = |fetch: &RunFetch| (&fetch.source, &fetch.version, &fetch.params) == (&source, &version, &params);
        let at = self.fetches.iter().position(same).unwrap_or_else(|| {
            self.fetches.push(RunFetch { source, version, params, ..RunFetch::default() });
            self.fetches.len() - 1
        });
        &mut self.fetches[at]
    }

    fn step(&mut self, name: &str) -> &mut RunStep {
        let at = self.steps.iter().position(|step| step.step == name).unwrap_or_else(|| {
            self.steps.push(RunStep { step: name.into(), ..RunStep::default() });
            self.steps.len() - 1
        });
        &mut self.steps[at]
    }
}

/// A run, as `obc data runs` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct Summary {
    pub id: String,
    /// The arguments after `obc data` that started the run.
    pub args: Vec<String>,
    /// `YYYY-MM-DDTHH:MM:SSZ`
    pub started: String,
    pub state: State,
    /// `null` until it ends.
    pub wall_ms: Option<u64>,
    pub bytes_fetched: u64,
    pub bytes_built: u64,
    /// The target that it changes: the TARGET of `update`, `publish` and `rollback`.
    pub target: Option<String>,
    /// The region and the parts that an update bakes.
    pub region: Option<String>,
    pub parts: Vec<String>,
    /// The releases that it switched its target to.
    pub switched: Vec<String>,
    /// `null` unless it failed or stopped.
    pub error: Option<RunError>,
}

impl Summary {
    fn of(status: &Status) -> Summary {
        let changes = ["update", "publish", "rollback"].contains(&status.args.first().map_or("", String::as_str));
        Summary {
            id: status.id.clone(),
            args: status.args.clone(),
            started: status.started.clone(),
            state: status.state,
            wall_ms: status.wall_ms,
            bytes_fetched: status.bytes_fetched,
            bytes_built: status.bytes_built,
            target: status.args.get(1).filter(|_| changes).cloned(),
            region: status.region.clone(),
            parts: status.parts.clone(),
            switched: status.switched.clone(),
            error: status.error.clone(),
        }
    }
}

/// A run as `obc data runs RUN` gives it: its status, with the users and the earlier times of its
/// steps, and the end of its log.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct View {
    #[serde(flatten)]
    pub status: Status,
    /// The last lines of `runs/<id>/log`.
    pub log: Vec<String>,
    /// The path of that log on the machine of the run.
    pub log_path: String,
    /// The review that a run of `update --dry-run` wrote; `null` for another run, and until the
    /// review is done.
    pub review: Option<serde_json::Value>,
}

/// How many lines of the log a [`View`] gives.
const TAIL: usize = 50;

/// The status of run `id`. A run whose process ended before it finished has failed.
pub fn status(store: &Store, id: &str) -> Result<Status, String> {
    check_id(id)?;
    let dir = store.run(id);
    if !dir.is_dir() {
        return Err(format!("no run `{id}`"));
    }
    // The lock before the status: a run that ends after this has written its last status.
    let running = store.is_locked(&format!("run-{id}"))?;
    let read = fs::read(dir.join(STATUS)).map_err(|e| e.to_string());
    let mut status: Status = match read.and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string())) {
        Ok(status) => status,
        // Its process is not known (pid 0): `stop` signals no process of it.
        Err(e) => {
            let message = format!("run {id}: {STATUS} cannot be read: {e}; its log tells why");
            let fix = "Read its log: `obc data runs RUN`.";
            return Ok(Status {
                id: id.into(),
                state: if running { State::Running } else { State::Failed },
                error: (!running).then(|| RunError::new(RUN_FAILED, message, fix)),
                ..Status::default()
            });
        }
    };
    let died = match status.state {
        State::Running => Some(("its process ended before it finished", ENDED)),
        State::Starting if !alive(status.pid) => Some(("its process never started", "Run its command again.")),
        _ => None,
    };
    if let Some((message, fix)) = died.filter(|_| !running) {
        status.state = State::Failed;
        status
            .phases
            .iter_mut()
            .filter(|phase| phase.state == State::Running)
            .for_each(|phase| phase.state = State::Failed);
        status.layers.iter_mut().for_each(|layer| layer.leaves_baking.clear());
        // A step that started and did not finish has no layer and no error yet.
        let building: Vec<&str> = status
            .steps
            .iter()
            .filter(|step| step.layer.is_empty() && step.error.is_none())
            .map(|step| step.step.as_str())
            .collect();
        let message = match building.is_empty() {
            true => message.to_string(),
            false => format!("{message}, while it built {}", building.join(", ")),
        };
        status.error.get_or_insert_with(|| RunError::new(RUN_FAILED, message, fix));
    }
    Ok(status)
}

/// The fix of a run whose process ended before it finished.
const ENDED: &str = "A process that ends without an error was often stopped by the kernel, for lack of memory \
                     or at a restart; the system log names it. Run its command again: it takes over a lock that \
                     the run kept, and reuses what the run built.";

/// Whether `holder` is a run of this machine in `store` whose process ended, and no process of its
/// session runs, such as a program of a step: it cannot free the lock that it holds, so the next
/// run takes the lock over.
pub fn died(store: &Store, holder: &crate::lock::Holder) -> bool {
    ended(store, holder) && status(store, &holder.run).is_ok_and(|status| !session_alive(status.pid))
}

/// Whether the run that holds a lock is a run of this machine in `store` that does not run: it ended
/// without freeing the lock.
pub fn ended(store: &Store, holder: &crate::lock::Holder) -> bool {
    holder.machine == crate::machine()
        && status(store, &holder.run).is_ok_and(|status| !matches!(status.state, State::Running | State::Starting))
}

/// Whether a process of the session `pid` runs. A detached run leads its session, so the programs
/// of its steps stay in the session after it ended, each step in a process group of its own.
#[cfg(target_os = "linux")]
fn session_alive(pid: u32) -> bool {
    let Ok(sid @ 1..) = libc::pid_t::try_from(pid) else { return false };
    let Ok(processes) = fs::read_dir("/proc") else { return true };
    let mut pids = processes.flatten().filter_map(|entry| entry.file_name().to_str()?.parse::<libc::pid_t>().ok());
    // SAFETY: getsid reads the session of a process.
    pids.any(|process| unsafe { libc::getsid(process) } == sid)
}

/// Only Linux lists the processes of a session. Elsewhere a session counts as running, so only
/// `unlock` frees the lock of a run that died.
#[cfg(not(target_os = "linux"))]
fn session_alive(_: u32) -> bool {
    true
}

/// Whether the process `pid` runs.
fn alive(pid: u32) -> bool {
    #[cfg(unix)]
    if let Ok(pid @ 1..) = libc::pid_t::try_from(pid) {
        // SAFETY: signal 0 only checks that the process exists.
        let found = unsafe { libc::kill(pid, 0) } == 0;
        return found || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
    }
    false
}

/// Every run in the store, newest first. It reads the summary of each run, and the status only of a
/// run without a summary, or of a run that ran when it last wrote its summary and whose process no
/// longer holds it. Such a run that ended gets its summary then, once: its status no longer
/// changes. A reserved run that no process took yet can still start, so it gets none.
pub fn list(store: &Store) -> Result<Vec<Summary>, String> {
    let summary = |id: &String| -> Result<Summary, String> {
        let read = fs::read(store.run(id).join(SUMMARY)).ok();
        let found = read.and_then(|bytes| serde_json::from_slice::<Summary>(&bytes).ok());
        let ended = |state: State| !matches!(state, State::Starting | State::Running);
        match found {
            Some(summary) if ended(summary.state) => Ok(summary),
            Some(summary) if store.is_locked(&format!("run-{id}"))? => Ok(summary),
            found => {
                let summary = Summary::of(&status(store, id)?);
                if ended(summary.state) && found.is_none_or(|found| found.state != State::Starting) {
                    // A summary that cannot be written leaves the read of the status to the next list.
                    let _ = write_summary(&store.run(id), &summary);
                }
                Ok(summary)
            }
        }
    };
    ids(store)?.iter().rev().map(summary).collect()
}

/// Run `id`, with the users of each step and the end of its log. With `last`, each step has its
/// time in the newest earlier run that built it, which reads the status of each earlier run.
pub fn view(store: &Store, id: &str, last: bool) -> Result<View, String> {
    let mut run = status(store, id)?;
    let names: HashSet<String> = run.steps.iter().map(|step| step.step.clone()).collect();
    let mut users: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for step in &run.steps {
        for read in step.reads.iter().filter(|read| names.contains(read.as_str())) {
            users.entry(read.clone()).or_default().push(step.step.clone());
        }
    }
    let earlier = match last {
        true => {
            let ids = ids(store)?;
            let at = ids.iter().position(|run| run == id).unwrap_or(ids.len());
            ids[..at].iter().rev().map(|id| status(store, id)).collect::<Result<Vec<_>, _>>()?
        }
        false => Vec::new(),
    };
    for step in &mut run.steps {
        step.users = users.get(&step.step).cloned().unwrap_or_default();
        step.last_wall_ms = earlier
            .iter()
            .find_map(|run| run.steps.iter().find(|earlier| earlier.step == step.step && !earlier.reused)?.wall_ms);
    }
    let path = store.run(id).join(LOG);
    let review = fs::read(store.run(id).join(REVIEW)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
    Ok(View { status: run, log: tail(&path), log_path: path.display().to_string(), review })
}

/// The last [`TAIL`] lines of the log at `path`, from its last bytes only. The output of a step
/// can be any bytes.
fn tail(path: &Path) -> Vec<String> {
    let Ok(mut file) = File::open(path) else { return Vec::new() };
    let length = file.seek(SeekFrom::End(0)).unwrap_or(0);
    let from = length.saturating_sub(TAIL as u64 * 400);
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(from)).and_then(|_| file.read_to_end(&mut bytes)).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    // A read from the middle of the file starts in the middle of a line.
    let lines: Vec<&str> = text.lines().skip(usize::from(from > 0)).collect();
    lines[lines.len().saturating_sub(TAIL)..].iter().map(|line| line.to_string()).collect()
}

/// The id of every run, oldest first.
fn ids(store: &Store) -> Result<Vec<String>, String> {
    let dir = store.root().join("runs");
    let mut ids: Vec<String> = match fs::read_dir(&dir) {
        Ok(entries) => entries
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|id| check_id(id).is_ok())
            .collect(),
        Err(e) if e.kind() == ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    };
    ids.sort_by_key(|id| {
        let (time, suffix) = id.split_at(17);
        (time.to_string(), suffix.trim_start_matches('-').parse::<u32>().unwrap_or(1))
    });
    Ok(ids)
}

/// Follow run `id` until it ends, or until SIGINT or SIGTERM come: give `each` the lines that its
/// log gets and its status, when one of them changed. The status when it ended, or `None` after a
/// signal: the run continues.
pub fn follow(
    store: &Store,
    id: &str,
    mut each: impl FnMut(&str, &Status) -> Result<(), String>,
) -> Result<Option<Status>, String> {
    let path = store.run(id).join(LOG);
    let mut log = File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut last: Option<Status> = None;
    loop {
        let running = store.is_locked(&format!("run-{id}"))?;
        let mut bytes = Vec::new();
        log.read_to_end(&mut bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        // A part of a line waits for its end.
        let complete = bytes.iter().rposition(|byte| *byte == b'\n').map_or(0, |end| end + 1);
        log.seek(SeekFrom::Current(complete as i64 - bytes.len() as i64)).map_err(|e| e.to_string())?;
        let status = status(store, id)?;
        if complete > 0 || last.as_ref() != Some(&status) {
            each(&String::from_utf8_lossy(&bytes[..complete]), &status)?;
        }
        if !running && status.state != State::Starting {
            return Ok(Some(status));
        }
        last = Some(status);
        if signalled() {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The variable that names the run of a process that [`detach`] started.
pub const RUN: &str = "OBC_DATA_RUN";

/// Start the command `args`, the arguments after `obc data`, as a run in a process of its own: a
/// session without a terminal, so closing the terminal does not stop it. It writes its output to
/// its log. Gives the id of the run once its process wrote its status.
pub fn detach(store: &Store, args: &[String]) -> Result<String, String> {
    let id = reserve(store, args)?;
    let dir = store.run(&id);
    let log = OpenOptions::new().create(true).append(true).open(dir.join(LOG));
    let log = log.map_err(|e| format!("{}: {e}", dir.join(LOG).display()))?;
    // On Linux, the image of this process, also when its file was replaced since: the run does the
    // review that this process made.
    #[cfg(target_os = "linux")]
    let program = PathBuf::from("/proc/self/exe");
    #[cfg(not(target_os = "linux"))]
    let program = std::env::current_exe().map_err(|e| format!("the program of `obc data`: {e}"))?;
    let mut command = std::process::Command::new(program);
    command.args(args).env(RUN, &id).stdin(std::process::Stdio::null());
    command.stdout(log.try_clone().map_err(|e| e.to_string())?).stderr(log);
    #[cfg(unix)]
    // SAFETY: setsid is async-signal-safe.
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(&mut command, || match libc::setsid() {
            -1 => Err(std::io::Error::last_os_error()),
            _ => Ok(()),
        });
    }
    // The lock of the run keeps its process waiting until its status names it.
    let lock = store.lock(&format!("run-{id}"))?;
    let starting = |pid: u32, error: Option<String>| -> Result<(), String> {
        let reserved = status(store, &id)?;
        // A status that left `starting` is the one of the run.
        if reserved.state != State::Starting {
            return Ok(());
        }
        let failed =
            error.map(|message| RunError::new(RUN_FAILED, message, format!("Read its log: `obc data runs {id}`.")));
        let state = if failed.is_some() { State::Failed } else { State::Starting };
        write_status(&dir, &Status { pid, state, error: failed, ..reserved })
    };
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) => {
            starting(0, Some(format!("its process did not start: {e}")))?;
            return Err(format!("run {id} did not start: {e}"));
        }
    };
    starting(child.id(), None)?;
    drop(lock);
    loop {
        if status(store, &id)?.state != State::Starting {
            return Ok(id);
        }
        if let Some(exit) = child.try_wait().map_err(|e| format!("run {id}: {e}"))? {
            if status(store, &id)?.state != State::Starting {
                return Ok(id);
            }
            starting(child.id(), Some(format!("its process ended before it started the run ({exit})")))?;
            return Err(format!("run {id} did not start ({exit}); `obc data runs {id}` shows its log"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Only the caller that creates the marker may signal the run.
fn request_stop(path: &Path) -> Result<bool, String> {
    match File::create_new(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// Stop run `id`: write its stop file, and send SIGTERM to the process group of its process, once.
/// It frees what it holds, and keeps what it baked. A run that starts, or whose process is not
/// known because its status cannot be read, gets only the stop file.
pub fn stop(store: &Store, id: &str) -> Result<Status, String> {
    let status = status(store, id)?;
    if !matches!(status.state, State::Starting | State::Running) {
        return Err(format!("run {id} does not run"));
    }
    let path = store.run(id).join(STOP);
    // A second signal would end the process at once, and leave its lock held.
    if !request_stop(&path)? {
        return self::status(store, id);
    }
    // Read after the stop file: a process that takes the run later reads that file. The process of
    // a run that starts can be the one that reserved it.
    let status = self::status(store, id)?;
    #[cfg(unix)]
    if let Some(pid @ 1..) = libc::pid_t::try_from(status.pid).ok().filter(|_| status.state == State::Running) {
        // SAFETY: kill sends a signal. The lock of the run says that its process still runs. A
        // detached run leads its process group; a run in a terminal may not.
        unsafe {
            if libc::kill(-pid, libc::SIGTERM) != 0 {
                libc::kill(pid, libc::SIGTERM);
            }
        }
    }
    Ok(status)
}

/// `SOURCE@VERSION NAME=VALUE…`
pub fn fetched(source: &str, version: &str, params: &[(String, String)]) -> String {
    let params = params.iter().map(|(name, value)| format!(" {name}={value}"));
    format!("{source}@{}{}", crate::prepared::show(version), params.collect::<String>())
}

pub fn duration(ms: u64) -> String {
    let seconds = ms / 1000;
    match seconds {
        0 => format!("{ms} ms"),
        1..60 => format!("{seconds}s"),
        60..3600 => format!("{}m {:02}s", seconds / 60, seconds % 60),
        _ => format!("{}h {:02}m", seconds / 3600, seconds / 60 % 60),
    }
}

pub fn bytes(n: u64) -> String {
    match n {
        0..1_000 => format!("{n} B"),
        1_000..1_000_000 => format!("{:.1} kB", n as f64 / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.2} GB", n as f64 / 1e9),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::engine::tests::{fixture, pipeline, snapshot, step, summary, write, JOIN, NAMED};
    use crate::engine::{Function, Input, Request, Run as StepRun};
    use crate::store::Requested;

    /// The log of run `id`, without the time of each line.
    fn logged(store: &Store, id: &str) -> Vec<String> {
        let text = std::fs::read_to_string(store.run(id).join(LOG)).unwrap();
        text.lines().map(|line| line[9..].to_string()).collect()
    }

    #[test]
    fn a_run_records_its_status_and_log_and_a_later_run_resumes_after_a_failed_step() {
        let fixture = fixture("runs-resume");
        let join = fixture.root().join("join.py");
        std::fs::write(&join, "raise SystemExit(3)\n").unwrap();
        let err = fixture.build(&pipeline()).unwrap_err();
        assert!(err.starts_with("step `test/join`: `python3 join.py` failed"), "{err}");
        let failed = list(&fixture.store).unwrap().remove(0);
        let lines = logged(&fixture.store, &failed.id);
        assert_eq!(lines[0], "started `obc data build test`");
        assert!(lines[1].starts_with("limits: ") && lines[1].ends_with(" of memory"), "{lines:?}");
        assert_eq!(lines[2], "test/upper started");
        assert!(lines[3].starts_with("test/upper built in ") && lines[3].ends_with(", 5 B"), "{lines:?}");
        assert!(lines[5].starts_with("test/join failed: "), "{lines:?}");
        let status = status(&fixture.store, &failed.id).unwrap();
        let progress = (&status.layers[0].layer, status.layers[0].done, status.layers[0].total);
        assert_eq!(progress, (&"test".to_string(), 1, 3), "test/upper of three steps");
        assert_eq!(status.error.unwrap().kept, ["test/upper"], "the store keeps what it built");

        std::fs::write(&join, JOIN).unwrap();
        let built = fixture.build(&pipeline()).unwrap();
        assert_eq!(summary(&built), [("test/join", false), ("test/count", false)], "test/upper is in the store");
        let mut steps = pipeline();
        steps[1].options = serde_json::json!({"note": "the same bytes"});
        fixture.build(&steps).unwrap();

        let runs = list(&fixture.store).unwrap();
        let states: Vec<_> = runs.iter().map(|run| (run.args.join(" "), run.state)).collect();
        let build = || "build test".to_string();
        assert_eq!(states, [(build(), State::Ok), (build(), State::Ok), (build(), State::Failed)]);
        assert_eq!(runs[2], failed);
        assert_eq!(runs[1].bytes_built, 10 + 1, "joined.txt and count/lines.txt");
        assert_eq!(runs[0].bytes_built, 10, "test/count is reused");

        let resumed = view(&fixture.store, &runs[1].id, true).unwrap().status;
        let steps: Vec<(&str, &[String])> =
            resumed.steps.iter().map(|s| (s.step.as_str(), s.users.as_slice())).collect();
        assert_eq!(steps, [("test/join", &["test/count".to_string()][..]), ("test/count", &[][..])]);
        assert!(
            resumed.steps.iter().all(|step| step.start_ms <= step.end_ms && step.start_ms.is_some()),
            "{resumed:?}"
        );
        let last = view(&fixture.store, &runs[0].id, true).unwrap();
        assert_eq!(last.status.steps[0].last_wall_ms, resumed.steps[0].wall_ms);
        assert_eq!(last.log.last().map(|line| &line[9..18]), Some("finished "));
        let error = view(&fixture.store, &failed.id, true).unwrap().status.steps[1].error.clone();
        assert_eq!(error.as_deref(), Some(&err["step `test/join`: ".len()..]));
    }

    #[test]
    fn a_run_marks_the_cache_layers_that_it_used() {
        static CACHE: crate::engine::Layer =
            crate::engine::Layer { name: "cache", cache: true, ..crate::engine::tests::TEST };
        let fixture = fixture("runs-cache");
        let steps = |after: u32| {
            let cache = step("test/cache", vec![snapshot("head", "1", &[])], "out.txt", StepRun::Rust(&NAMED));
            let next = step("test/after", vec![Input::step("test/cache")], "out.txt", StepRun::Rust(&NAMED));
            vec![Step { layer: &CACHE, ..cache }, Step { options: serde_json::json!({ "after": after }), ..next }]
        };
        let built = fixture.build(&steps(1)).unwrap();
        let key = built.iter().find(|built| built.receipt.step == "test/cache").unwrap().receipt.key.clone();
        let mut receipt = fixture.store.layer(&key).unwrap().unwrap();
        assert!(receipt.used.is_some(), "the run that built it used it");
        receipt.used = None;
        fixture.store.put_layer(&receipt).unwrap();
        // A run that reads the cache layer and builds only the step after it.
        let built = fixture.build(&steps(2)).unwrap();
        assert!(built.iter().all(|built| built.receipt.step != "test/cache"));
        assert!(fixture.store.layer(&key).unwrap().unwrap().used.is_some(), "a run that read it used it");
    }

    #[test]
    fn a_run_shows_the_leaves_of_a_tiled_layer_that_bake_and_that_finished() {
        static TILED: crate::engine::Layer = crate::engine::Layer { shape: Shape::Tiled, ..crate::engine::tests::TEST };
        let fixture = fixture("runs-leaves");
        let mut steps: Vec<Step> = ["test/0001-0002", "test/0001-0003"]
            .map(|name| step(name, vec![snapshot("head", "1", &[])], "out.txt", StepRun::Rust(&NAMED)))
            .into();
        steps.iter_mut().for_each(|step| step.layer = &TILED);
        let plan = fixture.plan(&steps).unwrap();
        let mut run = Run::create(&fixture.store, ["build", "test"]).unwrap();
        run.plan_layers(&plan, &steps.iter().collect::<Vec<_>>()).unwrap();
        for step in ["test/0001-0002", "test/0001-0003"] {
            run.record(&Event::StepStarted { step: step.into() }).unwrap();
        }
        run.record(&Event::StepFailed { step: "test/0001-0002".into(), error: "no".into() }).unwrap();
        run.flush().unwrap();
        let baking = &status(&fixture.store, run.id()).unwrap().layers[0];
        assert_eq!((baking.done, baking.total, &baking.leaves_baking[..]), (0, 2, &["0001-0003".to_string()][..]));
        assert!(baking.started.is_some(), "the first step that starts starts the layer");
        // A failed step that starts again has no error until it ends.
        run.record(&Event::StepStarted { step: "test/0001-0002".into() }).unwrap();
        run.flush().unwrap();
        let again = status(&fixture.store, run.id()).unwrap();
        let step = again.steps.iter().find(|step| step.step == "test/0001-0002").unwrap();
        assert_eq!((&step.error, step.end_ms), (&None, None));

        fixture.run(&steps, &plan, Limits::machine()).unwrap();
        let built = &status(&fixture.store, &list(&fixture.store).unwrap()[0].id).unwrap().layers[0];
        // The leaves run together, so they finish in any order.
        let mut done: Vec<&str> = built.leaves_done.iter().map(String::as_str).collect();
        done.sort();
        assert_eq!((built.done, &done[..], built.leaves_baking.len()), (2, &["0001-0002", "0001-0003"][..], 0));
    }

    #[test]
    fn a_leaf_stays_baking_until_both_planned_steps_finish() {
        static TILED: crate::engine::Layer = crate::engine::Layer { shape: Shape::Tiled, ..crate::engine::tests::TEST };
        let fixture = fixture("runs-shared-leaf");
        let names = ["test/landmarks/0001-0002", "test/peaks/0001-0002"];
        let steps = names.map(|name| Step {
            layer: &TILED,
            ..step(name, vec![snapshot("head", "1", &[])], "out.txt", StepRun::Rust(&NAMED))
        });
        let plan = fixture.plan(&steps).unwrap();
        let mut run = Run::create(&fixture.store, ["build", "test"]).unwrap();
        run.plan_layers(&plan, &steps.iter().collect::<Vec<_>>()).unwrap();
        for name in names {
            run.apply(&Event::StepStarted { step: name.into() });
        }
        let finish = |step: &Step| Event::StepFinished {
            step: step.name.clone(),
            reused: false,
            unchanged: false,
            receipt: Box::new(crate::engine::prepare(&fixture.store, step, &HashMap::new()).unwrap().0),
        };
        run.apply(&finish(&steps[0]));
        let layer = &run.status.layers[0];
        assert_eq!(layer.leaves_baking, ["0001-0002"]);
        assert!(layer.leaves_done.is_empty());
        assert_eq!((layer.done, layer.total), (1, 2));
        run.apply(&finish(&steps[1]));
        let layer = &run.status.layers[0];
        assert_eq!(layer.leaves_done, ["0001-0002"]);
        assert!(layer.leaves_unchanged.is_empty() && layer.leaves_baking.is_empty());
        assert_eq!((layer.done, layer.total), (2, 2));
    }

    #[test]
    fn a_stopped_run_stops_before_its_next_step_and_ends_as_stopped() {
        let fixture = fixture("runs-stop");
        let run = Run::create(&fixture.store, ["update", "local"]).unwrap();
        let id = run.id().to_string();
        assert!(run.check_stop(&fixture.store).is_ok());
        std::fs::write(fixture.store.run(&id).join(STOP), "").unwrap();
        let stopped = run.check_stop(&fixture.store).unwrap_err();
        assert!(stopped.contains("--stop"), "{stopped}");
        run.finish(Some(RunError::new(RUN_FAILED, stopped, "Run it again."))).unwrap();
        let status = status(&fixture.store, &id).unwrap();
        assert_eq!(status.state, State::Stopped);
        assert!(stop(&fixture.store, &id).unwrap_err().contains("does not run"));
    }

    pub(crate) static STOPPED: Function = Function { name: "test/stopped", run: stopped_while_it_runs };

    /// A step that starts `sleep 30` and writes its process id to the option `sleep`, writes the
    /// stop file of its run in the store of the option `store`, as `obc data runs RUN --stop` does,
    /// and waits for the sleep.
    fn stopped_while_it_runs(request: &Request) -> Result<(), String> {
        let mut sleep = std::process::Command::new("sleep").arg("30").spawn().map_err(|e| e.to_string())?;
        let option = |name: &str| PathBuf::from(request.options[name].as_str().unwrap());
        std::fs::write(option("sleep"), sleep.id().to_string()).map_err(|e| e.to_string())?;
        let store = Store::at(option("store"));
        std::fs::write(store.run(&list(&store)?[0].id).join(STOP), "").map_err(|e| e.to_string())?;
        sleep.wait().map(drop).map_err(|e| e.to_string())
    }

    #[cfg(unix)]
    #[test]
    fn a_stop_ends_each_step_that_runs_with_the_programs_that_it_started() {
        let fixture = fixture("runs-stop-step");
        let sleep = fixture.scratch.0.join("sleep");
        let mut long = step("test/long", vec![snapshot("head", "1", &[])], "out.txt", StepRun::Rust(&STOPPED));
        long.options = serde_json::json!({"sleep": sleep, "store": fixture.store.root()});
        let steps = [long];
        let start = Instant::now();
        let error = fixture.run(&steps, &fixture.plan(&steps).unwrap(), Limits::machine()).unwrap_err();
        assert!(start.elapsed() < Duration::from_secs(10), "the step stops in seconds: {:?}", start.elapsed());
        assert_eq!(error, "step `test/long`: the run stopped");
        let run = &list(&fixture.store).unwrap()[0];
        assert_eq!(status(&fixture.store, &run.id).unwrap().state, State::Stopped);
        // The sleep was in the process group of the step.
        let pid: libc::pid_t = std::fs::read_to_string(&sleep).unwrap().parse().unwrap();
        // SAFETY: a signal 0 only checks that the process exists.
        let ended = || unsafe { libc::kill(pid, 0) } != 0;
        while !ended() && start.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(ended(), "the sleep ended");
    }

    #[test]
    fn a_run_that_frees_the_store_lets_a_collection_start() {
        let fixture = fixture("runs-release-store");
        let mut run = Run::create(&fixture.store, ["serve", "local"]).unwrap();
        assert!(fixture.store.try_alone().unwrap().is_none(), "a run holds the store");
        run.release_store();
        assert!(fixture.store.try_alone().unwrap().is_some());
    }

    #[test]
    fn a_reserved_run_shows_as_starting_and_a_stop_signals_no_process_of_it() {
        let fixture = fixture("runs-reserved");
        let id = reserve(&fixture.store, &["update".into(), "local".into()]).unwrap();
        assert_eq!(list(&fixture.store).unwrap()[0].state, State::Starting);
        // Its process is the one that reserved it, this test: only the stop file stops the run.
        stop(&fixture.store, &id).unwrap();
        let run = Run::attach(&fixture.store, &id).unwrap();
        assert_eq!(status(&fixture.store, &id).unwrap().args, ["update", "local"]);
        assert!(run.check_stop(&fixture.store).is_err());

        let gone = reserve(&fixture.store, &[]).unwrap();
        let mut exited = std::process::Command::new("true").spawn().unwrap();
        exited.wait().unwrap();
        let status = Status { pid: exited.id(), ..status(&fixture.store, &gone).unwrap() };
        write_status(&fixture.store.run(&gone), &status).unwrap();
        let never = super::status(&fixture.store, &gone).unwrap();
        assert_eq!((never.state, never.error.unwrap().message.as_str()), (State::Failed, "its process never started"));
    }

    #[test]
    fn concurrent_stop_requests_claim_the_signal_once() {
        let fixture = fixture("runs-stop-once");
        let marker = fixture.store.root().join(STOP);
        let start = std::sync::Barrier::new(2);
        let request = || {
            start.wait();
            request_stop(&marker).unwrap()
        };
        std::thread::scope(|scope| {
            let other = scope.spawn(request);
            assert_ne!(request(), other.join().unwrap());
        });
        assert!(marker.is_file());
    }

    #[cfg(unix)]
    #[test]
    fn a_stop_sends_sigterm_to_the_process_group_of_the_run() {
        use std::os::unix::process::{CommandExt, ExitStatusExt};
        let fixture = fixture("runs-stop-signal");
        let mut sleep = std::process::Command::new("sleep");
        sleep.arg("30");
        // SAFETY: setsid is async-signal-safe.
        unsafe { sleep.pre_exec(|| (libc::setsid() != -1).then_some(()).ok_or_else(std::io::Error::last_os_error)) };
        let mut child = sleep.spawn().unwrap();
        let mut run = Run::create(&fixture.store, ["update", "local"]).unwrap();
        run.status.pid = child.id();
        run.save().unwrap();
        stop(&fixture.store, run.id()).unwrap();
        assert_eq!(child.wait().unwrap().signal(), Some(libc::SIGTERM));
        assert!(run.check_stop(&fixture.store).is_err(), "the stop file stops it");
    }

    #[test]
    fn a_run_keeps_old_inputs_and_outputs_until_it_finishes() {
        use crate::store::gc;

        let fixture = fixture("run-gc-phases");
        let steps = [step(
            "test/upper",
            vec![snapshot("head", "1", &["head.txt"])],
            "upper.txt",
            StepRun::Rust(&crate::engine::tests::UPPERCASE),
        )];
        let plan = fixture.plan(&steps).unwrap();
        let mut run = Run::create(&fixture.store, ["apply", "test"]).unwrap();
        let (root, http) = (fixture.root(), Http::new());
        let context = Context {
            store: &fixture.store,
            root: &root,
            sources: &[],
            http: &http,
            kept: &crate::engine::plan::Kept::new(),
            served: &BTreeMap::new(),
            limits: Limits { jobs: 1, memory_bytes: None },
        };
        let built = run.build(&context, &steps, &plan).unwrap();
        let output = &built[0].receipt.files[0];
        fixture.fetched_version("head", "2", "head.txt", b"newer head\n");
        let mut newest = fixture.store.snapshot("head", "2").unwrap().unwrap();
        newest.files.iter_mut().for_each(|file| file.retrieved = "2026-10-06T00:00:00Z".into());
        fixture.store.put_snapshot(&newest).unwrap();
        let roots = gc::Roots::default();
        let cleanup = gc::plan(&fixture.store, &roots).unwrap();
        assert!(cleanup.snapshots.contains(&"head@1".into()));
        assert!(cleanup.objects.iter().any(|(sha256, _)| sha256 == &output.sha256));

        run.record(&Event::Phase { phase: Phase::Verify }).unwrap();
        assert!(gc::apply(&fixture.store, &roots, &cleanup).unwrap().is_none());
        assert!(fixture.store.snapshot("head", "1").unwrap().is_some());
        let object = fixture.store.object(&output.sha256);
        assert_eq!(std::fs::read(&object).unwrap(), b"HEAD\n");
        run.record(&Event::Phase { phase: Phase::Upload }).unwrap();
        assert!(gc::apply(&fixture.store, &roots, &cleanup).unwrap().is_none());

        let id = run.id().to_string();
        run.finish(None).unwrap();
        let read = status(&fixture.store, &id).unwrap();
        assert_eq!(read.state, State::Ok);
        let phases: Vec<_> = read.phases.iter().map(|phase| (phase.phase, phase.state)).collect();
        assert_eq!(phases, [(Phase::Verify, State::Ok), (Phase::Upload, State::Ok)]);
        assert!(gc::apply(&fixture.store, &roots, &cleanup).unwrap().is_some());
        assert!(fixture.store.snapshot("head", "1").unwrap().is_none());
        assert!(!object.exists());
    }

    #[test]
    fn a_run_whose_process_ends_before_it_finishes_has_failed() {
        let fixture = fixture("runs-interrupted");
        let mut run = Run::create(&fixture.store, ["build", "test"]).unwrap();
        run.record(&Event::Phase { phase: Phase::Verify }).unwrap();
        run.record(&Event::StepStarted { step: "test/upper".into() }).unwrap();
        run.flush().unwrap();
        assert_eq!(list(&fixture.store).unwrap()[0].state, State::Running);
        let id = run.id().to_string();
        drop(run);
        assert_eq!(list(&fixture.store).unwrap()[0].state, State::Failed);
        let saved = std::fs::read(fixture.store.run(&id).join(SUMMARY)).unwrap();
        assert_eq!(serde_json::from_slice::<Summary>(&saved).unwrap().state, State::Failed, "the list saved its end");
        assert_eq!(status(&fixture.store, &id).unwrap().phases[0].state, State::Failed);
        let ended = follow(&fixture.store, &id, |_, _| Ok(())).unwrap().unwrap();
        assert_eq!(ended.error.unwrap().message, "its process ended before it finished, while it built test/upper");

        std::fs::create_dir(fixture.store.run("2026-01-01-000000")).unwrap();
        let empty = list(&fixture.store).unwrap().pop().unwrap();
        assert_eq!((empty.id.as_str(), empty.state), ("2026-01-01-000000", State::Failed));
        assert_eq!(check_id("../x").unwrap_err(), "`../x` is not a run id: YYYY-MM-DD-HHMMSS");
        assert!(status(&fixture.store, "2026-01-01-000000-x").is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_run_of_a_thousand_steps_spends_little_time_in_its_bookkeeping() {
        use crate::engine::plan::Group;
        let fixture = fixture("runs-thousands");
        let steps: Vec<Step> = (0..1000)
            .map(|i| step(&format!("test/{i}"), vec![snapshot("head", "1", &[])], "out.txt", StepRun::Rust(&NAMED)))
            .collect();
        // The store has the layer of each step, so a step that starts ends at once, reused. The
        // receipts are written without the fsync of `put_layer`, which would take most of the test.
        let layers = fixture.store.root().join("layers");
        std::fs::create_dir_all(&layers).unwrap();
        for step in &steps {
            let receipt = crate::engine::prepare(&fixture.store, step, &HashMap::new()).unwrap().0;
            std::fs::write(layers.join(format!("{}.json", receipt.key)), serde_json::to_vec(&receipt).unwrap())
                .unwrap();
        }
        let build = |step: &Step| Build {
            step: step.name.clone(),
            recipe: String::new(),
            key: None,
            estimate: None,
            again: false,
            built: None,
        };
        let builds = steps.iter().map(build).collect();
        let plan = Plan { groups: vec![Group { builds, ..Group::new("all".into(), None) }] };
        // The bookkeeping runs on this thread, the steps on threads of their own.
        let cpu = || {
            // SAFETY: rusage is plain data, and getrusage fills it.
            let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
            assert_eq!(unsafe { libc::getrusage(libc::RUSAGE_THREAD, &mut usage) }, 0);
            let time = |t: libc::timeval| Duration::new(t.tv_sec as u64, t.tv_usec as u32 * 1000);
            time(usage.ru_utime) + time(usage.ru_stime)
        };
        let before = cpu();
        // One job: each step that ends lets the run look at every step that waits.
        let built = fixture.run(&steps, &plan, Limits { jobs: 1, memory_bytes: None }).unwrap();
        let spent = cpu() - before;
        assert_eq!(built.len(), steps.len());
        assert!(built.iter().all(|built| built.reused), "no step ran");
        // Measured in a debug build: about 0.3 s, and 3.4 s with a stop check per waiting step.
        assert!(spent < Duration::from_millis(1500), "{spent:?}");
    }

    #[test]
    fn a_run_refuses_an_outdated_plan() {
        let fixture = fixture("runs-outdated");
        let plan = fixture.plan(&pipeline()).unwrap();
        let mut steps = pipeline();
        steps[2].options = serde_json::json!({"case": "upper"});
        let err = fixture.run(&steps, &plan, Limits::machine()).unwrap_err();
        assert_eq!(err, "step `test/upper`: the plan is outdated; plan again");
        let none = Limits { jobs: 0, memory_bytes: None };
        assert!(fixture.run(&pipeline(), &plan, none).unwrap_err().contains("the limit of jobs is 0"));
    }

    /// Waits until each of the `argv[1]` steps of the run started, for 0.3 s at most: steps that
    /// run together end at once, and a step that runs alone waits the whole time. Then it runs on
    /// until `argv[2]` seconds after its start.
    const MEET: &str = "import json, os, sys, time
request = json.load(sys.stdin)
start = time.time()
os.makedirs('started', exist_ok=True)
open(os.path.join('started', request['step'].replace('/', '-')), 'w').close()
while len(os.listdir('started')) < int(sys.argv[1]) and time.time() < start + 0.3:
    time.sleep(0.005)
time.sleep(max(0, start + float(sys.argv[2]) - time.time()))
open(os.path.join(request['output'], 'out.txt'), 'w').write(f'{start} {time.time()}')
";

    /// Run the independent command steps `test/<name>`, in this order, each with its estimate or
    /// none, with `memory_bytes`, and each for `seconds` at least. Gives the start and end of each.
    fn spans(
        fixture: &crate::engine::tests::Fixture,
        steps: &[(&str, Option<Estimate>)],
        memory_bytes: u64,
        seconds: f64,
    ) -> HashMap<String, (f64, f64)> {
        write(&fixture.root().join("meet.py"), MEET);
        let argv = ["python3".into(), "meet.py".into(), steps.len().to_string(), seconds.to_string()];
        let command = || StepRun::Command(argv.to_vec());
        let estimates: HashMap<String, _> =
            steps.iter().map(|(name, estimate)| (format!("test/{name}"), *estimate)).collect();
        let steps: Vec<Step> = steps
            .iter()
            .map(|(name, _)| step(&format!("test/{name}"), vec![snapshot("head", "1", &[])], "out.txt", command()))
            .collect();
        let mut plan = fixture.plan(&steps).unwrap();
        for build in plan.groups.iter_mut().flat_map(|group| &mut group.builds) {
            build.estimate = estimates[&build.step];
        }
        let built = fixture.run(&steps, &plan, Limits { jobs: 4, memory_bytes: Some(memory_bytes) }).unwrap();
        let span = |built: &Built| {
            let text = std::fs::read_to_string(fixture.store.object(&built.receipt.files[0].sha256)).unwrap();
            let (start, end) = text.split_once(' ').unwrap();
            (built.receipt.step[5..].to_string(), (start.parse().unwrap(), end.parse().unwrap()))
        };
        built.iter().map(span).collect()
    }

    fn estimate(wall_ms: u64, peak_rss_bytes: Option<u64>) -> Option<Estimate> {
        Some(Estimate { wall_ms, bytes_out: 0, work_bytes: 0, client_bytes: 0, peak_rss_bytes, guess: false })
    }

    fn overlap(a: (f64, f64), b: (f64, f64)) -> bool {
        a.0 < b.1 && b.0 < a.1
    }

    /// Whether two independent command steps with these estimated peaks ran at the same time.
    fn together(fixture: &crate::engine::tests::Fixture, peaks: [Option<u64>; 2], memory_bytes: u64) -> bool {
        let spans = spans(fixture, &[("a", estimate(0, peaks[0])), ("b", estimate(0, peaks[1]))], memory_bytes, 0.0);
        overlap(spans["a"], spans["b"])
    }

    #[test]
    fn the_steps_that_run_together_fit_in_the_memory_budget() {
        assert!(together(&fixture("runs-memory-fits"), [Some(600), Some(600)], 1200));
        assert!(!together(&fixture("runs-memory-over"), [Some(600), Some(600)], 1000));
        let alone = fixture("runs-memory-alone");
        assert!(!together(&alone, [Some(1500), Some(100)], 1000), "a step over the budget runs alone");
        let unknown = fixture("runs-memory-unknown");
        assert!(!together(&unknown, [None, Some(100)], 1000), "an unmeasured step reserves 512 MiB");
        let room = 2 * UNMEASURED.0 + (1 << 10);
        assert!(together(&fixture("runs-memory-unmeasured"), [None, None], room), "a 512 MiB part and 16 per byte");
        let tight = fixture("runs-memory-unmeasured-tight");
        assert!(!together(&tight, [None, None], 2 * UNMEASURED.0 + 1), "the part per byte counts");

        // A receipt of the step measured 100 bytes for 5 bytes of input: the step without an
        // estimate that reads 5 bytes reserves 100.
        let measured = |fixture: &crate::engine::tests::Fixture, step: &str, peak: u64| {
            let receipt = Receipt {
                layer: "test".into(),
                step: step.into(),
                format: 1,
                revision: 1,
                cache: false,
                key: crate::store::sha256_hex(b"old"),
                inputs: Vec::new(),
                options: serde_json::json!({}),
                digest: String::new(),
                files: Vec::new(),
                built: "2026-10-01T00:00:00Z".into(),
                used: None,
                wall_ms: 0,
                cpu_ms: None,
                peak_rss_bytes: Some(peak),
                own_process: true,
                work_bytes: None,
                bytes_in: 5,
                bytes_out: 0,
                metrics: BTreeMap::new(),
            };
            fixture.store.put_layer(&receipt).unwrap();
        };
        let scaled = fixture("runs-memory-scaled");
        measured(&scaled, "test/a", 100);
        assert!(together(&scaled, [None, Some(100)], 1000), "it reserves the peak per input byte of the step");
        let large = fixture("runs-memory-scaled-large");
        measured(&large, "test/a", 600);
        assert!(!together(&large, [None, Some(600)], 1000));
        let other = fixture("runs-memory-other-step");
        measured(&other, "test/other", 100);
        assert!(!together(&other, [None, Some(100)], 1000), "another step of the layer does not count");
    }

    #[test]
    fn an_optional_cache_only_reserves_space_left_after_the_planned_builds() {
        let mut need = 30;
        assert!(!Disks::reserve_cache(RESERVE + 100, 10, &mut need, 20, 41));
        assert_eq!(need, 30);
        assert!(Disks::reserve_cache(RESERVE + 100, 10, &mut need, 20, 40));
        assert_eq!(need, 70);
    }

    #[test]
    fn a_step_that_does_not_fit_on_the_disk_waits_for_the_steps_that_run_and_alone_fails_the_run() {
        // Two thirds of the room each: one fits beside nothing, and the second waits.
        let (free, part) = ([RESERVE + 90, RESERVE + 90], 60);
        assert_eq!(Disks::short(free, [0, 0], [part, 0]), None);
        assert_eq!(Disks::short(free, [part, 0], [part, 0]), Some(0));
        assert_eq!(Disks::short(free, [part, 0], [0, part]), None, "the other disk");
        assert_eq!(Disks::short(free, [0, part], [0, part]), Some(1));

        let fixture = fixture("runs-disk");
        let Some((_, free)) = crate::store::free_bytes(fixture.store.root()).unwrap() else { return };
        let argv = ["python3", "meet.py", "1", "0"].map(String::from).to_vec();
        let c = step("test/c", vec![snapshot("head", "1", &[])], "out.txt", StepRun::Command(argv));
        let mut plan = fixture.plan(std::slice::from_ref(&c)).unwrap();
        for build in plan.groups.iter_mut().flat_map(|group| &mut group.builds) {
            build.estimate = Some(Estimate { work_bytes: free.saturating_mul(2), ..estimate(0, None).unwrap() });
        }
        let failed = fixture.run(&[c], &plan, Limits::machine()).unwrap_err();
        let expected = format!("step `test/c`: {} has ", fixture.store.root().display());
        assert!(failed.starts_with(&expected) && failed.contains("this needs"), "{failed}");
        assert!(!fixture.root().join("started/test-c").exists(), "it fails before it starts");
    }

    #[test]
    fn a_guess_reserves_also_what_the_measured_runs_tell_of_its_input_bytes() {
        // A run measured 100 bytes for 10 bytes of input; the step reads 50 now.
        let measured = Measured { smallest: 100, largest: (10, 100) };
        let of = |guess| Some(Estimate { guess, ..estimate(0, Some(200)).unwrap() });
        assert_eq!(reservation(of(false), Some(&measured), 50), 200, "a peak with the same options");
        assert_eq!(reservation(of(true), Some(&measured), 50), 500, "a guess: 50 bytes at 10 per byte");
        assert_eq!(reservation(of(true), Some(&measured), 1), 200, "a guess: no less than its peak");
    }

    #[test]
    fn the_first_leaf_of_an_unmeasured_step_runs_alone_and_the_others_reserve_its_peak() {
        let (memory, [a, b, c]) = (UNMEASURED.0 * 3 / 2, ["a/0000-0000", "a/0000-0001", "a/0000-0002"]);
        // Each leaf runs past the first sample of its memory.
        let spans = spans(&fixture("runs-memory-learn"), &[(a, None), (b, None), (c, None)], memory, 1.5);
        assert!(!overlap(spans[a], spans[b]) && !overlap(spans[a], spans[c]), "{spans:?}");
        assert!(overlap(spans[b], spans[c]), "{spans:?}");
    }

    #[test]
    fn a_step_gets_the_memory_that_the_steps_before_it_leave_free() {
        let fixture = fixture("runs-memory-env");
        let script = "import json, os, sys
request = json.load(sys.stdin)
open(os.path.join(request['output'], 'out.txt'), 'w').write(os.environ['OBC_DATA_MEMORY_BYTES'])
";
        write(&fixture.root().join("env.py"), script);
        let command = || StepRun::Command(vec!["python3".into(), "env.py".into()]);
        let steps: Vec<Step> =
            ["test/a", "test/b"].map(|name| step(name, vec![snapshot("head", "1", &[])], "out.txt", command())).into();
        let mut plan = fixture.plan(&steps).unwrap();
        for build in plan.groups.iter_mut().flat_map(|group| &mut group.builds) {
            build.estimate = if build.step == "test/a" { estimate(2000, Some(300)) } else { estimate(1000, Some(100)) };
        }
        let built = fixture.run(&steps, &plan, Limits { jobs: 2, memory_bytes: Some(1000) }).unwrap();
        let free = |name: &str| {
            let built = built.iter().find(|built| built.receipt.step == name).unwrap();
            std::fs::read_to_string(fixture.store.object(&built.receipt.files[0].sha256)).unwrap()
        };
        assert_eq!((free("test/a"), free("test/b")), ("1000".into(), "700".into()));
    }

    #[test]
    fn the_longest_step_starts_first_and_holds_back_the_steps_after_it_until_it_fits() {
        let steps =
            [("c", estimate(1000, Some(100))), ("b", estimate(2000, Some(600))), ("a", estimate(3000, Some(600)))];
        let spans = spans(&fixture("runs-longest"), &steps, 1000, 0.0);
        assert!(spans["b"].0 > spans["a"].1, "b does not fit beside a: {spans:?}");
        assert!(spans["c"].0 > spans["a"].1, "c waits for b, which is longer: {spans:?}");
        assert!(overlap(spans["b"], spans["c"]), "{spans:?}");
    }

    pub(crate) static FIRST_FILE: Function = Function { name: "test/first-file", run: first_file };

    fn first_file(request: &Request) -> Result<(), String> {
        let file = request.snapshots["land"].values().next().ok_or("no file")?;
        std::fs::copy(file, request.output.join("copy.bin")).map(|_| ()).map_err(|e| e.to_string())
    }

    #[test]
    fn a_run_fetches_the_files_that_the_params_of_an_input_give() {
        let (url, log) = crate::fetch::tests::serve(|_, _| crate::fetch::tests::whole(b"tile a"));
        let land = crate::fetch::tests::source(&url.replace("file.bin", "{tile}-{version}.bin"), "release");
        let fixture = fixture("runs-fetch");
        fixture.with_sources(std::slice::from_ref(&land));
        let tile = Input::Snapshot {
            source: "land".into(),
            version: "v1".into(),
            params: vec![("tile".into(), "a".into())],
            files: Vec::new(),
        };
        let mut steps = [step("test/copy", vec![tile], "copy.bin", StepRun::Rust(&FIRST_FILE))];
        let plan = fixture.plan(&steps).unwrap();
        let fetch = &plan.groups[0].fetches[0];
        assert_eq!(
            (fetch.files.len(), plan.groups[0].builds[0].key.as_deref()),
            (0, None),
            "the store cannot name them"
        );

        let mut run = Run::create(&fixture.store, ["build", "test"]).unwrap();
        let sources = [land];
        let http = crate::fetch::tests::quick();
        let context = Context {
            store: &fixture.store,
            root: &fixture.root(),
            sources: &sources,
            http: &http,
            kept: &crate::engine::plan::Kept::new(),
            served: &BTreeMap::new(),
            limits: Limits::machine(),
        };
        let built = run.build(&context, &steps, &plan).unwrap();
        run.finish(None).unwrap();
        assert_eq!(
            built[0].receipt.inputs[0].digest,
            crate::engine::digest([("a-v1.bin", sha256_of(b"tile a").as_str())])
        );
        let runs = list(&fixture.store).unwrap();
        let lines = logged(&fixture.store, &runs[0].id);
        assert_eq!(lines[1], "land@v1 tile=a fetch started");
        assert!(lines[2].starts_with("land@v1 tile=a fetched v1 in ") && lines[2].ends_with(", 6 B"), "{lines:?}");
        assert_eq!(runs[0].bytes_fetched, 6);
        assert_eq!(fixture.plan(&steps).unwrap().builds().count(), 0, "the store knows the files of the params");
        assert_eq!(log.lock().unwrap().len(), 1);

        // A fetch that gave no file: its input reads no file, not every file of the version.
        let none = Requested { version: "v1".into(), params: vec![("tile".into(), "z".into())], files: Vec::new() };
        fixture.store.put_requested("land", &none).unwrap();
        let Input::Snapshot { params, .. } = &mut steps[0].inputs[0] else { unreachable!() };
        *params = none.params.clone();
        let plan = fixture.plan(&steps).unwrap();
        assert_eq!((plan.groups[0].fetches.len(), plan.groups[0].builds[0].key.is_some()), (0, true));
    }

    fn sha256_of(bytes: &[u8]) -> String {
        crate::store::sha256_hex(bytes)
    }
}
