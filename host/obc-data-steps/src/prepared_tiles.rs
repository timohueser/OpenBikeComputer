//! The tiles of a prepared source that a program of its producer makes, one tile per run of the
//! program: `terrain`, `forest`, `climate`, `colour` and `snow`. Also what the producers share around them: the
//! outlines of the region of a version, the files that a version keeps of the version before, and
//! the record of what a service gave on the day of a version.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use obc_bake::coverage::Coverage;
use obc_data::prepared::{day, Job, Manifest, Program, Scope};
use obc_data::product::Wanted;
use obc_data::regions::{Area, Regions};
use obc_data::settings::Settings;
use obc_data::sources::compare_versions;
use obc_data::sources::Source;
use obc_data::store::Store;

use crate::device::{box_poly, POLY};

/// The tiles of one move into the home.
pub(crate) const BATCH: usize = 64;
/// The programs that run at once at most, fewer when the memory of the machine holds fewer or a
/// source allows fewer. Eight, chosen by the owner: a program waits mostly on its downloads.
pub(crate) const RUNNING: usize = 8;
/// The programs that ask a source without a `fetch.at_once` at the same time. Chosen by the owner:
/// with one request in flight per program, a server sees at most 4, which a public service carries.
pub(crate) const AT_ONCE: usize = 4;
/// The programs that a run starts in a minute at most, the rule of the project for a provider;
/// tests start them at once.
const PER_MINUTE: usize = if cfg!(test) { usize::MAX } else { 4 };
/// The exit code of a program whose provider refused it with a 403 or a 429 answer: `REFUSED` of
/// `tools/refusal.py`.
pub(crate) const REFUSED: i32 = 75;
/// The programs that fail in a row, with none that ends well between them, that end the first pass
/// at once: that is a bug or no network, not one server that is down. Chosen by the owner above the
/// longest row of Europe blocks in plan order that one national model covers, about 100 (Norway,
/// on the box of its extent). A source held to its `fetch.at_once` falls behind, so its blocks can be
/// the last that run; when its server is down, they end the run, but only once no other block waits.
/// Without network a block fails after about one retry ladder of its downloads, 12.6 min, so the
/// run stops after about 128 / 8 × 12.6 min, 3.4 h.
pub(crate) const IN_A_ROW: usize = 128;

/// A tile: its name, and its files in the version, each with the mark in `state/tiles/` that holds
/// its pixel digest; `marks` are other marks that the program writes before those. `sources` names
/// each source that its program asks for data.
pub struct Tile {
    pub name: String,
    pub files: Vec<(String, String)>,
    pub marks: Vec<String>,
    pub sources: Vec<String>,
}

/// Make each tile that the version lacks, `running_at_most` at a time or as many as [`Job::programs`]
/// allows, at most [`PER_MINUTE`] starts a minute, and move its files into the home in batches. A
/// free slot takes the first tile, in order, whose every source has fewer programs running than its
/// `fetch.at_once`, or [`AT_ONCE`], so a slow source does not hold every slot. A program that ends
/// with [`REFUSED`] ends the run at once, with an error that names the sources of its tile and
/// their hosts: no more tiles start. A tile whose program fails is
/// set aside, and the run goes on; once no other tile waits, each set-aside tile runs once more, one
/// at a time, since a tile that ran out of memory beside others may fit alone. A
/// tile that fails again ends the run with an error that names it, and the version stays incomplete,
/// so a resume makes only the tiles without marks. `in_a_row_at_most` failures in a row end the run
/// at once. `state/set-aside` names the set-aside tiles, so a run that was stopped and started again
/// keeps them for that last pass and begins with the tiles that no run has tried.
/// `command(job, name)` is the program that writes the files of tile `name` into `job.work`, then
/// their marks, the mark of the last file last; or the empty `<name>.none` for a tile without data.
/// Each line of its output, and its error, starts with `tile k/K <name>`: tile k of the K tiles of
/// the version. `state/tiles/` keeps the marks, so a resume makes no tile again that it has. Gives
/// the pixel digest of each file of the version by path.
pub fn make(
    job: &mut Job,
    tiles: &[Tile],
    running_at_most: usize,
    in_a_row_at_most: usize,
    command: impl Fn(&Job, &str) -> Result<Command, String>,
) -> Result<BTreeMap<String, String>, String> {
    let marks = job.state.join("tiles");
    fs::create_dir_all(&marks).map_err(|e| format!("{}: {e}", marks.display()))?;
    let running_at_most = job.programs(running_at_most);
    // The run shows each tile that a program makes as a step of the source, with its progress.
    let todo = tiles.iter().filter(|tile| !done(job, &marks, tile) && !waiting(job, &marks, tile));
    let steps: Vec<String> = todo.map(|tile| step(job, tile)).collect();
    job.plan_steps(&steps)?;
    let mut batch = Vec::new();
    let mut queue = Vec::new();
    for (k, tile) in tiles.iter().enumerate() {
        if done(job, &marks, tile) {
            continue;
        }
        if waiting(job, &marks, tile) {
            add(job, tile, &mut batch)?;
            continue;
        }
        queue.push(k);
    }
    // The tiles that an earlier run set aside wait for the last pass, as they would have in that run.
    let path = job.state.join(SET_ASIDE);
    let earlier = match fs::read_to_string(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        read => read.map_err(|e| format!("{}: {e}", path.display()))?,
    };
    let earlier: BTreeSet<&str> = earlier.lines().collect();
    let (mut aside, queue): (Vec<usize>, Vec<usize>) =
        queue.into_iter().partition(|k| earlier.contains(tiles[*k].name.as_str()));
    let made = run(job, tiles, queue, (running_at_most, in_a_row_at_most), &command, &mut batch, &mut aside);
    made.map_err(|e| match aside.len() {
        0 => e,
        n => {
            let names: Vec<&str> = aside.iter().map(|k| tiles[*k].name.as_str()).collect();
            format!("{e}; {n} set-aside tiles wait for a resume: {}", names.join(", "))
        }
    })?;
    job.finish(&batch)?;
    let mut digests = BTreeMap::new();
    for (path, mark) in tiles.iter().flat_map(|tile| &tile.files).filter(|(path, _)| job.done(path)) {
        let digest = fs::read_to_string(marks.join(mark)).map_err(|e| format!("{mark}: {e}"))?;
        digests.insert(path.clone(), digest.trim().to_string());
    }
    Ok(digests)
}

/// Run the program of each tile of `queue` (indices into `tiles`), `most.0` at a time, and keep in
/// `aside`, which starts with the tiles that an earlier run set aside, each tile whose program failed
/// and has not ended well since. A first pass runs `queue`, then a second runs `aside` once, one
/// tile at a time;
/// `most.1` failures in a row end the first pass.
fn run(
    job: &mut Job,
    tiles: &[Tile],
    mut queue: Vec<usize>,
    (running_at_most, in_a_row_at_most): (usize, usize),
    command: &impl Fn(&Job, &str) -> Result<Command, String>,
    batch: &mut Vec<String>,
    aside: &mut Vec<usize>,
) -> Result<(), String> {
    let marks = job.state.join("tiles");
    let at_once: BTreeMap<&str, usize> =
        tiles.iter().flat_map(|tile| &tile.sources).map(|id| (id.as_str(), at_once(job.sources(), id))).collect();
    // A return drops the programs that still run, which stops them.
    let mut running: Vec<(usize, Program)> = Vec::new();
    let (mut again, mut in_a_row, mut starts) = (false, 0, VecDeque::new());
    loop {
        // Any program that ends frees its slot, so a short tile does not wait behind a long one.
        let mut at = 0;
        while at < running.len() {
            if running[at].1.ended()? {
                let (k, program) = running.remove(at);
                if program.code() == Some(REFUSED) {
                    return Err(refused(job, &tiles[k], program)?);
                }
                if ended(job, &marks, &tiles[k], program, batch)? {
                    in_a_row = 0;
                    aside.retain(|other| *other != k);
                } else if !again {
                    in_a_row += 1;
                    aside.push(k);
                }
                remember(job, tiles, aside)?;
                // The second pass runs only tiles that failed, so its failures in a row say nothing.
                if !again && in_a_row == in_a_row_at_most {
                    return Err(format!("{in_a_row} tiles failed in a row"));
                }
            } else {
                at += 1;
            }
        }
        if queue.is_empty() && running.is_empty() {
            match (aside.is_empty(), again) {
                (true, _) => return Ok(()),
                (false, true) => return Err("the set-aside tiles failed again".into()),
                (false, false) => {
                    eprintln!("trying the {} set-aside tiles once more", aside.len());
                    (queue, again) = (aside.clone(), true);
                }
            }
        }
        let mut started = false;
        let most = if again { 1 } else { running_at_most };
        while running.len() < most {
            let held = |source: &str| {
                running.iter().filter(|(k, _)| tiles[*k].sources.iter().any(|other| other == source)).count()
            };
            let fits = |k: &usize| tiles[*k].sources.iter().all(|source| held(source) < at_once[source.as_str()]);
            let Some(at) = queue.iter().position(fits) else { break };
            if !paced(&mut starts, Instant::now(), PER_MINUTE) {
                break;
            }
            let k = queue.remove(at);
            let tile = &tiles[k];
            let label = format!("tile {}/{} {}", k + 1, tiles.len(), tile.name);
            eprintln!("{label}");
            // The programs are Python, which holds the lines that it writes to a pipe until it ends.
            let mut program = command(job, &tile.name)?;
            program.env("PYTHONUNBUFFERED", "1");
            let program = job.start(&mut program, Some(&label))?;
            job.step_started(&step(job, tile))?;
            running.push((k, program));
            started = true;
        }
        if !started {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

/// The `fetch.at_once` of the source `id` of `sources`, or [`AT_ONCE`].
pub(crate) fn at_once(sources: &[Source], id: &str) -> usize {
    let source = sources.iter().find(|source| source.id == id);
    source.and_then(|source| source.fetch.at_once).map_or(AT_ONCE, |most| most.get() as usize)
}

/// Whether a program may start at `now` when `starts` holds the starts of the last minute, at most
/// `per_minute`; then `now` joins them.
fn paced(starts: &mut VecDeque<Instant>, now: Instant, per_minute: usize) -> bool {
    while starts.front().is_some_and(|start| now.duration_since(*start) >= Duration::from_secs(60)) {
        starts.pop_front();
    }
    let free = starts.len() < per_minute;
    if free {
        starts.push_back(now);
    }
    free
}

/// Record the failed step of `tile`, whose program a provider refused, and give the error that ends
/// the run: it names the sources of the tile and their hosts.
fn refused(job: &mut Job, tile: &Tile, program: Program) -> Result<String, String> {
    let error = program.wait_usage().err().unwrap_or_default();
    job.step_failed(&step(job, tile), &error)?;
    let hosts =
        |id: &String| job.sources().iter().find(|source| source.id == *id).map(|source| source.hosts.join(", "));
    let named: Vec<String> =
        tile.sources.iter().map(|id| format!("`{id}` ({})", hosts(id).unwrap_or_default())).collect();
    Ok(format!(
        "the provider of {} refused tile {}: {error}; no more tiles start. Fix: find out why it refused before a resume",
        named.join(", "),
        tile.name
    ))
}

/// The file in `state/` that names the set-aside tiles, one per line.
const SET_ASIDE: &str = "set-aside";

/// Write the names of the set-aside tiles into `state/set-aside`, whole or not at all. The folder is
/// synced after the rename, so a power loss keeps the new list and not an older one.
fn remember(job: &Job, tiles: &[Tile], aside: &[usize]) -> Result<(), String> {
    let names: String = aside.iter().map(|k| format!("{}\n", tiles[*k].name)).collect();
    obc_data::store::write_atomic(&job.state.join(SET_ASIDE), names.as_bytes())?;
    fs::File::open(&job.state).and_then(|folder| folder.sync_all()).map_err(|e| format!("{}: {e}", job.state.display()))
}

/// Whether the home has the files of `tile`, or the tile has no data.
fn done(job: &Job, marks: &Path, tile: &Tile) -> bool {
    tile.files.iter().all(|(path, _)| job.done(path)) || marks.join(format!("{}.none", tile.name)).exists()
}

/// Whether a run made the files of `tile` and stopped before their move into the home.
fn waiting(job: &Job, marks: &Path, tile: &Tile) -> bool {
    tile.files.iter().all(|(path, mark)| marks.join(mark).exists() && job.work.join(path).exists())
}

/// The step of `tile` in the run: `terrain/4804-4215`.
fn step(job: &Job, tile: &Tile) -> String {
    format!("{}/{}", job.id, tile.name)
}

/// Wait for the program of `tile` and record its step: on success what it used and the bytes of
/// its files, then [`keep`] them. Whether the program ended well; a failed program is set aside.
fn ended(job: &mut Job, marks: &Path, tile: &Tile, program: Program, batch: &mut Vec<String>) -> Result<bool, String> {
    match program.wait_usage() {
        Ok(usage) => {
            let bytes = tile
                .files
                .iter()
                .filter_map(|(path, _)| fs::metadata(job.work.join(path)).ok())
                .map(|file| file.len())
                .sum();
            job.step_finished(&step(job, tile), &usage, bytes)?;
            keep(job, marks, tile, batch).map(|()| true)
        }
        Err(e) => {
            eprintln!("set aside: {e}");
            job.step_failed(&step(job, tile), &e)?;
            Ok(false)
        }
    }
}

/// Move the marks that the program of `tile` wrote into `marks`, and add its files to the batch.
fn keep(job: &mut Job, marks: &Path, tile: &Tile, batch: &mut Vec<String>) -> Result<(), String> {
    let none = format!("{}.none", tile.name);
    let written = tile.marks.iter().chain(tile.files.iter().map(|(_, mark)| mark)).chain([&none]);
    for mark in written.filter(|mark| job.work.join(mark).exists()) {
        fs::rename(job.work.join(mark), marks.join(mark)).map_err(|e| format!("{mark}: {e}"))?;
    }
    if marks.join(&none).exists() {
        return Ok(());
    }
    if tile.files.last().is_some_and(|(_, mark)| !marks.join(mark).exists()) {
        return Err(format!("the program of tile {} wrote neither its files nor `{none}`", tile.name));
    }
    add(job, tile, batch)
}

/// Add the files of `tile` to the batch, and move a full batch into the home.
fn add(job: &mut Job, tile: &Tile, batch: &mut Vec<String>) -> Result<(), String> {
    batch.extend(tile.files.iter().map(|(path, _)| path.clone()));
    if batch.len() >= BATCH {
        job.finish(&std::mem::take(batch))?;
    }
    Ok(())
}

/// `uv run python ARGS` in the repository root, with the packages of `groups` of `pyproject.toml`.
pub(crate) fn uv(root: &Path, groups: &[&str], args: &[&str]) -> Result<Command, String> {
    let mut command = Command::new("uv");
    command.args(["run", "--locked", "--offline", "--no-default-groups", "--no-python-downloads"]);
    command.args(groups.iter().flat_map(|group| ["--group", group])).arg("python").args(args);
    command.env("UV_PYTHON", obc_data::engine::python_executable(root)?).env("UV_NO_SYNC", "0");
    Ok(command)
}

/// Some blocks of a producer, as `(x, y)`.
type Blocks = Result<BTreeSet<(u32, u32)>, String>;

/// The blocks of each of `outlines`, where `blocks` gives those that one outline meets.
pub(crate) fn blocks_of(outlines: &[Coverage], blocks: fn(&Coverage) -> Blocks) -> Blocks {
    let mut found = BTreeSet::new();
    for outline in outlines {
        found.extend(blocks(outline)?);
    }
    Ok(found)
}

/// The regions of `scope`, and the id of its region.
pub(crate) fn regions(scope: &Scope) -> Result<(Regions, String), String> {
    let settings =
        Settings { region: scope.region.clone(), definitions: scope.definitions.clone(), ..Settings::default() };
    Ok((settings.regions()?, scope.region.clone()))
}

/// The fetch of the `geofabrik-poly` polygon of `area`, at `version` or the newest.
pub(crate) fn poly(area: &str, version: Option<String>) -> Wanted {
    Wanted { source: POLY.into(), version, params: vec![("area".into(), area.into())] }
}

/// What a plan knows of the region of `scope` before a download: the `geofabrik-poly` fetch of each
/// area of its leaves, and the outline of each box leaf; `None` for the outlines when a leaf is an
/// area, whose polygon only the run reads.
pub(crate) fn planned(scope: &Scope) -> Result<(Vec<obc_data::prepared::Input>, Option<Vec<Coverage>>), String> {
    let (regions, id) = regions(scope)?;
    let (mut inputs, mut outlines) = (Vec::new(), Some(Vec::new()));
    for leaf in regions.leaves(&id)? {
        match &regions.get(leaf).expect("a leaf is a region").area {
            Area::Box { bbox } => {
                if let Some(outlines) = &mut outlines {
                    outlines.push(Coverage::parse_poly(&box_poly(bbox))?);
                }
            }
            Area::Geofabrik { areas } => {
                inputs.extend(areas.iter().map(|area| (poly(area, None), None).into()));
                outlines = None;
            }
            Area::Union { .. } => {}
        }
    }
    Ok((inputs, outlines))
}

/// The outline of each leaf of the region of `job`: its box, or the polygon of each of its areas;
/// `None` for a version of everything.
pub(crate) fn outlines(job: &mut Job) -> Result<Option<Vec<Coverage>>, String> {
    let Some(scope) = job.scope.clone() else { return Ok(None) };
    let (regions, id) = regions(&scope)?;
    let mut outlines = Vec::new();
    for leaf in regions.leaves(&id)? {
        match &regions.get(leaf).expect("a leaf is a region").area {
            Area::Box { bbox } => outlines.push(Coverage::parse_poly(&box_poly(bbox))?),
            Area::Geofabrik { areas } => {
                for area in areas {
                    outlines.push(outline(job, area)?);
                }
            }
            Area::Union { .. } => {}
        }
    }
    Ok(Some(outlines))
}

/// The `geofabrik-poly` polygon of `area`, at the version of the first run of the job.
pub(crate) fn outline(job: &mut Job, area: &str) -> Result<Coverage, String> {
    let path = pinned(job, area, |version| poly(area, version))?;
    Coverage::parse_poly(&fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?)
}

/// The one file of `wanted`. The first run of a version reads the version that [`held`] gives and
/// keeps it for each `key` in `state/polygons.json`, so each run of the version reads the files of
/// the first.
pub(crate) fn pinned(job: &mut Job, key: &str, wanted: impl Fn(Option<String>) -> Wanted) -> Result<PathBuf, String> {
    let pins = job.state.join("polygons.json");
    let mut versions: BTreeMap<String, String> = match fs::read(&pins) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", pins.display()))?,
        Err(_) => BTreeMap::new(),
    };
    let pinned = versions.get(key).cloned();
    let asked = match &pinned {
        Some(_) => wanted(pinned.clone()),
        None => held(job.planning().store, wanted(None))?,
    };
    let (version, files) = job.fetch(&asked).map_err(|e| match pinned {
        Some(_) => format!(
            "{e}. Fix: the version of `{key}` of the first run is gone: delete {}; the next run starts a new version",
            job.state.parent().unwrap_or(&job.state).display()
        ),
        None => e,
    })?;
    if versions.insert(key.into(), version.clone()).as_ref() != Some(&version) {
        let bytes = serde_json::to_vec(&versions).expect("versions serialize");
        obc_data::store::write_atomic(&pins, &bytes)?;
    }
    let [path] = files.values().collect::<Vec<_>>()[..] else {
        return Err(format!("a fetch of `{key}` gives {} files, not one", files.len()));
    };
    Ok(path.clone())
}

/// `wanted` at the newest version, by the order of its source, whose files the store holds for its
/// params; at no version, the newest upstream, when the store holds none. A record whose file was
/// cleaned out does not count, so no fetch asks upstream for a day that it no longer keeps.
pub(crate) fn held(store: &Store, mut wanted: Wanted) -> Result<Wanted, String> {
    let mut versions = Vec::new();
    for request in store.requests(&wanted.source, &wanted.params)? {
        let files = obc_data::engine::snapshot_files(store, &wanted.source, &request.version, &wanted.params, &[])?;
        if files.is_some_and(|files| !files.is_empty()) {
            versions.push(request.version);
        }
    }
    wanted.version = versions.into_iter().max_by(|a, b| compare_versions(a, b));
    Ok(wanted)
}

/// Keep each file of the version before for which `keep` holds, without a copy.
pub(crate) fn reuse(job: &mut Job, previous: Option<&Manifest>, keep: impl Fn(&str) -> bool) -> Result<(), String> {
    let Some(previous) = previous else { return Ok(()) };
    for path in previous.files.iter().map(|file| &file.path).filter(|path| keep(path)) {
        job.reuse(previous, path)?;
    }
    Ok(())
}

/// Record that the prepare read `files`, path to digest, of `source`: a service has no versions of
/// its own, so the day of the version names what it gave.
pub(crate) fn read_on_day(job: &mut Job, source: &str, files: BTreeMap<String, String>) -> Result<(), String> {
    let version = day(&job.version).to_string();
    job.input(source, &version, files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::tests::{root, temp};
    use obc_data::engine::runs::Run;
    use obc_data::fetch::http::Http;
    use obc_data::prepared::Opening;
    use obc_data::sources::Registry;

    const SOURCES: &str = r#"
        [[source]]
        id = "colour"
        kind = "data"
        licence = "CC-BY-4.0"
        attribution = "Test"
        fetch = { kind = "prepared" }
        version = "date"
        keep = "prepared"
        redistribute = true

        [[source]]
        id = "mosaics"
        kind = "data"
        licence = "CC-BY-4.0"
        attribution = "Test"
        fetch = { kind = "capture", url = "https://example.org/items", at_once = 3 }
        hosts = ["eodata.example.org"]
        version = "date"
        keep = "prepared"
        redistribute = true
    "#;

    /// The program of a tile, a stand-in for a provider: tile `d` is refused at once; each other
    /// tile writes its file after a while. `most` gets the programs that run as one starts.
    const TOOL: &str = r#"name=$1; out=$2
echo "$name" >> started
if [ "$name" = d ]; then echo "eodata.example.org answered 403 Forbidden" >&2; exit 75; fi
mkdir -p running && touch "running/$name" && ls running | wc -l >> most && sleep 0.3
echo "$name" > "$out/$name.txt" && echo digest > "$out/$name.sha256"; rm "running/$name"
"#;

    #[test]
    fn a_source_runs_its_at_once_programs_and_a_refusal_ends_the_run_after_its_tile() {
        let temp = temp("prepared-tiles-refused");
        let root_dir = temp.0.join("repository");
        fs::create_dir_all(root_dir.join("data")).unwrap();
        fs::write(root_dir.join("data/sources.toml"), SOURCES).unwrap();
        fs::write(root_dir.join("tool.sh"), TOOL).unwrap();
        let store = Store::at(temp.0.join("store"));
        let (sources, http) = (Registry::load(&root_dir).unwrap().sources, Http::new());
        let mut run = Run::create(&store, ["source", "prepare", "colour"]).unwrap();
        let home = temp.0.join("archive");
        let opening = Opening { root: &root_dir, store: &store, http: &http, sources: &sources, home: &home };
        let mut job = Job::open(opening, ("colour", "2026-10-01"), None, &[], &mut run).unwrap();
        let tiles: Vec<Tile> = ["a", "b", "c", "d", "e", "f", "g", "h"]
            .map(|name| Tile {
                name: name.into(),
                files: vec![(format!("{name}.txt"), format!("{name}.sha256"))],
                marks: Vec::new(),
                sources: vec!["mosaics".into()],
            })
            .into();
        let error = make(&mut job, &tiles, RUNNING, IN_A_ROW, |job, name| {
            let mut command = Command::new("sh");
            command.arg("tool.sh").arg(name).arg(&job.work);
            Ok(command)
        })
        .unwrap_err();
        assert!(error.starts_with("the provider of `mosaics` (eodata.example.org) refused tile d: "), "{error}");
        assert!(error.contains("answered 403 Forbidden"), "{error}");
        let started = fs::read_to_string(root_dir.join("started")).unwrap();
        assert!(!started.contains('g') && !started.contains('h'), "no tile starts after the refusal: {started}");
        let most = fs::read_to_string(root_dir.join("most")).unwrap();
        let most = most.lines().map(|count| count.trim().parse::<usize>().unwrap()).max().unwrap();
        assert!((2..=3).contains(&most), "{most} programs at once");

        // The rule of the project for the providers of `snow` and `colour`, and for a source that
        // states no `fetch.at_once`: four programs at once.
        let registry = Registry::load(&root()).unwrap().sources;
        assert_eq!((at_once(&registry, "hr-wsi"), at_once(&registry, "sentinel-2-mosaics")), (4, 4));
        assert_eq!(at_once(&[], "dtm-xx"), 4);
    }

    #[test]
    fn a_run_starts_at_most_its_programs_a_minute() {
        let (mut starts, now) = (VecDeque::new(), Instant::now());
        assert!((0..4).all(|_| paced(&mut starts, now, 4)));
        assert!(!paced(&mut starts, now + Duration::from_secs(59), 4));
        assert!(paced(&mut starts, now + Duration::from_secs(60), 4));
    }
}
