//! `lock.json` of a target: one run at a time changes a target. A run takes the lock with a
//! conditional write, checks that it still holds the lock at each phase and just before its switch,
//! and frees the lock at its end, also when it fails, stops or panics. A `lock.json` that names
//! another run means that another run took the lock: this run stops and changes nothing more.

use std::sync::atomic::{AtomicBool, Ordering};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::target::{Condition, Tag, Target};

/// The key of the lock of a target.
pub const LOCK: &str = "lock.json";

/// `lock.json`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum LockFile {
    Free,
    Held(Holder),
}

/// The run that holds the lock of a target. A reader ignores keys that it does not know, so builds
/// of `obc data` read each other's lock.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize, JsonSchema)]
pub struct Holder {
    /// `OBC_DATA_MACHINE`, or else the short host name.
    pub machine: String,
    pub run: String,
}

/// The lock of a target that this run holds. Dropped, it is free again.
pub struct Held {
    target: Target,
    holder: Holder,
    tag: Tag,
    lost: AtomicBool,
    released: bool,
}

/// Why a run did not take the lock.
#[derive(Debug)]
pub enum Refused {
    /// Another run holds it.
    Held(Box<Holder>),
    Failed(String),
}

/// The lock of `target` and its tag; `None` when the target has no lock.
pub fn read(target: &Target) -> Result<Option<(LockFile, Tag)>, String> {
    let Some((bytes, tag)) = target.get_tagged(LOCK)? else { return Ok(None) };
    let lock = serde_json::from_slice(&bytes).map_err(|e| format!("{LOCK}: {e}"))?;
    Ok(Some((lock, tag)))
}

/// The run that holds the lock of `target`; `None` when the lock is free. It reads an R2 target
/// too.
pub fn holder(target: &Target) -> Result<Option<Holder>, String> {
    let Some(bytes) = target.get(LOCK)? else { return Ok(None) };
    match serde_json::from_slice(&bytes).map_err(|e| format!("{LOCK}: {e}"))? {
        LockFile::Held(holder) => Ok(Some(holder)),
        LockFile::Free => Ok(None),
    }
}

fn bytes(lock: &LockFile) -> Vec<u8> {
    serde_json::to_vec_pretty(lock).expect("a lock serializes")
}

impl Held {
    /// Take the lock of `target` for the run `run`.
    pub fn take(target: &Target, run: &str) -> Result<Held, Refused> {
        Held::take_over(target, run, None)
    }

    /// [`Held::take`], also while `ended` holds the lock: a run whose process ended, which cannot
    /// free it any more.
    pub fn take_over(target: &Target, run: &str, ended: Option<&Holder>) -> Result<Held, Refused> {
        let condition = match read(target).map_err(Refused::Failed)? {
            None => Condition::Absent,
            Some((LockFile::Free, tag)) => Condition::Match(tag),
            Some((LockFile::Held(holder), tag)) if Some(&holder) == ended => Condition::Match(tag),
            Some((LockFile::Held(holder), _)) => return Err(Refused::Held(Box::new(holder))),
        };
        let holder = Holder { machine: crate::machine(), run: run.into() };
        match write(target, &LockFile::Held(holder.clone()), condition, &holder).map_err(Refused::Failed)? {
            Some(tag) => {
                Ok(Held { target: target.clone(), holder, tag, lost: AtomicBool::new(false), released: false })
            }
            None => match read(target).map_err(Refused::Failed)? {
                Some((LockFile::Held(holder), _)) => Err(Refused::Held(Box::new(holder))),
                _ => Err(Refused::Failed(format!("{LOCK} changed while this run took it"))),
            },
        }
    }

    /// Whether this run still holds the lock, by a read of `lock.json`. `false` when it no longer
    /// names this run, as after another run took it or `unlock` freed it: then this run must stop.
    pub fn holds(&self) -> Result<bool, String> {
        if !self.lost() && !matches!(read(&self.target)?, Some((LockFile::Held(holder), _)) if holder == self.holder) {
            self.lost.store(true, Ordering::Relaxed);
        }
        Ok(!self.lost())
    }

    /// Whether another run took the lock, as the last [`Held::holds`] found.
    pub fn lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    /// Free the lock, when this run still holds it. `Refused::Held` when another run took it.
    pub fn release(mut self) -> Result<(), Refused> {
        self.released = true;
        self.free_if_held()
    }

    fn free_if_held(&mut self) -> Result<(), Refused> {
        if self.lost() {
            return Ok(());
        }
        match write(&self.target, &LockFile::Free, Condition::Match(self.tag.clone()), &self.holder) {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err(match read(&self.target) {
                Ok(Some((LockFile::Held(holder), _))) => Refused::Held(Box::new(holder)),
                _ => Refused::Failed(format!("{LOCK} changed before this run freed it")),
            }),
            Err(e) => Err(Refused::Failed(e)),
        }
    }
}

/// Write `lock` on `condition` for `holder`, and give its tag; `None` when another run changed
/// `lock.json`. The server can apply a write whose answer does not come: then a later write on the
/// tag that the run knows fails. So after a write that failed or got no answer, `lock.json` decides.
/// When it is `lock`, the write is done. When it names `holder`, the write is done again on its tag.
fn write(target: &Target, lock: &LockFile, condition: Condition, holder: &Holder) -> Result<Option<Tag>, String> {
    let written = target.put(LOCK, &bytes(lock), &condition);
    if let Ok(Some(tag)) = written {
        return Ok(Some(tag));
    }
    match read(target)? {
        Some((now, tag)) if now == *lock => Ok(Some(tag)),
        Some((LockFile::Held(now), tag)) if now == *holder => target.put(LOCK, &bytes(lock), &Condition::Match(tag)),
        _ => written,
    }
}

impl Drop for Held {
    /// A run that panics frees the lock too.
    fn drop(&mut self) {
        if !self.released {
            let _ = self.free_if_held();
        }
    }
}

/// Free the lock of `target` that has the tag `tag`.
pub fn free(target: &Target, tag: Tag) -> Result<(), String> {
    match target.put(LOCK, &bytes(&LockFile::Free), &Condition::Match(tag))? {
        Some(_) => Ok(()),
        None => Err("the lock changed after it was read; nothing changed".into()),
    }
}

/// `run R of machine M holds the lock`
pub fn held_by(holder: &Holder) -> String {
    format!("run {} of machine `{}` holds the lock", holder.run, holder.machine)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Give `lock.json` `lock`, as a write of another run or one whose answer did not come.
    fn written(target: &Target, lock: &LockFile) {
        target.put(LOCK, &bytes(lock), &Condition::Any).unwrap();
    }

    #[test]
    fn a_write_that_the_server_applied_without_an_answer_frees_the_lock_and_another_run_stops_this_one() {
        let fixture = crate::engine::tests::fixture("lock-applied");
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let held = Held::take(&target, "one").unwrap();
        let Some((lock, _)) = read(&target).unwrap() else { panic!("no lock") };
        written(&target, &lock);
        assert!(held.holds().unwrap(), "lock.json names this run");
        held.release().unwrap();
        assert_eq!(read(&target).unwrap().unwrap().0, LockFile::Free);

        let held = Held::take(&target, "two").unwrap();
        written(&target, &LockFile::Held(Holder { machine: crate::machine(), run: "three".into() }));
        assert!(!held.holds().unwrap(), "another run holds the lock");
        let Err(Refused::Held(other)) = Held::take(&target, "four") else { panic!("taken") };
        assert_eq!(other.run, "three");
        held.release().unwrap();
        assert_eq!(holder(&target).unwrap().unwrap().run, "three", "a run that lost the lock does not free it");
    }

    #[test]
    fn a_lock_that_a_run_drops_without_release_is_free() {
        let fixture = crate::engine::tests::fixture("lock-drop");
        let target = Target::Dir(fixture.scratch.0.join("local"));
        drop(Held::take(&target, "panicked").unwrap());
        assert_eq!(read(&target).unwrap().unwrap().0, LockFile::Free);
    }
}
