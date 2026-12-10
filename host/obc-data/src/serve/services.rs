//! The services of a planner release: routing, search and downloads, as processes on this machine
//! that read the files of the release.

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::Value;

use super::{Fetched, Served};
use crate::release::{is_sha256, File as Named};
use crate::store::{hash_file, sha256_hex, Store};
use crate::target::Target;

pub struct Service {
    pub name: &'static str,
    /// The path of the service that the API path of a release gives after its name.
    pub path: &'static str,
    /// A GET that answers 200 once the service serves.
    ready: &'static str,
    /// Whether it stops the work of a request whose client leaves.
    pub cancels: bool,
}

/// The services of each planner release, in the order of their ports.
pub const SERVICES: [Service; 3] = [
    Service { name: "routing", path: "", ready: "/health", cancels: true },
    Service { name: "search", path: "/api/planner-search", ready: "/api/planner-search/status", cancels: false },
    Service { name: "downloads", path: "", ready: "/catalog", cancels: false },
];

/// The folders of a planner release that its services read.
const RUNTIME: [&str; 3] = ["routing", "search", "offline"];

/// The folder of the search cells of a planner release: a phone's offline download. The search
/// service reads the whole databases beside it.
const SEARCH_CELLS: &str = "search/tiles/";

/// The largest size of the prepared downloads of one planner release.
const DOWNLOADS_CACHE: u64 = 256 << 20;

/// The folder of an install that holds the routing package of format 10, which the installer of
/// the routing program writes.
const CELLS: &str = "route-cells";

/// The workers of that installer. They run at nice 10, so the services of the other releases keep
/// the CPUs.
const CELLS_THREADS: usize = 2;

/// Whether the file `name` of a planner release belongs to its routing package of format 10. The
/// installer reads these files from the store; they are not linked into `routing/`.
fn cells(name: &str) -> bool {
    name == "routing/directory.bin" || name == "routing/package.json" || name.starts_with("routing/objects/")
}

/// The repository whose code runs the search and downloads services, and the routing service.
pub struct Programs {
    root: PathBuf,
    routing: PathBuf,
    /// What each service reads: the service, a layer and its format.
    reads: Vec<(&'static str, String, u32)>,
    /// The workers of the routing program, by its own rule: `routing --workers`.
    workers: u64,
}

/// The requests that the search service answers at once (`planner/search/server.mjs`), and that
/// the downloads service gets at once.
const SLOTS: usize = 16;

/// Where the clients of a planner release reach its API and the objects of its target.
pub struct Origins {
    pub api: String,
    /// The URL of `objects/`.
    pub objects: String,
}

impl Programs {
    /// The programs, with the formats that each service prints with `--formats`: a JSON object of
    /// layer and format.
    pub fn new(root: PathBuf, routing: PathBuf) -> Result<Self, String> {
        let mut all = Vec::new();
        for (mut command, service) in commands(&root, &routing).into_iter().zip(&SERVICES) {
            let fail = |e: String| format!("the {} service does not give its formats: {e}", service.name);
            let output = command.arg("--formats").output().map_err(|e| fail(e.to_string()))?;
            if !output.status.success() {
                return Err(fail(String::from_utf8_lossy(&output.stderr).trim().to_string()));
            }
            let reads: BTreeMap<String, u32> =
                serde_json::from_slice(&output.stdout).map_err(|e| fail(e.to_string()))?;
            all.extend(reads.into_iter().map(|(layer, format)| (service.name, layer, format)));
        }
        let workers = workers(&routing)?;
        Ok(Self { root, routing, reads: all, workers })
    }

    /// The requests that each of the [`SERVICES`] takes at once.
    pub fn slots(&self) -> [usize; SERVICES.len()] {
        [self.workers as usize, SLOTS, SLOTS]
    }

    /// The format of each layer that the services read.
    pub fn formats(&self) -> BTreeMap<String, u32> {
        self.reads.iter().map(|(_, layer, format)| (layer.clone(), *format)).collect()
    }

    /// Programs that read these formats, for a test that starts no service. Its routing program
    /// installs a package as the marker `install.bin` alone, with the bytes of `directory.bin`: a
    /// new file, not a copy of the read-only object.
    #[cfg(test)]
    pub(crate) fn reading(reads: Vec<(&'static str, String, u32)>) -> Self {
        static INSTALLER: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        let routing = INSTALLER.get_or_init(|| {
            let path = std::env::temp_dir().join(format!("obc-data-test-installer-{}", std::process::id()));
            let script = "#!/bin/sh\n[ \"$2\" = --missing ] && { echo 0; exit 0; }\nmkdir -p \"$1\" && cat \"$3\" > \"$1/install.bin\"\n";
            fs::write(&path, script).unwrap();
            #[cfg(unix)]
            fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
            path
        });
        Self { root: PathBuf::new(), routing: routing.clone(), reads, workers: 1 }
    }
}

/// The command of each of the [`SERVICES`], before the arguments of a start.
fn commands(root: &Path, routing: &Path) -> [Command; 3] {
    let (mut search, mut downloads) = (Command::new("node"), Command::new("python3"));
    search.arg("server.mjs").current_dir(root.join("planner/search"));
    downloads.args(["-m", "tools.planner_downloads"]).current_dir(root);
    [Command::new(routing), search, downloads]
}

/// Refuse a release with a layer that its service reads in another format.
fn readable(programs: &Programs, served: &Served) -> Result<(), String> {
    for (service, layer, reads) in &programs.reads {
        if let Some(format) = served.formats.get(layer).filter(|format| *format != reads) {
            return Err(format!("needs a {service} service that reads {layer} format {format}; it reads {reads}"));
        }
    }
    Ok(())
}

/// One service of a planner release: a process on this machine. It stops when it drops.
pub struct Process {
    child: Child,
    port: u16,
    /// Its place in [`SERVICES`].
    service: usize,
    /// When it was asked to stop.
    signalled: Option<Instant>,
    /// The last line of its standard error, once it closes.
    said: Receiver<String>,
}

/// How many objects download at once. It hides the request time of objects of a few MB; 8
/// requests fill one link.
const PARALLEL: usize = 8;

/// The file that an install writes last. It holds the planner release id.
const MARKER: &str = "installed";

/// The free bytes of a file system for this user, and its size.
pub struct Disk {
    pub free: u64,
    pub size: u64,
}

/// The [`Disk`] that holds `path`.
#[cfg(unix)]
// The fields of `statvfs` are narrower than 64 bits on some systems.
#[allow(clippy::useless_conversion)]
pub fn disk(path: &Path) -> Result<Disk, String> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())?;
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: a valid C string, and statvfs fills `stat` when it returns 0.
    if unsafe { libc::statvfs(c.as_ptr(), stat.as_mut_ptr()) } != 0 {
        return Err(format!("{}: {}", path.display(), std::io::Error::last_os_error()));
    }
    // SAFETY: statvfs returned 0.
    let stat = unsafe { stat.assume_init() };
    let block = u64::from(stat.f_frsize);
    Ok(Disk { free: u64::from(stat.f_bavail) * block, size: u64::from(stat.f_blocks) * block })
}

#[cfg(not(unix))]
pub fn disk(_: &Path) -> Result<Disk, String> {
    Ok(Disk { free: u64::MAX, size: 0 })
}

/// Check that the services read the layers of `served` in their formats, then install its files in
/// `dir`, `<store>/serve/<target>/<planner id>/`. An install with a marker stays as it is. Else the
/// folder loses its content except [`CELLS`], `store` gets the document of the planner release, its
/// step indexes and the directory and `package.json` of a routing package of format 10 from
/// `target`, the disk check compares the bytes that the install needs with `disk` of `store`, and
/// the missing objects download before [`install`]. It stops between two files when `wanted` is
/// false or serve stops.
pub fn fetch(
    programs: &Programs,
    store: &Store,
    target: &Target,
    served: &Served,
    dir: &Path,
    wanted: &AtomicBool,
    disk: &dyn Fn(&Path) -> Result<Disk, String>,
) -> Fetched {
    let go = || match () {
        _ if !wanted.load(Ordering::Relaxed) => Err("no release of the target names it any more".to_string()),
        _ if crate::fetch::http::stopped() => Err("serve stops".to_string()),
        _ => Ok(()),
    };
    let fetched = || {
        readable(programs, served)?;
        if installed(dir) {
            return Ok(Fetched::Installed);
        }
        clear(dir)?;
        let document = &served.document;
        download(store, target, vec![(document.key.clone(), document.sha256.clone())], &go)?;
        let document = read(store, document)?;
        let indexes = indexes(&document, runs)?.into_iter();
        download(
            store,
            target,
            indexes.map(|index| (format!("objects/{}", index.sha256), index.sha256)).collect(),
            &go,
        )?;
        let runtime = runtime(store, &document)?;
        let package = package(&runtime)?;
        let first = [&package.directory, &package.info].map(|sha256| (format!("objects/{sha256}"), sha256.clone()));
        download(store, target, first.to_vec(), &go)?;
        let installed = package.missing(&programs.routing, store, &dir.join(CELLS))?;
        let missing: BTreeMap<&str, u64> = (runtime.iter())
            .filter(|(_, entry)| !store.has(&entry.transport.sha256))
            .map(|(_, entry)| (entry.transport.sha256.as_str(), entry.transport.bytes))
            .collect();
        let decoded = runtime.iter().filter(|(_, entry)| entry.transport.encoding != "identity");
        let Disk { free, size } = disk(store.root())?;
        // The reserve keeps room for the logs, the downloads cache and the file system itself.
        let need =
            missing.values().sum::<u64>() + decoded.map(|(_, entry)| entry.bytes).sum::<u64>() + installed + size / 20;
        if need > free {
            return Ok(Fetched::NoRoom { need, free });
        }
        let missing = missing.keys().map(|sha256| (format!("objects/{sha256}"), sha256.to_string())).collect();
        download(store, target, missing, &go)?;
        install(store, dir, served, &runtime, (programs.routing.as_path(), &package), &go)?;
        Ok(Fetched::Installed)
    };
    fetched().unwrap_or_else(Fetched::Failed)
}

/// Give `store` each of `objects`, a key on `target` and its object, that it lacks, with
/// [`PARALLEL`] downloads at once. The first error stops the others at their next object.
fn download(
    store: &Store,
    target: &Target,
    objects: Vec<(String, String)>,
    go: &(dyn Fn() -> Result<(), String> + Sync),
) -> Result<(), String> {
    let missing: Vec<(String, String)> = objects.into_iter().filter(|(_, sha256)| !store.has(sha256)).collect();
    let (next, failed) = (AtomicUsize::new(0), Mutex::new(None));
    std::thread::scope(|scope| {
        for _ in 0..PARALLEL.min(missing.len()) {
            scope.spawn(|| {
                while failed.lock().unwrap().is_none() {
                    let Some((key, sha256)) = missing.get(next.fetch_add(1, Ordering::Relaxed)) else { return };
                    let downloaded = go().and_then(|()| {
                        target.download(key, sha256, store)?.map(drop).ok_or_else(|| format!("the target has no {key}"))
                    });
                    if let Err(e) = downloaded {
                        failed.lock().unwrap().get_or_insert(e);
                    }
                }
            });
        }
    });
    failed.into_inner().unwrap().map_or(Ok(()), Err)
}

/// The key on the target and the object of each file that the services of `served` read: its
/// document, once `store` has it the step indexes that it names for [`RUNTIME`], and once `store`
/// has those each file of [`runtime`].
fn objects(store: &Store, served: &Served) -> Result<Vec<(String, String)>, String> {
    let document = &served.document;
    let mut objects = vec![(document.key.clone(), document.sha256.clone())];
    if !store.has(&document.sha256) {
        return Ok(objects);
    }
    let document = read(store, document)?;
    let indexes = indexes(&document, runs)?;
    let complete = indexes.iter().all(|index| store.has(&index.sha256));
    objects.extend(indexes.into_iter().map(|index| (format!("objects/{}", index.sha256), index.sha256)));
    if complete {
        let runtime = runtime(store, &document)?.into_iter().map(|(_, entry)| entry.transport.sha256);
        objects.extend(runtime.map(|sha256| (format!("objects/{sha256}"), sha256)));
    }
    Ok(objects)
}

/// Delete from `store`, the store of a follower of `target`, each object and each unfinished
/// download that the services of none of `wanted` read. A `gzip` object and a file of the routing
/// package of format 10 of a release with an install in `work` go too: its install holds the
/// decoded file. Any other `identity` object is a link that takes no space, and the next release can
/// need it.
pub fn prune(store: &Store, target: &Target, work: &Path, wanted: &[&Served]) -> Result<(), String> {
    let mut keep = Vec::new();
    for served in wanted {
        let mut objects = objects(store, served)?;
        if installed(&work.join(&served.planner)) {
            let runtime = runtime(store, &read(store, &served.document)?)?;
            let decoded: HashSet<String> = (runtime.into_iter())
                .filter(|(name, entry)| entry.transport.encoding != "identity" || cells(name))
                .map(|(_, entry)| entry.transport.sha256)
                .collect();
            objects.retain(|(_, sha256)| !decoded.contains(sha256));
        }
        keep.extend(objects);
    }
    // A download names its file in `partial/` by the URL of an R2 target, or by the object.
    let part = |(key, sha256): &(String, String)| match target {
        Target::R2(remote) => crate::fetch::http::key(&remote.url(key)),
        Target::Dir(_) => sha256.clone(),
    };
    let parts: Vec<String> = keep.iter().map(part).collect();
    crate::store::gc::keep_only(store, &keep.into_iter().map(|(_, sha256)| sha256).collect(), &parts)
}

/// Delete each folder in `work` whose name `keep` does not take.
pub fn uninstall(work: &Path, keep: impl Fn(&str) -> bool) -> Result<(), String> {
    let Ok(folders) = fs::read_dir(work) else { return Ok(()) };
    for folder in folders {
        let path = folder.map_err(|e| format!("{}: {e}", work.display()))?.path();
        if !path.file_name().and_then(|name| name.to_str()).is_some_and(&keep) {
            fs::remove_dir_all(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// Delete the folder `dir`; whether it was there.
pub fn remove(dir: &Path) -> Result<bool, String> {
    match fs::remove_dir_all(dir) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{}: {e}", dir.display())),
    }
}

/// Start the service `service` of [`SERVICES`] of the planner release `served`, installed in `dir`,
/// on a free port of this machine. The routing service gets the folder [`CELLS`] as its argument.
pub fn start(
    programs: &Programs,
    dir: &Path,
    served: &Served,
    origins: &Origins,
    service: usize,
) -> Result<Process, String> {
    let port = free_port()?;
    let mut command = commands(&programs.root, &programs.routing).into_iter().nth(service).expect("a service");
    match SERVICES[service].name {
        "routing" => {
            command.arg(dir.join(CELLS)).env("ROUTE_LISTEN", format!("127.0.0.1:{port}")).env_remove("ROUTE_ORIGIN")
        }
        "search" => {
            let document = dir.join("release.json");
            let read = fs::read(&document).map_err(|e| format!("{}: {e}", document.display()))?;
            let document: Value = serde_json::from_slice(&read).map_err(|e| format!("{}: {e}", document.display()))?;
            let region = document["region"].as_str().ok_or("the planner release has no region")?;
            command
                .env("OBC_SEARCH_DATA", dir.join("search"))
                .env("OBC_SEARCH_PORT", port.to_string())
                .env("OBC_SEARCH_REGIONS", region)
                .env_remove("OBC_SEARCH_ORIGINS")
        }
        _ => command
            .arg("--source")
            .arg(dir.join("offline"))
            .arg("--cache")
            .arg(dir.join("downloads"))
            .args(["--max-cache-bytes", &DOWNLOADS_CACHE.to_string(), "--port", &port.to_string()])
            .args(["--public-url", &format!("{}/planner-api/releases/{}/downloads", origins.api, served.planner)])
            .args(["--objects-url", &origins.objects]),
    };
    let name = SERVICES[service].name;
    #[cfg(target_os = "linux")]
    limit(&mut command, name, programs.workers);
    let mut child =
        spawn(command.stderr(Stdio::piped())).map_err(|e| format!("cannot start the {name} service: {e}"))?;
    let said = crate::engine::copy_lines(child.stderr.take(), "");
    Ok(Process { child, port, service, signalled: None, said })
}

/// The workers of the routing program `routing`, by its own rule: `routing --workers`.
fn workers(routing: &Path) -> Result<u64, String> {
    let output = Command::new(routing).arg("--workers").output();
    let output = output.map_err(|e| format!("the routing service gives no worker count: {e}"))?;
    let count = output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().parse().ok());
    count.flatten().ok_or_else(|| {
        format!("the routing service gives no worker count: {}", String::from_utf8_lossy(&output.stderr).trim())
    })
}

/// Keep one service that grows from taking the memory of the unit from the routing service. The
/// RSS of a routing service that maps the files of `route-cells/` counts its mapped pages, so the
/// kernel would kill it first when the unit runs out of memory: search and downloads get
/// `oom_score_adj` 1000, which the kernel kills before it. A routing service that maps the files
/// gets `RLIMIT_DATA` of 1 GiB for each of its `workers` and 1 GiB for the shared part; the limit
/// counts its private writable memory, not the read-only maps of the files.
#[cfg(target_os = "linux")]
fn limit(command: &mut Command, service: &str, workers: u64) {
    use std::os::unix::process::CommandExt;
    match service {
        "routing" => {
            let bytes = ((workers + 1) << 30) as libc::rlim_t;
            let limit = libc::rlimit { rlim_cur: bytes, rlim_max: bytes };
            // SAFETY: setrlimit is async-signal-safe, and the closure allocates nothing.
            unsafe {
                command.pre_exec(move || match libc::setrlimit(libc::RLIMIT_DATA, &limit) {
                    0 => Ok(()),
                    _ => Err(std::io::Error::last_os_error()),
                });
            }
        }
        "search" | "downloads" => {
            // SAFETY: open, write and close are async-signal-safe, and the closure allocates nothing.
            unsafe {
                command.pre_exec(|| {
                    let file = libc::open(c"/proc/self/oom_score_adj".as_ptr(), libc::O_WRONLY);
                    if file < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                    let written = libc::write(file, b"1000".as_ptr().cast(), 4);
                    libc::close(file);
                    match written {
                        4 => Ok(()),
                        _ => Err(std::io::Error::last_os_error()),
                    }
                });
            }
        }
        _ => {}
    }
}

/// Install the files `runtime` of the planner release of `served` in `dir` from the objects that
/// [`fetch`] gave `store`: each file, then with the installer of the routing program the routing
/// package of format 10 in [`CELLS`], then the document as `release.json`, then the marker, after
/// the data of the file system is on the disk. It stops between two files when `go` fails.
fn install(
    store: &Store,
    dir: &Path,
    served: &Served,
    runtime: &[(String, Entry)],
    (routing, package): (&Path, &Package),
    go: &dyn Fn() -> Result<(), String>,
) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", dir.display());
    fs::create_dir_all(dir).map_err(fail)?;
    materialize(store, runtime, dir, go)?;
    package.install(routing, store, &dir.join(CELLS), go)?;
    crate::target::link(&store.object(&served.document.sha256), &dir.join("release.json")).map_err(fail)?;
    let folder = File::open(dir).map_err(fail)?;
    sync(&folder).map_err(fail)?;
    let part = crate::target::part(&dir.join(MARKER));
    let mut marker = File::options().write(true).create_new(true).open(&part).map_err(fail)?;
    std::io::Write::write_all(&mut marker, served.planner.as_bytes()).map_err(fail)?;
    marker.sync_all().map_err(fail)?;
    fs::rename(&part, dir.join(MARKER)).map_err(fail)?;
    folder.sync_all().map_err(fail)
}

/// Write the data of the file system of `folder` to the disk.
fn sync(folder: &File) -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        // SAFETY: an open descriptor.
        if unsafe { libc::syncfs(folder.as_raw_fd()) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        let _ = folder;
        // SAFETY: no arguments.
        unsafe { libc::sync() };
    }
    #[cfg(not(unix))]
    let _ = folder;
    Ok(())
}

/// Whether `dir` holds a complete install: a marker that names the folder.
pub fn installed(dir: &Path) -> bool {
    let name = dir.file_name().and_then(|name| name.to_str());
    fs::read_to_string(dir.join(MARKER)).is_ok_and(|marker| Some(marker.as_str()) == name)
}

/// Start `command` in a process group of its own, which [`stop`] stops. It writes its log to
/// standard error, as `obc data` does.
pub fn spawn(command: &mut Command) -> std::io::Result<Child> {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    // A child stops when `obc data serve` ends without stopping it, such as on SIGKILL. The signal
    // comes when the thread that spawned the child ends, and the threads that spawn live until then.
    #[cfg(target_os = "linux")]
    // SAFETY: prctl is async-signal-safe, and the closure allocates nothing.
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(command, || {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    command.stdout(std::io::stderr()).spawn()
}

impl super::Process for Process {
    fn ready(&mut self) -> Result<bool, String> {
        if let Some(stopped) = self.stopped() {
            return Err(stopped);
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .proxy(None)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(2)))
            .build()
            .into();
        let service = &SERVICES[self.service];
        let Ok(mut response) = agent.get(format!("http://127.0.0.1:{}{}", self.port, service.ready)).call() else {
            return Ok(false);
        };
        let body = response.body_mut().read_to_string().unwrap_or_default();
        // Search answers before its query model loads.
        let model = serde_json::from_str::<Value>(&body).is_ok_and(|status| status["parser"]["ready"] == true);
        Ok(response.status() == 200 && (service.name != "search" || model))
    }

    fn port(&self) -> u16 {
        self.port
    }

    fn stopped(&mut self) -> Option<String> {
        let name = SERVICES[self.service].name;
        match self.child.try_wait() {
            Ok(None) => None,
            Ok(Some(status)) => {
                let said = crate::engine::last_line(status, &self.said).map(|said| format!(": {said}"));
                let said = said.unwrap_or_default();
                Some(format!("the {name} service stopped: {status}{said}"))
            }
            Err(e) => Some(format!("the {name} service: {e}")),
        }
    }

    fn signal(&mut self) {
        if self.signalled.is_none() && running(&mut self.child) {
            signal(&mut self.child, false);
        }
        self.signalled.get_or_insert_with(Instant::now);
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        super::Process::signal(self);
        end(&mut self.child, self.signalled.unwrap_or_else(Instant::now));
    }
}

/// Ask the process group of each child to stop, and kill those that still run after five seconds.
pub fn stop(children: &mut [Child]) {
    for child in children.iter_mut() {
        if running(child) {
            signal(child, false);
        }
    }
    let signalled = Instant::now();
    for child in children {
        end(child, signalled);
    }
}

/// A child that was waited for may have a new process at its id: only a running child gets a signal.
fn running(child: &mut Child) -> bool {
    matches!(child.try_wait(), Ok(None))
}

/// Wait for `child`, asked to stop at `signalled`, and kill it when it still runs five seconds later.
fn end(child: &mut Child, signalled: Instant) {
    let deadline = signalled + Duration::from_secs(5);
    while Instant::now() < deadline && running(child) {
        std::thread::sleep(Duration::from_millis(50));
    }
    if running(child) {
        signal(child, true);
    }
    let _ = child.wait();
}

#[cfg(unix)]
fn signal(child: &mut Child, kill: bool) {
    // SAFETY: the group of a running child that leads it.
    unsafe { libc::kill(-(child.id() as libc::pid_t), if kill { libc::SIGKILL } else { libc::SIGTERM }) };
}

#[cfg(not(unix))]
fn signal(child: &mut Child, _kill: bool) {
    let _ = child.kill();
}

/// A port of this machine that is free now.
pub fn free_port() -> Result<u16, String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| format!("no free port: {e}"))?;
    Ok(listener.local_addr().map_err(|e| e.to_string())?.port())
}

#[derive(Deserialize)]
struct Entry {
    bytes: u64,
    sha256: String,
    transport: Transport,
}

#[derive(Deserialize)]
struct Transport {
    bytes: u64,
    sha256: String,
    encoding: String,
}

/// The document of a planner release, from `store`.
fn read(store: &Store, document: &Named) -> Result<Value, String> {
    if !is_sha256(&document.sha256) {
        return Err(format!("{} names no object", document.key));
    }
    let path = store.object(&document.sha256);
    let read = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_slice(&read).map_err(|e| format!("{}: {e}", document.key))
}

/// Whether the services read the files of the folder `folder` of a planner release.
fn runs(folder: &str) -> bool {
    RUNTIME.contains(&folder)
}

/// A step index that the document of a planner release of format 2 names in `indexes`.
pub struct Index {
    pub step: String,
    pub bytes: u64,
    pub sha256: String,
}

/// The step indexes of the planner release `document` that list a file of a folder that `wanted`
/// takes. A document of format 1 names none: it lists each file in `files`.
pub fn indexes(document: &Value, wanted: impl Fn(&str) -> bool) -> Result<Vec<Index>, String> {
    #[derive(Deserialize)]
    struct Named {
        bytes: u64,
        sha256: String,
        folders: Vec<String>,
    }
    match document["format"].as_u64() {
        Some(1) => Ok(Vec::new()),
        Some(2) => {
            let named: BTreeMap<String, Named> =
                serde_json::from_value(document["indexes"].clone()).map_err(|e| format!("indexes: {e}"))?;
            let named = named.into_iter().filter(|(_, index)| index.folders.iter().any(|folder| wanted(folder)));
            named
                .map(|(step, Named { bytes, sha256, .. })| match is_sha256(&sha256) {
                    true => Ok(Index { step, bytes, sha256 }),
                    false => Err(format!("the index of {step} names no object")),
                })
                .collect()
        }
        _ => Err(format!("the planner release has the format {}, not 1 or 2", document["format"])),
    }
}

/// The entry of each file of the planner release `document` whose first folder `wanted` takes:
/// from the step [`indexes`], which `read` gives, and from `files`. Each index must have the size
/// and the SHA-256 that the document gives.
pub fn files(
    document: &Value,
    wanted: impl Fn(&str) -> bool,
    read: impl Fn(&Index) -> Result<Vec<u8>, String>,
) -> Result<BTreeMap<String, Value>, String> {
    let mut files = BTreeMap::new();
    let mut add = |listed: &Value, of: &str| {
        let listed = listed.as_object().ok_or_else(|| format!("{of} has no files"))?;
        let taken = listed.iter().filter(|(name, _)| wanted(name.split('/').next().unwrap_or_default()));
        files.extend(taken.map(|(name, entry)| (name.clone(), entry.clone())));
        Ok::<_, String>(())
    };
    for index in indexes(document, &wanted)? {
        let bytes = read(&index)?;
        if bytes.len() as u64 != index.bytes || sha256_hex(&bytes) != index.sha256 {
            return Err(format!("the index of {} is not the one of the planner release", index.step));
        }
        let parsed: Value = serde_json::from_slice(&bytes).map_err(|e| format!("the index of {}: {e}", index.step))?;
        add(&parsed["files"], &format!("the index of {}", index.step))?;
    }
    add(&document["files"], "the planner release")?;
    Ok(files)
}

/// Each file under [`RUNTIME`] but [`SEARCH_CELLS`] of the planner release whose document is
/// `document`, with its step indexes from `store`.
fn runtime(store: &Store, document: &Value) -> Result<Vec<(String, Entry)>, String> {
    let read = |index: &Index| {
        let path = store.object(&index.sha256);
        fs::read(&path).map_err(|e| format!("the index of {}: {}: {e}", index.step, path.display()))
    };
    files(document, runs, read)?
        .into_iter()
        .filter(|(name, _)| !name.starts_with(SEARCH_CELLS))
        .map(|(name, entry)| {
            crate::r2::check_key(&name)?;
            let entry: Entry = serde_json::from_value(entry).map_err(|e| format!("{name}: {e}"))?;
            match is_sha256(&entry.transport.sha256) {
                true => Ok((name, entry)),
                false => Err(format!("{name} names no object")),
            }
        })
        .collect()
}

/// Install each file of `runtime`, the files under [`RUNTIME`] of a planner release, in `dir`, from
/// the objects of `store`, while `go` passes. A gzip object is decoded; each file must have the
/// SHA-256 of the release. The files of the routing package of format 10 are left to its installer.
fn materialize(
    store: &Store,
    runtime: &[(String, Entry)],
    dir: &Path,
    go: &dyn Fn() -> Result<(), String>,
) -> Result<(), String> {
    for (name, entry) in runtime.iter().filter(|(name, _)| !cells(name)) {
        go()?;
        let (object, path) = (store.object(&entry.transport.sha256), dir.join(name));
        fs::create_dir_all(path.parent().expect("a file has a folder")).map_err(|e| e.to_string())?;
        let written = match entry.transport.encoding.as_str() {
            "identity" => crate::target::link(&object, &path),
            "gzip" => decode(&object, &path, entry.bytes),
            other => return Err(format!("{name} has the encoding `{other}`")),
        };
        written.map_err(|e| format!("{name} from {}: {e}", object.display()))?;
        if hash_file(&path)? != (entry.sha256.clone(), entry.bytes) {
            return Err(format!("{name} from {} is not the file of the planner release", object.display()));
        }
    }
    Ok(())
}

/// Decode the gzip object `object` to a new file under a [`crate::target::part`] name, then
/// rename it to `path`: nothing opens an existing file for writing.
fn decode(object: &Path, path: &Path, bytes: u64) -> std::io::Result<()> {
    let part = crate::target::part(path);
    let written = File::open(object).and_then(|object| {
        let mut file = File::options().write(true).create_new(true).open(&part)?;
        // A larger output is not the file of the release.
        std::io::copy(&mut std::io::Read::take(flate2::read::GzDecoder::new(object), bytes + 1), &mut file).map(drop)
    });
    let renamed = written.and_then(|()| fs::rename(&part, path));
    if renamed.is_err() {
        let _ = fs::remove_file(&part);
    }
    renamed
}

/// The routing package of format 10 of a planner release: the objects of its `directory.bin` and
/// `package.json`.
struct Package {
    directory: String,
    info: String,
}

/// The [`Package`] of `runtime`, the files under [`RUNTIME`] of a planner release.
fn package(runtime: &[(String, Entry)]) -> Result<Package, String> {
    let object = |name: &str| runtime.iter().find(|(file, _)| file == name).map(|(_, entry)| &entry.transport.sha256);
    match (object("routing/directory.bin"), object("routing/package.json")) {
        (Some(directory), Some(info)) => Ok(Package { directory: directory.clone(), info: info.clone() }),
        (None, _) => Err("the planner release has no routing package".into()),
        (Some(_), None) => Err("the routing package has routing/directory.bin and no routing/package.json".into()),
    }
}

impl Package {
    /// The arguments of the installer of the routing program `routing` for `target`: the folder, the
    /// action and the directory and `package.json` in `store`.
    fn command(&self, routing: &Path, store: &Store, target: &Path, action: &str) -> Command {
        let mut command = Command::new(routing);
        command.arg(target).arg(action).arg(store.object(&self.directory)).arg(store.object(&self.info));
        command
    }

    /// The installed bytes of the files of all cells and profile groups that `target` lacks.
    fn missing(&self, routing: &Path, store: &Store, target: &Path) -> Result<u64, String> {
        let output = (self.command(routing, store, target, "--missing").output())
            .map_err(|e| format!("cannot start the installer of the routing cells: {e}"))?;
        if !output.status.success() {
            let said = String::from_utf8_lossy(&output.stderr);
            let last = said.lines().map(str::trim).rfind(|line| !line.is_empty() && output.status.code().is_some());
            return Err(failed(output.status, last.map(String::from)));
        }
        let said = String::from_utf8_lossy(&output.stdout);
        said.trim().parse().map_err(|_| format!("the installer of the routing cells gives no byte count: {said}"))
    }

    /// Install all cells and profile groups in `target` from the objects of `store`, in a process at
    /// nice 10 or more whose installer drops each file from the page cache after its sync, so that the
    /// install does not evict the files of the serving release. It stops when `go` fails; the next
    /// call goes on from the complete files. An object that the installer refuses leaves the store,
    /// so that the next fetch downloads it again.
    fn install(
        &self,
        routing: &Path,
        store: &Store,
        target: &Path,
        go: &dyn Fn() -> Result<(), String>,
    ) -> Result<(), String> {
        let mut command = self.command(routing, store, target, "--install");
        command.arg(store.root().join("objects")).arg(CELLS_THREADS.to_string()).stderr(Stdio::piped());
        #[cfg(unix)]
        // SAFETY: getpriority and setpriority are plain system calls that take no lock, and the
        // closure allocates nothing.
        unsafe {
            std::os::unix::process::CommandExt::pre_exec(&mut command, || {
                // An unprivileged process may not lower its nice value (EACCES), so a follower at
                // nice 10 or more keeps its own.
                if libc::getpriority(libc::PRIO_PROCESS, 0) >= 10 {
                    return Ok(());
                }
                match libc::setpriority(libc::PRIO_PROCESS, 0, 10) {
                    0 => Ok(()),
                    _ => Err(std::io::Error::last_os_error()),
                }
            });
        }
        let mut child =
            spawn(&mut command).map_err(|e| format!("cannot start the installer of the routing cells: {e}"))?;
        let said = crate::engine::copy_lines(child.stderr.take(), "");
        let status = loop {
            if let Err(e) = go() {
                let _ = child.kill();
                let _ = child.wait();
                return Err(e);
            }
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                Err(e) => return Err(format!("the installer of the routing cells: {e}")),
            }
        };
        let last = crate::engine::last_line(status, &said);
        if status.success() {
            return Ok(());
        }
        let object = last.as_deref().and_then(|line| line.strip_prefix("object ")?.split(':').next());
        if let Some(object) = object.filter(|object| status.code() == Some(OBJECT) && is_sha256(object)) {
            let _ = fs::remove_file(store.object(object));
        }
        Err(failed(status, last))
    }
}

/// The exit status of the installer of the routing cells when a published object is missing or
/// damaged. Its last line is then `object <SHA-256>: <why>`.
const OBJECT: i32 = 3;

/// Why the installer of the routing cells failed: its exit status and its last line, if any.
fn failed(status: std::process::ExitStatus, last: Option<String>) -> String {
    match last {
        Some(last) => format!("the routing cells ({status}): {last}"),
        None => format!("the routing cells: {status}"),
    }
}

/// Delete the content of `dir`, a folder without the marker of an install, except [`CELLS`]: its
/// installer goes on from the complete files.
fn clear(dir: &Path) -> Result<(), String> {
    let Ok(entries) = fs::read_dir(dir) else { return Ok(()) };
    for entry in entries {
        let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
        let path = entry.path();
        let removed = match entry.file_type().map_err(|e| format!("{}: {e}", path.display()))?.is_dir() {
            _ if entry.file_name() == CELLS => continue,
            true => fs::remove_dir_all(&path),
            false => fs::remove_file(&path),
        };
        removed.map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use serde_json::json;

    use super::*;
    use crate::store::sha256_hex;
    use crate::store::tests::Scratch;

    #[test]
    fn a_release_in_a_format_that_a_service_does_not_read_starts_nothing() {
        let scratch = Scratch::new("serve-formats");
        let reads = vec![
            ("routing", "planner/routing".into(), 9),
            ("search", "planner/index".into(), 3),
            ("downloads", "planner/index".into(), 3),
        ];
        let programs = Programs::reading(reads);
        let served = |routing, index| Served {
            id: "b".repeat(64),
            planner: "a".repeat(64),
            document: Named {
                key: format!("releases/{}/release.json", "a".repeat(64)),
                size: 0,
                sha256: "c".repeat(64),
            },
            pointers: BTreeMap::new(),
            formats: [("planner/routing".into(), routing), ("planner/index".into(), index)].into(),
        };
        let store = Store::at(scratch.0.join("store"));
        let target = Target::Dir(scratch.0.join("target"));
        let dir = scratch.0.join("work").join("a".repeat(64));
        let Fetched::Failed(refused) =
            fetch(&programs, &store, &target, &served(10, 3), &dir, &AtomicBool::new(true), &|_| unreachable!())
        else {
            panic!("the release starts")
        };
        assert_eq!(refused, "needs a routing service that reads planner/routing format 10; it reads 9");
        assert!(!store.root().exists(), "nothing downloads");
        let index = readable(&programs, &served(9, 4)).unwrap_err();
        assert_eq!(index, "needs a search service that reads planner/index format 4; it reads 3");
        assert!(readable(&programs, &served(9, 3)).is_ok());
    }

    /// The planner catalog reads the previous release of a target with `files` too: before its
    /// first update after format 2, that release has format 1.
    #[test]
    fn the_files_of_a_planner_release_of_format_1_are_its_files() {
        let entry = json!({"bytes": 1});
        let document = json!({"format": 1, "files": {"maps/basemap.json": entry, "routing/blocks.json": entry}});
        let unread = |index: &Index| -> Result<Vec<u8>, String> { panic!("{} is read", index.step) };
        let all = files(&document, |_| true, unread).unwrap();
        assert_eq!(all.keys().collect::<Vec<_>>(), ["maps/basemap.json", "routing/blocks.json"]);
        assert_eq!(all["maps/basemap.json"], entry);
        let refused = files(&json!({"format": 3, "files": {}}), |_| true, unread).unwrap_err();
        assert_eq!(refused, "the planner release has the format 3, not 1 or 2");
    }

    #[test]
    fn the_files_of_a_planner_release_come_from_its_objects() {
        let scratch = Scratch::new("serve-materialize");
        let target = scratch.0.join("target");
        let object = |bytes: &[u8]| {
            let sha256 = sha256_hex(bytes);
            fs::create_dir_all(target.join("objects")).unwrap();
            fs::write(target.join("objects").join(&sha256), bytes).unwrap();
            sha256
        };
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(b"places").unwrap();
        let (pages, places) = (object(b"pages"), object(&encoder.finish().unwrap()));
        let (directory, info) = (object(b"directory"), object(b"{}"));
        let entry = |bytes: &[u8], transport: &str, encoding: &str| {
            let (sha256, size) =
                (sha256_hex(bytes), fs::metadata(target.join("objects").join(transport)).map_or(0, |m| m.len()));
            json!({"bytes": bytes.len(), "sha256": sha256, "transport": {"bytes": size, "sha256": transport, "encoding": encoding}})
        };
        let mut document = json!({"format": 1, "region": "test", "files": {
            "offline/pages.bin": entry(b"pages", &pages, "identity"),
            "routing/directory.bin": entry(b"directory", &directory, "identity"),
            "routing/package.json": entry(b"{}", &info, "identity"),
            "search/pois/test.sqlite": entry(b"places", &places, "gzip"),
            "search/tiles/pois/9-1-1.sqlite": entry(b"cell", &"1".repeat(64), "identity"),
            "maps/basemap.json": entry(b"basemap", &"0".repeat(64), "identity"),
        }});
        let release = |document: &Value| {
            let bytes = serde_json::to_vec(document).unwrap();
            let key = format!("releases/{}/release.json", sha256_hex(&bytes));
            fs::create_dir_all(target.join(&key).parent().unwrap()).unwrap();
            fs::write(target.join(&key), &bytes).unwrap();
            Named { key, size: bytes.len() as u64, sha256: sha256_hex(&bytes) }
        };
        let (store, dir_target) = (Store::at(scratch.0.join("store")), Target::Dir(target.clone()));
        let served = |document: &Named| Served {
            id: String::new(),
            planner: String::new(),
            document: document.clone(),
            pointers: BTreeMap::new(),
            formats: BTreeMap::new(),
        };
        let disk = |_: &Path| Ok(Disk { free: u64::MAX, size: 0 });
        let fetched = |document: &Named, dir: &Path, wanted: bool| {
            let programs = Programs::reading(Vec::new());
            match fetch(&programs, &store, &dir_target, &served(document), dir, &AtomicBool::new(wanted), &disk) {
                Fetched::Installed => Ok(()),
                Fetched::Failed(e) => Err(e),
                Fetched::NoRoom { .. } => panic!("the disk has room"),
            }
        };
        let materialize = |document: &Named, dir: &Path| fetched(document, dir, true);
        let named = release(&document);
        let unwanted = fetched(&named, &scratch.0.join("unwanted"), false);
        assert_eq!(unwanted.unwrap_err(), "no release of the target names it any more");
        assert!(!store.object(&named.sha256).exists(), "a download that no release wants stops at its next object");
        let dir = scratch.0.join("work");
        materialize(&named, &dir).unwrap();
        assert_eq!(fs::read(dir.join("offline/pages.bin")).unwrap(), b"pages");
        assert_eq!(fs::read(dir.join("search/pois/test.sqlite")).unwrap(), b"places");
        assert!(!dir.join("maps").exists(), "no service reads the maps");
        assert!(!dir.join("search/tiles").exists(), "the search service reads no cell of a phone");
        assert!(dir.join("route-cells/install.bin").is_file() && !dir.join("routing").exists());
        let mut without = document.clone();
        without["files"].as_object_mut().unwrap().retain(|name, _| !name.starts_with("routing/"));
        let refused = materialize(&release(&without), &scratch.0.join("without")).unwrap_err();
        assert_eq!(refused, "the planner release has no routing package");

        // Format 2 names the step indexes. The follower reads only those of the folders of its services:
        // the target has no index of the maps.
        let index = serde_json::to_vec(&json!({"files": {
            "offline/pages.bin": entry(b"pages", &pages, "identity"),
            "routing/directory.bin": entry(b"directory", &directory, "identity"),
            "routing/package.json": entry(b"{}", &info, "identity"),
        }}));
        let index = index.unwrap();
        let routing = object(&index);
        let step = |bytes: usize, sha256: &str, folders: &[&str]| json!({"bytes": bytes, "sha256": sha256, "folders": folders});
        let mut indexed = json!({"format": 2, "region": "test", "indexes": {
            "planner/routing/grid": step(index.len(), &routing, &["routing"]),
            "planner/maps/grid": step(1, &"d".repeat(64), &["maps"])},
            "files": {"search/pois/test.sqlite": entry(b"places", &places, "gzip")}});
        let (indexed_release, dir) = (release(&indexed), scratch.0.join("indexed"));
        materialize(&indexed_release, &dir).unwrap();
        assert_eq!(fs::read(dir.join("offline/pages.bin")).unwrap(), b"pages");
        assert_eq!(fs::read(dir.join("search/pois/test.sqlite")).unwrap(), b"places");
        let kept = objects(&store, &served(&indexed_release)).unwrap();
        assert!(kept.contains(&(format!("objects/{routing}"), routing.clone())), "prune keeps the index");
        indexed["indexes"]["planner/routing/grid"]["bytes"] = json!(index.len() + 1);
        let refused = materialize(&release(&indexed), &scratch.0.join("changed")).unwrap_err();
        assert!(refused.contains("not the one of the planner release"), "{refused}");

        // An existing file is never opened for writing: it can be a link to an object of the store.
        let (object, again) = (scratch.0.join("object"), scratch.0.join("again"));
        fs::write(&object, b"store object").unwrap();
        for name in ["offline/pages.bin", "search/pois/test.sqlite"] {
            fs::create_dir_all(again.join(name).parent().unwrap()).unwrap();
            fs::hard_link(&object, again.join(name)).unwrap();
        }
        let files = runtime(&store, &read(&store, &named).unwrap()).unwrap();
        assert!(super::materialize(&store, &files, &again, &|| Ok(())).unwrap_err().contains("exists"));
        fs::remove_file(again.join("offline/pages.bin")).unwrap();
        super::materialize(&store, &files, &again, &|| Ok(())).unwrap();
        assert_eq!(fs::read(again.join("search/pois/test.sqlite")).unwrap(), b"places");
        assert_eq!(fs::read(&object).unwrap(), b"store object");

        document["files"]["offline/pages.bin"]["sha256"] = json!("b".repeat(64));
        let refused = materialize(&release(&document), &scratch.0.join("other")).unwrap_err();
        assert!(refused.contains("not the file of the planner release"), "{refused}");
        document["files"]["offline/pages.bin"]["sha256"] = json!(sha256_hex(b"pages"));
        document["files"]["routing/../x"] = document["files"]["offline/pages.bin"].clone();
        let refused = materialize(&release(&document), &scratch.0.join("third")).unwrap_err();
        assert!(refused.contains("does not name"), "{refused}");
    }

    /// The routing program installs the routing package of format 10. Here a script stands in for
    /// it: `directory.bin` lists the objects, and each object installs as one file of `cells/`.
    #[cfg(unix)]
    #[test]
    fn a_routing_package_of_format_10_installs_and_goes_on_after_a_stop() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = Scratch::new("serve-cells");
        let (target, log, flag) = (scratch.0.join("target"), scratch.0.join("log"), scratch.0.join("stop"));
        let damaged = scratch.0.join("damaged");
        let object = |bytes: &[u8]| {
            let sha256 = sha256_hex(bytes);
            fs::create_dir_all(target.join("objects")).unwrap();
            fs::write(target.join("objects").join(&sha256), bytes).unwrap();
            let transport = json!({"bytes": bytes.len(), "sha256": sha256, "encoding": "identity"});
            (sha256.clone(), json!({"bytes": bytes.len(), "sha256": sha256, "transport": transport}))
        };
        let (a, b) = (object(b"cell a"), object(b"cell b"));
        let directory = object(format!("{}\n{}\n", a.0, b.0).as_bytes());
        let document = serde_json::to_vec(&json!({"format": 1, "region": "test", "files": {
            "offline/pages.bin": object(b"pages").1,
            "routing/directory.bin": directory.1,
            "routing/package.json": object(b"{}").1,
            format!("routing/objects/{}", a.0): a.1,
            format!("routing/objects/{}", b.0): b.1,
        }}))
        .unwrap();
        let planner = "a".repeat(64);
        let key = format!("releases/{planner}/release.json");
        fs::create_dir_all(target.join(&key).parent().unwrap()).unwrap();
        fs::write(target.join(&key), &document).unwrap();
        let served = Served {
            id: String::new(),
            planner: planner.clone(),
            document: Named { key, size: document.len() as u64, sha256: sha256_hex(&document) },
            pointers: BTreeMap::new(),
            formats: BTreeMap::new(),
        };
        let script = format!(
            r#"#!/bin/sh
echo "$*" >> {log}
target=$1 action=$2 directory=$3 objects=$5 missing=0
[ "$action" = --install ] && mkdir -p "$target/cells"
[ "$action" = --install ] && [ -f {damaged} ] && {{ echo "object $(head -n 1 "$directory"): damaged" >&2; exit 3; }}
for sha in $(cat "$directory"); do
  [ -f "$target/cells/$sha" ] && continue
  if [ "$action" = --missing ]; then missing=$((missing + 6)); continue; fi
  cp "$objects/$(echo "$sha" | cut -c1-2)/$sha" "$target/cells/$sha"
  echo "wrote $sha" >> {log}
  [ -f {flag} ] && {{ echo "stopped after $sha" >&2; exit 1; }}
done
if [ "$action" = --missing ]; then echo $missing; else touch "$target/install.bin"; fi
"#,
            log = log.display(),
            flag = flag.display(),
            damaged = damaged.display(),
        );
        let routing = scratch.0.join("routing");
        fs::write(&routing, script).unwrap();
        fs::set_permissions(&routing, fs::Permissions::from_mode(0o755)).unwrap();
        let programs = Programs { routing, ..Programs::reading(Vec::new()) };
        let (store, dir_target) = (Store::at(scratch.0.join("store")), Target::Dir(target.clone()));
        let (work, free) = (scratch.0.join("work"), std::cell::Cell::new(u64::MAX));
        let dir = work.join(&planner);
        let disk = |_: &Path| Ok(Disk { free: free.get(), size: 0 });
        let fetched = |dir: &Path| fetch(&programs, &store, &dir_target, &served, dir, &AtomicBool::new(true), &disk);

        // A damaged object leaves the store, so that the next fetch downloads it again.
        fs::write(&damaged, b"").unwrap();
        let Fetched::Failed(refused) = fetched(&dir) else { panic!("the install takes a damaged object") };
        assert_eq!(refused, format!("the routing cells (exit status: 3): object {}: damaged", a.0));
        assert!(!store.object(&a.0).exists() && store.object(&b.0).is_file());
        fs::remove_file(&damaged).unwrap();

        fs::write(&flag, b"").unwrap();
        let Fetched::Failed(stopped) = fetched(&dir) else { panic!("the install does not stop") };
        assert_eq!(stopped, format!("the routing cells (exit status: 1): stopped after {}", a.0));
        let cells = dir.join("route-cells/cells");
        assert!(cells.join(&a.0).is_file() && !cells.join(&b.0).exists() && !installed(&dir));
        assert_eq!(fs::read(dir.join("offline/pages.bin")).unwrap(), b"pages");
        assert!(!dir.join("routing").exists(), "the installer reads the package from the store");

        fs::remove_file(&flag).unwrap();
        assert!(matches!(fetched(&dir), Fetched::Installed));
        assert!(installed(&dir) && dir.join("route-cells/install.bin").is_file());
        let calls = fs::read_to_string(&log).unwrap();
        let wrote: Vec<&str> = calls.lines().filter(|line| line.starts_with("wrote")).collect();
        assert_eq!(wrote, [format!("wrote {}", a.0), format!("wrote {}", b.0)], "the second install goes on");
        let objects = store.root().join("objects");
        let install = format!(
            "{} --install {} {} {} 2",
            dir.join("route-cells").display(),
            store.object(&directory.0).display(),
            store.object(&sha256_hex(b"{}")).display(),
            objects.display()
        );
        assert!(calls.lines().any(|line| line == install), "{calls}");

        // The disk check counts the installed bytes of the cells that an install lacks.
        free.set(0);
        let Fetched::NoRoom { need, .. } = fetched(&scratch.0.join("fresh")) else { panic!("the disk has room") };
        assert_eq!(need, 12, "the store has each object, and the install lacks two cells of 6 bytes");

        // Once the install has its marker, its cells hold the package: its objects go from the store.
        prune(&store, &dir_target, &work, &[&served]).unwrap();
        assert!(store.object(&sha256_hex(b"pages")).is_file());
        for sha256 in [&a.0, &b.0, &directory.0] {
            assert!(!store.object(sha256).exists(), "{sha256} stays");
        }
    }

    /// A process that a signal ended, or that wrote nothing, gives only its status: what it wrote
    /// last is not why it ended.
    #[cfg(unix)]
    #[test]
    fn a_stopped_service_gives_its_last_line_only_after_an_exit_with_a_reason() {
        let stopped = |script: &str| {
            let mut child = spawn(Command::new("sh").args(["-c", script]).stderr(Stdio::piped())).unwrap();
            let said = crate::engine::copy_lines(child.stderr.take(), "");
            child.wait().unwrap();
            super::super::Process::stopped(&mut Process { child, port: 0, service: 0, signalled: None, said }).unwrap()
        };
        assert_eq!(stopped("echo listening >&2; kill -9 $$"), "the routing service stopped: signal: 9 (SIGKILL)");
        assert_eq!(stopped("exit 3"), "the routing service stopped: exit status: 3");
        assert_eq!(
            stopped("echo listening >&2; echo why >&2; exit 1"),
            "the routing service stopped: exit status: 1: why"
        );
    }

    /// The routing service that maps `route-cells/` gets a data limit from its own worker count;
    /// search and downloads go first when the unit runs out of memory.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_services_start_with_their_memory_limits() {
        use std::os::unix::fs::PermissionsExt;
        let scratch = Scratch::new("serve-limits");
        let (out, dir) = (scratch.0.join("out"), scratch.0.join("install"));
        fs::create_dir_all(dir.join(CELLS)).unwrap();
        let script = format!("#!/bin/sh\necho \"$(ulimit -d) $1\" > {}\n", out.display());
        let routing = scratch.0.join("routing");
        fs::write(&routing, script).unwrap();
        fs::set_permissions(&routing, fs::Permissions::from_mode(0o755)).unwrap();
        let programs = Programs { routing, workers: 3, ..Programs::reading(Vec::new()) };
        let served = Served {
            id: String::new(),
            planner: String::new(),
            document: Named { key: String::new(), size: 0, sha256: String::new() },
            pointers: BTreeMap::new(),
            formats: BTreeMap::new(),
        };
        let origins = Origins { api: String::new(), objects: String::new() };
        let mut process = start(&programs, &dir, &served, &origins, 0).unwrap();
        process.child.wait().unwrap();
        let limited = fs::read_to_string(&out).unwrap();
        assert_eq!(limited.trim(), format!("{} {}", 4 << 20, dir.join(CELLS).display()), "4 GiB in KiB for 3 workers");

        let mut search = Command::new("sh");
        search.args(["-c", "cat /proc/self/oom_score_adj"]);
        limit(&mut search, "search", 0);
        assert_eq!(String::from_utf8(search.output().unwrap().stdout).unwrap().trim(), "1000");
    }
}
