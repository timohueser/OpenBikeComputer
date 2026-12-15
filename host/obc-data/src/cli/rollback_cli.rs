//! `obc data rollback TARGET`: make a target serve its rollback release again. The release that
//! served becomes the rollback, so a second rollback undoes the first. It bakes, uploads and
//! deletes nothing.

use std::path::Path;

use clap::Args;
use schemars::JsonSchema;
use serde::Serialize;

use super::{print_json, update_cli, Code, Error};
use crate::engine::runs::{Phase, Run};
use crate::fetch::http::Http;
use crate::lock::Held;
use crate::product::Product;
use crate::ready::Wait;
use crate::release;
use crate::store::Store;
use crate::target::Target;

#[derive(Args)]
pub struct RollbackArgs {
    /// The target, as `data/targets.toml` names it.
    target: String,
    /// Roll back only when the rollback release has this id, or an id that starts with these 12 or
    /// more hex digits, so a release published since it was read is not the one that goes.
    #[arg(long, value_name = "ID")]
    expect: Option<String>,
    /// Do not ask before the rollback of an R2 target. Required without a terminal.
    #[arg(long)]
    yes: bool,
}

/// What a rollback did.
#[derive(Debug, Serialize, JsonSchema)]
pub struct RolledBack {
    pub run: String,
    pub target: String,
    /// The release that the target serves now: its rollback before.
    pub serving: String,
    /// The release that it served before.
    pub rollback: String,
}

pub fn command(root: &Path, args: RollbackArgs, json: bool, products: &[&dyn Product]) -> Result<(), Error> {
    let store = Store::open()?;
    let target = crate::target::find(root, &args.target, &store).map_err(|e| Code::Usage.error(e))?;
    super::api::writable(&args.target, &target, true)?;
    if let Target::R2(remote) = &target {
        let question = format!("Serve the rollback release of `{}` ({}) to riders again?", args.target, remote.url(""));
        super::confirm(&question, args.yes)?;
    }
    let mut run = crate::engine::runs::Run::create(&store, ["rollback", args.target.as_str()])?;
    eprintln!("obc data: run {}; `obc data runs {0}` shows it", run.id());
    let wait = matches!(target, Target::R2(_)).then_some(Wait::RUN);
    let result = rollback(&store, (&args.target, &target), args.expect.as_deref(), &mut run, wait, products);
    let rolled = super::api::finish_run(run, result)?;
    if json {
        return print_json(&rolled);
    }
    println!("{} serves release {}; rollback {}", rolled.target, &rolled.serving[..12], &rolled.rollback[..12]);
    Ok(())
}

/// Switch `target` to its rollback release, after a check that the target has each of its keys,
/// while the run holds the lock of the target. With `wait`, as for an R2 target, it switches as a
/// publish does: `release.json` names the rollback as `next`, in place of one that a run left, and
/// the switch waits until the follower serves its planner release.
pub(super) fn rollback(
    store: &Store,
    (name, target): (&str, &Target),
    expect: Option<&str>,
    run: &mut Run,
    wait: Option<Wait>,
    products: &[&dyn Product],
) -> Result<RolledBack, Error> {
    update_cli::locked(store, (name, target), run, |run, held| {
        let rolled = switch((name, target, store), expect, (run, held), wait, products)?;
        Ok(RolledBack { run: run.id().into(), target: name.into(), serving: rolled.0, rollback: rolled.1 })
    })
}

/// The switch of a rollback: the release that the target serves now, and its rollback.
fn switch(
    (name, target, store): (&str, &Target, &Store),
    expect: Option<&str>,
    (run, held): (&mut Run, &Held),
    wait: Option<Wait>,
    products: &[&dyn Product],
) -> Result<(String, String), Error> {
    let base = release::serving(target)?.ok_or_else(|| {
        Code::Usage
            .error(format!("target `{name}` serves no release"))
            .fix(format!("Run `obc data update {name} --region ID` first."))
    })?;
    let Some(rollback) = base.0.rollback.clone() else {
        return Err(Code::Usage.error(format!("target `{name}` has no rollback release")).fix(format!(
            "An update of `{name}` that publishes a new release keeps the release before as the rollback."
        )));
    };
    if let Some(expect) = expect.filter(|expect| expect.len() < 12 || !rollback.id.starts_with(expect)) {
        return Err(Code::Blocked
            .error(format!("the rollback release of `{name}` is {}, not {expect}; nothing changed", &rollback.id[..12]))
            .fix(format!("Run `obc data` to see what `{name}` serves now.")));
    }
    let (label, again) = (format!("target `{name}`"), format!("obc data rollback {name}"));
    update_cli::enter_as((run, held), (&label, &again), Phase::Verify)?;
    let release = update_cli::read(name, target, &rollback.id)?;
    let short = &rollback.id[..12];
    let lacks = |e: String| {
        let fix = format!("Run `obc data update {name}` to publish again.");
        Code::VerifyFailed.error(format!("release {short}: {e}; nothing changed")).fix(fix)
    };
    let files = release.load(release::in_store(&store.reading(target))).map_err(lacks)?;
    let brotli = files.brotli_keys(products);
    let files: Vec<(String, u64)> = files.files().into_iter().map(|file| (file.key, file.size)).collect();
    let missing = target.missing(&files, &brotli)?;
    if let Some(key) = missing.first() {
        return Err(Code::VerifyFailed
            .error(format!(
                "the target lacks {} keys of release {short}, such as {key}; nothing changed",
                missing.len()
            ))
            .fix(format!("Run `obc data update {name}` to publish again.")));
    }
    // The follower keeps the services of the rollback running, so it answers the first question,
    // unless a `next` that a run left has an install: then it starts them again once `next` names
    // the rollback.
    update_cli::switch_to((name, target, &again), Some(&base), &rollback.id, &Http::new(), wait, (run, held))?;
    Ok((rollback.id, base.0.serving.id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::update_cli::tests::{head, reading, region, update};
    use crate::engine::tests::fixture;
    use crate::release::Release;

    fn rollback(
        fixture: &crate::engine::tests::Fixture,
        target: &Target,
        expect: Option<&str>,
    ) -> Result<RolledBack, Error> {
        let mut run = Run::create(&fixture.store, ["rollback", "local"]).unwrap();
        let rolled = super::rollback(&fixture.store, ("local", target), expect, &mut run, None, &[]);
        crate::cli::api::finish_run(run, rolled)
    }

    #[test]
    fn a_rollback_swaps_the_serving_and_the_rollback_release_and_deletes_nothing() {
        let fixture = fixture("rollback");
        fixture.with_sources(&[head()]);
        let target = Target::Dir(fixture.scratch.0.join("local"));
        let a = update(&fixture, &target, region).unwrap().serving;
        let refused = rollback(&fixture, &target, None).unwrap_err();
        assert_eq!((refused.code, refused.message.as_str()), (Code::Usage, "target `local` has no rollback release"));
        fixture.fetched_version("head", "2", "head.txt", b"newer\n");
        let b = reading(&fixture, &target, "2").unwrap().serving;
        let keys = || target.list().unwrap().into_iter().map(|listed| listed.key).collect::<Vec<_>>();
        let stale = release::POINTERS[0];
        target.put(stale, b"stale", &crate::target::Condition::Any).unwrap();
        let before = keys();

        // A rollback that expects another release than the rollback changes nothing.
        let json = || target.get(release::SERVING).unwrap().unwrap();
        let read = json();
        let refused = rollback(&fixture, &target, Some(&b[..12])).unwrap_err();
        assert_eq!(refused.code, Code::Blocked, "{}", refused.message);
        assert_eq!(json(), read);

        for (serving, rollback_id, expect) in [(&a, &b, &a[..]), (&b, &a, &b[..12])] {
            let rolled = rollback(&fixture, &target, Some(expect)).unwrap();
            assert_eq!((&rolled.serving, &rolled.rollback), (serving, rollback_id));
            let now = release::serving(&target).unwrap().unwrap().0;
            assert_eq!((&now.serving.id, now.rollback.map(|role| role.id).as_ref()), (serving, Some(rollback_id)));
            assert_eq!(target.get(stale).unwrap().unwrap(), b"stale");
            assert_eq!(keys(), before, "a rollback deletes nothing");
        }

        // The rollback release lacks a key: nothing switches.
        let files = |id: &str| {
            let store = fixture.store.reading(&target);
            let files = Release::read(&target, id).unwrap().load(release::in_store(&store)).unwrap();
            files.files().into_iter().map(|file| file.key)
        };
        let only_a = files(&a).find(|key| !files(&b).any(|other| other == *key)).unwrap();
        target.remove(&only_a).unwrap();
        let refused = rollback(&fixture, &target, None).unwrap_err();
        assert_eq!(refused.code, Code::VerifyFailed, "{}", refused.message);
        assert_eq!(release::serving(&target).unwrap().unwrap().0.serving.id, b);
    }

    #[test]
    fn an_r2_rollback_waits_for_the_follower_and_replaces_a_next_that_a_run_left() {
        let fixture = fixture("rollback-ready");
        let dir = fixture.scratch.0.join("local");
        let target = Target::Dir(dir.clone());
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let failed = r#"{"state":"failed","reason":"not ready: the search service stopped: exit status 1"}"#;
        let answers = [(503, failed), (200, r#"{"state":"ready"}"#)];
        let (api, asked) = crate::cli::update_cli::tests::follower(&runtime, &dir, &answers);
        let [a, b, c] = ["a", "b", "c"].map(|name| {
            let routing = format!("routing {name}");
            crate::serve::tests::release_at(&target, &format!("device {name}"), routing.as_bytes(), 1, &api).0
        });
        for id in [&a, &b] {
            assert!(release::switch(&target, release::serving(&target).unwrap().as_ref(), id).unwrap());
        }
        let rollback = |give_up| {
            let mut run = Run::create(&fixture.store, ["rollback", "local"]).unwrap();
            let wait = Some(crate::cli::update_cli::tests::clock(give_up));
            let rolled = super::rollback(&fixture.store, ("local", &target), None, &mut run, wait, &[]);
            crate::cli::api::finish_run(run, rolled)
        };

        // The follower does not serve the rollback when the wait ends: nothing changed.
        let before = release::serving(&target).unwrap().unwrap().0;
        let refused = rollback(std::time::Duration::ZERO).unwrap_err();
        assert_eq!(refused.code, Code::Failed);
        assert_eq!(refused.message, "local unchanged: not ready: the search service stopped: exit status 1");
        assert_eq!(release::serving(&target).unwrap().unwrap().0, before);

        // A publish of c that was killed in its wait left `next`.
        let (now, tag) = release::serving(&target).unwrap().unwrap();
        let left = release::Role { id: c, since: now.serving.since.clone() };
        let named = release::Serving { next: Some(left), ..now };
        named.write(&target, &crate::target::Condition::Match(tag)).unwrap().unwrap();
        let rolled = rollback(crate::ready::GIVE_UP).unwrap();
        assert_eq!((&rolled.serving, &rolled.rollback), (&a, &b));
        let asks = vec![(Some(a.clone()), b.clone()); 2];
        assert_eq!(*asked.lock().unwrap(), asks, "at each answer, release.json named the rollback as next");
        let now = release::serving(&target).unwrap().unwrap().0;
        assert_eq!((now.serving.id, now.rollback.map(|role| role.id), now.next), (a, Some(b), None));
    }
}
