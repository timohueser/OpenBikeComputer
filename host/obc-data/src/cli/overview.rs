//! `obc data`: what each target serves, how its layers stand against the steps of now, and the
//! command to run next.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use schemars::JsonSchema;
use serde::Serialize;

use super::{cells, listing, print_json, print_table, Code, Error};
use crate::engine::runs::{self, Limits};
use crate::engine::state::{LayerState, Verdict};
use crate::fetch::http::Http;
use crate::lock::{self, Holder};
use crate::prepared::Prepared;
use crate::product::{BlockedLayer, Inputs, Note, Product};
use crate::regions::{geofabrik, Area, Bbox, Regions};
use crate::release::{self, Release, Serving, SERVING};
use crate::sources::{Registry, Source};
use crate::store::Store;
use crate::target::Target;

/// What `obc data` writes.
#[derive(Serialize, JsonSchema)]
pub struct Overview {
    pub machine: Machine,
    /// One per target of `data/targets.toml`, by name.
    pub targets: Vec<TargetState>,
}

/// The machine that runs the command.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Machine {
    /// `OBC_DATA_MACHINE`, or else the short host name.
    pub name: String,
    /// `linux` or `macos`.
    pub os: String,
    pub cores: usize,
    /// `null` where the system does not tell.
    pub memory_bytes: Option<u64>,
    /// The free bytes of the disk of the store; `null` where the system does not tell.
    pub store_free_bytes: Option<u64>,
    /// The load average of the last minute; `null` where the system does not tell.
    pub load: Option<f64>,
    /// The memory that programs can still take; `null` where the system does not tell.
    pub memory_available_bytes: Option<u64>,
}

#[derive(Serialize, JsonSchema)]
pub struct TargetState {
    /// Suggested OSM day for this folder, never earlier than the served roads.
    pub road_day: String,
    pub actions: Vec<UpdateAction>,
    /// The local release offered for publication after a separate review.
    pub publish: Option<String>,
    pub publish_blocked: Vec<String>,
    pub target: String,
    /// `dir` or `r2`, as `data/targets.toml` says.
    pub kind: String,
    /// The folder of a dir target, or the public URL of an R2 bucket.
    pub at: String,
    /// What `release.json` of the target says; `null` while it serves nothing.
    pub release: Option<Serving>,
    /// What the serving release holds; `null` while the target serves nothing.
    pub serving: Option<ReleaseSummary>,
    /// What the rollback release holds; `null` while the target has none.
    pub rollback: Option<ReleaseSummary>,
    /// Where `obc data serve` serves a dir target, and how each app opens it; `null` for an R2
    /// target.
    pub serve: Option<super::serve_cli::Listening>,
    /// The run that holds the lock of the target; `null` while it is free.
    pub lock: Option<Lock>,
    /// Why `lock.json` of the target cannot be read; `null` when it can.
    pub lock_error: Option<String>,
    /// The area of the serving release, as boxes that a map draws; `null` while it serves nothing.
    pub area: Option<AreaBoxes>,
    /// Each source version that the serving release read.
    pub sources: Vec<SourceVersion>,
    /// Each layer of the steps and of the serving release; `null` while the target serves nothing
    /// or its steps cannot be listed.
    pub layers: Option<Vec<LayerState>>,
    /// The steps that cannot be planned.
    pub blocked: Vec<BlockedLayer>,
    /// What layers bake without, such as a prepared source that no target lists yet.
    pub notes: Vec<Note>,
    /// The pointer keys whose bytes are not those of the serving release.
    pub drift: Vec<String>,
    /// Why the target or its steps could not be read; `null` when they could.
    pub error: Option<String>,
    /// What to do about `error`.
    pub fix: Option<String>,
    /// The command to run next, or the run to wait for while it holds the lock; `null` when the
    /// target serves its settings as the steps make them now. For an R2 target, the command is the
    /// review: its update needs the id that the owner approved.
    pub next: Option<String>,
}

/// What a release that a target keeps holds, and who made it when.
#[derive(Serialize, JsonSchema)]
pub struct ReleaseSummary {
    pub contents: Vec<String>,
    pub region: String,
    /// The name of the region; its id when the registry has no such region.
    pub area: String,
    /// The parts that it has on, as `--add` names them.
    pub parts: Vec<String>,
    /// Each source version that its layers read, by source and version.
    pub reads: Vec<SourceRead>,
    pub machine: String,
    /// When it was made, `YYYY-MM-DDTHH:MM:SSZ`.
    pub time: String,
}

#[derive(Serialize, JsonSchema)]
pub struct SourceRead {
    pub source: String,
    pub version: String,
    /// The layers whose outputs read it, sorted.
    pub layers: Vec<String>,
}

/// The name of the region of `release`; its id when the registry has no such region.
pub(super) fn area_name(release: &Release) -> String {
    let region = &release.settings.region;
    let regions = release.settings.regions().ok();
    regions.and_then(|regions| Some(regions.get(region)?.name.clone())).unwrap_or_else(|| region.clone())
}

fn summary(products: &[&dyn Product], release: &Release) -> ReleaseSummary {
    let mut reads: BTreeMap<(&str, &str), BTreeSet<&str>> = BTreeMap::new();
    for output in &release.outputs {
        for (source, read) in &output.snapshots {
            reads.entry((source, &read.version)).or_default().insert(&output.layer);
        }
    }
    ReleaseSummary {
        contents: super::choices::contents(products, &release.settings.layers),
        region: release.settings.region.clone(),
        area: area_name(release),
        parts: release.settings.layers.clone(),
        reads: reads
            .into_iter()
            .map(|((source, version), layers)| SourceRead {
                source: source.into(),
                version: version.into(),
                layers: layers.into_iter().map(str::to_string).collect(),
            })
            .collect(),
        machine: release.machine.clone(),
        time: release.time.clone(),
    }
}

/// An area as boxes.
#[derive(Serialize, JsonSchema)]
pub struct AreaBoxes {
    pub name: String,
    /// A box for each part: the box of a box region, and the bounds of each Geofabrik area in the
    /// cached index.
    pub boxes: Vec<Bbox>,
    /// Why a part has no box; `null` when each part has one.
    pub missing: Option<String>,
}

/// The areas of the cached Geofabrik index, read when a region first needs them.
pub(super) type Index<'a> = &'a dyn Fn() -> Result<Option<&'a BTreeMap<String, geofabrik::Area>>, String>;

/// The area of region `id` of `regions`, with the bounds of its Geofabrik areas from `index`.
pub(super) fn area(regions: &Regions, id: &str, index: Index) -> Option<AreaBoxes> {
    let name = regions.get(id)?.name.clone();
    let (mut boxes, mut missing) = (Vec::new(), None);
    for part in regions.leaves(id).ok()?.into_iter().filter_map(|leaf| regions.get(leaf)) {
        match &part.area {
            Area::Box { bbox } => boxes.push(*bbox),
            Area::Geofabrik { areas } => match index() {
                Ok(Some(index)) => {
                    for path in areas {
                        match index.get(path) {
                            Some(area) => boxes.push(area.bounds),
                            None => missing = Some(format!("the Geofabrik index has no area `{path}`")),
                        }
                    }
                }
                Ok(None) => missing = Some("the store has no Geofabrik index: `obc data fetch geofabrik-index`".into()),
                Err(error) => missing = Some(format!("the Geofabrik index cannot be read: {error}")),
            },
            Area::Union { .. } => {}
        }
    }
    Some(AreaBoxes { name, boxes, missing })
}

/// A source version that a release read.
#[derive(Serialize, JsonSchema)]
pub struct SourceVersion {
    pub source: String,
    pub version: String,
    /// When a machine first retrieved a file of it, `YYYY-MM-DDTHH:MM:SSZ`; `null` without a file.
    pub retrieved: Option<String>,
}

/// The run that holds the lock of a target, as its `lock.json` says.
#[derive(Serialize, JsonSchema)]
pub struct Lock {
    #[serde(flatten)]
    pub holder: Holder,
    /// Whether the run is a run of this machine in this store that does not run: it ended without
    /// freeing the lock, and `obc data unlock` frees it.
    pub ended: bool,
    /// Whether, besides, its process and every process of its session ended: the next run takes the
    /// lock over.
    pub died: bool,
}

pub fn overview(
    root: &Path,
    (products, producers): (&[&dyn Product], &[&dyn Prepared]),
    json: bool,
) -> Result<(), Error> {
    let (store, http) = (Store::open()?, Http::new());
    let targets = crate::target::load(root, &store).map_err(|e| Code::InvalidData.error(e))?;
    let sources = Registry::load(root).map_err(|e| Code::InvalidData.error(e))?.sources;
    // A target names its Geofabrik areas without their bounds; the cached index has them. It is
    // read only for a region with a Geofabrik area.
    let cached = std::cell::OnceCell::new();
    let index = || match cached.get_or_init(|| super::cached_index(&store).map_err(|e| e.message)) {
        Ok(found) => Ok(found.as_ref().map(|(_, areas)| areas)),
        Err(error) => Err(error.clone()),
    };
    // What a publish to an R2 target gives: the release of this computer.
    let given = targets.get(super::publish_cli::FROM).and_then(|target| release::serving(target).ok().flatten());
    let given = given.and_then(|(given, _)| {
        let local = targets.get(super::publish_cli::FROM)?;
        let id = given.serving.id;
        let release = super::update_cli::read(super::publish_cli::FROM, local, &id).ok()?;
        Some((id, release))
    });
    let targets = targets.iter().map(|(name, target)| {
        state(root, &store, &http, (products, producers), (&sources, &index), (name, target), given.as_ref())
    });
    let limits = Limits::machine();
    let free = crate::store::free_bytes(store.root())?.map(|(_, free)| free);
    let name = crate::machine();
    let machine = Machine {
        name,
        os: std::env::consts::OS.into(),
        cores: limits.jobs,
        memory_bytes: runs::memory(),
        store_free_bytes: free,
        load: load(),
        memory_available_bytes: memory_available(),
    };
    let overview = Overview { machine, targets: targets.collect() };
    if json {
        return print_json(&overview);
    }
    for target in &overview.targets {
        println!("{}  {}", target.target, target.at);
        let mut rows = Vec::new();
        match &target.release {
            None => rows.push(cells(["  serves", "nothing"])),
            Some(serving) => {
                let role = |role: &release::Role| format!("{} since {}", &role.id[..12], role.since);
                rows.push(vec!["  serves".into(), role(&serving.serving)]);
                if let Some(ReleaseSummary { machine, time, .. }) = &target.serving {
                    rows.push(vec!["  made".into(), format!("on {machine} at {time}")]);
                }
                if let Some(rollback) = &serving.rollback {
                    rows.push(vec!["  rollback".into(), role(rollback)]);
                }
            }
        }
        if let Some(Lock { holder, ended, died }) = &target.lock {
            let held = format!(
                "run {} of `{}`{}",
                holder.run,
                holder.machine,
                match (ended, died) {
                    (_, true) => "; its process ended, so the next run takes the lock over".to_string(),
                    (true, false) => format!("; it ended: `obc data unlock {}` frees the lock", target.target),
                    _ => String::new(),
                }
            );
            rows.push(vec!["  lock".into(), held]);
        }
        if let Some(error) = &target.lock_error {
            rows.push(vec!["  lock".into(), format!("unreadable: {error}")]);
        }
        if let Some(serving) = &target.serving {
            rows.push(vec!["  region".into(), serving.region.clone()]);
        }
        for layer in target.layers.iter().flatten().filter(|layer| layer.state == Verdict::Stale) {
            rows.push(vec![format!("  stale {}", layer.layer), layer.text.clone().unwrap_or_default()]);
        }
        for action in &target.actions {
            rows.push(vec!["  optional".into(), format!("obc data {}", action.args.join(" "))]);
        }
        for blocked in &target.blocked {
            rows.push(vec![format!("  blocked {}", blocked.layer), blocked.reason.clone()]);
        }
        for note in &target.notes {
            rows.push(vec![format!("  note {}", note.layer), note.text.clone()]);
        }
        for key in &target.drift {
            rows.push(vec!["  drift".into(), key.clone()]);
        }
        if let Some(error) = &target.error {
            rows.push(vec!["  error".into(), error.clone()]);
        }
        if let Some(fix) = &target.fix {
            rows.push(vec!["  fix".into(), fix.clone()]);
        }
        let next = target.next.clone().unwrap_or_else(|| "nothing to do".into());
        rows.push(vec!["  next".into(), next]);
        print_table(&rows);
    }
    Ok(())
}

fn load() -> Option<f64> {
    let mut load = [0f64];
    #[cfg(unix)]
    // SAFETY: getloadavg writes at most the one value that it is asked for.
    if unsafe { libc::getloadavg(load.as_mut_ptr(), 1) } == 1 {
        return Some(load[0]);
    }
    None
}

/// `MemAvailable` of `/proc/meminfo`, on Linux.
fn memory_available() -> Option<u64> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kib = meminfo.lines().find_map(|line| line.strip_prefix("MemAvailable:"))?.trim().strip_suffix(" kB")?;
    kib.trim().parse::<u64>().ok().map(|kib| kib * 1024)
}

fn state(
    root: &Path,
    store: &Store,
    http: &Http,
    (products, producers): (&[&dyn Product], &[&dyn Prepared]),
    (sources, index): (&[Source], Index),
    (name, target): (&str, &Target),
    given: Option<&(String, Release)>,
) -> TargetState {
    let (kind, at) = match target {
        Target::Dir(dir) => ("dir", dir.display().to_string()),
        Target::R2(remote) => ("r2", remote.url("").trim_end_matches('/').to_string()),
    };
    let mut state = TargetState {
        road_day: proposed(crate::date::today()),
        actions: Vec::new(),
        publish: None,
        publish_blocked: Vec::new(),
        target: name.into(),
        kind: kind.into(),
        at,
        release: None,
        serving: None,
        rollback: None,
        serve: matches!(target, Target::Dir(_))
            .then(|| super::serve_cli::listening(root, name, true, super::serve_cli::PORT)),
        lock: None,
        lock_error: None,
        area: None,
        sources: Vec::new(),
        layers: None,
        blocked: Vec::new(),
        notes: Vec::new(),
        drift: Vec::new(),
        error: None,
        fix: None,
        next: None,
    };
    // An R2 target changes only by a publish of what this computer serves, from a review that the
    // owner approves: one is due when this computer serves a release that the target neither serves
    // nor keeps as its rollback.
    let r2 = matches!(target, Target::R2(_));
    let (first, update) = match r2 {
        false => (format!("obc data update {name} --region ID"), format!("obc data update {name}")),
        true => (format!("obc data publish {name}"), format!("obc data publish {name}")),
    };
    match lock::holder(target) {
        Ok(holder) => {
            state.lock = holder.map(|holder| Lock {
                ended: runs::ended(store, &holder),
                died: runs::died(store, &holder),
                holder,
            })
        }
        Err(error) => state.lock_error = Some(error),
    }
    let judged = (|| -> Result<(), Error> {
        let Some(bytes) = target.get(SERVING)? else {
            state.next = Some(first);
            return Ok(());
        };
        let serving: Serving = serde_json::from_slice(&bytes).map_err(|e| format!("{SERVING}: {e}"))?;
        let published = |id: &str| serving.serving.id == id || serving.rollback.as_ref().is_some_and(|r| r.id == id);
        let due = given.is_some_and(|(id, _)| !published(id));
        let release = super::update_cli::read(name, target, &serving.serving.id)?;
        let files = release.load(release::in_store(&store.reading(target)))?;
        // A rollback that cannot be read hides only its own summary: the target still serves.
        let rollback = serving.rollback.as_ref().and_then(|role| super::update_cli::read(name, target, &role.id).ok());
        state.rollback = rollback.as_ref().map(|r| summary(products, r));
        (state.release, state.serving) = (Some(serving), Some(summary(products, &release)));
        let mut versions: BTreeMap<(&str, &str), Option<&str>> = BTreeMap::new();
        for fetched in &files.sources {
            let first = versions.entry((&fetched.source, &fetched.version)).or_default();
            let retrieved = fetched.files.iter().map(|file| file.retrieved.as_str());
            *first = first.iter().copied().chain(retrieved).min();
        }
        state.sources = versions
            .into_iter()
            .map(|((source, version), retrieved)| SourceVersion {
                source: source.into(),
                version: version.into(),
                retrieved: retrieved.map(str::to_string),
            })
            .collect();
        state.drift = release::drift(target, &release)?;
        let regions = release.settings.regions()?;
        state.area = area(&regions, &release.settings.region, index);
        let mut settings = release.settings.clone();
        settings.layers = super::choices::resolve(root, name, products, &settings.layers, &[], &[])?;
        let mut inputs = Inputs::new(settings, release.versions(), sources);
        crate::prepared::resolve(http.roots(), (sources, producers), &mut inputs)?;
        let fetch = listing::fetcher(root, store, http, sources, None, false);
        let listed = listing::steps(root, products, &mut inputs, &regions, store, true, fetch)?;
        state.blocked = listed.blocked;
        state.notes = listed.notes;
        let outputs = files.outputs.into_iter().map(|output| (output.step.clone(), output)).collect();
        let layers = crate::engine::state::state(store, &listed.steps, &outputs, &crate::product::refreshes(products))?;
        let due = if r2 { due } else { layers.iter().any(|layer| layer.state == Verdict::Stale) };
        state.next = (due || !state.drift.is_empty()).then_some(update);
        state.layers = Some(layers);
        Ok(())
    })();
    if let Err(error) = judged {
        (state.error, state.fix) = (Some(error.message), Some(error.fix));
    }
    let available =
        state.lock.as_ref().is_none_or(|lock| lock.died) && state.lock_error.is_none() && state.error.is_none();
    if r2 {
        if let Some((id, release)) = given {
            state.publish_blocked = super::publish_cli::refusals(root, name, products, release);
            if available && state.next.is_some() {
                if state.publish_blocked.is_empty() {
                    state.publish = Some(id.clone());
                } else {
                    state.next = Some(format!("Bake the missing products on {} first", super::publish_cli::FROM));
                }
            }
        }
    } else if let Some(serving) = &state.serving {
        let road = serving.reads.iter().filter(|r| r.source == ROADS).map(|r| &r.version).max();
        if let Some(day) = road {
            state.road_day = state.road_day.max(day.clone());
        }
        if available {
            if road.is_some_and(|day| day < &state.road_day) {
                state.actions.push(action(name, "roads", "--source", &format!("{ROADS}@{}", state.road_day)));
            }
            if state.next.is_some() {
                state.actions.push(UpdateAction {
                    name: "stale".into(),
                    args: ["update", name, "--dry-run"].map(String::from).into(),
                });
            }
            let refreshes: BTreeSet<_> = state.layers.iter().flatten().filter_map(|l| l.refresh.as_deref()).collect();
            for refresh in refreshes {
                state.actions.push(action(name, refresh, "--refresh", refresh));
            }
        }
    }
    match &state.lock {
        Some(Lock { holder, ended: false, .. }) => {
            state.next = Some(format!("wait for run {} of `{}` to end", holder.run, holder.machine))
        }
        Some(Lock { died: false, .. }) => state.next = Some(format!("obc data unlock {name}")),
        _ => {}
    }
    state
}

const ROADS: &str = "geofabrik-extracts";

/// Geofabrik retains monthly extracts. Today's extract isn't complete yet.
fn proposed(today: i64) -> String {
    format!("{}-01", &crate::date::format(today - 1)[..7])
}

#[derive(Serialize, JsonSchema)]
pub struct UpdateAction {
    pub name: String,
    pub args: Vec<String>,
}

fn action(target: &str, name: &str, flag: &str, value: &str) -> UpdateAction {
    UpdateAction { name: name.into(), args: ["update", target, flag, value, "--dry-run"].map(String::from).into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regions::Region;

    #[test]
    fn the_proposed_month_starts_after_its_first_extract_is_available() {
        let first = crate::date::parse("2026-01-01").unwrap();
        assert_eq!(proposed(first), "2025-12-01");
        assert_eq!(proposed(first + 1), "2026-01-01");
    }

    #[test]
    fn the_area_of_a_box_and_of_two_geofabrik_areas_is_their_boxes() {
        let bbox = |edges| Bbox::new(edges).unwrap();
        let region =
            |id: &str, area| Region { id: id.into(), name: id.into(), area, countries: Vec::new(), time_zone: None };
        let paths = vec!["europe/a".to_string(), "europe/b".to_string()];
        let box_ = bbox([7.65, 47.85, 8.15, 48.15]);
        let regions = Regions::new(vec![
            region("box", Area::Box { bbox: box_ }),
            region("areas", Area::Geofabrik { areas: paths.clone() }),
        ])
        .unwrap();
        let bounds = [bbox([5.0, 45.0, 6.0, 46.0]), bbox([6.0, 45.0, 7.0, 46.0])];
        let index: BTreeMap<String, geofabrik::Area> = paths
            .iter()
            .zip(bounds)
            .map(|(id, bounds)| {
                let (name, parent, countries, polygons) = (id.clone(), None, Vec::new(), Vec::new());
                (id.clone(), geofabrik::Area { id: id.clone(), name, parent, countries, polygons, bounds })
            })
            .collect();
        let boxes = |id| area(&regions, id, &|| Ok(Some(&index))).unwrap().boxes;
        assert_eq!(boxes("areas"), bounds);
        let unread = area(&regions, "box", &|| panic!("a box region reads no index")).unwrap();
        assert_eq!(unread.boxes, [box_]);
        let missing = area(&regions, "areas", &|| Ok(None)).unwrap();
        assert!(missing.boxes.is_empty() && missing.missing.unwrap().contains("no Geofabrik index"));
    }
}
