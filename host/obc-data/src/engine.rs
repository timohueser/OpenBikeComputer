//! The engine: it builds each step from snapshots, the layers of other steps and options, and
//! reuses a step whose key the store has. A plan says what a run would fetch and build, a run
//! builds it, and the state of each layer is computed when asked. `specs/obc-data-layers.md` describes
//! layers, steps, keys, receipts, plans, runs and states.

pub mod cgroup;
pub mod changes;
pub mod plan;
mod process;
mod stages;
pub use process::{child, peak_rss, python_executable, Usage};
pub(crate) use process::{copy_lines, ended, last_line, panicked};
#[cfg(unix)]
pub(crate) use process::{try_wait_pid, wait_pid};
pub use stages::{kib, own_memory, stage, Stages};

pub mod runs;
pub mod state;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::date;
use crate::release::Output;
use crate::store::{hash_file, sha256_hex, FileRecord, Snapshot, Store};

/// What the store holds data of, with a version. An operator names an operator layer, such as
/// `device/map`. An internal layer has no readers: only the steps of other layers read it.
#[derive(Debug, PartialEq, Eq)]
pub struct Layer {
    /// Kebab-case segments joined by `/`.
    pub name: &'static str,
    pub shape: Shape,
    /// The number that its readers check: a change means that the readers need new data.
    pub format: u32,
    /// A person changes it in the change that improves the output.
    pub revision: u32,
    /// The programs that read its files.
    pub readers: &'static [&'static Reader],
    /// The store keeps only the newest layer of each step and options: a work layer that a later
    /// step reads, which a new version of its inputs makes worthless.
    pub cache: bool,
}

/// A program that reads the files of a layer.
#[derive(Debug, PartialEq, Eq)]
pub struct Reader {
    pub name: &'static str,
    /// What a new format of the layer means for this reader, for the review.
    pub on_new_format: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// Baked per grid leaf: a leaf whose inputs did not change is not baked again.
    Tiled,
    /// Baked once over the full coverage of a target.
    Whole,
    /// Whole, in these named partitions: the last part of the name of each of its steps names one
    /// ([`partition`]). A partition stales, bakes and publishes on its own, as a step does.
    Partitioned(&'static [&'static str]),
}

/// One part of a layer: what it reads and how it runs. The version of its layer applies to it.
pub struct Step {
    pub layer: &'static Layer,
    /// Kebab-case segments joined by `/`.
    pub name: String,
    pub inputs: Vec<Input>,
    /// A JSON object.
    pub options: Value,
    /// Paths in the output directory: a file, or a directory whose every file is part of the layer.
    pub outputs: Vec<String>,
    pub run: Run,
    /// The outputs that a client reads. Other files stay in the store.
    pub client: Client,
}

/// The published outputs of a layer: none, all, or selected declared paths (including directories).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Client {
    None,
    All,
    Paths(Vec<String>),
}

impl Client {
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }

    pub fn includes(&self, path: &str) -> bool {
        match self {
            Self::None => false,
            Self::All => true,
            Self::Paths(paths) => paths.iter().any(|prefix| covers(prefix, path)),
        }
    }

    /// The client with its paths sorted and without duplicates, as a release records it.
    pub fn sorted(&self) -> Self {
        match self {
            Self::Paths(paths) => {
                let mut paths = paths.clone();
                paths.sort();
                paths.dedup();
                Self::Paths(paths)
            }
            other => other.clone(),
        }
    }
}

fn covers(prefix: &str, path: &str) -> bool {
    path == prefix || path.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('/'))
}

pub enum Input {
    Snapshot {
        source: String,
        version: String,
        /// The `NAME=VALUE` of the fetch. The step reads the files that this fetch gives.
        params: Vec<(String, String)>,
        /// Without params: the names of the files the step reads, or none for every file.
        files: Vec<String>,
    },
    /// The files of another step. `files` names the paths of the step that this step reads, or
    /// none for every file. A path that ends in `/` names every file below it, maybe none.
    Step { name: String, files: Vec<String> },
}

impl Input {
    /// Every file of the step `name`.
    pub fn step(name: impl Into<String>) -> Self {
        Input::Step { name: name.into(), files: Vec::new() }
    }
}

/// How a step runs: each in a child process that starts in the repository root, with the request
/// as JSON on standard input.
pub enum Run {
    /// A function of this binary, in a child process of the binary (see [`child`]). One binary
    /// links every product, so Cargo unifies their features: a step crate enables every feature its
    /// bytes depend on itself, or makes its bytes independent of it (structs, or sorted keys for
    /// JSON objects).
    Rust(&'static Function),
    /// A program and its arguments. No argument names a path outside the repository root.
    Command(Vec<String>),
    /// A command that runs `uv run`: it also gets the interpreter of [`python_executable`].
    Python(Vec<String>),
}

/// A function that Rust steps run, with the name that the child process of a step finds it by.
pub struct Function {
    /// `<crate>/<function>`, kebab-case, the same in each build. A test binary reads it as the name
    /// of a test, and a name with `/` names no test.
    pub name: &'static str,
    pub run: fn(&Request) -> Result<(), String>,
}

/// What a step reads and where it writes.
#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    pub step: String,
    /// Source id, then file name, then object path.
    pub snapshots: BTreeMap<String, BTreeMap<String, PathBuf>>,
    /// Step name, then path in its layer, then object path.
    pub layers: BTreeMap<String, BTreeMap<String, PathBuf>>,
    /// Receipt metadata for exactly the selected files of each step input.
    pub layer_files: BTreeMap<String, Vec<LayerFile>>,
    pub options: Value,
    /// An empty directory: the layer is the files the step writes in it.
    pub output: PathBuf,
    /// Where the step may write a JSON object of metrics.
    pub metrics: PathBuf,
    /// The memory that the other steps of the run leave free when it starts. It is not in the JSON:
    /// the process of the step gets it as `OBC_DATA_MEMORY_BYTES`.
    #[serde(skip)]
    pub memory_bytes: Option<u64>,
}

/// The record of what one step made: its key, its files, and what building it cost.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub layer: String,
    pub step: String,
    pub format: u32,
    pub revision: u32,
    /// The `cache` of the layer: a collection keeps only the newest layer of the step and options.
    #[serde(default)]
    pub cache: bool,
    pub key: String,
    pub inputs: Vec<InputRecord>,
    pub options: Value,
    /// The digest of `files`: what a step that reads this layer puts in its key.
    pub digest: String,
    pub files: Vec<LayerFile>,
    /// `YYYY-MM-DDTHH:MM:SSZ`
    pub built: String,
    /// When the last run that read or built a layer of a cache layer ended: a collection keeps the
    /// one that a run used last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used: Option<String>,
    pub wall_ms: u64,
    pub cpu_ms: Option<u64>,
    /// The highest anonymous memory of the step with all its processes (`process::wait`). A block
    /// of a prepare run records the peak resident set of its largest process.
    pub peak_rss_bytes: Option<u64>,
    /// Whether the step ran in a process of its own, so that `cpu_ms` and `peak_rss_bytes` are its
    /// own. Without it, the peak can be that of the engine, and no estimate reads it.
    #[serde(default)]
    pub own_process: bool,
    /// The highest size on disk of the files in the `TMPDIR` of the step, sampled while it runs and
    /// when it ends.
    #[serde(default)]
    pub work_bytes: Option<u64>,
    pub bytes_in: u64,
    pub bytes_out: u64,
    pub metrics: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InputRecord {
    pub kind: InputKind,
    /// The source id or the step name.
    pub name: String,
    pub digest: String,
    /// Exact resolved snapshot file names, including an empty read. For a step input, the
    /// selected paths, or none for every file. The digest names the bytes in the key.
    #[serde(default)]
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum InputKind {
    // In the byte order of the names: a key sorts its inputs by kind.
    Snapshot,
    Step,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LayerFile {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug)]
pub struct Built {
    pub receipt: Receipt,
    pub reused: bool,
    /// The output that the release keeps by reference when the step is unchanged: the files of its
    /// output in the serving release, whose key is its key, with the versions and the client of the
    /// step now. It did not bake.
    pub kept: Option<crate::release::Output>,
}

/// The partition of a step of a partitioned layer: the last part of its name, when the layer
/// declares it.
pub fn partition(step: &Step) -> Option<&str> {
    let Shape::Partitioned(partitions) = step.layer.shape else { return None };
    step.name.rsplit('/').next().filter(|last| partitions.contains(last))
}

/// The grid leaf of the step `name`: its last part when that is `<i>-<j>`.
pub fn leaf(name: &str) -> Option<&str> {
    let (_, last) = name.rsplit_once('/')?;
    let (i, j) = last.split_once('-')?;
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    (digits(i) && digits(j)).then_some(last)
}

/// The SHA-256 of the lines that `sha256sum` writes for these files: `<sha256>  <name>`, sorted
/// by name.
pub fn digest<'a>(files: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
    let mut files: Vec<_> = files.into_iter().collect();
    files.sort();
    let text: String = files.iter().map(|(name, sha256)| format!("{sha256}  {name}\n")).collect();
    sha256_hex(text.as_bytes())
}

/// The key of the files of a step: the SHA-256 of its layer, its step, the version of its layer,
/// the digests of its inputs and its options, in canonical JSON. Code is not in it.
pub fn key(receipt: &Receipt) -> String {
    let inputs: Vec<Value> = receipt
        .inputs
        .iter()
        .map(|input| serde_json::json!({"kind": input.kind, "name": input.name, "digest": input.digest}))
        .collect();
    let spec = serde_json::json!({
        "layer": receipt.layer,
        "step": receipt.step,
        "format": receipt.format,
        "revision": receipt.revision,
        "inputs": inputs,
        "options": receipt.options,
    });
    sha256_hex(&serde_json::to_vec(&sorted(spec)).expect("JSON values serialize"))
}

/// The recipe of a step: its key without the digests of its inputs, and with what a client reads.
/// A plan holds it for each build, also for one whose key waits for a fetch or another build.
pub fn recipe(step: &Step) -> String {
    let mut inputs: Vec<Value> = step
        .inputs
        .iter()
        .map(|input| match input {
            Input::Snapshot { source, version, params, files } => {
                let mut files = files.clone();
                files.sort();
                let params = crate::store::sorted(params);
                serde_json::json!({"kind": InputKind::Snapshot, "name": source, "version": version, "params": params, "files": files})
            }
            Input::Step { name, files } => {
                let mut files = files.clone();
                files.sort();
                serde_json::json!({"kind": InputKind::Step, "name": name, "files": files})
            }
        })
        .map(sorted)
        .collect();
    inputs.sort_by_key(|input| input.to_string());
    let spec = serde_json::json!({
        "layer": step.layer.name,
        "step": step.name,
        "format": step.layer.format,
        "revision": step.layer.revision,
        "inputs": inputs,
        "options": step.options,
        "client": step.client.sorted(),
    });
    sha256_hex(&serde_json::to_vec(&sorted(spec)).expect("JSON values serialize"))
}

/// `value` with the keys of every object in byte order, whatever map serde_json was built with.
pub fn sorted(value: Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<_> = map.into_iter().collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            Value::Object(entries.into_iter().map(|(key, value)| (key, sorted(value))).collect())
        }
        Value::Array(items) => Value::Array(items.into_iter().map(sorted).collect()),
        value => value,
    }
}

/// The steps with each one after the steps whose layers it reads.
fn order(steps: &[Step]) -> Result<Vec<&Step>, String> {
    let (mut names, mut layers) = (HashMap::new(), HashMap::new());
    for step in steps {
        if ![step.name.as_str(), step.layer.name].iter().all(|name| name.split('/').all(crate::is_kebab)) {
            return Err(format!("step `{}`: a name is kebab-case segments joined by `/`", step.name));
        }
        if names.insert(step.name.as_str(), step).is_some() {
            return Err(format!("step `{}` is listed twice", step.name));
        }
        if let Run::Rust(function) = &step.run {
            if !function.name.contains('/') || !function.name.split('/').all(crate::is_kebab) {
                return Err(format!(
                    "step `{}`: the function `{}` is not `<crate>/<function>`",
                    step.name, function.name
                ));
            }
        }
        if let (Shape::Partitioned(partitions), None) = (step.layer.shape, partition(step)) {
            return Err(format!(
                "step `{}`: the last part of its name is no partition of `{}`: {}",
                step.name,
                step.layer.name,
                partitions.join(", ")
            ));
        }
        // The version of a layer applies to each of its steps.
        if *layers.entry(step.layer.name).or_insert(step.layer) != step.layer {
            return Err(format!("step `{}`: the layer `{}` has two declarations", step.name, step.layer.name));
        }
    }
    for step in steps {
        let relative = |path: &String| {
            !path.contains(['\\', '\r', '\n'])
                && path.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
        };
        if let Some(path) = step.outputs.iter().find(|path| !relative(path)) {
            return Err(format!("step `{}`: output `{path}` is not a normalized relative path", step.name));
        }
        if let Client::Paths(paths) = &step.client {
            if paths.is_empty() {
                return Err(format!("step `{}`: client paths is empty; use none", step.name));
            }
            if let Some(path) = paths.iter().find(|path| !step.outputs.contains(path)) {
                return Err(format!("step `{}`: client path `{path}` is not a declared output", step.name));
            }
        }
        if let Some(name) = step.reads().find(|name| !names.contains_key(name)) {
            return Err(format!("step `{}` reads the step `{name}`, which is not listed", step.name));
        }
        for input in &step.inputs {
            let Input::Step { name, files } = input else { continue };
            let declared = &names[name.as_str()].outputs;
            if let Some(file) = files.iter().find(|file| !declared.iter().any(|output| covers(output, file))) {
                return Err(format!("step `{}` reads {file}, which the step `{name}` does not declare", step.name));
            }
        }
        let both = |input: &Input| matches!(input, Input::Snapshot { params, files, .. } if !params.is_empty() && !files.is_empty());
        if step.inputs.iter().any(both) {
            return Err(format!(
                "step `{}`: a snapshot input selects its files by params or by name, not both",
                step.name
            ));
        }
    }
    let mut ordered = Vec::new();
    let mut placed = HashSet::new();
    while ordered.len() < steps.len() {
        let ready: Vec<&Step> = steps
            .iter()
            .filter(|step| !placed.contains(step.name.as_str()) && step.reads().all(|name| placed.contains(name)))
            .collect();
        if ready.is_empty() {
            return Err("the steps read each other's files in a cycle".into());
        }
        placed.extend(ready.iter().map(|step| step.name.as_str()));
        ordered.extend(ready);
    }
    Ok(ordered)
}

impl Step {
    /// The names of the steps whose files it reads.
    pub(crate) fn reads(&self) -> impl Iterator<Item = &str> {
        self.inputs.iter().filter_map(|input| match input {
            Input::Step { name, .. } => Some(name.as_str()),
            Input::Snapshot { .. } => None,
        })
    }
}

/// What the store has of a snapshot input.
enum Selection {
    /// The files that the input reads, each with its object.
    Present(Vec<FileRecord>),
    /// The names of the files that the store lacks. None when the store cannot name them: it has
    /// no record of the version, or no record of a fetch with the params.
    Lacks(Vec<String>),
}

fn selection(
    store: &Store,
    source: &str,
    version: &str,
    params: &[(String, String)],
    files: &[String],
) -> Result<Selection, String> {
    let names = match params {
        [] => files.to_vec(),
        params => match store.requested(source, version, params)? {
            // A fetch that gave no file: no names here must not select every file.
            Some(names) if names.is_empty() => return Ok(Selection::Present(Vec::new())),
            Some(names) => names,
            None => return Ok(Selection::Lacks(Vec::new())),
        },
    };
    let Some(snapshot) = store.snapshot(source, version)? else {
        return Ok(Selection::Lacks(names));
    };
    let (files, missing) = select(&snapshot, &names);
    let absent = files.iter().filter(|file| !store.has(&file.sha256)).map(|file| file.name.as_str());
    let lacks: BTreeSet<&str> = missing.into_iter().chain(absent).collect();
    if lacks.is_empty() {
        return Ok(Selection::Present(files.into_iter().cloned().collect()));
    }
    Ok(Selection::Lacks(lacks.into_iter().map(str::to_string).collect()))
}

/// The files of `snapshot` that `selected` names, or all of them when it names none, and the
/// selected names that the snapshot lacks.
fn select<'a>(snapshot: &'a Snapshot, selected: &'a [String]) -> (Vec<&'a FileRecord>, Vec<&'a str>) {
    chosen(&snapshot.files, |file| &file.name, selected)
}

/// The records of the selected snapshot files, including their download dates, when all are held.
pub fn snapshot_records(
    store: &Store,
    source: &str,
    version: &str,
    params: &[(String, String)],
    files: &[String],
) -> Result<Option<Vec<FileRecord>>, String> {
    Ok(match selection(store, source, version, params, files)? {
        Selection::Present(files) => Some(files),
        Selection::Lacks(_) => None,
    })
}

/// The object of each file that a snapshot input with these fields reads, by file name, or `None`
/// while the store lacks one. A product reads a file that its step list depends on this way.
pub fn snapshot_files(
    store: &Store,
    source: &str,
    version: &str,
    params: &[(String, String)],
    files: &[String],
) -> Result<Option<BTreeMap<String, PathBuf>>, String> {
    Ok(snapshot_records(store, source, version, params, files)?
        .map(|files| files.into_iter().map(|file| (file.name, store.object(&file.sha256))).collect()))
}

/// The files of a layer that `selected` names, or all of them when it names none, and the selected
/// paths that the layer lacks. A path that ends in `/` names every file below it, maybe none.
pub(crate) fn select_layer<'a>(files: &'a [LayerFile], selected: &'a [String]) -> (Vec<&'a LayerFile>, Vec<&'a str>) {
    chosen(files, |file| &file.path, selected)
}

/// The items whose name `selected` names, or all of them when it names none, and the selected
/// names that no item has. A name that ends in `/` names every item below it, and no item lacks
/// it. A record can have tens of thousands of files, so one pass looks the names up in sets.
fn chosen<'a, T>(
    items: &'a [T],
    name: impl Fn(&'a T) -> &'a String,
    selected: &'a [String],
) -> (Vec<&'a T>, Vec<&'a str>) {
    if selected.is_empty() {
        return (items.iter().collect(), Vec::new());
    }
    let folder = |name: &&str| name.ends_with('/');
    let folders: Vec<&str> = selected.iter().map(String::as_str).filter(folder).collect();
    let wanted: HashSet<&str> = selected.iter().map(String::as_str).filter(|name| !folder(name)).collect();
    let mut found = HashSet::new();
    let chosen = items
        .iter()
        .filter(|item| {
            let name = name(item).as_str();
            let hit = wanted.contains(name);
            if hit {
                found.insert(name);
            }
            hit || folders.iter().any(|folder| name.starts_with(folder))
        })
        .collect();
    let lacks = selected.iter().map(String::as_str).filter(|name| !folder(name) && !found.contains(name));
    (chosen, lacks.collect())
}

/// The digest of the files of a layer that `selected` names: what a step that reads them keys.
pub(crate) fn layer_digest(files: &[LayerFile], selected: &[String]) -> String {
    digest(select_layer(files, selected).0.into_iter().map(|file| (file.path.as_str(), file.sha256.as_str())))
}

/// Link each file of `files` (a path such as `layer/a.pbf`, and its object) into the new directory
/// `dir`, for a tool that reads a directory. `dir` must not be in the output of the step; the
/// directory beside it, `request.output.with_file_name("view")`, goes when the step ends.
pub fn view(files: &BTreeMap<String, PathBuf>, dir: &Path) -> Result<(), String> {
    fs::create_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for (name, object) in files {
        if name.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
            return Err(format!("{name} is not a relative path"));
        }
        let link = dir.join(name);
        fs::create_dir_all(link.parent().expect("a joined path has a parent"))
            .map_err(|e| format!("{}: {e}", link.display()))?;
        symlink(object, &link).map_err(|e| format!("{}: {e}", link.display()))?;
    }
    Ok(())
}

/// The functions of the Rust steps of this crate.
pub const FUNCTIONS: &[&Function] = &[&PASS];

/// A step whose files are the one file of its snapshot or selected step inputs, at the path of
/// the option `path`: files that other steps read, whatever gives their bytes.
pub static PASS: Function = Function { name: "obc-data/pass", run: pass };

fn pass(request: &Request) -> Result<(), String> {
    let path = request.options["path"].as_str().ok_or("option `path` is not a string")?;
    let files: Vec<&PathBuf> =
        request.snapshots.values().chain(request.layers.values()).flat_map(BTreeMap::values).collect();
    let [file] = files[..] else {
        return Err(format!("the step reads {} files, not one", files.len()));
    };
    let output = request.output.join(path);
    // The output is the same object as the input, so a link saves a copy.
    fs::hard_link(file, &output)
        .or_else(|_| fs::copy(file, &output).map(drop))
        .map_err(|e| format!("{}: {e}", output.display()))
}

#[cfg(unix)]
fn symlink(object: &Path, link: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(object, link)
}

#[cfg(not(unix))]
fn symlink(object: &Path, link: &Path) -> std::io::Result<()> {
    std::os::windows::fs::symlink_file(object, link)
}

/// The receipt of `step` before it runs, with its key, and its request. `layers` holds the
/// receipts of the steps whose files it reads.
fn prepare(store: &Store, step: &Step, layers: &HashMap<&str, Output>) -> Result<(Receipt, Request), String> {
    if !step.options.is_object() {
        return Err("the options are not a JSON object".into());
    }
    let mut request = Request {
        step: step.name.clone(),
        snapshots: BTreeMap::new(),
        layers: BTreeMap::new(),
        layer_files: BTreeMap::new(),
        options: step.options.clone(),
        output: PathBuf::new(),
        metrics: PathBuf::new(),
        memory_bytes: None,
    };
    let mut inputs = Vec::new();
    let mut bytes_in = 0;
    for input in &step.inputs {
        let (kind, name, selected, files): (_, _, _, Vec<(String, String, u64)>) = match input {
            Input::Snapshot { source, version, params, files: selected } => {
                let files = match selection(store, source, version, params, selected)? {
                    Selection::Present(files) => files,
                    Selection::Lacks(names) => return Err(lacks(store, source, version, names.first())),
                };
                let mut names: Vec<_> = files.iter().map(|file| file.name.clone()).collect();
                names.sort();
                let files = files.into_iter().map(|file| (file.name, file.sha256, file.size));
                (InputKind::Snapshot, source, names, files.collect())
            }
            Input::Step { name, files: selected } => {
                let (files, missing) = select_layer(&layers[name.as_str()].files, selected);
                if let Some(path) = missing.first() {
                    return Err(format!("step `{name}` has no file {path}"));
                }
                let files = files.into_iter().map(|file| (file.path.clone(), file.sha256.clone(), file.size));
                let mut selected = selected.clone();
                selected.sort();
                (InputKind::Step, name, selected, files.collect())
            }
        };
        let digest = digest(files.iter().map(|(name, sha256, _)| (name.as_str(), sha256.as_str())));
        let record = InputRecord { kind, name: name.clone(), digest, files: selected };
        if kind == InputKind::Step {
            let metadata = files
                .iter()
                .map(|(path, sha256, size)| LayerFile { path: path.clone(), sha256: sha256.clone(), size: *size })
                .collect();
            request.layer_files.insert(name.clone(), metadata);
        }
        let mut paths = BTreeMap::new();
        // A run takes the objects of a kept step from the target before the step runs.
        for (name, sha256, size) in files {
            if paths.insert(name.clone(), store.object(&sha256)).is_some() {
                return Err(format!("{} `{}` has two files named {name}", record.kind.label(), record.name));
            }
            bytes_in += size;
        }
        let map = match record.kind {
            InputKind::Snapshot => &mut request.snapshots,
            InputKind::Step => &mut request.layers,
        };
        if map.insert(record.name.clone(), paths).is_some() {
            return Err(format!("{} `{}` is an input twice", record.kind.label(), record.name));
        }
        inputs.push(record);
    }
    inputs.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
    if let Run::Command(argv) | Run::Python(argv) = &step.run {
        let outside = |arg: &&String| {
            Path::new(arg).is_absolute() || arg.contains("=/") || arg.split(['/', '=']).any(|part| part == "..")
        };
        if let Some(arg) = argv.iter().find(outside) {
            return Err(format!(
                "the argument {arg} names a path outside the repository, which differs between machines"
            ));
        }
    }
    let mut receipt = Receipt {
        layer: step.layer.name.into(),
        step: step.name.clone(),
        format: step.layer.format,
        revision: step.layer.revision,
        cache: step.layer.cache,
        key: String::new(),
        inputs,
        options: step.options.clone(),
        digest: String::new(),
        files: Vec::new(),
        built: String::new(),
        used: None,
        wall_ms: 0,
        cpu_ms: None,
        peak_rss_bytes: None,
        own_process: false,
        work_bytes: None,
        bytes_in,
        bytes_out: 0,
        metrics: BTreeMap::new(),
    };
    receipt.key = key(&receipt);
    Ok((receipt, request))
}

/// Why a snapshot input lacks the file `name`, or the whole snapshot without a name. A symbolic-link
/// object whose archive file is missing or changed names that file.
fn lacks(store: &Store, source: &str, version: &str, name: Option<&String>) -> String {
    let Some(name) = name else { return format!("the store has no snapshot {source}@{version}; fetch it first") };
    let snapshot = store.snapshot(source, version).ok().flatten();
    let file = snapshot.and_then(|snapshot| snapshot.files.into_iter().find(|file| &file.name == name));
    let unlinked = file.and_then(|file| crate::store::readable(&store.object(&file.sha256)).err());
    unlinked.unwrap_or_else(|| format!("snapshot {source}@{version} has no file {name}; fetch it first"))
}

/// The receipt of the layer with `key` when the store has it and all of its objects.
fn reusable(store: &Store, key: &str) -> Result<Option<Receipt>, String> {
    let stored = store.layer(key)?;
    Ok(stored.filter(|receipt| receipt.files.iter().all(|file| store.has(&file.sha256))))
}

/// Reuse the layer of the prepared key, or run the step and record its layer. With `again`, run
/// the step also when the store has the layer: its receipt replaces the stored one. Once `stop` is
/// set, the step gets SIGTERM and fails.
fn build_step(
    store: &Store,
    root: &Path,
    step: &Step,
    (mut receipt, mut request): (Receipt, Request),
    cache: bool,
    again: bool,
    stop: &AtomicBool,
) -> Result<Built, String> {
    let _lock = store.lock(&format!("layer-{}", receipt.key))?;
    if let Some(mut stored) = reusable(store, &receipt.key)?.filter(|_| !again) {
        stored.inputs = receipt.inputs.clone();
        return Ok(Built { receipt: stored, reused: true, kept: None });
    }
    let (folder, work) = (store.partial(&format!("layer-{}", receipt.key)), store.work(&receipt.key));
    request.output = folder.join("output");
    request.metrics = folder.join("metrics.json");
    remove_dir(&folder)?;
    remove_dir(&work)?;
    let result = execute(store, root, step, &request, (&work, cache), &mut receipt, stop);
    let removed = remove_dir(&folder).and(remove_dir(&work));
    result?;
    removed?;
    store.put_layer(&receipt)?;
    Ok(Built { receipt, reused: false, kept: None })
}

/// Run the step, move its files into the objects, and record them, its metrics and its cost.
fn execute(
    store: &Store,
    root: &Path,
    step: &Step,
    request: &Request,
    (work, cache): (&Path, bool),
    receipt: &mut Receipt,
    stop: &AtomicBool,
) -> Result<(), String> {
    fs::create_dir_all(&request.output).map_err(|e| format!("{}: {e}", request.output.display()))?;
    let usage = process::run(root, &step.run, request, work, cache, stop)?;
    receipt.files = collect(store, &request.output, &step.outputs)?;
    receipt.metrics = match fs::read_to_string(&request.metrics) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("the metrics are not a JSON object: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Err(e) => return Err(format!("{}: {e}", request.metrics.display())),
    };
    receipt.digest = digest(receipt.files.iter().map(|file| (file.path.as_str(), file.sha256.as_str())));
    receipt.bytes_out = receipt.files.iter().map(|file| file.size).sum();
    receipt.built = date::timestamp(date::now());
    receipt.wall_ms = usage.wall_ms;
    receipt.cpu_ms = usage.cpu_ms;
    receipt.peak_rss_bytes = usage.peak_rss_bytes;
    receipt.work_bytes = usage.work_bytes;
    receipt.own_process = true;
    Ok(())
}

impl InputKind {
    fn label(self) -> &'static str {
        match self {
            Self::Snapshot => "snapshot",
            Self::Step => "step",
        }
    }
}

/// Move the files of `output` into the objects. The step must write each declared output, and
/// nothing else.
fn collect(store: &Store, output: &Path, declared: &[String]) -> Result<Vec<LayerFile>, String> {
    let mut paths = Vec::new();
    walk(output, "", &mut paths)?;
    if let Some(missing) = declared
        .iter()
        .find(|declared| !output.join(declared).is_dir() && !paths.iter().any(|path| covers(declared, path)))
    {
        return Err(format!("it did not write its output {missing}"));
    }
    if let Some(extra) = paths.iter().find(|path| !declared.iter().any(|declared| covers(declared, path))) {
        return Err(format!("it wrote {extra}, which is not one of its outputs"));
    }
    let mut files = Vec::new();
    for path in paths {
        let file = output.join(&path);
        let (sha256, size) = hash_file(&file)?;
        store.insert(&file, &sha256)?;
        files.push(LayerFile { path, size, sha256 });
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// The paths of the files below `dir`, joined by `/` after `prefix`.
fn walk(dir: &Path, prefix: &str, paths: &mut Vec<String>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
        let name = entry.file_name().into_string().map_err(|name| format!("{name:?} is not UTF-8"))?;
        let path = format!("{prefix}{name}");
        let kind = entry.file_type().map_err(|e| format!("{path}: {e}"))?;
        if kind.is_dir() {
            walk(&entry.path(), &format!("{path}/"), paths)?;
        } else if kind.is_file() {
            paths.push(path);
        } else {
            return Err(format!("it wrote {path}, which is not a file or a directory"));
        }
    }
    Ok(())
}

fn remove_dir(dir: &Path) -> Result<(), String> {
    match fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", dir.display())),
        _ => Ok(()),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::store::tests::Scratch;
    use crate::store::write_atomic;
    use serde_json::json;
    #[cfg(target_os = "linux")]
    use std::io::Write;
    use std::process::Command;

    pub(crate) const JOIN: &str = "import json, os, sys
request = json.load(sys.stdin)
upper = open(request['layers']['test/upper']['upper.txt']).read()
tail = open(request['snapshots']['tail']['tail.txt']).read()
open(os.path.join(request['output'], 'joined.txt'), 'w').write(upper + tail)
json.dump({'characters': len(upper + tail)}, open(request['metrics'], 'w'))
";

    /// The reader of the test layers.
    pub(crate) static TESTS: super::Reader = super::Reader { name: "tests", on_new_format: "The tests read it." };
    /// The layer of the test steps.
    pub(crate) static TEST: Layer =
        Layer { name: "test", shape: Shape::Whole, format: 1, revision: 1, readers: &[&TESTS], cache: false };
    /// The layer that [`revise`] gives a step.
    pub(crate) static REVISED: Layer =
        Layer { name: "revised", shape: Shape::Whole, format: 1, revision: 1, readers: &[&TESTS], cache: false };

    /// The layer of `test/upper` in [`layered`].
    pub(crate) static UPPER: Layer =
        Layer { name: "upper", shape: Shape::Whole, format: 1, revision: 1, readers: &[&TESTS], cache: false };

    /// The test pipeline, with `test/upper` in its own layer.
    pub(crate) fn layered() -> Vec<Step> {
        let mut steps = pipeline();
        steps[2].layer = &UPPER;
        steps
    }

    /// Give the step that the file `revised` of `root` names the layer [`REVISED`]: a test product
    /// changes the key of a step this way.
    pub(crate) fn revise(root: &Path, steps: &mut [Step]) {
        if let Ok(name) = fs::read_to_string(root.join("revised")) {
            steps.iter_mut().find(|step| step.name == name.trim()).expect("a listed step").layer = &REVISED;
        }
    }

    pub(crate) struct Fixture {
        pub(crate) scratch: Scratch,
        pub(crate) store: Store,
    }

    impl Fixture {
        pub(crate) fn root(&self) -> PathBuf {
            self.scratch.0.join("repository")
        }

        pub(crate) fn with_sources(&self, sources: &[crate::sources::Source]) {
            let mut registry = sources.to_vec();
            for source in &mut registry {
                // Registry URLs stay HTTPS; requests use the existing loopback transport seam.
                if let Some(url) = &mut source.fetch.url {
                    *url = url.replacen("http://", "https://", 1);
                }
            }
            write(
                &self.root().join("data/sources.toml"),
                &toml::to_string(&std::collections::BTreeMap::from([("source", registry)])).unwrap(),
            );
        }

        pub(crate) fn plan(&self, steps: &[Step]) -> Result<plan::Plan, String> {
            plan::plan(&self.store, steps)
        }

        /// Plan `steps`, and run the plan.
        pub(crate) fn build(&self, steps: &[Step]) -> Result<Vec<Built>, String> {
            self.run(steps, &self.plan(steps)?, runs::Limits::machine())
        }

        pub(crate) fn run(
            &self,
            steps: &[Step],
            plan: &plan::Plan,
            limits: runs::Limits,
        ) -> Result<Vec<Built>, String> {
            self.run_with(steps, plan, &plan::Kept::new(), limits)
        }

        /// Run `plan` of an update that keeps `kept`.
        pub(crate) fn run_kept(
            &self,
            steps: &[Step],
            plan: &plan::Plan,
            kept: &plan::Kept,
        ) -> Result<Vec<Built>, String> {
            self.run_with(steps, plan, kept, runs::Limits::machine())
        }

        fn run_with(
            &self,
            steps: &[Step],
            plan: &plan::Plan,
            kept: &plan::Kept,
            limits: runs::Limits,
        ) -> Result<Vec<Built>, String> {
            let mut run = runs::Run::create(&self.store, ["build", "test"])?;
            let (root, http) = (self.root(), crate::fetch::http::Http::new());
            let served = BTreeMap::new();
            let context = runs::Context {
                store: &self.store,
                root: &root,
                sources: &[],
                http: &http,
                kept,
                served: &served,
                limits,
            };
            let built = run.build(&context, steps, plan);
            run.finish(built.as_ref().err().map(|e| runs::RunError::new(runs::RUN_FAILED, e, "")))?;
            built
        }

        /// Add a file to the record of `source@1`.
        pub(crate) fn fetched(&self, source: &str, name: &str, bytes: &[u8]) {
            self.fetched_version(source, "1", name, bytes);
        }

        pub(crate) fn fetched_version(&self, source: &str, version: &str, name: &str, bytes: &[u8]) {
            let file = self.store.partial(name);
            write_atomic(&file, bytes).unwrap();
            let sha256 = sha256_hex(bytes);
            self.store.insert(&file, &sha256).unwrap();
            let url = format!("https://example.org/{name}");
            let retrieved = "2026-10-05T00:00:00Z".into();
            let mut snapshot = self.store.snapshot(source, version).unwrap().unwrap_or_else(|| Snapshot {
                source: source.into(),
                version: version.into(),
                files: Vec::new(),
            });
            snapshot.files.push(FileRecord {
                name: name.into(),
                url,
                size: bytes.len() as u64,
                sha256,
                retrieved,
                archive: None,
            });
            self.store.put_snapshot(&snapshot).unwrap();
        }
    }

    /// The Python that the repository pins. A fixture project asks for the same one, which CI
    /// installs as the system Python.
    pub(crate) const PYTHON: &str = include_str!("../../../.python-version");

    pub(crate) fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// A store with the snapshots `head@1` and `tail@1`, and a git checkout with `join.py`.
    pub(crate) fn fixture(name: &str) -> Fixture {
        let scratch = Scratch::new(name);
        let store = Store::at(scratch.0.join("store"));
        let fixture = Fixture { scratch, store };
        fixture.fetched("head", "head.txt", b"head\n");
        fixture.fetched("tail", "tail.txt", b"tail\n");
        write(&fixture.root().join("join.py"), JOIN);
        assert!(Command::new("git").args(["init", "-q"]).current_dir(fixture.root()).status().unwrap().success());
        fixture
    }

    /// The child process of a Rust step of a test runs it here.
    #[test]
    fn obc_data_step() {
        let mut functions = vec![&UPPERCASE, &COUNT, &NAMED, &SEA, &SPLIT, &ONE, &NOTHING, &EXTRA, &LINK, &OPTIONS];
        functions.extend([&runs::tests::STOPPED, &runs::tests::FIRST_FILE, &plan::tests::LOWER]);
        functions.extend([&changes::tests::PART, &changes::tests::LOUDER]);
        functions.extend(crate::cli::tests::FUNCTIONS);
        #[cfg(target_os = "linux")]
        functions.push(&SHARED);
        child(&functions);
    }

    pub(crate) static UPPERCASE: Function = Function { name: "test/upper", run: upper };

    fn upper(request: &Request) -> Result<(), String> {
        let text = fs::read_to_string(&request.snapshots["head"]["head.txt"]).map_err(|e| e.to_string())?;
        fs::write(request.output.join("upper.txt"), text.to_uppercase()).map_err(|e| e.to_string())
    }

    static COUNT: Function = Function { name: "test/count", run: count };

    fn count(request: &Request) -> Result<(), String> {
        let text = fs::read_to_string(&request.layers["test/join"]["joined.txt"]).map_err(|e| e.to_string())?;
        fs::create_dir(request.output.join("count")).map_err(|e| e.to_string())?;
        fs::write(request.output.join("count/lines.txt"), text.lines().count().to_string()).map_err(|e| e.to_string())
    }

    /// Writes the name of its step to `out.txt`.
    pub(crate) static NAMED: Function = Function { name: "test/named", run: named };

    fn named(request: &Request) -> Result<(), String> {
        fs::write(request.output.join("out.txt"), &request.step).map_err(|e| e.to_string())
    }

    pub(crate) fn step(name: &str, inputs: Vec<Input>, output: &str, run: Run) -> Step {
        Step {
            layer: &TEST,
            name: name.into(),
            inputs,
            options: json!({}),
            outputs: vec![output.into()],
            run,
            client: Client::All,
        }
    }

    pub(crate) fn snapshot(source: &str, version: &str, files: &[&str]) -> Input {
        Input::Snapshot {
            source: source.into(),
            version: version.into(),
            params: Vec::new(),
            files: files.iter().map(|file| file.to_string()).collect(),
        }
    }

    /// Two fetched sources and three steps, the second a Python command. The last step is listed
    /// first: the engine orders them. `test/upper` selects `head.txt`; `test/join` reads every file
    /// of `tail@1`.
    pub(crate) fn pipeline() -> Vec<Step> {
        let python = Run::Command(vec!["python3".into(), "join.py".into()]);
        vec![
            step("test/count", vec![Input::step("test/join")], "count", Run::Rust(&COUNT)),
            step("test/join", vec![Input::step("test/upper"), snapshot("tail", "1", &[])], "joined.txt", python),
            step("test/upper", vec![snapshot("head", "1", &["head.txt"])], "upper.txt", Run::Rust(&UPPERCASE)),
        ]
    }

    pub(crate) fn summary(built: &[Built]) -> Vec<(&str, bool)> {
        built.iter().map(|built| (built.receipt.step.as_str(), built.reused)).collect()
    }

    #[test]
    fn a_pipeline_builds_then_reuses_and_records_receipts() {
        let fixture = fixture("engine-pipeline");
        let first = fixture.build(&pipeline()).unwrap();
        assert_eq!(summary(&first), [("test/upper", false), ("test/join", false), ("test/count", false)]);

        let join = &first[1].receipt;
        let joined = LayerFile { path: "joined.txt".into(), size: 10, sha256: sha256_hex(b"HEAD\ntail\n") };
        assert_eq!(join.files, [joined]);
        assert_eq!(join.digest, digest([("joined.txt", join.files[0].sha256.as_str())]));
        assert_eq!((join.bytes_in, join.bytes_out), (10, 10));
        assert_eq!(join.metrics["characters"], 10);
        assert_eq!(join.key, key(join));
        assert_eq!(fixture.store.layer(&join.key).unwrap().as_ref(), Some(join));
        assert!(fs::metadata(fixture.store.object(&join.files[0].sha256)).unwrap().permissions().readonly());
        if cfg!(unix) {
            assert!(join.cpu_ms.is_some(), "{join:?}");
        }
        assert_eq!(first[2].receipt.files[0].path, "count/lines.txt");

        assert_eq!(fixture.plan(&pipeline()).unwrap().builds().count(), 0, "the store has every layer");
    }

    static SEA: Function = Function { name: "test/sea", run: sea };

    fn sea(request: &Request) -> Result<(), String> {
        fs::create_dir(request.output.join("terrain")).map_err(|e| e.to_string())?;
        write_atomic(&request.output.join("metadata/empty.json"), b"[\"13/10000/10000\"]")
    }

    /// Writes its options as JSON to `out.txt`.
    static OPTIONS: Function = Function { name: "test/options", run: options };

    fn options(request: &Request) -> Result<(), String> {
        fs::write(request.output.join("out.txt"), request.options.to_string()).map_err(|e| e.to_string())
    }

    #[test]
    fn a_rust_step_gets_the_floats_of_its_options_exactly() {
        let fixture = fixture("engine-floats");
        // Coordinates with 17 significant digits, as a step list computes them.
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        let floats: Vec<f64> = (0..10_000)
            .map(|_| {
                state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                (state >> 11) as f64 / (1u64 << 53) as f64 * 360.0 - 180.0
            })
            .collect();
        let options = json!({ "bounds": floats });
        let expected = options.to_string();
        let step =
            Step { options: options.clone(), ..step("test/options", Vec::new(), "out.txt", Run::Rust(&OPTIONS)) };
        let built = fixture.build(&[step]).unwrap();
        let written = fs::read_to_string(fixture.store.object(&built[0].receipt.files[0].sha256)).unwrap();
        assert!(written == expected, "a float changed in the child process");
    }

    /// Four workers that each write 100 MiB. It writes `ready` when all of them hold it, and holds
    /// it until it is killed.
    #[cfg(target_os = "linux")]
    const POOL: &str = "import signal, subprocess, sys\n\
                        hold = \"import signal; held = b'x' * (100 << 20); print(flush=True); signal.pause()\"\n\
                        workers = [subprocess.Popen([sys.executable, '-c', hold], stdout=subprocess.PIPE) \
                        for _ in range(4)]\n\
                        [worker.stdout.readline() for worker in workers]\n\
                        print('ready', flush=True)\n\
                        signal.pause()\n";

    /// Holds 200 MiB beside a process that shares its memory, as a child between `vfork` and `exec`
    /// does, writes `ready`, and holds it until it is killed.
    #[cfg(target_os = "linux")]
    static SHARED: Function = Function { name: "test/shared", run: shared };

    #[cfg(target_os = "linux")]
    fn shared(_: &Request) -> Result<(), String> {
        extern "C" fn pause(_: *mut libc::c_void) -> libc::c_int {
            // SAFETY: pause only waits.
            unsafe { libc::pause() };
            0
        }
        let held = std::hint::black_box(vec![1u8; 200 << 20]);
        let mut stack = vec![0u128; 4096];
        // SAFETY: the child runs `pause` on a stack of its own, which outlives it: the step waits
        // for the child.
        let child = unsafe {
            let top = stack.as_mut_ptr().add(stack.len()).cast();
            libc::clone(pause, top, libc::CLONE_VM | libc::SIGCHLD, std::ptr::null_mut())
        };
        if child < 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        // Not `println!`, which a test binary captures.
        std::io::stdout().write_all(b"ready\n").map_err(|e| e.to_string())?;
        // SAFETY: waitpid waits for the child.
        unsafe { libc::waitpid(child, std::ptr::null_mut(), 0) };
        std::hint::black_box(&held);
        Ok(())
    }

    /// The [`process::anonymous`] memory of `command`, run in a process group of its own with
    /// `input`, once it writes a line that ends in `ready`. Then the group is killed.
    #[cfg(target_os = "linux")]
    fn held(mut command: Command, input: &[u8]) -> Option<u64> {
        use std::io::{BufRead, BufReader};
        use std::os::unix::process::CommandExt;
        use std::process::Stdio;
        let mut child = command.process_group(0).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        // A test harness on one thread writes `test obc_data_step ... ` before it, on the same line.
        let lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let ready = lines.map_while(Result::ok).any(|line| line.ends_with("ready"));
        let memory = process::anonymous(child.id()).filter(|_| ready);
        // SAFETY: kill sends a signal to the group of the child, which is not reaped yet.
        unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL) };
        child.wait().unwrap();
        assert!(ready, "it ended before it wrote `ready`");
        memory
    }

    /// A sample that comes while the processes hold their memory, not after a time.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_memory_of_a_step_is_that_of_all_its_processes_with_a_shared_memory_once() {
        let mut pool = Command::new("python3");
        pool.args(["-c", POOL]);
        let pool = held(pool, b"").unwrap();
        assert!(pool >= 400 << 20, "{pool}");
        let scratch = Scratch::new("engine-shared");
        let request = Request {
            step: "test/shared".into(),
            snapshots: BTreeMap::new(),
            layers: BTreeMap::new(),
            layer_files: BTreeMap::new(),
            options: json!({}),
            output: scratch.0.join("output"),
            metrics: scratch.0.join("metrics.json"),
            memory_bytes: None,
        };
        let mut shared = Command::new("/proc/self/exe");
        shared.args([process::CHILD, SHARED.name]);
        let shared = held(shared, &serde_json::to_vec(&request).unwrap()).unwrap();
        assert!((200 << 20..300 << 20).contains(&shared), "a memory that two processes share counts once: {shared}");
    }

    /// Leaves a file of 64 MiB with two names in its temporary folder, and writes that folder.
    const SPOOL: &str = "import json, os, sys, tempfile\nrequest = json.load(sys.stdin)\n\
                         handle, path = tempfile.mkstemp()\n\
                         with os.fdopen(handle, 'wb') as spool:\n    \
                         [spool.write(os.urandom(1 << 20)) for _ in range(64)]\n\
                         os.link(path, path + '.link')\n\
                         open(os.path.join(request['output'], 'temp.txt'), 'w').write(os.path.dirname(path))\n";

    #[test]
    fn a_program_writes_its_temporary_files_in_the_work_folder_and_the_receipt_has_their_size() {
        let fixture = fixture("engine-temporary");
        write(&fixture.root().join("spool.py"), SPOOL);
        let spool = step("test/spool", Vec::new(), "temp.txt", Run::Command(vec!["python3".into(), "spool.py".into()]));
        let receipt = &fixture.build(&[spool]).unwrap()[0].receipt;
        let used = fs::read_to_string(fixture.store.object(&receipt.files[0].sha256)).unwrap();
        assert_eq!(Path::new(&used), fixture.store.work(&receipt.key));
        assert!(!Path::new(&used).exists(), "the engine removes it when the step ends");
        if cfg!(unix) {
            let bytes = receipt.work_bytes.unwrap();
            assert!((64 << 20..65 << 20).contains(&bytes), "a file with two names counts once: {bytes}");
        }
    }

    #[test]
    fn an_empty_client_directory_retains_metadata_and_missing_outputs_still_fail() {
        let fixture = fixture("engine-empty-client");
        let sea = || Step {
            outputs: vec!["terrain".into(), "metadata".into()],
            client: Client::Paths(vec!["terrain".into()]),
            ..step("test/sea", Vec::new(), "", Run::Rust(&SEA))
        };
        let built = fixture.build(&[sea()]).unwrap();
        assert_eq!(
            built[0].receipt.files.iter().map(|file| file.path.as_str()).collect::<Vec<_>>(),
            ["metadata/empty.json"]
        );
        let missing =
            Step { name: "test/missing".into(), outputs: vec!["absent".into()], client: Client::All, ..sea() };
        assert!(fixture.build(&[missing]).unwrap_err().contains("did not write its output absent"));
        let outputs = plan::outputs(&fixture.store, &[sea()], &plan::Kept::new()).unwrap().unwrap();
        assert_eq!(outputs[0].client_files().count(), 0);
        assert_eq!(outputs[0].files.len(), 1);
    }

    #[test]
    fn recipe_orders_inputs_by_their_canonical_json() {
        let inputs = vec![Input::step("a"), Input::Step { name: "z".into(), files: vec!["index.json".into()] }];
        let grid = step("test/grid", inputs, "out.txt", Run::Rust(&NAMED));
        let canonical = concat!(
            r#"{"client":"all","format":1,"inputs":["#,
            r#"{"files":["index.json"],"kind":"step","name":"z"},{"files":[],"kind":"step","name":"a"}],"#,
            r#""layer":"test","options":{},"revision":1,"step":"test/grid"}"#,
        );
        assert_eq!(recipe(&grid), sha256_hex(canonical.as_bytes()));
    }

    #[test]
    fn the_version_of_its_layer_keys_a_step_and_its_code_does_not() {
        static JOINED: Layer =
            Layer { name: "joined", shape: Shape::Whole, format: 1, revision: 1, readers: &[], cache: false };
        static REVISION: Layer = Layer { revision: 2, ..JOINED };
        let fixture = fixture("engine-version");
        let mut steps = pipeline();
        steps[1].layer = &JOINED;
        let first = fixture.build(&steps).unwrap();

        write(&fixture.root().join("join.py"), &JOIN.replace("upper + tail", "tail + upper"));
        assert_eq!(fixture.plan(&steps).unwrap().builds().count(), 0, "other code with the same version");

        write(&fixture.root().join("join.py"), JOIN);
        steps[1].layer = &REVISION;
        let second = fixture.build(&steps).unwrap();
        assert_eq!(summary(&second), [("test/join", false), ("test/count", true)], "the same bytes stop there");
        assert_ne!(second[0].receipt.key, first[1].receipt.key);
        assert_eq!(second[1].receipt, first[2].receipt);
    }

    #[test]
    fn a_leaf_is_the_last_part_of_a_step_name_of_the_form_i_j() {
        assert_eq!(leaf("device/map/0037-0033"), Some("0037-0033"));
        assert_eq!(leaf("device/landmark-content"), None);
        assert_eq!(leaf("device/landmark-content/europe-alps"), None);
    }

    #[test]
    fn a_snapshot_input_keys_only_the_files_it_selects() {
        let fixture = fixture("engine-select");
        let built = fixture.build(&pipeline()).unwrap();
        let mut old = built[0].receipt.clone();
        let resolved = old.inputs[0].files.clone();
        assert!(!resolved.is_empty());
        old.inputs[0].files.clear();
        fixture.store.put_layer(&old).unwrap();
        let outputs = plan::outputs(&fixture.store, &pipeline(), &plan::Kept::new()).unwrap().unwrap();
        let restored = outputs.iter().find(|output| output.key == old.key).unwrap();
        assert_eq!(
            restored.inputs[0].files, resolved,
            "a freshly resolved digest-matching selection repairs provenance without rebuilding bytes"
        );

        fixture.fetched("head", "other.txt", b"other\n");
        assert_eq!(fixture.plan(&pipeline()).unwrap().builds().count(), 0);

        fixture.fetched("tail", "other.txt", b"other\n");
        let built = fixture.build(&pipeline()).unwrap();
        assert_eq!(summary(&built), [("test/join", false), ("test/count", true)]);

        let mut steps = pipeline();
        steps[2].inputs = vec![snapshot("head", "1", &["x"])];
        let fetches = &fixture.plan(&steps).unwrap().fetches();
        assert_eq!(fetches[0].files, ["x"], "a missing file is a fetch");
        let err = fixture.build(&steps).err().unwrap();
        assert_eq!(err, "fetch head@1: no source `head` in data/sources.toml");
    }

    static SPLIT: Function = Function { name: "test/split", run: split };

    fn split(request: &Request) -> Result<(), String> {
        fs::create_dir(request.output.join("leaves")).map_err(|e| e.to_string())?;
        for (name, object) in &request.snapshots["head"] {
            fs::copy(object, request.output.join("leaves").join(name)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    static ONE: Function = Function { name: "test/one", run: one };

    fn one(request: &Request) -> Result<(), String> {
        assert_eq!(request.layer_files.keys().collect::<Vec<_>>(), request.layers.keys().collect::<Vec<_>>());
        let files = &request.layer_files["test/leaves"];
        assert_eq!(
            files.iter().map(|file| &file.path).collect::<Vec<_>>(),
            request.layers["test/leaves"].keys().collect::<Vec<_>>()
        );
        assert_eq!((files[0].sha256.as_str(), files[0].size), (sha256_hex(b"head\n").as_str(), 5));
        let [object] = request.layers["test/leaves"].values().collect::<Vec<_>>()[..] else {
            return Err("the step reads more than one file".into());
        };
        fs::copy(object, request.output.join("one.txt")).map(drop).map_err(|e| e.to_string())
    }

    #[test]
    fn a_layer_input_keys_and_passes_only_the_files_it_selects() {
        let steps = |file: &str| {
            vec![
                step("test/leaves", vec![snapshot("head", "1", &[])], "leaves", Run::Rust(&SPLIT)),
                step(
                    "test/one",
                    vec![Input::Step { name: "test/leaves".into(), files: vec![file.into()] }],
                    "one.txt",
                    Run::Rust(&ONE),
                ),
            ]
        };
        let fixture = fixture("engine-layer-files");
        fixture.build(&steps("leaves/head.txt")).unwrap();
        fixture.fetched("head", "other.txt", b"other\n");
        let built = fixture.build(&steps("leaves/head.txt")).unwrap();
        assert_eq!(summary(&built), [("test/leaves", false), ("test/one", true)]);

        let err = fixture.build(&steps("leaves/x.txt")).err().unwrap();
        assert!(err.contains("step `test/leaves` has no file leaves/x.txt"), "{err}");
        let err = fixture.build(&steps("x.txt")).err().unwrap();
        assert!(err.contains("step `test/one` reads x.txt, which the step `test/leaves` does not declare"), "{err}");
    }

    #[test]
    fn a_selected_folder_names_every_file_below_it_and_lacks_none() {
        let file = |path: &str| LayerFile { path: path.into(), size: 1, sha256: String::new() };
        let files = [file("metadata/credits.json"), file("terrain/0600/0526.obcd"), file("terrain.txt")];
        let select = |selected: &[&str]| {
            let selected: Vec<String> = selected.iter().map(|path| path.to_string()).collect();
            let (chosen, lacks) = select_layer(&files, &selected);
            let chosen: Vec<String> = chosen.iter().map(|file| file.path.clone()).collect();
            (chosen, lacks.iter().map(|path| path.to_string()).collect::<Vec<_>>())
        };
        assert_eq!(select(&["terrain/"]), (vec!["terrain/0600/0526.obcd".to_string()], vec![]));
        assert_eq!(select(&["cells/", "terrain.txt", "x"]), (vec!["terrain.txt".to_string()], vec!["x".to_string()]));
    }

    static NOTHING: Function = Function { name: "test/nothing", run: |_| Ok(()) };

    static EXTRA: Function = Function { name: "test/extra", run: extra };

    fn extra(request: &Request) -> Result<(), String> {
        upper(request)?;
        fs::write(request.output.join("extra.txt"), "").map_err(|e| e.to_string())
    }

    static LINK: Function = Function { name: "test/link", run: link };

    fn link(request: &Request) -> Result<(), String> {
        symlink(Path::new("/etc/hostname"), &request.output.join("upper.txt")).map_err(|e| e.to_string())
    }

    #[test]
    fn a_step_that_breaks_its_contract_fails_and_leaves_no_receipt_and_no_work() {
        let fixture = fixture("engine-contract");
        let head = || vec![snapshot("head", "1", &[])];
        let cases = [
            (Run::Rust(&NOTHING), "did not write its output upper.txt"),
            (Run::Rust(&EXTRA), "wrote extra.txt, which is not one of its outputs"),
            (Run::Rust(&LINK), "wrote upper.txt, which is not a file or a directory"),
            (Run::Rust(&Function { name: "upper", run: upper }), "the function `upper` is not `<crate>/<function>`"),
            (Run::Command(vec!["/usr/bin/true".into()]), "argument /usr/bin/true names a path"),
            (Run::Command(vec!["x".into(), "--in=/tmp".into()]), "argument --in=/tmp names a path"),
            (Run::Python(vec!["x".into(), "a/../../b".into()]), "argument a/../../b names a path"),
        ];
        for (run, expected) in cases {
            let err = fixture.build(&[step("test/bad", head(), "upper.txt", run)]).err().unwrap();
            assert!(err.contains(expected), "{err}");
        }
        assert!(!fixture.store.root().join("layers").exists());
        let work = fs::read_dir(fixture.store.root().join("partial")).unwrap();
        let work: Vec<_> = work.map(|entry| entry.unwrap().file_name()).collect();
        assert!(work.iter().all(|name| !name.to_string_lossy().starts_with("layer-")), "{work:?}");
    }

    #[test]
    fn a_step_reads_a_symbolic_link_object_through_its_archive_file_until_the_file_changes() {
        let fixture = fixture("engine-linked");
        let archived = fixture.scratch.0.join("archive/head.txt");
        write(&archived, "head\n");
        let object = fixture.store.object(&sha256_hex(b"head\n"));
        fs::remove_file(&object).unwrap();
        crate::store::symlink_archived(&archived, &fs::metadata(&archived).unwrap(), &object).unwrap();
        let upper = |name: &str| step(name, vec![snapshot("head", "1", &[])], "upper.txt", Run::Rust(&UPPERCASE));
        let built = fixture.build(&[upper("test/first")]).unwrap();
        assert_eq!(fs::read(fixture.store.object(&built[0].receipt.files[0].sha256)).unwrap(), b"HEAD\n");

        // Other bytes of the same size, after the plan.
        let plan = fixture.plan(&[upper("test/second")]).unwrap();
        write(&archived, "tail\n");
        fs::File::options().write(true).open(&archived).unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
        let err = fixture.run(&[upper("test/second")], &plan, runs::Limits::machine()).unwrap_err();
        let file = archived.display();
        assert!(err.contains(&format!("the archive file {file} of OBC_DATA_ARCHIVE")), "{err}");
        assert!(err.contains("has another modification time"), "{err}");
    }

    #[test]
    fn a_view_links_each_file_to_its_object() {
        let scratch = Scratch::new("engine-view");
        let object = scratch.0.join("object");
        write(&object, "tile");
        let files = BTreeMap::from([("tiles/a.pbf".to_string(), object.clone())]);
        view(&files, &scratch.0.join("view")).unwrap();
        assert_eq!(fs::read_link(scratch.0.join("view/tiles/a.pbf")).unwrap(), object);
        let outside = BTreeMap::from([("../a.pbf".to_string(), object)]);
        assert_eq!(view(&outside, &scratch.0.join("other")).unwrap_err(), "../a.pbf is not a relative path");
    }
}
