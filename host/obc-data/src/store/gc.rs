//! The collection of `obc data clean`: delete the objects and the snapshot records that no release
//! of a target or fixture reaches. Receipts stay: they are history.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::Serialize;

use super::{read_record, read_records, sorted, Snapshot, Store};
use crate::engine::{self, InputKind};
use crate::release::Files;

/// What the releases of the targets and the repository keep.
#[derive(Debug, Default, Clone)]
pub struct Roots {
    /// `(source, version)` that an output of a release read, with the targets.
    pub served: BTreeMap<(String, String), Vec<String>>,
    /// Each SHA-256 that an output of a release or a fixture names, with which of them.
    pub sha256s: BTreeMap<String, &'static str>,
    /// The SHA-256 of each file of a release output that no client reads, by the key of the
    /// output. They are roots unless the layer is a cache layer: a release does not keep the work
    /// layers that made it.
    pub unread: BTreeMap<String, Vec<String>>,
    /// `(source, version)` that `obc data source refresh` took: the next update reads it.
    pub refreshed: BTreeSet<(String, String)>,
    /// The SHA-256 of each file that the archive lists; `None` keeps every unpacked copy.
    pub archived: Option<HashSet<String>>,
}

impl Roots {
    /// The SHA-256 values in the fixture catalog and the fixture build records.
    pub fn from_repo(root: &Path) -> Result<Self, String> {
        let mut roots = Roots::default();
        let fixtures = files(&root.join("fixtures/sources"), &["json", "toml"])?;
        let mut named = vec![(root.join("fixtures/catalog.toml"), "fixture")];
        named.extend(fixtures.into_iter().map(|path| (path, "fixture")));
        for (path, why) in named {
            match fs::read_to_string(&path) {
                Ok(text) => roots.name(sha256s(&text), why),
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(format!("{}: {e}", path.display())),
            }
        }
        Ok(roots)
    }

    /// Add the lists of a release of `target`, and the files and the snapshots of each output.
    pub fn add_release(&mut self, target: &str, files: &Files) {
        self.name(files.lists.iter().map(|list| list.sha256.clone()), "release");
        for output in &files.outputs {
            self.name(output.client_files().map(|file| file.sha256.clone()), "release");
            let unread = output.files.iter().filter(|file| !output.client.includes(&file.path));
            self.unread.entry(output.key.clone()).or_default().extend(unread.map(|file| file.sha256.clone()));
            for (source, read) in &output.snapshots {
                let targets = self.served.entry((source.clone(), read.version.clone())).or_default();
                if !targets.iter().any(|known| known == target) {
                    targets.push(target.into());
                }
            }
        }
    }

    /// Record `why` for each SHA-256 that no other root named first.
    fn name(&mut self, sha256s: impl Iterator<Item = String>, why: &'static str) {
        sha256s.for_each(|sha256| {
            self.sha256s.entry(sha256).or_insert(why);
        });
    }
}

/// What `clean` deletes from the store, or deleted, and what stays.
#[derive(Debug, Default, Clone, Serialize, JsonSchema)]
#[schemars(rename = "GcPlan")]
pub struct Plan {
    /// What stays, and why.
    pub kept: Vec<Kept>,
    /// `source@version` of each snapshot record that nothing reaches.
    pub snapshots: Vec<String>,
    /// SHA-256 and size of each object that nothing reaches.
    pub objects: Vec<(String, u64)>,
    /// The size of `objects` and `unpacked`.
    pub remove_bytes: u64,
    /// The objects that stay.
    pub keep_objects: u64,
    /// The unpacked copies that stay.
    pub keep_copies: u64,
    /// The size of the objects and the unpacked copies that stay.
    pub keep_bytes: u64,
    /// The size on disk of `partial/` and of the `layer-*` folders of the work folder: unfinished
    /// downloads and the work of steps that stopped. A collection removes them.
    pub partial_bytes: u64,
    /// The SHA-256 and size of each unpacked copy of an archive file that the archive no longer lists.
    pub unpacked: Vec<(String, u64)>,
}

/// A snapshot record, the layers of one step, or the objects that one kind of root names and no
/// kept record or layer has.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Kept {
    /// `source@version`, a step, or `N objects`.
    pub entry: String,
    /// The size of its files.
    pub bytes: u64,
    /// `served by TARGET, …`, `newest of the source`, `newest of a request`, `refreshed`, `inputs
    /// kept`, `release`, `fixture`, `in the archive` or `archive not read`.
    pub because: Vec<String>,
}

/// What a collection deletes. A snapshot record is reached when an output of a release read it, or
/// when it is the newest record of its source or of a request. An object is reached when an output
/// of a release or a fixture names it, or a reached record or layer has it. A layer is reached when each input
/// is: a snapshot input whose digest is of the files that it names of a reached record of its
/// source, and a step input whose digest is of the files that it selects (all when it names
/// none) of a reached layer of its step. A layer of a cache layer is reached only when it is also
/// the newest of its step and options, by the last run that used it.
pub fn plan(store: &Store, roots: &Roots) -> Result<Plan, String> {
    let mut named = roots.sha256s.clone();
    // The objects of the kept records and layers.
    let mut reached = HashSet::new();
    let mut kept_snapshots = HashMap::<&str, Vec<&Snapshot>>::new();
    let mut plan = Plan::default();
    let mut snapshots = Vec::new();
    for (source, version) in records(store)? {
        snapshots.extend(store.snapshot(&source, &version)?);
    }
    // The newest record of a source is what a plan without a version reads, and what a source whose
    // upstream serves only its newest file cannot give again.
    let retrieved = |snapshot: &Snapshot| snapshot.files.iter().map(|file| file.retrieved.clone()).max();
    let mut newest: HashMap<&str, Option<String>> = HashMap::new();
    for snapshot in &snapshots {
        let entry = newest.entry(&snapshot.source).or_default();
        *entry = (*entry).clone().max(retrieved(snapshot));
    }
    // The same for each request: a fetch of one Geofabrik area on an older day is the newest
    // file of that area.
    let mut kept: HashSet<(String, String)> = HashSet::new();
    for source in names(&store.root().join("requests"), "")? {
        let requests = store.requests_of(&source)?;
        // Params, then the latest retrieval and its version.
        let mut newest_of = HashMap::<_, (Option<String>, String)>::new();
        for request in requests {
            let Some(snapshot) = snapshots.iter().find(|s| s.source == source && s.version == request.version) else {
                continue;
            };
            let files = snapshot.files.iter().filter(|file| request.files.contains(&file.name));
            let day = files.map(|file| file.retrieved.clone()).max();
            let entry = newest_of.entry(sorted(&request.params)).or_insert((None, String::new()));
            if day > entry.0 {
                *entry = (day, request.version);
            }
        }
        kept.extend(newest_of.into_values().map(|(_, version)| (source.clone(), version)));
    }
    for snapshot in &snapshots {
        let (source, version) = (&snapshot.source, &snapshot.version);
        let key = (source.clone(), version.clone());
        let served = roots.served.get(&key).map(|targets| format!("served by {}", targets.join(", ")));
        let newest_of_source = (retrieved(snapshot) >= newest[source.as_str()]).then(|| "newest of the source".into());
        let newest_of_request = kept.contains(&key).then(|| "newest of a request".into());
        let refreshed = roots.refreshed.contains(&key).then(|| "refreshed".into());
        let because: Vec<String> =
            [served, newest_of_source, newest_of_request, refreshed].into_iter().flatten().collect();
        if because.is_empty() {
            plan.snapshots.push(format!("{source}@{version}"));
            continue;
        }
        let bytes = snapshot.files.iter().map(|file| file.size).sum();
        plan.kept.push(Kept { entry: format!("{source}@{version}"), bytes, because });
        kept_snapshots.entry(source).or_default().push(snapshot);
        reached.extend(snapshot.files.iter().map(|file| file.sha256.clone()));
    }
    // A receipt that this build cannot read can be of a newer build: its objects stay.
    let receipts: Vec<engine::Receipt> = read_records(&store.root().join("layers"), read_record)
        .map_err(|e| format!("{e}; a newer obc data may have written it, so nothing is collected"))?;
    let cache: HashSet<&str> =
        receipts.iter().filter(|receipt| receipt.cache).map(|receipt| receipt.key.as_str()).collect();
    for (_, sha256s) in roots.unread.iter().filter(|(key, _)| !cache.contains(key.as_str())) {
        for sha256 in sha256s {
            named.entry(sha256.clone()).or_insert("release");
        }
    }
    // Of the layers of a cache step with the same options, only the one that a run used last
    // can be reached, whatever else is; the key decides a tie, so the order of the receipts does
    // not.
    let last = |receipt: &engine::Receipt| {
        (receipt.used.clone().unwrap_or_else(|| receipt.built.clone()), receipt.key.clone())
    };
    let mut newest = HashMap::<(&str, String), &engine::Receipt>::new();
    for receipt in receipts.iter().filter(|receipt| receipt.cache) {
        let group = (receipt.step.as_str(), engine::sorted(receipt.options.clone()).to_string());
        let entry = newest.entry(group).or_insert(receipt);
        if last(receipt) > last(entry) {
            *entry = receipt;
        }
    }
    let newest: HashSet<&str> = newest.values().map(|receipt| receipt.key.as_str()).collect();
    let mut keys = HashSet::new();
    // The reached layers of each step.
    let mut layers = HashMap::<&str, Vec<&engine::Receipt>>::new();
    let mut steps = BTreeMap::<&str, u64>::new();
    loop {
        let before = keys.len();
        for receipt in &receipts {
            if receipt.cache && !newest.contains(receipt.key.as_str()) {
                continue;
            }
            let inputs_reached = receipt.inputs.iter().all(|input| match input.kind {
                InputKind::Snapshot => kept_snapshots.get(input.name.as_str()).is_some_and(|snapshots| {
                    let names: HashSet<&str> = input.files.iter().map(String::as_str).collect();
                    snapshots.iter().any(|snapshot| {
                        let files = snapshot.files.iter().filter(|file| names.contains(file.name.as_str()));
                        engine::digest(files.map(|file| (file.name.as_str(), file.sha256.as_str()))) == input.digest
                    })
                }),
                InputKind::Step => layers.get(input.name.as_str()).is_some_and(|layers| {
                    layers.iter().any(|layer| engine::layer_digest(&layer.files, &input.files) == input.digest)
                }),
            });
            if inputs_reached && keys.insert(receipt.key.as_str()) {
                layers.entry(&receipt.step).or_default().push(receipt);
                reached.extend(receipt.files.iter().map(|file| file.sha256.clone()));
                *steps.entry(&receipt.step).or_default() += receipt.files.iter().map(|file| file.size).sum::<u64>();
            }
        }
        if keys.len() == before {
            break;
        }
    }
    plan.kept.sort_by(|a, b| a.entry.cmp(&b.entry));
    let inputs_kept =
        |(step, bytes): (&str, u64)| Kept { entry: step.into(), bytes, because: vec!["inputs kept".into()] };
    plan.kept.extend(steps.into_iter().map(inputs_kept));
    // The number and size of the objects that only a root of each kind keeps.
    let mut only_named = BTreeMap::<&str, (u64, u64)>::new();
    for prefix in names(&store.root().join("objects"), "")? {
        for sha256 in names(&store.root().join("objects").join(prefix), "")? {
            let size = size(&store.object(&sha256))?;
            let root = named.get(sha256.as_str()).filter(|_| !reached.contains(&sha256));
            if let Some(why) = root {
                let (objects, bytes) = only_named.entry(why).or_default();
                (*objects, *bytes) = (*objects + 1, *bytes + size);
            }
            if reached.contains(&sha256) || root.is_some() {
                plan.keep_objects += 1;
                plan.keep_bytes += size;
            } else {
                plan.remove_bytes += size;
                plan.objects.push((sha256, size));
            }
        }
    }
    for (why, (objects, bytes)) in only_named {
        plan.kept.push(Kept { entry: objects_text(objects), bytes, because: vec![why.into()] });
    }
    plan.objects.sort();
    plan.snapshots.sort();
    let (mut copies, mut bytes) = (0, 0);
    for sha256 in names(&store.root().join("unpacked"), "")? {
        let size = size(&store.unpacked(&sha256))?;
        match &roots.archived {
            Some(archived) if !archived.contains(&sha256) => {
                plan.remove_bytes += size;
                plan.unpacked.push((sha256, size));
            }
            _ => (copies, bytes) = (copies + 1, bytes + size),
        }
    }
    plan.unpacked.sort();
    if copies > 0 {
        let why = if roots.archived.is_some() { "in the archive" } else { "archive not read" };
        let entry = format!("{copies} unpacked cop{}", if copies == 1 { "y" } else { "ies" });
        plan.kept.push(Kept { entry, bytes, because: vec![why.into()] });
        (plan.keep_copies, plan.keep_bytes) = (copies, plan.keep_bytes + bytes);
    }
    plan.partial_bytes = unfinished(store)?.iter().map(|path| crate::store::disk_bytes(path)).sum();
    Ok(plan)
}

/// The entries of `partial/`, and the `layer-*` folders of the work folder.
fn unfinished(store: &Store) -> Result<Vec<PathBuf>, String> {
    let mut paths: Vec<PathBuf> =
        names(&store.root().join("partial"), "")?.iter().map(|name| store.partial(name)).collect();
    if let Some(work) = store.work_folder() {
        let layers = names(work, "")?.into_iter().filter(|name| name.starts_with("layer-"));
        paths.extend(layers.map(|name| work.join(name)));
    }
    Ok(paths)
}

/// The size of the files below `path`, without following links.
fn size(path: &Path) -> Result<u64, String> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    if !metadata.is_dir() {
        return Ok(metadata.len());
    }
    let entries = fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))?;
    entries.map(|entry| size(&entry.map_err(|e| e.to_string())?.path())).sum()
}

/// Delete what nothing reaches, and say what. `None`, and nothing deleted, while a fetch or a build
/// holds the store, including the verification and publication phases of a run.
/// A plan that removes anything but `confirmed` deletes nothing.
pub fn apply(store: &Store, roots: &Roots, confirmed: &Plan) -> Result<Option<Plan>, String> {
    let Some(_alone) = store.try_alone()? else {
        return Ok(None);
    };
    let plan = plan(store, roots)?;
    if (&confirmed.snapshots, &confirmed.objects, confirmed.partial_bytes, &confirmed.unpacked)
        != (&plan.snapshots, &plan.objects, plan.partial_bytes, &plan.unpacked)
    {
        return Err("the store changed after the plan; nothing was deleted".into());
    }
    for snapshot in &plan.snapshots {
        let (source, version) = snapshot.split_once('@').expect("source@version");
        let _lock = store.lock(&format!("snapshot-{source}@{version}"))?;
        remove(&store.snapshot_path(source, version))?;
    }
    for (sha256, _) in &plan.objects {
        remove(&store.object(sha256))?;
    }
    for (sha256, _) in &plan.unpacked {
        let path = store.unpacked(sha256);
        // First, so that a stopped collection leaves no damaged copy marked whole.
        remove(&path.join(".complete"))?;
        fs::remove_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    // No fetch or step writes there while the collection holds the store alone.
    for path in unfinished(store)? {
        match fs::symlink_metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?.is_dir() {
            true => fs::remove_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?,
            false => remove(&path)?,
        }
    }
    Ok(Some(plan))
}

/// Delete each object of `store` but those of `keep`, and each entry of `partial/` whose name
/// starts with none of `parts`: for a store that holds only what some releases read, such as the
/// store of `obc data serve`.
pub fn keep_only(store: &Store, keep: &BTreeSet<String>, parts: &[String]) -> Result<(), String> {
    let objects = store.root().join("objects");
    for prefix in names(&objects, "")? {
        for sha256 in names(&objects.join(&prefix), "")? {
            if !keep.contains(&sha256) {
                remove(&objects.join(&prefix).join(sha256))?;
            }
        }
    }
    for name in names(&store.root().join("partial"), "")? {
        let path = store.partial(&name);
        match parts.iter().any(|part| name.starts_with(part.as_str())) {
            true => {}
            false if path.is_dir() => fs::remove_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?,
            false => remove(&path)?,
        }
    }
    Ok(())
}

/// `1 object`, `2 objects`.
pub fn objects_text(objects: u64) -> String {
    format!("{objects} object{}", if objects == 1 { "" } else { "s" })
}

fn remove(path: &Path) -> Result<(), String> {
    // Windows refuses to delete a read-only file. Elsewhere this is skipped: it would make the
    // archive file of a linked object writable.
    #[cfg(windows)]
    if let Ok(metadata) = fs::metadata(path) {
        let mut permissions = metadata.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        let _ = fs::set_permissions(path, permissions);
    }
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(format!("{}: {e}", path.display())),
        _ => Ok(()),
    }
}

/// `(source, version)` of every snapshot record. A version may have several segments.
fn records(store: &Store) -> Result<Vec<(String, String)>, String> {
    let mut records = Vec::new();
    for source in names(&store.root().join("snapshots"), "")? {
        let dir = store.root().join("snapshots").join(&source);
        for path in files(&dir, &["json"])? {
            let relative = path.strip_prefix(&dir).expect("below dir").with_extension("");
            let version: Vec<_> = relative.components().map(|c| c.as_os_str().to_string_lossy()).collect();
            records.push((source.clone(), version.join("/")));
        }
    }
    Ok(records)
}

/// The names in `dir` without the extension `extension` (all names when it is empty), or none
/// when `dir` does not exist. Hidden names, such as a temporary record, are skipped.
fn names(dir: &Path, extension: &str) -> Result<Vec<String>, String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    };
    let mut names = Vec::new();
    for entry in entries {
        let name = entry.map_err(|e| format!("{}: {e}", dir.display()))?.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        match extension {
            "" => names.push(name),
            extension => names.extend(name.strip_suffix(&format!(".{extension}")).map(str::to_string)),
        }
    }
    Ok(names)
}

/// The files below `dir` with one of `extensions`, or none when `dir` does not exist. Hidden
/// names are skipped.
pub(super) fn files(dir: &Path, extensions: &[&str]) -> Result<Vec<PathBuf>, String> {
    let mut found = Vec::new();
    let mut pending = vec![dir.to_path_buf()];
    while let Some(current) = pending.pop() {
        let entries = match fs::read_dir(&current) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("{}: {e}", current.display())),
        };
        for entry in entries {
            let entry = entry.map_err(|e| format!("{}: {e}", current.display()))?;
            let path = entry.path();
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| extensions.iter().any(|e| ext == *e)) {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

/// Every run of exactly 64 lowercase hex digits in `text`.
fn sha256s(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_ascii_hexdigit() || c.is_ascii_uppercase())
        .filter(|word| word.len() == 64)
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{InputRecord, LayerFile, Receipt};
    use crate::store::tests::Scratch;
    use crate::store::{sha256_hex, write_atomic, FileRecord, Requested, Snapshot};
    use serde_json::json;

    fn object(store: &Store, bytes: &[u8]) -> String {
        let sha256 = sha256_hex(bytes);
        let part = store.partial("object");
        write_atomic(&part, bytes).unwrap();
        store.insert(&part, &sha256).unwrap();
        sha256
    }

    /// A record of `files`, retrieved on `day`.
    fn snapshot(store: &Store, source: &str, version: &str, day: &str, files: &[(&str, &[u8])]) {
        let files = files
            .iter()
            .map(|(name, bytes)| FileRecord {
                name: name.to_string(),
                url: format!("https://example.org/{name}"),
                size: bytes.len() as u64,
                sha256: object(store, bytes),
                retrieved: format!("{day}T00:00:00Z"),
                archive: None,
            })
            .collect();
        store.put_snapshot(&Snapshot { source: source.into(), version: version.into(), files }).unwrap();
    }

    /// A layer with one file, `bytes`, that reads `inputs`; its digest.
    fn layer(store: &Store, key: &str, inputs: Vec<InputRecord>, bytes: &[u8]) -> String {
        layer_of(store, key, inputs, &[("out", bytes)])
    }

    /// A layer of `files`, `(path, bytes)`, that reads `inputs`; its digest.
    fn layer_of(store: &Store, key: &str, inputs: Vec<InputRecord>, files: &[(&str, &[u8])]) -> String {
        put(store, Receipt { step: key.into(), key: key.into(), ..receipt(store, inputs, files) })
    }

    fn put(store: &Store, receipt: Receipt) -> String {
        store.put_layer(&receipt).unwrap();
        receipt.digest
    }

    /// The receipt of a test layer of `files` that reads `inputs`.
    fn receipt(store: &Store, inputs: Vec<InputRecord>, files: &[(&str, &[u8])]) -> Receipt {
        let files: Vec<LayerFile> = files
            .iter()
            .map(|(path, bytes)| LayerFile {
                path: path.to_string(),
                size: bytes.len() as u64,
                sha256: object(store, bytes),
            })
            .collect();
        let digest = engine::digest(files.iter().map(|file| (file.path.as_str(), file.sha256.as_str())));
        Receipt {
            layer: "test".into(),
            step: String::new(),
            format: 1,
            revision: 1,
            cache: false,
            key: String::new(),
            inputs,
            options: serde_json::json!({}),
            digest: digest.clone(),
            files,
            built: "2026-10-05T00:00:00Z".into(),
            used: None,
            wall_ms: 0,
            cpu_ms: None,
            peak_rss_bytes: None,
            work_bytes: None,
            own_process: true,
            bytes_in: 0,
            bytes_out: 0,
            metrics: Default::default(),
        }
    }

    fn input(kind: InputKind, name: &str, digest: String, files: &[&str]) -> InputRecord {
        InputRecord { kind, name: name.into(), digest, files: files.iter().map(|file| file.to_string()).collect() }
    }

    #[test]
    fn a_collection_keeps_the_newest_records_and_what_a_fixture_reaches() {
        let scratch = Scratch::new("gc");
        let (repo, store) = (scratch.0.join("repo"), Store::at(scratch.0.join("store")));
        let fixture = sha256_hex(b"fixture");
        fs::create_dir_all(repo.join("fixtures")).unwrap();
        fs::write(repo.join("fixtures/catalog.toml"), format!("[packages.a]\nsha256 = \"{fixture}\"\n")).unwrap();
        let roots = Roots::from_repo(&repo).unwrap();

        let new = [("a.zip", &b"land new"[..]), ("b.zip", b"land b"), ("c.zip", b"land c")];
        snapshot(&store, "land", "2026-09-01", "2026-09-01", &new);
        snapshot(&store, "land", "2026-08-01", "2026-08-01", &[("a.zip", b"land old"), ("b.zip", b"land b")]);
        snapshot(&store, "osm", "release/1", "2026-10-05", &[("planet.pbf", b"planet")]);
        snapshot(&store, "extract", "2026-08-01", "2026-08-01", &[("a.pbf", b"extract old")]);
        snapshot(&store, "extract", "2026-09-30", "2026-09-30", &[("a.pbf", b"extract new")]);
        // Area `b` was last fetched on an older day than area `a`.
        snapshot(&store, "extract", "2026-09-20", "2026-09-20", &[("b.pbf", b"extract b")]);
        for (version, area) in [("2026-09-30", "a"), ("2026-09-20", "b"), ("2026-08-01", "a")] {
            let params = vec![("area".to_string(), area.to_string())];
            let files = vec![format!("{area}.pbf")];
            store.put_requested("extract", &Requested { version: version.into(), params, files }).unwrap();
        }
        object(&store, b"fixture");
        let land = store.snapshot("land", "2026-09-01").unwrap().unwrap();
        let read = |names: &[&str]| {
            let files = land.files.iter().filter(|file| names.contains(&file.name.as_str()));
            input(
                InputKind::Snapshot,
                "land",
                engine::digest(files.map(|f| (f.name.as_str(), f.sha256.as_str()))),
                names,
            )
        };
        let cells = layer(&store, "cells", vec![read(&["a.zip", "b.zip", "c.zip"])], b"cells");
        layer(&store, "one", vec![read(&["a.zip"])], b"one");
        layer(&store, "two", vec![read(&["a.zip", "c.zip"])], b"two");
        layer(&store, "joined", vec![input(InputKind::Step, "cells", cells, &[])], b"joined");
        let old = engine::digest([("a.zip", sha256_hex(b"land old").as_str())]);
        let stale = layer(&store, "stale", vec![input(InputKind::Snapshot, "land", old, &["a.zip"])], b"stale");
        layer(&store, "on-stale", vec![input(InputKind::Step, "stale", stale, &[])], b"on stale");

        let plan = plan(&store, &roots).unwrap();
        assert_eq!(plan.snapshots, ["extract@2026-08-01", "land@2026-08-01"]);
        let mut removed: Vec<_> = [&b"land old"[..], b"extract old", b"stale", b"on stale"]
            .iter()
            .map(|bytes| (sha256_hex(bytes), bytes.len() as u64))
            .collect();
        removed.sort();
        assert_eq!(plan.objects, removed);
        let kept: Vec<String> = plan.kept.iter().map(|k| format!("{}: {}", k.entry, k.because.join(" · "))).collect();
        assert_eq!(
            kept,
            [
                "extract@2026-09-20: newest of a request",
                "extract@2026-09-30: newest of the source · newest of a request",
                "land@2026-09-01: newest of the source",
                "osm@release/1: newest of the source",
                "cells: inputs kept",
                "joined: inputs kept",
                "one: inputs kept",
                "two: inputs kept",
                "1 object: fixture",
            ]
        );
        assert_eq!(plan.keep_objects, 11, "the newest of each source and request, the fixture and four layers");

        let using = store.using().unwrap();
        assert!(apply(&store, &roots, &plan).unwrap().is_none(), "a running fetch stops a collection");
        drop(using);
        let older = Plan { objects: plan.objects[1..].to_vec(), ..plan.clone() };
        assert!(apply(&store, &roots, &older).is_err(), "a plan that is not the plan of now deletes nothing");
        assert!(store.snapshot("land", "2026-08-01").unwrap().is_some());
        let applied = apply(&store, &roots, &plan).unwrap().unwrap();
        assert_eq!(applied.objects, plan.objects, "it deletes what the plan names");
        assert!(store.snapshot("land", "2026-08-01").unwrap().is_none());
        assert!(store.object(&sha256_hex(b"land b")).is_file(), "a file of the newest record stays");
        assert!(!store.object(&sha256_hex(b"stale")).exists());
        assert!(store.layer("stale").unwrap().is_some(), "a receipt is history and stays");
        let again = super::plan(&store, &roots).unwrap();
        assert!(again.snapshots.is_empty() && again.objects.is_empty());
        write_atomic(&store.root().join("layers/newer.json"), b"{\"format\": 2}").unwrap();
        assert!(super::plan(&store, &roots).unwrap_err().contains("nothing is collected"));
    }

    #[test]
    fn a_layer_input_that_selects_files_reaches_the_layer_that_has_them() {
        let scratch = Scratch::new("gc-select");
        let (repo, store) = (scratch.0.join("repo"), Store::at(scratch.0.join("store")));
        fs::create_dir_all(&repo).unwrap();
        snapshot(&store, "osm", "1", "2026-10-05", &[("planet.pbf", b"planet")]);
        let planet = engine::digest([("planet.pbf", sha256_hex(b"planet").as_str())]);
        let leaves = [("osm/a.pbf", &b"leaf a"[..]), ("osm/b.pbf", b"leaf b")];
        layer_of(&store, "leaves", vec![input(InputKind::Snapshot, "osm", planet, &["planet.pbf"])], &leaves);
        let a = engine::digest([("osm/a.pbf", sha256_hex(b"leaf a").as_str())]);
        layer(&store, "cells", vec![input(InputKind::Step, "leaves", a, &["osm/a.pbf"])], b"cells a");

        let plan = plan(&store, &Roots::from_repo(&repo).unwrap()).unwrap();
        assert!(plan.objects.is_empty(), "the layer that reads one leaf is reached: {:?}", plan.objects);
    }

    #[test]
    fn a_collection_keeps_the_outputs_and_the_snapshots_of_the_releases() {
        let scratch = Scratch::new("gc-release");
        let store = Store::at(scratch.0.join("store"));
        snapshot(&store, "land", "2026-10-01", "2026-10-01", &[("land.zip", b"land live")]);
        snapshot(&store, "land", "2026-10-02", "2026-10-02", &[("land.zip", b"land new")]);
        // A digest of an earlier day that a refresh took.
        snapshot(&store, "earth", "a", "2026-09-01", &[("earth.zip", b"earth a")]);
        snapshot(&store, "earth", "b", "2026-10-01", &[("earth.zip", b"earth b")]);
        // A layer file whose receipt the store does not have.
        object(&store, b"layer");
        let mut roots = Roots::default();
        roots.add_release("local", &crate::release::tests::reading(b"layer", "land", "2026-10-01"));
        roots.refreshed.insert(("earth".into(), "a".into()));

        let plan = plan(&store, &roots).unwrap();
        assert!(plan.snapshots.is_empty() && plan.objects.is_empty(), "{plan:?}");
        let kept: Vec<String> = plan.kept.iter().map(|k| format!("{}: {}", k.entry, k.because.join(" · "))).collect();
        assert_eq!(
            kept,
            [
                "earth@a: refreshed",
                "earth@b: newest of the source",
                "land@2026-10-01: served by local",
                "land@2026-10-02: newest of the source",
                "1 object: release"
            ]
        );
    }

    #[test]
    fn a_collection_deletes_an_unpacked_copy_only_when_the_archive_lists_no_file_with_its_sha256() {
        let scratch = Scratch::new("gc-unpacked");
        let store = Store::at(scratch.0.join("store"));
        for sha256 in ["aa", "bb"] {
            fs::create_dir_all(store.unpacked(sha256).join("map.gdb")).unwrap();
            fs::write(store.unpacked(sha256).join("map.gdb/table"), b"xyz").unwrap();
        }
        let kept =
            |plan: &Plan| plan.kept.iter().map(|k| format!("{}: {}", k.entry, k.because.join(""))).collect::<Vec<_>>();
        let unread = plan(&store, &Roots::default()).unwrap();
        assert_eq!((unread.unpacked.len(), kept(&unread)), (0, vec!["2 unpacked copies: archive not read".into()]));
        assert_eq!((unread.keep_copies, unread.keep_bytes), (2, 6), "the kept copies count as kept");
        let roots = Roots { archived: Some(HashSet::from(["aa".to_string()])), ..Roots::default() };
        let plan = plan(&store, &roots).unwrap();
        assert_eq!(
            (plan.unpacked.clone(), kept(&plan)),
            (vec![("bb".into(), 3)], vec!["1 unpacked copy: in the archive".into()])
        );
        assert_eq!((plan.remove_bytes, plan.keep_bytes), (3, 3));
        apply(&store, &roots, &plan).unwrap().unwrap();
        assert!(store.unpacked("aa").is_dir() && !store.unpacked("bb").exists());
    }

    #[test]
    fn a_collection_deletes_the_work_of_its_own_store_and_not_of_another_in_the_same_work_folder() {
        let scratch = Scratch::new("gc-work");
        let [a, b] = ["a", "b"].map(|name| {
            fs::create_dir_all(scratch.0.join(name)).unwrap();
            Store::at(scratch.0.join(name)).with_work(Some(scratch.0.join("work")))
        });
        for store in [&a, &b] {
            fs::create_dir_all(store.work("key")).unwrap();
            fs::write(store.work("key").join("spill"), b"work").unwrap();
        }
        let plan = plan(&a, &Roots::default()).unwrap();
        apply(&a, &Roots::default(), &plan).unwrap().unwrap();
        assert!(!a.work("key").exists());
        assert_eq!(fs::read(b.work("key").join("spill")).unwrap(), b"work");
    }

    #[test]
    fn a_collection_deletes_a_linked_object_and_leaves_its_archive_file_whole_and_read_only() {
        let scratch = Scratch::new("gc-linked");
        let store = Store::at(scratch.0.join("store"));
        let (hard, soft) = (scratch.0.join("archive/hard"), scratch.0.join("archive/soft"));
        write_atomic(&hard, b"hard").unwrap();
        let part = store.partial("hard.archive");
        fs::create_dir_all(part.parent().unwrap()).unwrap();
        crate::store::link_archived(&hard, &part).unwrap();
        store.insert(&part, &sha256_hex(b"hard")).unwrap();
        write_atomic(&soft, b"soft").unwrap();
        let mut permissions = fs::metadata(&soft).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&soft, permissions).unwrap();
        let link = store.object(&sha256_hex(b"soft"));
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&soft, &link).unwrap();

        let plan = plan(&store, &Roots::default()).unwrap();
        assert_eq!(plan.remove_bytes, 4 + soft.as_os_str().len() as u64, "a symbolic link counts its own size");
        apply(&store, &Roots::default(), &plan).unwrap().unwrap();
        for (file, bytes) in [(&hard, b"hard"), (&soft, b"soft")] {
            assert!(fs::symlink_metadata(store.object(&sha256_hex(bytes))).is_err());
            assert_eq!(fs::read(file).unwrap(), bytes);
            assert!(fs::metadata(file).unwrap().permissions().readonly(), "{}", file.display());
        }
    }

    #[test]
    fn a_collection_keeps_the_cache_layer_of_each_step_and_options_that_a_run_used_last() {
        // Two costs layers on one roads layer, the older first and then last in key order, and a
        // costs layer of other bounds. A release that read the older one does not keep it.
        let collected = |scratch: &str, old: &str, new: &str, used: Option<&str>| {
            let scratch = Scratch::new(scratch);
            let (repo, store) = (scratch.0.join("repo"), Store::at(scratch.0.join("store")));
            fs::create_dir_all(&repo).unwrap();
            snapshot(&store, "osm", "1", "2026-10-05", &[("cut.pbf", b"cut")]);
            let cut = engine::digest([("cut.pbf", sha256_hex(b"cut").as_str())]);
            let cache = |step: &str, key: &str, inputs, options, day: &str, bytes: &[u8]| {
                let built = format!("2026-10-{day}T00:00:00Z");
                let receipt = receipt(&store, inputs, &[("out", bytes)]);
                Receipt { step: step.into(), key: key.into(), cache: true, options, built, ..receipt }
            };
            let osm = vec![input(InputKind::Snapshot, "osm", cut, &["cut.pbf"])];
            let roads = put(&store, cache("roads", "roads", osm, json!({"bounds": [1]}), "05", b"roads"));
            let on_roads = || vec![input(InputKind::Step, "roads", roads.clone(), &[])];
            let swiss = json!({"bounds": [1], "profiles": ["all"]});
            let older = cache("costs", old, on_roads(), swiss.clone(), "06", b"costs old");
            put(&store, Receipt { used: used.map(|day| format!("2026-10-{day}T00:00:00Z")), ..older.clone() });
            put(&store, cache("costs", new, on_roads(), swiss, "07", b"costs new"));
            put(
                &store,
                cache("costs", "other", on_roads(), json!({"bounds": [2], "profiles": ["all"]}), "06", b"costs other"),
            );
            let mut roots = Roots::from_repo(&repo).unwrap();
            let output = crate::release::Output {
                layer: older.layer,
                step: older.step,
                format: 1,
                revision: 1,
                key: older.key,
                inputs: older.inputs,
                options: older.options,
                digest: older.digest,
                files: older.files,
                snapshots: Default::default(),
                client: engine::Client::None,
                cost: crate::release::Cost { wall_ms: 0, peak_rss_bytes: None, bytes_out: 0 },
            };
            roots.add_release("local", &Files { outputs: vec![output], ..Files::default() });
            let plan = plan(&store, &roots).unwrap();
            plan.objects.into_iter().map(|(sha256, _)| sha256).collect::<Vec<_>>()
        };
        let (old, new) = ([sha256_hex(b"costs old")], [sha256_hex(b"costs new")]);
        assert_eq!(collected("gc-cache-a", "costs-a", "costs-b", None), old);
        assert_eq!(collected("gc-cache-b", "costs-b", "costs-a", None), old);
        // An update back to the older layer reused it, after the newer one was built.
        assert_eq!(collected("gc-cache-c", "costs-a", "costs-b", Some("08")), new);
    }
}
