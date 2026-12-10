//! `obc data unlock (TARGET | --source ID)`: free the lock of a target, or of a prepared source in
//! the archive, whose run ended without freeing it. A run of this machine must be in this store and
//! must not run.

use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::Serialize;

use super::{confirm, print_json, Code, Error};
use crate::engine::runs::{self, State};
use crate::lock::{self, Holder, LockFile};
use crate::store::Store;
use crate::target::Target;

/// What `unlock` did.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Unlocked {
    /// The target whose lock it freed; `null` for the lock of a prepared source.
    pub target: Option<String>,
    /// The prepared source whose lock it freed; `null` for the lock of a target.
    pub source: Option<String>,
    /// The run that held the lock.
    pub holder: Holder,
}

pub fn command(root: &Path, (name, source): (Option<&str>, Option<&str>), yes: bool, json: bool) -> Result<(), Error> {
    let store = Store::open()?;
    let (label, unlock, target) = match (name, source) {
        (_, Some(id)) => source_lock(&crate::fetch::archive::roots(), id)?,
        (Some(name), None) => {
            let target = crate::target::find(root, name, &store).map_err(|e| Code::Usage.error(e))?;
            super::api::writable(name, &target, false)?;
            (format!("target `{name}`"), format!("obc data unlock {name}"), target)
        }
        (None, None) => return Err(Code::Usage.error("name a target or `--source ID`")),
    };
    let holder = free(&store, (&label, &unlock), &target, yes)?;
    let unlocked = Unlocked {
        target: name.filter(|_| source.is_none()).map(str::to_string),
        source: source.map(str::to_string),
        holder,
    };
    if json {
        return print_json(&unlocked);
    }
    println!("the lock of {label} is free; run {} of `{}` held it", unlocked.holder.run, unlocked.holder.machine);
    Ok(())
}

/// The label, the command and the home of the lock of the prepared source `id` in `roots`.
fn source_lock(roots: &[PathBuf], id: &str) -> Result<(String, String, Target), Error> {
    crate::prepared::warn_shadowed(roots, id);
    let home = crate::prepared::home(roots, id).ok_or_else(|| {
        Code::Usage
            .error(format!("no root of OBC_DATA_ARCHIVE has prepared/{id}/; nothing changed"))
            .fix("Set OBC_DATA_ARCHIVE to the roots of the archive and mount their drives.")
    })?;
    let (label, unlock) = super::prepare_cli::lock_names(id);
    Ok((label, unlock, crate::prepared::folder(home, id)))
}

/// Free the lock of `target` when its run is a run of this machine in `store` that does not run, or
/// a run of another machine; give that run.
fn free(store: &Store, (label, unlock): (&str, &str), target: &Target, yes: bool) -> Result<Holder, Error> {
    let unreadable = |e: String| {
        Code::Failed
            .error(format!("{label}: {e}"))
            .fix(format!("Read {} of the target: another build of `obc data` can have written it, and a run can hold it. Wait for that run, or use that build.", lock::LOCK))
    };
    let (holder, tag) = match lock::read(target).map_err(unreadable)? {
        Some((LockFile::Held(holder), tag)) => (holder, tag),
        _ => {
            return Err(Code::Usage
                .error(format!("the lock of {label} is free; nothing changed"))
                .fix("No run holds it: start the command that you want."))
        }
    };
    let held = lock::held_by(&holder);
    let known = if holder.machine != crate::machine() {
        "this machine cannot see whether it runs"
    } else {
        match runs::status(store, &holder.run).map(|status| status.state) {
            Err(_) => {
                return Err(Code::Blocked
                    .error(format!("{label}: {held}, and this store has no such run; nothing changed"))
                    .fix(format!("Run `{unlock}` with the store of that run (`OBC_DATA_STORE`).")))
            }
            Ok(State::Running | State::Starting) => {
                return Err(Code::Blocked
                    .error(format!("{label}: {held}, and it runs; nothing changed"))
                    .fix(format!("Wait for it to end, or stop it: `obc data runs {} --stop`.", holder.run)))
            }
            Ok(_) => "it does not run in this store",
        }
    };
    let question = format!("Free the lock of {label}? {held}; {known}.");
    confirm(&question, yes)?;
    lock::free(target, tag)
        .map_err(|e| Code::Failed.error(format!("{label}: {e}")).fix(format!("Run `{unlock}` again.")))?;
    Ok(holder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlock_of_a_source_frees_the_lock_in_its_home_unless_its_run_runs_here() {
        let scratch = crate::store::tests::Scratch::new("unlock-source");
        let store = Store::at(scratch.0.join("store"));
        let roots = [scratch.0.join("empty"), scratch.0.join("archive")];
        assert_eq!(source_lock(&roots, "terrain").err().map(|e| e.code), Some(Code::Usage), "no home");
        let home = crate::prepared::path(&roots[1], "terrain");
        std::fs::create_dir_all(&home).unwrap();
        let (label, unlock, target) = source_lock(&roots, "terrain").unwrap();
        assert_eq!(
            (label.as_str(), unlock.as_str()),
            ("source `terrain` in the archive", "obc data unlock --source terrain")
        );
        let held = |machine: &str, run: &str| {
            let lock = format!(r#"{{"state": "held", "machine": "{machine}", "run": "{run}"}}"#);
            std::fs::write(home.join(lock::LOCK), lock).unwrap();
        };
        let running = runs::Run::create(&store, ["source", "prepare", "terrain"]).unwrap();
        let id = running.id().to_string();
        held(&crate::machine(), &id);
        assert_eq!(free(&store, (&label, &unlock), &target, true).unwrap_err().code, Code::Blocked, "it runs");
        held(&crate::machine(), "r1");
        let other = free(&store, (&label, &unlock), &target, true).unwrap_err();
        assert!(other.fix.contains("OBC_DATA_STORE"), "a run of another store: {}", other.fix);

        running.finish(None).unwrap();
        held(&crate::machine(), &id);
        assert_eq!(free(&store, (&label, &unlock), &target, true).unwrap().run, id, "it ended");
        assert_eq!(lock::read(&target).unwrap().unwrap().0, LockFile::Free);
        held("bake", "r2");
        assert_eq!(free(&store, (&label, &unlock), &target, true).unwrap().run, "r2", "another machine");
    }
}
