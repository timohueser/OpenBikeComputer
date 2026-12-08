//! The local store: read-only objects named by their SHA-256, the snapshot records that say
//! which objects are which source version, the receipts that say which objects are which layer,
//! and the events of each run. `specs/obc-data-store.md` describes the layout.

pub mod gc;

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::engine::Receipt;

/// The files of one source version, as fetched.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub source: String,
    pub version: String,
    pub files: Vec<FileRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FileRecord {
    /// The part of `url` that names the file within its source, unique in a record: the name a
    /// step gives the file when it needs one.
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    /// `YYYY-MM-DDTHH:MM:SSZ`
    pub retrieved: String,
    /// The path in the archive (`OBC_DATA_ARCHIVE`) of the file that gave the bytes instead of `url`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive: Option<String>,
}

impl Snapshot {
    pub fn file(&self, url: &str) -> Option<&FileRecord> {
        self.files.iter().find(|file| file.url == url)
    }
}

pub struct Store {
    root: PathBuf,
    /// The target whose client files fill an object that the store lacks: a store is a cache.
    remote: Option<crate::target::Target>,
    /// The work folder (`OBC_DATA_WORK`), which holds the `TMPDIR` of each step.
    work: Option<PathBuf>,
}

const STORE_LOCK: &str = "store";

/// The number in `layout`. A change of the layout of the store changes it.
const LAYOUT: &str = "3";

/// The directories that a store of an older layout holds in an older format, by layout. Its
/// snapshot records and objects keep their format. Layout 2 kept runs as event journals.
const OLDER: [&str; 9] =
    ["layers", "releases", "runs", "operations", "settings", "regions", "code", "producers", "local"];
const SECOND: [&str; 1] = ["runs"];

const FAILED: &str = "Correct the directory that the message names, then run the command again.";

/// Why `Store::open` refuses the store, and what to do.
#[derive(Debug)]
pub struct Refused {
    pub message: String,
    pub fix: String,
}

impl From<Refused> for String {
    fn from(refused: Refused) -> String {
        format!("{}. {}", refused.message, refused.fix)
    }
}

/// Held while it lives; the operating system releases it when the process ends.
pub struct Lock(pub(crate) File);

impl Drop for Lock {
    /// Unlock before the file closes: a child that another thread forks holds a copy of the file
    /// until it runs its program, and a close alone leaves the lock to that copy.
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Store {
    /// The store at `OBC_DATA_STORE`, or else at `~/.cache/openbikecomputer/store`, with the work
    /// folder at `OBC_DATA_WORK`.
    pub fn open() -> Result<Self, Refused> {
        let store = match std::env::var_os("OBC_DATA_STORE").filter(|dir| !dir.is_empty()) {
            Some(dir) => Self::open_at(dir)?,
            None => {
                let home = std::env::var_os("HOME").ok_or_else(|| Refused {
                    message: "HOME is not set".into(),
                    fix: "Set OBC_DATA_STORE to the directory of the store.".into(),
                })?;
                Self::open_at(Path::new(&home).join(".cache/openbikecomputer/store"))?
            }
        };
        Ok(store.with_work(std::env::var_os("OBC_DATA_WORK").filter(|dir| !dir.is_empty()).map(PathBuf::from)))
    }

    /// The store at `root`, when its `layout` is [`LAYOUT`]. An empty or new store gets the file.
    pub fn open_at(root: impl Into<PathBuf>) -> Result<Self, Refused> {
        let store = Self::at(root);
        let marker = store.root.join("layout");
        let read = || match fs::read_to_string(&marker) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            read => read
                .map(Some)
                .map_err(|e| Refused { message: format!("{}: {e}", marker.display()), fix: FAILED.into() }),
        };
        let root = store.root.display();
        let layout = match read()? {
            None if store.is_new() => {
                let written = write_atomic(&marker, format!("{LAYOUT}\n").as_bytes());
                written.map_err(|message| Refused { message, fix: FAILED.into() })?;
                return Ok(store);
            }
            // Another process can have written the marker since the first read.
            None => read()?.unwrap_or_default(),
            Some(layout) => layout,
        };
        match layout.trim() {
            LAYOUT => Ok(store),
            older @ ("" | "1" | "2") => {
                let dirs: &[&str] = if older == "2" { &SECOND } else { &OLDER };
                let older = dirs.iter().map(|dir| format!("{root}/{dir}")).collect::<Vec<_>>().join(" ");
                Err(Refused {
                    message: format!("the store {root} has records of an older `obc data`"),
                    fix: format!(
                        "Remove them and mark the store, then run the command again: `rm -rf {older} && \
                         printf '{LAYOUT}\\n' > {root}/layout`. Its snapshots and objects stay."
                    ),
                })
            }
            layout => Err(Refused {
                message: format!("the store {root} has the layout {layout}, and this `obc data` reads {LAYOUT}"),
                fix: format!("Use the `obc data` of that layout, or move the store aside with `mv {root} {root}.old`."),
            }),
        }
    }

    /// Whether the store directory is missing or holds nothing but temporary markers.
    fn is_new(&self) -> bool {
        let Ok(entries) = fs::read_dir(&self.root) else { return true };
        entries.flatten().all(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.starts_with(".layout.") && name.ends_with(".tmp")
        })
    }

    pub fn at(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), remote: None, work: None }
    }

    /// This store, whose steps work in its own folder of `work`, or else in `partial/`. The folder
    /// is named by the SHA-256 of the canonical path of the store, so that stores that share `work`
    /// never touch the work of another. A relative `work` counts from the working directory.
    pub fn with_work(self, work: Option<PathBuf>) -> Self {
        let root = fs::canonicalize(&self.root).unwrap_or_else(|_| self.root.clone());
        let own = |work: PathBuf| {
            let work = std::path::absolute(&work).unwrap_or(work);
            work.join(&sha256_hex(root.as_os_str().as_encoded_bytes())[..12])
        };
        Self { work: work.map(own), ..self }
    }

    /// This store, which takes an object that it lacks from `objects/` of `target`.
    pub fn reading(&self, target: &crate::target::Target) -> Self {
        Self { root: self.root.clone(), remote: Some(target.clone()), work: self.work.clone() }
    }

    /// The object `sha256`, downloaded from the target of [`Store::reading`] when the store lacks
    /// it.
    pub fn ensure(&self, sha256: &str) -> Result<PathBuf, String> {
        if self.has(sha256) {
            return Ok(self.object(sha256));
        }
        let downloaded = match &self.remote {
            Some(target) => target.download(&format!("objects/{sha256}"), sha256, self)?,
            None => None,
        };
        downloaded.ok_or_else(|| format!("the store and its target have no object {sha256}"))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn object(&self, sha256: &str) -> PathBuf {
        self.root.join("objects").join(&sha256[..2]).join(sha256)
    }

    /// A file that a download writes and a later download resumes.
    pub fn partial(&self, name: &str) -> PathBuf {
        self.root.join("partial").join(name)
    }

    /// Whether the store holds the object `sha256`. A symbolic link is an object while its archive
    /// file exists and has the modification time it had when it was linked, which the link's own
    /// modification time holds. Else a fetch links the file and reads its SHA-256 again.
    pub fn has(&self, sha256: &str) -> bool {
        held(&self.object(sha256))
    }

    /// The own folder of the store in the work folder, when it has one.
    pub fn work_folder(&self) -> Option<&Path> {
        self.work.as_deref()
    }

    /// The `TMPDIR` of the step of the layer `key`: in the work folder, or else beside the output
    /// of the step in `partial/`.
    pub fn work(&self, key: &str) -> PathBuf {
        match &self.work {
            Some(work) => work.join(format!("layer-{key}")),
            None => self.partial(&format!("layer-{key}")).join("tmp"),
        }
    }

    /// The unpacked copy of the archived zip whose SHA-256 is `sha256`.
    pub fn unpacked(&self, sha256: &str) -> PathBuf {
        self.root.join("unpacked").join(sha256)
    }

    /// Move `file`, whose SHA-256 is `sha256`, into the objects and make it read-only; a hard link
    /// makes its archive file read-only. `file` must be in the store: a rename on one file system is
    /// atomic, so an object is always whole.
    pub fn insert(&self, file: &Path, sha256: &str) -> Result<PathBuf, String> {
        let object = self.object(sha256);
        if self.has(sha256) {
            fs::remove_file(file).map_err(|e| format!("{}: {e}", file.display()))?;
            return Ok(object);
        }
        let metadata = fs::symlink_metadata(file).map_err(|e| format!("{}: {e}", file.display()))?;
        let mut permissions = metadata.permissions();
        // Never through a symbolic link: its archive file can be another user's or on a read-only
        // disk, and a new mode would make the link look changed.
        if !metadata.is_symlink() && !permissions.readonly() {
            permissions.set_readonly(true);
            fs::set_permissions(file, permissions).map_err(|e| format!("{}: {e}", file.display()))?;
        }
        create_parent(&object)?;
        fs::rename(file, &object).map_err(|e| format!("{}: {e}", object.display()))?;
        Ok(object)
    }

    /// Give the store `bytes` as an object, and give its path.
    pub fn put_object(&self, bytes: &[u8]) -> Result<PathBuf, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let sha256 = sha256_hex(bytes);
        if self.has(&sha256) {
            return Ok(self.object(&sha256));
        }
        let part =
            self.partial(&format!("{sha256}.{}.{}.object", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        write_atomic(&part, bytes)?;
        self.insert(&part, &sha256)
    }

    /// Wait for the lock of `key`, and hold it until the guard drops.
    pub fn lock(&self, key: &str) -> Result<Lock, String> {
        let (file, path) = self.lock_file(key)?;
        file.lock().map_err(|e| format!("lock {}: {e}", path.display()))?;
        Ok(Lock(file))
    }

    /// The lock of `key`, or `None` when another holds it.
    pub fn try_lock(&self, key: &str) -> Result<Option<Lock>, String> {
        let (file, path) = self.lock_file(key)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Lock(file))),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(format!("lock {}: {e}", path.display())),
        }
    }

    /// Inspect an existing owner lock without creating a file or a directory.
    pub fn is_locked(&self, key: &str) -> Result<bool, String> {
        let file = match File::open(self.lock_path(key)) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e.to_string()),
        };
        match file.try_lock() {
            Ok(()) => {
                drop(Lock(file));
                Ok(false)
            }
            Err(TryLockError::WouldBlock) => Ok(true),
            Err(TryLockError::Error(e)) => Err(e.to_string()),
        }
    }

    /// The shared lock that a mutating run, fetch or import holds while it uses objects and their
    /// records. A collection waits for no holder: it refuses to start.
    pub fn using(&self) -> Result<Lock, String> {
        let (file, path) = self.lock_file(STORE_LOCK)?;
        file.lock_shared().map_err(|e| format!("lock {}: {e}", path.display()))?;
        Ok(Lock(file))
    }

    /// The store alone, for a collection, or `None` while a mutating run, fetch or import runs.
    pub fn try_alone(&self) -> Result<Option<Lock>, String> {
        self.try_lock(STORE_LOCK)
    }

    fn lock_file(&self, key: &str) -> Result<(File, PathBuf), String> {
        let path = self.lock_path(key);
        create_parent(&path)?;
        let file = OpenOptions::new().create(true).truncate(false).write(true).open(&path);
        Ok((file.map_err(|e| format!("{}: {e}", path.display()))?, path))
    }

    pub(crate) fn lock_path(&self, key: &str) -> PathBuf {
        let name: String =
            key.chars().map(|c| if c.is_ascii_alphanumeric() || "@.-".contains(c) { c } else { '_' }).collect();
        self.root.join("locks").join(format!("{name}.lock"))
    }

    pub(crate) fn snapshot_path(&self, source: &str, version: &str) -> PathBuf {
        self.root.join("snapshots").join(source).join(format!("{version}.json"))
    }

    pub fn snapshot(&self, source: &str, version: &str) -> Result<Option<Snapshot>, String> {
        read_record(&self.snapshot_path(source, version))
    }

    /// Every snapshot record of `source` whose version is one path segment.
    pub fn snapshots(&self, source: &str) -> Result<Vec<Snapshot>, String> {
        let dir = self.root.join("snapshots").join(source);
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(format!("{}: {e}", dir.display())),
        };
        let mut snapshots = Vec::new();
        for entry in entries {
            let name = entry.map_err(|e| format!("{}: {e}", dir.display()))?.file_name();
            if let Some(version) = name.to_str().and_then(|name| name.strip_suffix(".json")) {
                snapshots.extend(self.snapshot(source, version)?);
            }
        }
        Ok(snapshots)
    }

    /// All snapshots for the source inventory, including version names with multiple path segments.
    pub(crate) fn inventory_snapshots(&self, source: &str) -> Result<Vec<Snapshot>, String> {
        let mut records = Vec::new();
        for path in gc::files(&self.root.join("snapshots").join(source), &["json"])? {
            records.extend(read_record::<Snapshot>(&path)?);
        }
        Ok(records)
    }

    /// The snapshot records of `source` that a fetch without params made: no record of a fetch with
    /// params names their version, so a source that lost its params never reads an older box.
    pub fn paramless_snapshots(&self, source: &str) -> Result<Vec<Snapshot>, String> {
        let boxed: std::collections::BTreeSet<String> = self
            .requests_of(source)?
            .into_iter()
            .filter(|request| !request.params.is_empty())
            .map(|request| request.version)
            .collect();
        Ok(self.snapshots(source)?.into_iter().filter(|snapshot| !boxed.contains(&snapshot.version)).collect())
    }

    pub fn put_snapshot(&self, snapshot: &Snapshot) -> Result<(), String> {
        write_record(&self.snapshot_path(&snapshot.source, &snapshot.version), snapshot)
    }

    fn layer_path(&self, key: &str) -> PathBuf {
        self.root.join("layers").join(format!("{key}.json"))
    }

    /// The receipt of the layer with this key.
    pub fn layer(&self, key: &str) -> Result<Option<Receipt>, String> {
        read_receipt(&self.layer_path(key))
    }

    pub fn put_layer(&self, receipt: &Receipt) -> Result<(), String> {
        write_record(&self.layer_path(&receipt.key), receipt)
    }

    /// Every receipt in the store.
    pub fn layers(&self) -> Result<Vec<Receipt>, String> {
        read_records(&self.root.join("layers"), read_receipt)
    }

    /// The folder of run `id`.
    pub fn run(&self, id: &str) -> PathBuf {
        self.root.join("runs").join(id)
    }

    /// The path of a request record. The order of the params does not matter.
    fn request_path(&self, source: &str, version: &str, params: &[(String, String)]) -> PathBuf {
        let id = serde_json::to_vec(&(version, sorted(params))).expect("strings serialize");
        self.root.join("requests").join(source).join(format!("{}.json", sha256_hex(&id)))
    }

    /// The names of the files that a fetch of `source@version` with `params` gave.
    pub fn requested(
        &self,
        source: &str,
        version: &str,
        params: &[(String, String)],
    ) -> Result<Option<Vec<String>>, String> {
        let record: Option<Requested> = read_record(&self.request_path(source, version, params))?;
        Ok(record.map(|record| record.files))
    }

    /// Every record of a fetch of `source` with `params`, in any version.
    pub fn requests(&self, source: &str, params: &[(String, String)]) -> Result<Vec<Requested>, String> {
        let records = self.requests_of(source)?;
        Ok(records.into_iter().filter(|record| sorted(&record.params) == sorted(params)).collect())
    }

    /// Every record of a fetch of `source`, in any version and with any params.
    pub fn requests_of(&self, source: &str) -> Result<Vec<Requested>, String> {
        read_records(&self.root.join("requests").join(source), read_record)
    }

    pub fn put_requested(&self, source: &str, record: &Requested) -> Result<(), String> {
        write_record(&self.request_path(source, &record.version, &record.params), record)
    }

    /// What `obc data source refresh` of `source` took last.
    pub fn refreshed(&self, source: &str) -> Result<Option<RefreshedVersion>, String> {
        read_record(&self.root.join("refreshed").join(format!("{source}.json")))
    }

    pub fn put_refreshed(&self, refreshed: &RefreshedVersion) -> Result<(), String> {
        write_record(&self.root.join("refreshed").join(format!("{}.json", refreshed.source)), refreshed)
    }

    /// What each refresh took last.
    pub fn refreshes(&self) -> Result<Vec<RefreshedVersion>, String> {
        read_records(&self.root.join("refreshed"), read_record)
    }
}

pub fn sorted(params: &[(String, String)]) -> Vec<(String, String)> {
    let mut params = params.to_vec();
    params.sort();
    params
}

/// The version of a source that `obc data source refresh` took, and the versions that the targets
/// served then: a target that serves another version keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RefreshedVersion {
    pub source: String,
    pub from: Vec<String>,
    pub to: String,
}

/// The files that a fetch with `params` gave: what a snapshot input with these params reads.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Requested {
    pub version: String,
    pub params: Vec<(String, String)>,
    /// File names in the snapshot record of the version.
    pub files: Vec<String>,
}

/// Make the new part `part` a link of the archive file `file`: a hard link, or else a [symbolic
/// link](symlink_archived). A file that cannot be opened fails. A stale part goes first: it can be
/// a link of an archive file, so nothing writes into it.
pub fn link_archived(file: &Path, part: &Path) -> std::io::Result<()> {
    // A hard link of a symbolic link would link the link, not the file.
    let file = fs::canonicalize(file)?;
    // The time that a symbolic link records is that of the file when it is opened, before the hash.
    let opened = File::open(&file)?.metadata()?;
    let _ = fs::remove_file(part);
    match fs::hard_link(&file, part) {
        #[cfg(unix)]
        Err(_) => symlink_archived(&file, &opened, part),
        linked => linked,
    }
}

/// Make `part` a symbolic link to the absolute path `file` whose own modification time is that of
/// `found`, the metadata of `file`: what [`Store::has`] compares. A file system that cannot keep
/// the time fails.
#[cfg(unix)]
pub(crate) fn symlink_archived(file: &Path, found: &fs::Metadata, part: &Path) -> std::io::Result<()> {
    use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};
    std::os::unix::fs::symlink(file, part)?;
    let path = std::ffi::CString::new(part.as_os_str().as_bytes())?;
    let omit = libc::timespec { tv_sec: 0, tv_nsec: libc::UTIME_OMIT };
    let times = [omit, libc::timespec { tv_sec: found.mtime() as _, tv_nsec: found.mtime_nsec() as _ }];
    // SAFETY: the NUL-terminated path and the two times stay valid for this call.
    if unsafe { libc::utimensat(libc::AT_FDCWD, path.as_ptr(), times.as_ptr(), libc::AT_SYMLINK_NOFOLLOW) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    match held(part) {
        true => Ok(()),
        false => Err(std::io::Error::other("the store cannot keep the time of a symbolic link")),
    }
}

/// Whether `object` is an object, as [`Store::has`] says.
fn held(object: &Path) -> bool {
    match fs::symlink_metadata(object) {
        Ok(link) => match link.is_symlink() {
            true => fs::metadata(object).is_ok_and(|file| {
                file.is_file() && file.modified().ok().is_some_and(|time| link.modified().ok() == Some(time))
            }),
            false => link.is_file(),
        },
        Err(_) => false,
    }
}

/// The file that a step reads for `object`: the object, or the archive file of a symbolic-link
/// object. A link that is no object any more fails with a message that names its archive file.
pub fn readable(object: &Path) -> Result<PathBuf, String> {
    let Ok(file) = fs::read_link(object) else { return Ok(object.to_path_buf()) };
    match held(object) {
        true => Ok(file),
        false => Err(format!(
            "the archive file {} of OBC_DATA_ARCHIVE, which the object {} links, is missing or has another modification time than when the store linked it: mount its disk, or update again so that a fetch links it anew",
            file.display(),
            object.display()
        )),
    }
}

/// The file that `path` names: the archive file of a symbolic-link object, else `path`.
pub fn through(path: &Path) -> PathBuf {
    fs::read_link(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The space that fetches and builds leave free on a disk. Chosen, not measured: room for the
/// system and the other programs of a laptop.
pub const RESERVE: u64 = 4 << 30;

/// Fail when the disk of `path` cannot take `needed` more bytes and keep [`RESERVE`] free.
pub fn check_free(path: &Path, needed: u64) -> Result<(), String> {
    let Some((existing, free)) = free_bytes(path)? else { return Ok(()) };
    if free < needed.saturating_add(RESERVE) {
        let gib = |bytes: u64| bytes as f64 / (1u64 << 30) as f64;
        return Err(format!(
            "{} has {:.1} GiB free; this needs {:.1} GiB and keeps {:.0} GiB free. Release space with `obc data clean`, then retry",
            existing.display(),
            gib(free),
            gib(needed),
            gib(RESERVE)
        ));
    }
    Ok(())
}

/// The nearest existing directory of `path`, and the bytes free on its disk; `None` where the
/// system does not tell.
pub fn free_bytes(path: &Path) -> Result<Option<(&Path, u64)>, String> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let existing = path.ancestors().find(|path| path.exists()).ok_or("the store has no existing directory")?;
        let name = std::ffi::CString::new(existing.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
        let mut status = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        // SAFETY: the NUL-terminated path and the writable output stay valid for this call.
        if unsafe { libc::statvfs(name.as_ptr(), status.as_mut_ptr()) } != 0 {
            return Err(format!("{}: {}", existing.display(), std::io::Error::last_os_error()));
        }
        // SAFETY: statvfs initialized the output on success.
        let status = unsafe { status.assume_init() };
        #[allow(clippy::unnecessary_cast)]
        let free = (status.f_bavail as u64).saturating_mul(status.f_frsize as u64);
        Ok(Some((existing, free)))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(None)
    }
}

/// The bytes on disk of the file or the files below the folder at `path`, without following links,
/// and of a file with more names only once. A file that goes during the walk does not count.
pub(crate) fn disk_bytes(path: &Path) -> u64 {
    fn walk(path: &Path, metadata: fs::Metadata, seen: &mut std::collections::HashSet<(u64, u64)>) -> u64 {
        if !metadata.is_dir() {
            return on_disk(&metadata, seen);
        }
        let Ok(entries) = fs::read_dir(path) else { return 0 };
        let entries = entries.flatten().filter_map(|entry| Some((entry.path(), entry.metadata().ok()?)));
        entries.map(|(path, metadata)| walk(&path, metadata, seen)).sum()
    }
    #[cfg(unix)]
    fn on_disk(metadata: &fs::Metadata, seen: &mut std::collections::HashSet<(u64, u64)>) -> u64 {
        use std::os::unix::fs::MetadataExt;
        match metadata.nlink() > 1 && !seen.insert((metadata.dev(), metadata.ino())) {
            true => 0,
            false => metadata.blocks() * 512,
        }
    }
    #[cfg(not(unix))]
    fn on_disk(metadata: &fs::Metadata, _: &mut std::collections::HashSet<(u64, u64)>) -> u64 {
        metadata.len()
    }
    fs::symlink_metadata(path).map_or(0, |metadata| walk(path, metadata, &mut Default::default()))
}

fn read_text(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn read_record<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    let text = read_text(path)?;
    text.map(|text| serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))).transpose()
}

/// For reuse, a receipt that this build cannot parse, such as one of an older format, is absent:
/// its step builds again. The collection reads receipts strictly.
fn read_receipt(path: &Path) -> Result<Option<Receipt>, String> {
    Ok(read_text(path)?.and_then(|text| serde_json::from_str(&text).ok()))
}

/// The records in `dir`, or none when it does not exist.
fn read_records<T>(dir: &Path, read: fn(&Path) -> Result<Option<T>, String>) -> Result<Vec<T>, String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    };
    let mut records = Vec::new();
    for entry in entries {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        if path.extension() == Some("json".as_ref()) {
            records.extend(read(&path)?);
        }
    }
    Ok(records)
}

fn write_record(path: &Path, record: &impl Serialize) -> Result<(), String> {
    let text = serde_json::to_string_pretty(record).map_err(|e| e.to_string())?;
    write_atomic(path, text.as_bytes())
}

/// Write `bytes` to a temporary file beside `path`, then rename it: a reader sees the old file or
/// the new one, never a part.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    create_parent(path)?;
    let name = path.file_name().ok_or_else(|| format!("{} has no file name", path.display()))?;
    let temporary = path.with_file_name(format!(".{}.{}.tmp", name.to_string_lossy(), std::process::id()));
    let written = File::create(&temporary).and_then(|mut file| {
        file.write_all(bytes)?;
        file.sync_all()
    });
    written.and_then(|()| fs::rename(&temporary, path)).map_err(|e| {
        let _ = fs::remove_file(&temporary);
        format!("{}: {e}", path.display())
    })
}

/// [`write_atomic`], and the directory entries too: the file survives a power loss.
pub fn durable(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("durable file has no directory")?;
    durable_directory(parent)?;
    write_atomic(path, bytes)?;
    File::open(parent).and_then(|directory| directory.sync_all()).map_err(|e| e.to_string())
}

/// Create `path` and persist its entry and the entries of its ancestors.
pub fn durable_directory(path: &Path) -> Result<(), String> {
    fs::create_dir_all(path).map_err(|e| e.to_string())?;
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    for directory in path.ancestors() {
        File::open(directory).and_then(|file| file.sync_all()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The SHA-256 of a file, in lowercase hex, and its size.
pub fn hash_file(path: &Path) -> Result<(String, u64), String> {
    let mut file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 1 << 16];
    let mut size = 0;
    loop {
        let read = file.read(&mut buffer).map_err(|e| format!("{}: {e}", path.display()))?;
        if read == 0 {
            return Ok((hex(&hasher.finalize()), size));
        }
        hasher.update(&buffer[..read]);
        size += read as u64;
    }
}

/// The SHA-256 and the MD5 of a file, in lowercase hex, and its size, from one read.
pub fn digests(path: &Path) -> Result<(String, String, u64), String> {
    let mut file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let (mut sha256, mut md5) = (Sha256::new(), md5::Md5::new());
    let mut buffer = vec![0; 1 << 16];
    let mut size = 0;
    loop {
        let read = file.read(&mut buffer).map_err(|e| format!("{}: {e}", path.display()))?;
        if read == 0 {
            return Ok((hex(&sha256.finalize()), hex(&md5.finalize()), size));
        }
        sha256.update(&buffer[..read]);
        md5.update(&buffer[..read]);
        size += read as u64;
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn create_parent(path: &Path) -> Result<(), String> {
    let parent = path.parent().ok_or_else(|| format!("{} has no parent", path.display()))?;
    fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    /// An empty directory that is removed when the test ends.
    pub(crate) struct Scratch(pub PathBuf);

    impl Scratch {
        pub(crate) fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("obc-data-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            make_writable(&self.0);
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Windows refuses to delete a read-only file.
    fn make_writable(dir: &Path) {
        for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            // Never through a link: it can lead into an archive.
            let Ok(metadata) = fs::symlink_metadata(&path) else { continue };
            if metadata.is_dir() {
                make_writable(&path);
            } else if metadata.is_file() {
                let mut permissions = metadata.permissions();
                #[allow(clippy::permissions_set_readonly_false)]
                permissions.set_readonly(false);
                let _ = fs::set_permissions(&path, permissions);
            }
        }
    }

    #[test]
    fn a_store_without_the_current_layout_is_refused_and_a_new_one_gets_it() {
        let scratch = Scratch::new("store-layout");
        let store = Store::open_at(scratch.0.join("new")).unwrap();
        assert_eq!(fs::read_to_string(store.root().join("layout")).unwrap(), "3\n");
        assert!(Store::open_at(store.root()).is_ok());

        for (name, layout) in [("unmarked", None), ("first", Some(b"1\n"))] {
            let old = scratch.0.join(name);
            for record in ["layers/key.json", "settings/pending.json", "snapshots/osm/1.json"] {
                write_atomic(&old.join(record), b"{}").unwrap();
            }
            if let Some(layout) = layout {
                write_atomic(&old.join("layout"), layout).unwrap();
            }
            let Err(refused) = Store::open_at(&old) else { panic!("an old store is refused") };
            let command = refused.fix.split('`').nth(1).unwrap();
            assert!(std::process::Command::new("sh").args(["-c", command]).status().unwrap().success());
            assert!(!old.join("layers").exists() && !old.join("settings").exists(), "{command}");
            assert!(old.join("snapshots/osm/1.json").exists(), "{command}");
            assert!(Store::open_at(&old).is_ok());
        }
        // A store of layout 2 loses only its runs.
        let second = scratch.0.join("second");
        for record in ["layers/key.json", "runs/2026-01-01-000000.jsonl"] {
            write_atomic(&second.join(record), b"{}").unwrap();
        }
        write_atomic(&second.join("layout"), b"2\n").unwrap();
        let Err(refused) = Store::open_at(&second) else { panic!("a store of layout 2 is refused") };
        let command = refused.fix.split('`').nth(1).unwrap();
        assert!(std::process::Command::new("sh").args(["-c", command]).status().unwrap().success());
        assert!(!second.join("runs").exists() && second.join("layers/key.json").exists(), "{command}");
        write_atomic(&scratch.0.join("first/layout"), b"4\n").unwrap();
        let Err(newer) = Store::open_at(scratch.0.join("first")) else { panic!("a newer layout is refused") };
        assert!(newer.fix.contains("of that layout"), "{}", newer.fix);
    }

    #[test]
    fn an_atomic_write_replaces_the_file_and_leaves_no_temporary() {
        let scratch = Scratch::new("atomic");
        let path = scratch.0.join("deep/record.json");
        write_atomic(&path, b"old").unwrap();
        write_atomic(&path, b"new").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn a_dropped_lock_is_free_while_a_copy_of_its_file_is_open() {
        let scratch = Scratch::new("store-lock");
        let store = Store::at(scratch.0.join("store"));
        let held = store.lock("key").unwrap();
        // The copy that a child forked on another thread holds until it runs its program.
        let copy = held.0.try_clone().unwrap();
        drop(held);
        assert!(store.try_lock("key").unwrap().is_some());
        drop(copy);
    }

    #[test]
    fn an_object_is_named_by_its_digest_and_read_only() {
        let scratch = Scratch::new("object");
        let store = Store::at(&scratch.0);
        let mut objects = Vec::new();
        for copy in ["a", "b"] {
            let file = store.partial(copy);
            write_atomic(&file, b"bytes").unwrap();
            let (sha256, size) = hash_file(&file).unwrap();
            assert_eq!((sha256.as_str(), size), (sha256_hex(b"bytes").as_str(), 5));
            objects.push(store.insert(&file, &sha256).unwrap());
            assert!(!file.exists());
        }
        assert_eq!(objects[0], objects[1], "the same bytes are one object");
        assert!(fs::metadata(&objects[0]).unwrap().permissions().readonly());
    }

    #[test]
    fn an_archive_file_on_another_file_system_is_a_symbolic_link_that_a_step_reads_through() {
        use std::os::unix::fs::MetadataExt;
        let scratch = Scratch::new("link-across");
        let other = Path::new("/dev/shm");
        let device = |path: &Path| fs::metadata(path).map(|metadata| metadata.dev()).ok();
        if device(other).is_none_or(|other| Some(other) == device(&scratch.0)) {
            eprintln!("skipped: /dev/shm is not another file system here");
            return;
        }
        let archived = other.join(format!("obc-data-link-across-{}", std::process::id()));
        write_atomic(&archived, b"far").unwrap();
        let store = Store::at(&scratch.0);
        let part = store.partial("far.archive");
        create_parent(&part).unwrap();
        link_archived(&archived, &part).unwrap();
        let sha256 = sha256_hex(b"far");
        let object = store.insert(&part, &sha256).unwrap();
        let linked = (fs::read_link(&object).ok(), readable(&object));
        fs::remove_file(&archived).unwrap();
        assert_eq!(linked, (Some(archived.clone()), Ok(archived)));
    }

    #[test]
    fn a_symbolic_link_object_stays_through_a_new_mode_or_hard_link_and_goes_when_its_file_is_replaced() {
        let scratch = Scratch::new("link-time");
        let store = Store::at(&scratch.0);
        let archived = scratch.0.join("archive/file");
        write_atomic(&archived, b"far").unwrap();
        let part = store.partial("far.archive");
        create_parent(&part).unwrap();
        symlink_archived(&archived, &fs::metadata(&archived).unwrap(), &part).unwrap();
        let sha256 = sha256_hex(b"far");
        store.insert(&part, &sha256).unwrap();
        let mut permissions = fs::metadata(&archived).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&archived, permissions).unwrap();
        fs::hard_link(&archived, scratch.0.join("archive/second")).unwrap();
        assert!(store.has(&sha256), "a new mode and a second hard link keep the object");

        // Other bytes of the same size, renamed over the file.
        write_atomic(&archived, b"FAR").unwrap();
        File::options().write(true).open(&archived).unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
        assert!(!store.has(&sha256), "the next fetch links the file again");
    }

    #[test]
    fn a_request_record_does_not_depend_on_the_order_of_its_params() {
        let scratch = Scratch::new("requested");
        let store = Store::at(&scratch.0);
        let pair = |name: &str, value: &str| (name.to_string(), value.to_string());
        let files = vec!["a.tif".to_string()];
        let record = Requested { version: "v1".into(), params: vec![pair("tile", "a"), pair("bbox", "1")], files };
        store.put_requested("land", &record).unwrap();
        let swapped = [pair("bbox", "1"), pair("tile", "a")];
        assert_eq!(store.requested("land", "v1", &swapped).unwrap(), Some(record.files.clone()));
        assert_eq!(store.requests("land", &swapped).unwrap(), [record]);
    }

    #[test]
    fn a_lock_waits_for_the_holder() {
        let scratch = Scratch::new("lock");
        let store = Store::at(&scratch.0);
        let held = store.lock("osm-planet@2026-10-04").unwrap();
        let acquired = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let _lock = store.lock("osm-planet@2026-10-04").unwrap();
                acquired.store(true, Ordering::SeqCst);
            });
            let _other = store.lock("osm-planet@2026-09-27").unwrap();
            std::thread::sleep(Duration::from_millis(100));
            assert!(!acquired.load(Ordering::SeqCst), "the second holder waits");
            drop(held);
        });
        assert!(acquired.load(Ordering::SeqCst));
    }
}
