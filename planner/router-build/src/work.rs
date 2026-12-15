//! The work folder and the memory budgets of the bake.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use obc_data::engine::{kib, own_memory};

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
    kib(&fs::read_to_string("/proc/meminfo").ok()?, key)
}

/// `TMPDIR`, which `obc data` sets on every platform, else the temporary folder of the system.
fn base() -> PathBuf {
    std::env::var_os("TMPDIR").filter(|value| !value.is_empty()).map_or_else(std::env::temp_dir, PathBuf::from)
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
