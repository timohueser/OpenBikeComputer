//! `obc data`: update a target, show what each target serves, read the sources and the regions,
//! fetch sources into the store, and show runs. Without a command, it shows every target.

mod api;
mod archive_cli;
mod bake_cli;
mod choices;
mod deploy_cli;
mod get_cli;
mod holding;
mod listing;
mod open_cli;
mod overview;
mod prepare_cli;
mod publish_cli;
mod r2_cli;
mod rollback_cli;
mod router_cli;
mod runs_cli;
mod serve_cli;
mod setup_cli;
mod source_cli;
mod unlock_cli;
mod update_cli;

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use schemars::JsonSchema;
use serde::Serialize;

use crate::fetch::http::Http;
use crate::fetch::Request;
use crate::prepared::Prepared;
use crate::product::Product;
use crate::regions::{geofabrik, Area, Bbox, Region, Regions};
use crate::release::{Release, SERVING};
use crate::sources::{Registry, Source};
use crate::store::{gc, hash_file, FileRecord, Snapshot, Store};
use api::{confirm, print_json};
pub use api::{Code, Error};
pub use bake_cli::Bake;

/// `obc data ui`: serve the page of this machine. It takes the repository root. The binary that
/// links the page gives it; `obc_data` keeps no page, because the page is GPL.
pub type Ui = fn(&Path) -> Result<(), Error>;

#[derive(Parser)]
#[command(name = "obc data", about = "Data sources, regions, targets and their releases")]
struct Cli {
    /// Write JSON to standard output, also when the command fails.
    #[arg(long, global = true)]
    json: bool,
    /// Without a command: what each target serves, and the command to run next.
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Build a local experiment in a new directory without changing a release.
    Bake(bake_cli::Args),
    /// Bake a folder release with map, routing and search. Add device for production.
    /// Review first with --dry-run. Publishing to riders is a separate command.
    Update(update_cli::UpdateArgs),
    /// Switch a target back to its rollback release. The release that served becomes the rollback,
    /// so a second rollback undoes the first.
    Rollback(rollback_cli::RollbackArgs),
    /// Publish the local release without baking. Run `publish prod` to review it,
    /// then `publish prod --expect ID` after owner approval. A directory target copies immediately.
    Publish(publish_cli::PublishArgs),
    /// Whether the follower of an R2 target serves the planner releases of its serving release and
    /// of its rollback. Changes nothing.
    Router { target: String },
    /// Free the lock of a target whose run ended without freeing it. A run of this machine must be
    /// in this store and must not run. Asks first.
    Unlock {
        #[arg(required_unless_present = "source", conflicts_with = "source")]
        target: Option<String>,
        /// The lock of this prepared source in the archive, not the lock of a target.
        #[arg(long, value_name = "ID")]
        source: Option<String>,
        /// Do not ask. Required without a terminal.
        #[arg(long)]
        yes: bool,
    },
    /// The sources that a bake of an area reads: what a bake still downloads or prepares of each,
    /// and whether it is on disk, missing or running.
    Sources {
        /// Preview additions to the local release, as for update.
        #[arg(long)]
        add: Vec<String>,
        /// Preview removals from the local release.
        #[arg(long)]
        remove: Vec<String>,
        /// A region of `data/regions/`, or Geofabrik paths joined by `,`.
        #[arg(long, value_name = "ID|PATH", conflicts_with = "bbox", required_unless_present = "bbox")]
        region: Option<String>,
        /// A box: west, south, east, north.
        #[arg(long = "box", value_name = "W,S,E,N", allow_hyphen_values = true)]
        bbox: Option<String>,
        /// Judge this version of a source, the one that `update --source` bakes.
        #[arg(long, value_name = "SOURCE@VERSION", value_parser = update_cli::named_version)]
        source: Vec<(String, String)>,
    },
    /// Fetch and prepare what a bake of an area lacks of these sources, in one run: the fetches,
    /// then the prepares one after another.
    Get(get_cli::GetArgs),
    /// Act on one source of `data/sources.toml`.
    Source {
        #[command(subcommand)]
        command: source_cli::SourceCommand,
    },
    /// Fetch a source version into the store, and print the store path of each file.
    Fetch {
        /// SOURCE or SOURCE@VERSION. Without a version: upstream's newest file.
        target: String,
        /// NAME=VALUE for each `{name}` in the URL of the source, such as `tile=…` or `area=…`.
        params: Vec<String>,
    },
    /// The datasets of the archive in OBC_DATA_ARCHIVE: their state, and their get and verify.
    Archive {
        #[command(subcommand)]
        command: archive_cli::ArchiveCommand,
    },
    /// The regions of `data/regions/` and the Geofabrik areas of the cached index whose id or name
    /// holds QUERY. Nothing is fetched.
    Areas {
        #[arg(default_value = "")]
        query: String,
    },
    /// Serve a dir target to the apps of this machine and of its network, and follow the release
    /// that it serves. It runs until Ctrl-C, or with `--detach` as a run.
    Serve(serve_cli::ServeArgs),
    /// The runs in the store, newest first; with RUN, its steps.
    Runs(runs_cli::Runs),
    /// Clean the local store: delete what no release of a target reaches, and empty `partial/` and
    /// the work folder.
    /// Shows the plan; `--apply` asks, then cleans.
    Clean {
        #[arg(long)]
        apply: bool,
        /// Do not ask. Required without a terminal.
        #[arg(long, requires = "apply")]
        yes: bool,
    },
    /// The follower and the tiles Worker of prod: which commit each runs; with an action, deploy
    /// the commit of this checkout.
    Deploy {
        #[command(subcommand)]
        command: Option<deploy_cli::DeployCommand>,
    },
    /// Plumbing for scripts: list, read, upload and delete objects in an R2 bucket.
    R2(r2_cli::R2),
    /// What this machine can do: its tools and credentials (only whether each is set), and the
    /// store.
    Setup,
    /// Serve the page of this machine on http://127.0.0.1:8700/ until it is stopped.
    Ui,
    /// Open the page of the machine HOST through an SSH tunnel at http://localhost:8701/.
    Open { host: String },
}

/// Run `obc data` with the products and the producers of prepared sources that this binary links,
/// and its page.
pub fn main(products: &[&dyn Product], prepared: &[&dyn Prepared], bakes: &[Bake], ui: Option<Ui>) -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        // The arguments did not parse, so `--json` is only known as a word among them.
        Err(e) if e.use_stderr() && std::env::args_os().any(|arg| arg == "--json") => {
            let text = e.render().to_string();
            let first = text.split("\n\n").next().unwrap_or_default().trim_start_matches("error: ");
            let message: Vec<&str> = first.lines().map(str::trim).collect();
            return Code::Usage.error(message.join(" ")).report(true);
        }
        Err(e) => e.exit(),
    };
    let json = cli.json;
    // The page passes its environment to later commands. Credential writers need the inherited
    // environment to report which variables take precedence over the file.
    if !matches!(
        cli.command,
        Some(
            Command::Ui
                | Command::Source { command: source_cli::SourceCommand::Credential { .. } }
                | Command::Deploy { command: Some(deploy_cli::DeployCommand::Credential { .. }) }
        )
    ) {
        crate::credentials::load_home();
    }
    match run(cli, products, prepared, bakes, ui) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => error.report(json),
    }
}

/// Report a startup failure with the command's existing error format.
pub fn failed(message: String) -> ExitCode {
    Code::Failed.error(message).report(std::env::args_os().any(|arg| arg == "--json"))
}

fn run(
    cli: Cli,
    products: &[&dyn Product],
    prepared: &[&dyn Prepared],
    bakes: &[Bake],
    ui: Option<Ui>,
) -> Result<(), Error> {
    let json = cli.json;
    let Some(command) = cli.command else {
        return overview::overview(&root()?, (products, prepared), json);
    };
    match command {
        Command::Bake(args) => bake_cli::command(&root()?, bakes, prepared, args, json),
        Command::Update(args) => update_cli::command(&root()?, (products, prepared), args, json),
        Command::Rollback(args) => rollback_cli::command(&root()?, args, json, products),
        Command::Publish(args) => publish_cli::command(&root()?, products, args, json),
        Command::Router { target } => router_cli::command(&root()?, &target, json),
        Command::Unlock { target, source, yes } => {
            unlock_cli::command(&root()?, (target.as_deref(), source.as_deref()), yes, json)
        }
        Command::Sources { region, bbox, source, add, remove } => {
            let (root, store, http) = (root()?, Store::open()?, Http::new());
            let area = (region.as_deref(), bbox.as_deref());
            let region =
                holding::of_area((&root, &store, &http), (products, prepared), area, &source, (&add, &remove))?;
            if json {
                return print_json(&region);
            }
            holding::print_region(&region);
            Ok(())
        }
        Command::Get(args) => get_cli::command(&root()?, (products, prepared), args, json),
        Command::Source { command } => source_cli::run(&root()?, prepared, command, json),
        Command::Fetch { target, params } => {
            let registry = registry(&root()?)?;
            let (id, version) = match target.split_once('@') {
                Some((id, version)) => (id, Some(version.to_string())),
                None => (target.as_str(), None),
            };
            let source = find(&registry, id)?;
            let store = Store::open()?;
            let request = Request { refresh: false, source, version, params: parse_params(&params)? };
            let snapshot = crate::fetch::fetch(&root()?, &store, &Http::new(), &request);
            print_snapshot(&store, &fetched(source, snapshot)?, json)
        }
        Command::Archive { command } => archive_cli::run(&root()?, command, json),
        Command::Areas { query } => print_areas(&root()?, &query, json),
        Command::Serve(args) => serve_cli::command(&root()?, args, json),
        Command::Runs(runs) => runs_cli::run(runs, json),
        Command::Clean { apply, yes } => clean_command(&root()?, apply, yes, json),
        Command::Deploy { command } => deploy_cli::command(&root()?, command, json),
        Command::R2(r2) => r2_cli::run(r2, json),
        Command::Setup => setup_cli::setup(&root()?, json),
        Command::Ui => match ui {
            Some(ui) => ui(&root()?),
            None => Err(Code::Usage.error("this binary has no page").fix("Run `obc data ui`.")),
        },
        Command::Open { host } => open_cli::open(&host),
    }
}

/// What `clean` removes from the store, or removed.
#[derive(Debug, Default, Clone, Serialize, JsonSchema)]
struct CleanPlan {
    /// The snapshot records and the objects that nothing reaches, and what stays.
    store: gc::Plan,
}

impl CleanPlan {
    fn is_empty(&self) -> bool {
        let gc = &self.store;
        gc.snapshots.is_empty() && gc.objects.is_empty() && gc.partial_bytes == 0 && gc.unpacked.is_empty()
    }

    /// The one question before a clean.
    fn question(&self) -> String {
        let gc = &self.store;
        match (gc.objects.len() + gc.unpacked.len(), gc.snapshots.len(), gc.partial_bytes) {
            (0, 1, 0) => "Remove 1 record from the local store?".into(),
            (0, records, 0) => format!("Remove {records} records from the local store?"),
            _ => format!("Remove {} from the local store?", bytes(gc.remove_bytes + gc.partial_bytes)),
        }
    }
}

/// The serving release and the rollback of a target, or why the target cannot be read.
type Releases = Result<Vec<Release>, Error>;

/// Each target and its [`Releases`], by name.
fn releases(root: &Path, store: &Store) -> Result<Vec<(String, crate::target::Target, Releases)>, Error> {
    let targets = crate::target::load(root, store).map_err(|e| Code::InvalidData.error(e))?;
    let read = |name: &str, target: &crate::target::Target| -> Result<Vec<Release>, Error> {
        let Some(bytes) = target.get(SERVING)? else { return Ok(Vec::new()) };
        let serving: crate::release::Serving = serde_json::from_slice(&bytes)
            .map_err(|e| Code::InvalidData.error(format!("target `{name}`: {SERVING}: {e}")))?;
        let ids = std::iter::once(&serving.serving).chain(&serving.rollback).map(|role| role.id.as_str());
        ids.map(|id| update_cli::read(name, target, id)).collect()
    };
    Ok(targets
        .into_iter()
        .map(|(name, target)| {
            let releases = read(&name, &target);
            (name, target, releases)
        })
        .collect())
}

/// The roots of a collection: the releases of the targets, and the checkout at `root`.
fn roots(root: &Path, store: &Store) -> Result<gc::Roots, Error> {
    let mut roots = gc::Roots::from_repo(root).map_err(|e| Code::InvalidData.error(e))?;
    for (name, target, releases) in releases(root, store)? {
        let unread = |e: Error| match e.code {
            Code::InvalidData => e,
            _ => {
                let fix = "A clean keeps what each target serves: run it again when every target can be read.";
                Code::Failed.error(format!("target `{name}`: {}", e.message)).fix(fix)
            }
        };
        for release in releases.map_err(unread)? {
            let reading = store.reading(&target);
            let files = release.load(crate::release::in_store(&reading)).map_err(|e| unread(e.into()))?;
            roots.add_release(&name, &files);
        }
    }
    roots.refreshed = store.refreshes()?.into_iter().map(|refreshed| (refreshed.source, refreshed.to)).collect();
    roots.archived = crate::fetch::archive::Archive::from_env().and_then(|archive| archive.sha256s());
    Ok(roots)
}

fn clean_command(root: &Path, apply: bool, yes: bool, json: bool) -> Result<(), Error> {
    let store = Store::open()?;
    let plan = CleanPlan { store: gc::plan(&store, &roots(root, &store)?)? };
    if json && !apply {
        return print_json(&plan);
    }
    print_plan(&clean_text(&store, &plan), json);
    if !apply {
        if !plan.is_empty() {
            println!("`--apply` asks once, then cleans.");
        }
        return Ok(());
    }
    if plan.is_empty() {
        return if json { print_json(&plan) } else { Ok(()) };
    }
    confirm(&plan.question(), yes)?;
    let removed = gc::apply(&store, &roots(root, &store)?, &plan.store)?.ok_or_else(|| {
        Code::Usage
            .error("a run or fetch uses the store; nothing was deleted")
            .fix("Run `obc data clean --apply` again when the run or fetch ends.")
    })?;
    let done = CleanPlan { store: removed };
    if json {
        return print_json(&done);
    }
    println!("Removed {} from the store.", bytes(done.store.remove_bytes + done.store.partial_bytes));
    Ok(())
}

/// Write the plan of a command that then changes something. With `--json` it goes to standard
/// error: standard output holds only the JSON of what the command did.
fn print_plan(text: &str, json: bool) {
    if json {
        eprint!("{text}");
    } else {
        print!("{text}");
    }
}

fn clean_text(store: &Store, plan: &CleanPlan) -> String {
    if plan.is_empty() {
        return "Nothing to clean.\n".into();
    }
    let (gc, mut text) = (&plan.store, String::new());
    text += &format!("REMOVE FROM {}\n", store.root().display());
    gc.snapshots.iter().for_each(|snapshot| text += &format!("  snapshot {snapshot}\n"));
    gc.objects.iter().for_each(|(sha256, size)| text += &format!("  object {sha256}  {}\n", bytes(*size)));
    let objects = gc.objects.iter().map(|(_, size)| size).sum();
    text += &format!("  {} that nothing reaches, {}\n", gc::objects_text(gc.objects.len() as u64), bytes(objects));
    for (sha256, size) in &gc.unpacked {
        text += &format!("  unpacked/{sha256}: its archive file is no longer listed, {}\n", bytes(*size));
    }
    if gc.partial_bytes > 0 {
        text += &format!(
            "  partial/ and the work folder: unfinished downloads and stopped steps, {}\n",
            bytes(gc.partial_bytes)
        );
    }
    let copies = match gc.keep_copies {
        0 => String::new(),
        1 => " and 1 unpacked copy".into(),
        copies => format!(" and {copies} unpacked copies"),
    };
    text += &format!("KEEP {}{copies}, {}\n", gc::objects_text(gc.keep_objects), bytes(gc.keep_bytes));
    let kept =
        gc.kept.iter().map(|kept| vec![format!("  {}", kept.entry), bytes(kept.bytes), kept.because.join(" · ")]);
    text += &table(&kept.collect::<Vec<_>>());
    text
}

fn bytes(bytes: u64) -> String {
    match bytes {
        0..1_000_000_000 => format!("{:.1} MB", bytes as f64 / 1e6),
        _ => format!("{:.1} GB", bytes as f64 / 1e9),
    }
}

fn root() -> Result<std::path::PathBuf, Error> {
    let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
    crate::find_root(&cwd).ok_or_else(|| Code::Usage.error("no data/sources.toml above the current directory"))
}

fn registry(root: &Path) -> Result<Registry, Error> {
    Registry::load(root).map_err(|e| Code::InvalidData.error(e))
}

fn find<'a>(registry: &'a Registry, id: &str) -> Result<&'a Source, Error> {
    registry.sources.iter().find(|s| s.id == id).ok_or_else(|| Code::Usage.error(format!("no source `{id}`")))
}

fn parse_params(params: &[String]) -> Result<Vec<(String, String)>, Error> {
    params
        .iter()
        .map(|param| match param.split_once('=') {
            Some((name, value)) if !name.is_empty() && !value.is_empty() => Ok((name.into(), value.into())),
            _ => Err(Code::Usage.error(format!("`{param}` is not NAME=VALUE"))),
        })
        .collect()
}

/// A fetch that fails while the credential of its source is not on this machine is blocked. An
/// archive file with other bytes than its manifest is data to correct, not a download to retry.
fn fetched(source: &Source, result: Result<Snapshot, String>) -> Result<Snapshot, Error> {
    let blocked = source.credential_missing();
    result.map_err(|e| {
        if crate::fetch::archive::mismatch(&e) {
            let fix = "Replace the archive file, or correct its manifest, then run again.".into();
            return Error { fix, ..Code::InvalidData.error(e) };
        }
        if crate::prepared::absent_from_archive(&e) {
            let fix = "Set OBC_DATA_ARCHIVE to the roots of the archive and mount their drives, or run on the \
                       machine that has them.";
            return Error { fix: fix.into(), ..Code::Blocked.error(e) };
        }
        if blocked { Code::Blocked } else { Code::FetchFailed }.error(e)
    })
}

/// The requested files of a snapshot.
#[derive(Serialize, JsonSchema)]
struct Fetched<'a> {
    source: &'a str,
    version: &'a str,
    files: Vec<FetchedFile<'a>>,
}

#[derive(Serialize, JsonSchema)]
struct FetchedFile<'a> {
    #[serde(flatten)]
    file: &'a FileRecord,
    /// The object in the store.
    path: &'a Path,
}

fn print_snapshot(store: &Store, snapshot: &Snapshot, json: bool) -> Result<(), Error> {
    let paths: Vec<_> = snapshot.files.iter().map(|file| store.object(&file.sha256)).collect();
    if json {
        let files = snapshot.files.iter().zip(&paths).map(|(file, path)| FetchedFile { file, path }).collect();
        return print_json(&Fetched { source: &snapshot.source, version: &snapshot.version, files });
    }
    paths.iter().for_each(|path| println!("{}", path.display()));
    Ok(())
}

/// What `areas` writes.
#[derive(Serialize, JsonSchema)]
struct Areas {
    /// The regions of `data/regions/` whose id or name holds the query.
    regions: Vec<Region>,
    /// The version of the cached Geofabrik index; `null` while the store has none.
    index: Option<String>,
    /// Its areas whose path or name holds the query.
    areas: Vec<GeofabrikArea>,
}

#[derive(Serialize, JsonSchema)]
struct GeofabrikArea {
    id: String,
    name: String,
    parent: Option<String>,
    countries: Vec<String>,
    bounds: Bbox,
}

fn print_areas(root: &Path, query: &str, json: bool) -> Result<(), Error> {
    let query = query.trim().to_lowercase();
    let holds = |id: &str, name: &str| id.contains(&query) || name.to_lowercase().contains(&query);
    let presets = Regions::load(root).map_err(|e| Code::InvalidData.error(e))?;
    let regions: Vec<Region> = presets.iter().filter(|region| holds(&region.id, &region.name)).cloned().collect();
    let (index, areas) = match cached_index(&Store::open()?)? {
        Some((version, index)) => {
            let areas = index.into_values().filter(|area| holds(&area.id, &area.name));
            let areas = areas.map(|area| GeofabrikArea {
                id: area.id,
                name: area.name,
                parent: area.parent,
                countries: area.countries,
                bounds: area.bounds,
            });
            (Some(version), areas.collect())
        }
        None => (None, Vec::new()),
    };
    let areas = Areas { regions, index, areas };
    if json {
        return print_json(&areas);
    }
    let mut rows = vec![cells(["REGION", "NAME", "DEFINITION"])];
    rows.extend(areas.regions.iter().map(|region| vec![region.id.clone(), region.name.clone(), definition(region)]));
    print_table(&rows);
    match &areas.index {
        None => println!("The store has no Geofabrik index: `obc data fetch geofabrik-index` gets it."),
        Some(_) => {
            let mut rows = vec![cells(["AREA", "NAME", "COUNTRIES"])];
            rows.extend(
                areas.areas.iter().map(|area| vec![area.id.clone(), area.name.clone(), area.countries.join(", ")]),
            );
            print_table(&rows);
        }
    }
    Ok(())
}

const INDEX_URL: &str = "https://download.geofabrik.de/index-v1.json";

/// The version of a Geofabrik index, and its areas by id.
type Index = (String, BTreeMap<String, geofabrik::Area>);

/// The newest Geofabrik index in the store, checked against its record.
fn cached_index(store: &Store) -> Result<Option<Index>, Error> {
    let mut records = store.snapshots("geofabrik-index")?;
    records.sort_by(|a, b| b.version.cmp(&a.version));
    let Some((version, file)) = records.into_iter().find_map(|snapshot| {
        snapshot.files.into_iter().find(|file| file.url == INDEX_URL).map(|file| (snapshot.version, file))
    }) else {
        return Ok(None);
    };
    let path = store.object(&file.sha256);
    if hash_file(&path)? != (file.sha256.clone(), file.size) {
        return Err(Code::InvalidData.error("the cached Geofabrik index does not match its snapshot"));
    }
    let body = std::fs::read(path).map_err(|e| e.to_string())?;
    Ok(Some((version, geofabrik::parse(&body).map_err(|e| Code::InvalidData.error(e))?)))
}

fn definition(region: &Region) -> String {
    match &region.area {
        Area::Geofabrik { areas } => format!("geofabrik: {}", areas.join(" + ")),
        Area::Box { bbox } => format!("box {},{} → {},{}", bbox.west, bbox.south, bbox.east, bbox.north),
        Area::Union { union } => format!("union: {}", union.join(" + ")),
    }
}

fn cells<const N: usize>(row: [&str; N]) -> Vec<String> {
    row.iter().map(|c| c.to_string()).collect()
}

fn print_table(rows: &[Vec<String>]) {
    print!("{}", table(rows));
}

/// The width of each column: its widest cell. A row of one cell is a heading and has no columns.
fn widths(rows: &[Vec<String>]) -> Vec<usize> {
    let columns = rows.iter().map(Vec::len).max().unwrap_or(0);
    (0..columns)
        .map(|i| {
            rows.iter().filter(|r| r.len() > 1).filter_map(|r| r.get(i)).map(|c| c.chars().count()).max().unwrap_or(0)
        })
        .collect()
}

fn table(rows: &[Vec<String>]) -> String {
    let widths = widths(rows);
    rows.iter().map(|row| row_text(row, &widths) + "\n").collect()
}

/// Each cell but the last padded to its column, two spaces apart.
fn row_text(row: &[String], widths: &[usize]) -> String {
    let cells: Vec<String> = row
        .iter()
        .enumerate()
        .map(|(i, cell)| if i + 1 == row.len() { cell.clone() } else { format!("{cell:<w$}", w = widths[i]) })
        .collect();
    cells.join("  ")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The functions of the Rust steps of the tests of the commands.
    pub(crate) const FUNCTIONS: [&crate::engine::Function; 5] = [
        &update_cli::tests::WAIT_FOR_GATE,
        &update_cli::tests::COPY_EARTH,
        &update_cli::tests::SPLIT_LINES,
        &update_cli::tests::COPY_LEAF,
        &prepare_cli::tests::COPY,
    ];

    #[test]
    fn the_sources_of_a_box_take_a_box_west_of_greenwich() {
        use clap::Parser;
        let cli = Cli::try_parse_from(["obc data", "sources", "--box", "-5,40,-4,41"]).unwrap();
        let Some(Command::Sources { bbox, .. }) = cli.command else { panic!("sources") };
        assert_eq!(bbox.as_deref(), Some("-5,40,-4,41"));
        assert!(Cli::try_parse_from(["obc data", "sources"]).is_err(), "an area");
    }
}
