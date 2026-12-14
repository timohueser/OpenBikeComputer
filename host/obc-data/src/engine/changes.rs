//! Select the steps of an update and explain the changes to each layer.

use std::collections::{BTreeMap, BTreeSet};

use super::order;
use super::plan::{worklist, Cause, Change, Kept, Plan};
use super::state::{self, judge};
use super::{select_layer, Input, Step};
use crate::product::Refresh;
use crate::release::Output;
use crate::store::Store;

/// The work of an update and the serving outputs it keeps.
pub struct Update {
    pub plan: Plan,
    pub kept: Kept,
    /// Layers keeping an earlier input and the refresh that would take it.
    pub deferred: Vec<(String, &'static str)>,
    /// The steps that bake again here only because the target does not hold files of them that a
    /// step that bakes reads.
    pub unheld: BTreeSet<String>,
}

/// A named layer forces its builds and follows stale prerequisites, including build-only
/// inputs. Only release dependencies propagate the change to downstream readers.
pub fn update(
    store: &Store,
    steps: &[Step],
    release: &BTreeMap<&str, &Output>,
    only: &[String],
    deferred: &[Refresh],
) -> Result<Update, String> {
    let made = |name: &&String| steps.iter().any(|step| step.layer.name == name.as_str());
    if let Some(name) = only.iter().find(|name| !made(name)) {
        return Err(format!("no step makes the layer `{name}`"));
    }
    let ordered = order(steps)?;
    let judged = judge(store, &ordered, release, deferred)?;
    let stale: BTreeSet<&str> = judged
        .iter()
        .flat_map(|layer| &layer.steps)
        .filter(|(_, cause)| cause.is_some())
        .map(|(step, _)| step.name.as_str())
        .collect();
    let named: BTreeSet<&str> =
        steps.iter().filter(|step| only.iter().any(|name| name == step.layer.name)).map(|s| s.name.as_str()).collect();
    let mut changed = if only.is_empty() {
        stale
    } else {
        let mut changed = named.clone();
        // Readers come after what they read, so a stale input at any depth joins before its turn.
        for step in ordered.iter().rev() {
            if changed.contains(step.name.as_str()) {
                changed.extend(step.reads().filter(|input| stale.contains(input)));
            }
        }
        let new = |step: &&Step| release.get(step.name.as_str()).is_none_or(|output| output.layer != step.layer.name);
        changed.extend(steps.iter().filter(new).map(|step| step.name.as_str()));
        for step in &ordered {
            if step
                .reads()
                .any(|input| changed.contains(input) && !deferred.iter().any(|rule| rule.applies(step, input)))
            {
                changed.insert(&step.name);
            }
        }
        changed
    };
    // A target holds only client files. A step that bakes and reads a file of a kept step that no
    // client reads, which the store lacks, needs that step baked again on this machine.
    let mut unheld = BTreeSet::new();
    for step in ordered.iter().rev() {
        if !changed.contains(step.name.as_str()) {
            continue;
        }
        for input in &step.inputs {
            let Input::Step { name, files } = input else { continue };
            let Some(output) = release.get(name.as_str()).filter(|_| !changed.contains(name.as_str())) else {
                continue;
            };
            let (read, _) = select_layer(&output.files, files);
            if read.iter().any(|file| !output.client.includes(&file.path) && !store.has(&file.sha256)) {
                changed.insert(name);
                unheld.insert(name.clone());
            }
        }
    }
    let kept: Kept = steps
        .iter()
        .filter(|step| !changed.contains(step.name.as_str()))
        .map(|step| (step.name.clone(), release[step.name.as_str()].clone()))
        .collect();
    let mut plan = worklist(store, &ordered, &kept, &named, release)?;
    let selected: BTreeMap<&str, &str> =
        ordered.iter().filter(|s| changed.contains(s.name.as_str())).map(|s| (s.name.as_str(), s.layer.name)).collect();
    let mut deferred = Vec::new();
    for layer in judged {
        let mine: Vec<&Step> =
            layer.steps.iter().map(|(step, _)| *step).filter(|s| selected.contains_key(s.name.as_str())).collect();
        let missing = mine.iter().any(|s| unheld.contains(&s.name));
        // Internal layers pass their causes to readers, except for a missing intermediate.
        if layer.internal && !missing {
            continue;
        }
        if mine.is_empty() && layer.drops.is_empty() {
            if let Some(refresh) = layer.refresh {
                deferred.push((layer.name, refresh));
            }
            continue;
        }
        let cause = if only.contains(&layer.name) {
            Cause::Named
        } else if layer.steps.is_empty() {
            Cause::Off
        } else if let Some(cause) = layer.cause {
            Cause::Stale { cause }
        } else if missing {
            Cause::Unheld
        } else {
            // A reader selected by --only follows its first changed input outside the layer.
            let name = mine
                .iter()
                .flat_map(|step| step.reads())
                .filter_map(|name| selected.get(name).copied())
                .find(|name| *name != layer.name)
                .ok_or_else(|| format!("no changed input explains layer `{}`", layer.name))?;
            Cause::Stale { cause: state::Cause::Input { name: name.into() } }
        };
        let partitions: BTreeSet<_> = mine.iter().filter_map(|step| super::partition(step)).collect();
        plan.changes.push(Change {
            layer: layer.name,
            cause,
            steps: mine.iter().map(|s| s.name.clone()).collect(),
            partitions: partitions.into_iter().map(str::to_string).collect(),
            drops: layer.drops,
        });
    }
    Ok(Update { plan, kept, deferred, unheld })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::engine::plan::outputs;
    use crate::engine::runs::Limits;
    use crate::engine::state::{Cause as Why, Field, OPTIONS};
    use crate::engine::tests::{fixture, layered, snapshot, summary, Fixture, REVISED, TEST};
    use crate::engine::{Function, Request, Run};

    fn change(layer: &str, cause: Cause, steps: &[&str], drops: &[&str]) -> Change {
        Change { layer: layer.into(), cause, steps: names(steps), partitions: vec![], drops: names(drops) }
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    /// Build `steps`, and give their outputs as a release.
    fn released(fixture: &Fixture, steps: &[Step]) -> Vec<Output> {
        fixture.build(steps).unwrap();
        outputs(&fixture.store, steps, &Kept::new()).unwrap().unwrap()
    }

    fn by_step(release: &[Output]) -> BTreeMap<&str, &Output> {
        release.iter().map(|output| (output.step.as_str(), output)).collect()
    }

    #[test]
    fn an_update_explains_stale_and_removed_layers() {
        let fixture = fixture("changes-layers");
        let mut release = released(&fixture, &layered());
        release.push(Output { layer: "sun".into(), step: "test/sun".into(), ..release[0].clone() });
        let release = by_step(&release);
        let update = |steps: &[Step]| super::update(&fixture.store, steps, &release, &[], &[]).unwrap().plan.changes;
        let off = || change("sun", Cause::Off, &[], &["test/sun"]);
        assert_eq!(update(&layered()), [off()]);

        static REVISION: crate::engine::Layer = crate::engine::Layer { revision: 2, ..TEST };
        let mut revised = layered();
        revised[0].layer = &REVISION;
        revised[1].layer = &REVISION;
        let revision = Cause::Stale { cause: Why::Version { field: Field::Revision, from: Some(1), to: 2 } };
        let test = change("test", revision, &["test/join", "test/count"], &[]);
        assert_eq!(update(&revised), [test, off()]);

        let mut wider = layered();
        wider[2].options = serde_json::json!({"bounds": [7, 43, 8, 44]});
        let options = Cause::Stale { cause: Why::Input { name: OPTIONS.into() } };
        let upper = change("upper", options, &["test/upper"], &[]);
        let follows = Cause::Stale { cause: Why::Input { name: "upper".into() } };
        let test = change("test", follows, &["test/join", "test/count"], &[]);
        assert_eq!(update(&wider), [upper, test, off()]);
    }

    #[test]
    fn a_partitioned_layer_stales_and_bakes_one_partition_alone() {
        use crate::engine::tests::step;
        static ROUTING: crate::engine::Layer = crate::engine::Layer {
            name: "routing",
            shape: crate::engine::Shape::Partitioned(&["east", "west"]),
            ..TEST
        };
        let part =
            |name: &str, read: Input| Step { layer: &ROUTING, ..step(name, vec![read], "part.txt", Run::Rust(&PART)) };
        let steps = |head: &str| {
            let west = part("test/routing/west", snapshot("tail", "1", &["tail.txt"]));
            vec![part("test/routing/east", snapshot("head", head, &["head.txt"])), west]
        };
        let fixture = fixture("changes-partitions");
        let release = released(&fixture, &steps("1"));
        fixture.fetched_version("head", "2", "head.txt", b"head 2\n");
        let update = super::update(&fixture.store, &steps("2"), &by_step(&release), &[], &[]).unwrap();
        assert_eq!(update.plan.changes[0].partitions, ["east"]);
        assert_eq!(update.kept.keys().collect::<Vec<_>>(), ["test/routing/west"], "kept by reference");
        let built = fixture.run_kept(&steps("2"), &update.plan, &update.kept).unwrap();
        assert_eq!(summary(&built), [("test/routing/east", false)]);

        let mut north = steps("1");
        north[1].name = "test/routing/north".into();
        let refused = fixture.plan(&north).unwrap_err();
        assert_eq!(
            refused,
            "step `test/routing/north`: the last part of its name is no partition of `routing`: east, west"
        );
    }

    pub(crate) static PART: Function = Function { name: "test/part", run: part };

    fn part(request: &Request) -> Result<(), String> {
        let read = request.snapshots.values().flat_map(|files| files.values()).next().ok_or("no file")?;
        std::fs::copy(read, request.output.join("part.txt")).map(drop).map_err(|e| e.to_string())
    }

    /// `test/upper` with an exclamation mark: other files of the same key.
    pub(crate) static LOUDER: Function = Function { name: "test/louder", run: louder };

    fn louder(request: &Request) -> Result<(), String> {
        let text = std::fs::read_to_string(&request.snapshots["head"]["head.txt"]).map_err(|e| e.to_string())?;
        std::fs::write(request.output.join("upper.txt"), text.to_uppercase() + "!").map_err(|e| e.to_string())
    }

    #[test]
    fn a_step_reads_the_release_files_of_a_kept_step_and_not_the_store() {
        let fixture = fixture("changes-kept");
        let release = released(&fixture, &layered());
        let warm = fixture.plan(&layered()).unwrap();
        // The store gets other files for the key of `test/upper`.
        let mut louder_steps = layered();
        louder_steps[2].run = Run::Rust(&LOUDER);
        let named = super::update(&fixture.store, &louder_steps, &by_step(&release), &names(&["upper"]), &[]).unwrap();
        fixture.run(&louder_steps, &named.plan, Limits::machine()).unwrap();
        let stale = fixture.run(&layered(), &warm, Limits::machine()).unwrap_err();
        assert_eq!(stale, "step `test/upper`: the plan is outdated; plan again");

        static REVISION: crate::engine::Layer = crate::engine::Layer { revision: 2, ..TEST };
        let mut revised = layered();
        revised[0].layer = &REVISION;
        revised[1].layer = &REVISION;
        let update = super::update(&fixture.store, &revised, &by_step(&release), &[], &[]).unwrap();
        assert_eq!(update.kept.keys().collect::<Vec<_>>(), ["test/upper"]);
        let built = fixture.run_kept(&revised, &update.plan, &update.kept).unwrap();
        assert_eq!(summary(&built), [("test/join", false), ("test/count", false)]);
        let joined = std::fs::read_to_string(fixture.store.object(&built[0].receipt.files[0].sha256)).unwrap();
        assert_eq!(joined, "HEAD\ntail\n", "the file of the release, not the store's");
    }

    #[test]
    fn naming_a_layer_bakes_it_again_with_its_stale_inputs_and_its_readers_when_their_keys_change() {
        let fixture = fixture("changes-named");
        let release = released(&fixture, &layered());
        let release = by_step(&release);
        let named =
            |steps: &[Step], only: &[&str]| super::update(&fixture.store, steps, &release, &names(only), &[]).unwrap();
        let update = named(&layered(), &["upper"]);
        assert!(update.kept.is_empty(), "the readers of `upper` bake when its files change");
        assert_eq!(update.plan.changes[0].cause, Cause::Named);
        assert_eq!(update.plan.changes[1].cause, Cause::Stale { cause: Why::Input { name: "upper".into() } });
        assert!(update.plan.work[1..].iter().all(|b| b.key.is_none() && !b.reused()));
        let built = fixture.run_kept(&layered(), &update.plan, &update.kept).unwrap();
        assert_eq!(summary(&built), [("test/upper", false), ("test/join", true), ("test/count", true)]);

        // `test` is named, and `test/upper`, which it reads, is stale: it bakes too.
        let mut wider = layered();
        wider[2].options = serde_json::json!({"bounds": [7, 43, 8, 44]});
        let update = named(&wider, &["test"]);
        let builds: Vec<(&str, bool)> = update.plan.builds().map(|b| (b.step.as_str(), b.again)).collect();
        assert_eq!(builds, [("test/upper", false), ("test/join", true), ("test/count", true)]);
        let unknown = super::update(&fixture.store, &layered(), &release, &names(&["nothing"]), &[]);
        assert_eq!(unknown.err(), Some("no step makes the layer `nothing`".into()));

        // `test/count` alone is named: it reads `test/join`, which reads the stale `test/upper`.
        let counted = || {
            let mut steps = layered();
            steps[0].layer = &REVISED;
            steps
        };
        let release = released(&fixture, &counted());
        let mut deep = counted();
        deep[2].options = serde_json::json!({"bounds": [7, 43, 8, 44]});
        let update = super::update(&fixture.store, &deep, &by_step(&release), &names(&["revised"]), &[]);
        let builds: Vec<(String, bool)> =
            update.unwrap().plan.builds().map(|build| (build.step.clone(), build.again)).collect();
        let expected = [("test/upper", false), ("test/join", false), ("test/count", true)];
        assert_eq!(builds, expected.map(|(step, again)| (step.to_string(), again)));
    }

    #[test]
    fn only_a_declared_input_can_lag_and_other_changes_still_propagate() {
        let fixture = fixture("refresh-input");
        let steps = layered();
        let base = released(&fixture, &steps);
        let deferred = [Refresh { name: "terrain", input: "test/upper", layers: &["test"] }];
        let builds = |steps: &[Step], outputs: &[Output], only: &[String], rules: &[Refresh]| {
            let update = super::update(&fixture.store, steps, &by_step(outputs), only, rules).unwrap();
            update.plan.work.iter().map(|b| b.step.clone()).collect::<Vec<_>>()
        };
        let mut next = layered();
        fixture.fetched_version("head", "2", "head.txt", b"newer\n");
        next[2].inputs = vec![snapshot("head", "2", &["head.txt"])];
        assert_eq!(builds(&next, &base, &[], &deferred), ["test/upper"]);
        assert_eq!(builds(&next, &base, &names(&["upper"]), &deferred), ["test/upper"]);
        let full = ["test/upper", "test/join", "test/count"];
        assert_eq!(builds(&next, &base, &[], &[]), full);
        let mut missing = base.clone();
        missing.iter_mut().find(|o| o.step == "test/join").unwrap().inputs.clear();
        assert_eq!(builds(&next, &missing, &[], &deferred), full);
        fixture.fetched_version("tail", "2", "tail.txt", b"heights\n");
        next[1].inputs[1] = snapshot("tail", "2", &[]);
        assert_eq!(builds(&next, &base, &[], &deferred), full);
        assert_eq!(
            builds(&next, &base, &names(&["upper"]), &deferred),
            ["test/upper"],
            "unrelated stale work stays put"
        );
    }
}
