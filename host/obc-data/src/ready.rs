//! The publisher side of [`crate::serve`]: before an R2 target switches to a new release,
//! `release.json` names it as `next`, so the follower of the target starts its planner release, and
//! the run waits until the follower says that it serves it.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::fetch::http::Http;
use crate::lock::Held;
use crate::release::{self, Role, Serving, SERVING};
use crate::target::{Condition, Tag, Target};

/// How often a run asks the follower whether it serves the next release.
pub const EVERY: Duration = Duration::from_secs(10);

/// How long a run waits for the follower before the target stays as it was: 24 hours, which the
/// owner chose so that a deploy of services that read a new format fits in the wait.
pub const GIVE_UP: Duration = Duration::from_secs(24 * 60 * 60);

/// How a run waits for the follower: in real time, or on the clock of a test.
#[derive(Clone, Copy)]
pub struct Wait {
    pub every: Duration,
    pub give_up: Duration,
    /// The time since an origin.
    pub now: fn() -> Duration,
    pub sleep: fn(Duration),
}

impl Wait {
    pub const RUN: Wait = Wait { every: EVERY, give_up: GIVE_UP, now: monotonic, sleep: std::thread::sleep };
}

fn monotonic() -> Duration {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed()
}

/// The URL at which the follower of `target` says whether it serves the planner release of the
/// release `id`: `/planner-api/releases/<planner>/ready` at the API origin of its planner pointer.
pub fn url(target: &Target, id: &str) -> Result<String, String> {
    let served = crate::serve::served(target, id)?;
    Ok(format!("{}/planner-api/releases/{}/ready", served.origins()?.api.trim_end_matches('/'), served.planner))
}

/// Why the follower does not serve at `url` yet, as it says; `None` when it serves. Only the
/// answer of a follower serves: 200 with the state `ready`.
pub fn ask(http: &Http, url: &str) -> Option<String> {
    let (status, body) = match http.answer(url, "application/json") {
        Ok(answer) => answer,
        Err(e) => return Some(e),
    };
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    match (status, body["state"].as_str(), body["reason"].as_str()) {
        (200, Some("ready"), _) => None,
        (_, _, Some(reason)) => Some(reason.into()),
        (503, Some(state), None) => Some(format!("the planner release is {state}")),
        _ => Some(format!("GET {url}: HTTP {status} is no answer of a follower")),
    }
}

/// `next` of `release.json` of a target while a run that holds its lock waits for its release.
/// Dropped without a switch, `next` is gone, unless the run lost the lock or `release.json` changed:
/// then the file belongs to the run that wrote it.
pub struct Next<'a> {
    target: &'a Target,
    held: &'a Held,
    /// What the target serves, with the tag of the write that named the release.
    base: (Serving, Tag),
    /// Whether a switch answered: it wrote the file, or found the one of another run.
    done: bool,
}

impl<'a> Next<'a> {
    /// Name the release `id` as `next` in `release.json` of `target`, in place of what a run that
    /// stopped left there. `None` when the file is no longer the one of `base`.
    pub fn name(target: &'a Target, held: &'a Held, base: &(Serving, Tag), id: &str) -> Result<Option<Self>, String> {
        let next = Role { id: id.into(), since: crate::date::timestamp(target.now()?) };
        let named = Serving { next: Some(next), ..base.0.clone() };
        let tag = named.write(target, &Condition::Match(base.1.clone()))?;
        Ok(tag.map(|tag| Self { target, held, base: (Serving { next: None, ..named }, tag), done: false }))
    }

    /// [`release::switch`] to the release `id`, on the tag of the write that named it: nothing
    /// changed `release.json` since the base of the run.
    pub fn switch(mut self, id: &str) -> Result<bool, String> {
        let switched = release::switch(self.target, Some(&self.base), id)?;
        self.done = true;
        Ok(switched)
    }
}

impl Drop for Next<'_> {
    /// Write `release.json` without `next` again, on the tag of the write that named it.
    fn drop(&mut self) {
        if self.done || self.held.lost() {
            return;
        }
        if let Err(e) = self.base.0.write(self.target, &Condition::Match(self.base.1.clone())) {
            eprintln!(
                "obc data: `next` of {SERVING} stays: {e}; the follower runs its planner release until a run \
                 switches or names another"
            );
        }
    }
}
