//! The work folder, the memory budgets and the memory guard of the bake.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use obc_data::engine::{own_memory, Request, Stages};
use serde_json::Value;

/// The memory that the bake can fill with the pages of its work files, and the source of the
/// figure: the smallest of the free memory of its cgroup, `MemAvailable`, and
/// `OBC_DATA_MEMORY_BYTES` less the own memory of the bake, each where it exists. The first two
/// already leave out the own memory. It is read once; the step reads it first, so that a bad
/// value fails before the import. It changes the speed of the bake, never its bytes.
pub fn page_budget() -> Result<(u64, &'static str), String> {
    static BUDGET: OnceLock<Result<(u64, &'static str), String>> = OnceLock::new();
    BUDGET
        .get_or_init(|| {
            let cgroup = obc_data::engine::cgroup::memory()
                .and_then(|cgroup| Some(cgroup.max?.saturating_sub(cgroup.anon)))
                .map(|bytes| (bytes, "the cgroup limit"));
            let available = meminfo("MemAvailable:").map(|bytes| (bytes, "MemAvailable"));
            let setting = match std::env::var("OBC_DATA_MEMORY_BYTES") {
                Err(_) => None,
                Ok(value) => {
                    let bytes = value
                        .parse::<u64>()
                        .map_err(|_| format!("OBC_DATA_MEMORY_BYTES is not a number of bytes: {value:?}"))?;
                    Some((bytes.saturating_sub(own_memory().unwrap_or(0)), "OBC_DATA_MEMORY_BYTES"))
                }
            };
            Ok([cgroup, available, setting].into_iter().flatten().min().unwrap_or((u64::MAX, "no limit")))
        })
        .clone()
}

/// The bytes of one sort run: a quarter of the page budget, from 1 MiB to 4 GiB. A run sorts in
/// place in its column's mapped file, so this bounds the file pages that one sort touches at once,
/// not the bake's own memory. The floor keeps the merge heap small.
pub fn sort_run_bytes() -> Result<usize, String> {
    Ok((page_budget()?.0 / 4).clamp(1 << 20, 4 << 30) as usize)
}

/// A value of `/proc/meminfo` in bytes.
fn meminfo(key: &str) -> Option<u64> {
    let text = fs::read_to_string("/proc/meminfo").ok()?;
    kib(text.lines().find_map(|line| line.strip_prefix(key))?)
}

fn kib(value: &str) -> Option<u64> {
    Some(value.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()? * 1024)
}

/// The budget of the routing bake's own memory, which the owner set.
pub const OWN_BYTES: u64 = 4 << 30;

/// The budget of each stage that started, newest last; `None` for a stage that the guard does not
/// check. A sample is checked against the budget of the stage that it belongs to, also when the
/// next stage starts at the same time.
static BUDGETS: Mutex<Vec<(&'static str, Option<u64>)>> = Mutex::new(Vec::new());
/// The budget of a stage that names none: that of `Guard::start`.
static BUDGET: AtomicU64 = AtomicU64::new(u64::MAX);

/// Records the stages of the bake (`obc_data::engine::Stages`), and ends the bake at the first
/// sample of its own memory above the budget of a stage that is not exempt, rather than let it run
/// on until an OOM kill.
pub struct Guard(Stages);

impl Guard {
    /// Starts the stage `first` with `budget`, the budget of each stage that names none.
    pub fn start(first: &'static str, budget: u64) -> Self {
        BUDGET.store(budget, Ordering::Relaxed);
        budgets().push((first, Some(budget)));
        Self(Stages::watch(first, check))
    }

    /// Starts the next stage.
    pub fn stage(name: &'static str) {
        next(name, Some(BUDGET.load(Ordering::Relaxed)));
    }

    /// Starts the next stage, which the guard checks against `budget` in place of the budget of
    /// `start`.
    pub fn stage_within(name: &'static str, budget: u64) {
        next(name, Some(budget));
    }

    /// Starts the next stage, which the guard measures but does not check.
    pub fn exempt(name: &'static str) {
        next(name, None);
    }

    /// Ends the last stage, and writes `metrics` with the stages to the metrics of the step.
    pub fn write(self, request: &Request, metrics: Value) -> Result<(), String> {
        self.0.write(request, metrics)
    }
}

fn budgets() -> MutexGuard<'static, Vec<(&'static str, Option<u64>)>> {
    BUDGETS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn next(name: &'static str, budget: Option<u64>) {
    budgets().push((name, budget));
    obc_data::engine::stage(name);
}

/// Ends the bake when `sample` bytes of own memory pass the budget of `stage`.
fn check(stage: &'static str, sample: u64) {
    let budget = budgets().iter().rev().find(|(name, _)| *name == stage).and_then(|&(_, budget)| budget);
    if let Some(message) = over(stage, budget, sample) {
        eprintln!("{message}");
        std::process::exit(1);
    }
}

/// The message that ends the bake when `sample` bytes of own memory pass the `budget` of a stage.
fn over(stage: &str, budget: Option<u64>, sample: u64) -> Option<String> {
    let gib = |bytes: u64| bytes as f64 / f64::from(1u32 << 30);
    let budget = budget?;
    (sample > budget).then(|| {
        format!("stage {stage} used {:.2} GiB of own memory, above the budget of {:.2} GiB", gib(sample), gib(budget))
    })
}

/// `OBC_DATA_WORK`, else `TMPDIR`, which `obc data` sets on every platform, else the temporary
/// folder of the system.
fn base() -> PathBuf {
    ["OBC_DATA_WORK", "TMPDIR"]
        .into_iter()
        .find_map(|name| std::env::var_os(name).filter(|value| !value.is_empty()))
        .map_or_else(std::env::temp_dir, PathBuf::from)
}

/// A new folder in `base`. The name holds the process ID, but a killed bake or another container
/// can have used it, so the name takes the first free number.
fn new_folder(base: &Path) -> std::io::Result<PathBuf> {
    fs::create_dir_all(base)?;
    for attempt in 0u64.. {
        let folder = base.join(format!("obc-router-build-{}-{attempt}", std::process::id()));
        match fs::create_dir(&folder) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            result => return result.map(|()| folder),
        }
    }
    unreachable!("a folder name is free before the numbers end")
}

/// The bake's folder while it holds a file, the name of the next file, and the number of files.
static FILES: Mutex<(Option<PathBuf>, u64, usize)> = Mutex::new((None, 0, 0));

/// A new empty file in the bake's own folder of the work folder, removed when dropped. The folder
/// exists while it holds a file, so the bake leaves nothing behind after an error or a panic.
pub struct File(PathBuf);

impl File {
    pub fn create() -> std::io::Result<Self> {
        let mut files = FILES.lock().unwrap_or_else(PoisonError::into_inner);
        let (folder, next, open) = &mut *files;
        if folder.is_none() {
            *folder = Some(new_folder(&base())?);
        }
        let path = folder.as_ref().expect("the folder exists").join(next.to_string());
        fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
        *next += 1;
        *open += 1;
        Ok(Self(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let mut files = FILES.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = fs::remove_file(&self.0);
        files.2 -= 1;
        if files.2 == 0 {
            if let Some(folder) = files.0.take() {
                let _ = fs::remove_dir(folder);
            }
        }
    }
}

/// A new folder of the bake in the work folder, removed with its content when dropped, so that
/// an error or a panic leaves nothing behind.
pub struct Folder(PathBuf);

impl Folder {
    pub fn create() -> std::io::Result<Self> {
        new_folder(&base()).map(Self)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sample_above_the_budget_names_the_stage() {
        let message = over("road-pass", Some(1), 2).unwrap();
        assert!(message.starts_with("stage road-pass used"), "{message}");
        assert_eq!(over("road-pass", Some(1), 1), None);
        assert_eq!(over("catalog", None, 2), None);
    }
}
