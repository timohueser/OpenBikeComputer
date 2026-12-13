//! `obc data get SOURCE… (--region ID | --box W,S,E,N)`: get what a bake of the area lacks of the
//! named sources, in one detached run: their fetches first, then their prepares one after another.
//! A prepare waits while another runs in the store. Stopping the run stops all of it.

use std::path::Path;

use clap::Args;
use schemars::JsonSchema;
use serde::Serialize;

use super::holding::{self, Need};
use super::prepare_cli::{self, Context, Done, PrepareReview};
use super::update_cli::{self, MachineCheck};
use super::{fetched, print_json, print_table, registry, Code, Error};
use crate::engine::runs::{self, Event, Phase, Run};
use crate::fetch::{http::Http, Request};
use crate::prepared::Prepared;
use crate::product::{Product, Wanted};
use crate::store::{sha256_hex, Store};

#[derive(Args)]
pub struct GetArgs {
    /// The sources, as `data/sources.toml` names them.
    #[arg(required = true)]
    sources: Vec<String>,
    /// The area of the bake: a region of `data/regions/`, or Geofabrik paths joined by `,`.
    #[arg(long, conflicts_with = "bbox", required_unless_present = "bbox")]
    region: Option<String>,
    /// The area of the bake as a box: west,south,east,north in degrees.
    #[arg(long = "box", allow_hyphen_values = true)]
    bbox: Option<String>,
    /// Get this version of a source, the one that `update --source` bakes.
    #[arg(long, value_name = "SOURCE@VERSION", value_parser = update_cli::named_version)]
    source: Vec<(String, String)>,
    /// Show the review, and change nothing.
    #[arg(long)]
    dry_run: bool,
    /// Start only when the review has this id, as `--dry-run` showed it.
    #[arg(long, value_name = "ID", conflicts_with = "dry_run")]
    expect: Option<String>,
}

/// What a person asks of a get.
struct Asked<'a> {
    /// Each once, in the order of the command.
    sources: Vec<&'a str>,
    area: holding::Area<'a>,
    /// `--source`.
    chosen: &'a [(String, String)],
    expect: Option<&'a str>,
}

/// The review of a get: what it starts, in order. Its id names that work, so `--expect ID` starts
/// a get only when it is the one that a person read.
#[derive(Debug, Serialize, JsonSchema)]
pub struct GetReview {
    /// The first 12 hex digits of the SHA-256 of the canonical JSON of the region, its boxes and
    /// each work: its source, each fetch with its version and params, and the review id of a
    /// prepare.
    pub id: String,
    pub region: String,
    pub name: String,
    /// The fetches, then the prepares, in the order of the command.
    pub work: Vec<Work>,
    /// What goes into the store: the known bytes of the fetches, and the store bytes of each
    /// prepare.
    pub store_bytes: u64,
    pub machine: MachineCheck,
    /// The arguments after `obc data` that start the get of this review.
    pub args: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Fetch,
    Prepare,
}

/// What a get does of one source.
#[derive(Debug, Serialize, JsonSchema)]
pub struct Work {
    pub source: String,
    pub action: Action,
    /// The version that the fetches get, `null` for the newest upstream; or the version that the
    /// prepare makes.
    pub version: Option<String>,
    /// The fetches of a fetch: one per set of params; 0 for a prepare.
    pub fetches: usize,
    /// The known bytes that go into the store; `null` when a fetch has no known size.
    pub bytes: Option<u64>,
    /// The review of a prepare, as `source prepare --dry-run` writes it; `null` for a fetch.
    pub prepare: Option<PrepareReview>,
    #[serde(skip)]
    fetch: Vec<Wanted>,
}

/// What a get did.
#[derive(Debug, Default)]
pub struct Got {
    /// Each source that it fetched, and the bytes of its files.
    fetched: Vec<(String, u64)>,
    prepared: Vec<Done>,
}

pub fn command(
    root: &Path,
    (products, prepared): (&[&dyn Product], &[&dyn Prepared]),
    args: GetArgs,
    json: bool,
) -> Result<(), Error> {
    let store = Store::open()?;
    let (http, today) = (Http::new(), crate::date::format(crate::date::today()));
    let context = Context { root, store: &store, http: &http, prepared };
    let mut sources: Vec<&str> = Vec::new();
    for id in &args.sources {
        if !sources.contains(&id.as_str()) {
            sources.push(id);
        }
    }
    let asked = Asked {
        sources,
        area: (args.region.as_deref(), args.bbox.as_deref()),
        chosen: &args.source,
        expect: args.expect.as_deref(),
    };
    let work = |run: &mut Run| get(&context, products, &asked, &today, run);
    if let Some(done) = super::api::detached(&store, work, print) {
        return done;
    }
    let review = review(&context, products, &asked, &today)?;
    if args.dry_run {
        return print_review(&review, json);
    }
    check(&review, asked.expect)?;
    super::api::start(&store, &review.args, Some(&review.id), json)
}

/// Review what a bake of the area lacks of each source of `asked`: the fetches that it lacks, or
/// the prepare of a version that covers the area.
fn review(context: &Context, products: &[&dyn Product], asked: &Asked, today: &str) -> Result<GetReview, Error> {
    let place = (context.root, context.store, context.http);
    let region = holding::of_area(place, (products, context.prepared), asked.area, asked.chosen)?;
    let (mut work, mut prepares) = (Vec::new(), Vec::new());
    for &id in &asked.sources {
        let at = region.sources.iter().find(|at| at.source == id).ok_or_else(|| {
            Code::Usage
                .error(format!("a bake of {} reads no `{id}`", region.name))
                .fix("Name a source that `obc data sources --region|--box` lists for the area.")
        })?;
        let need = &at.for_region;
        if let Some(reader) = &need.read_by {
            return Err(Code::Usage
                .error(format!("only the prepare of `{reader}` reads `{id}`"))
                .fix(format!("Get `{reader}`.")));
        }
        match need.need {
            Need::Held => {
                return Err(Code::Usage
                    .error(format!("a bake of {} lacks nothing of `{id}`; nothing changed", region.name))
                    .fix("Drop it from the command."))
            }
            Need::Unknown => {
                let why = at.why.as_deref().unwrap_or("a step list stops before it");
                return Err(Code::Blocked
                    .error(format!("what a bake of {} needs of `{id}` is not known yet: {why}", region.name))
                    .fix("Get what the step list stops at first, then this source."));
            }
            Need::Download => work.push(Work {
                source: id.into(),
                action: Action::Fetch,
                version: need.version.clone(),
                fetches: need.fetch.len(),
                bytes: (need.unknown_requests == 0).then_some(need.download_bytes),
                prepare: None,
                fetch: need.fetch.clone(),
            }),
            Need::Prepare => {
                let asked = prepare_cli::Asked { id, scope: asked.area, ..Default::default() };
                let review = prepare_cli::review(context, &asked, today)?;
                prepares.push(Work {
                    source: id.into(),
                    action: Action::Prepare,
                    version: Some(review.version.clone()),
                    fetches: 0,
                    bytes: Some(review.cost.store_bytes),
                    prepare: Some(review),
                    fetch: Vec::new(),
                });
            }
        }
    }
    work.extend(prepares);
    let store_bytes = work.iter().filter_map(|work| work.bytes).sum();
    let mut machine = MachineCheck::this(context.store)?;
    machine.refusals.extend(update_cli::disk_refusal(&machine, store_bytes));
    let sources = registry(context.root)?.sources;
    for work in &work {
        let refusals = work.prepare.iter().flat_map(|review| &review.machine.refusals);
        machine.refusals.extend(refusals.map(|refusal| format!("the prepare of `{}`: {refusal}", work.source)));
        let credential = sources.iter().find(|source| source.id == work.source).and_then(|s| s.credential.as_ref());
        if let Some(credential) = credential.filter(|credential| work.action == Action::Fetch && !credential.present())
        {
            machine.refusals.push(format!(
                "`{}` needs {}, which this machine lacks",
                work.source,
                credential.describe()
            ));
        }
    }
    let decisions = serde_json::json!({
        "region": region.region,
        "boxes": region.boxes,
        "work": work.iter().map(|work| serde_json::json!({
            "source": work.source,
            "fetch": work.fetch,
            "prepare": work.prepare.as_ref().map(|review| &review.id),
        })).collect::<Vec<_>>(),
    });
    let canonical = serde_json::to_vec(&crate::engine::sorted(decisions)).expect("the decisions are JSON");
    let id = sha256_hex(&canonical)[..12].to_string();
    let mut args: Vec<String> =
        ["get".to_string()].into_iter().chain(asked.sources.iter().map(|id| id.to_string())).collect();
    let (area, value) = match asked.area {
        (Some(region), _) => ("--region", region),
        (_, bbox) => ("--box", bbox.unwrap_or_default()),
    };
    args.extend([area.into(), value.into()]);
    for (source, version) in asked.chosen {
        args.extend(["--source".into(), format!("{source}@{version}")]);
    }
    args.extend(["--expect".into(), id.clone()]);
    Ok(GetReview { id, region: region.region, name: region.name, work, store_bytes, machine, args })
}

/// Refuse a get whose review is not `expect`, or that this machine cannot do.
fn check(review: &GetReview, expect: Option<&str>) -> Result<(), Error> {
    update_cli::expect("get", &review.id, expect)?;
    if !review.machine.refusals.is_empty() {
        return Err(Code::Blocked
            .error(format!("this machine cannot do the get: {}; nothing changed", review.machine.refusals.join("; ")))
            .fix("Do what each refusal says, or release space with `obc data clean`."));
    }
    Ok(())
}

/// Review again in `run`, then fetch, then prepare one source after another.
fn get(context: &Context, products: &[&dyn Product], asked: &Asked, today: &str, run: &mut Run) -> Result<Got, Error> {
    run.record(&Event::Phase { phase: Phase::Prepare })?;
    let review = review(context, products, asked, today)?;
    check(&review, asked.expect)?;
    let registry = registry(context.root)?;
    let mut got = Got::default();
    for work in &review.work {
        if run.stopping() {
            return Err(super::api::stopped());
        }
        if work.action == Action::Prepare {
            let asked = prepare_cli::Asked { id: &work.source, scope: asked.area, wait: true, ..Default::default() };
            got.prepared.push(prepare_cli::prepare(context, &asked, today, run)?);
            continue;
        }
        let source = super::find(&registry, &work.source)?;
        let mut bytes = 0;
        for wanted in &work.fetch {
            let request =
                Request { refresh: false, source, version: wanted.version.clone(), params: wanted.params.clone() };
            let snapshot = run.fetch_request(context.root, context.store, context.http, &request, &[]);
            bytes += fetched(source, snapshot)?.files.iter().map(|file| file.size).sum::<u64>();
        }
        got.fetched.push((work.source.clone(), bytes));
    }
    Ok(got)
}

fn print(got: &Got) -> Result<(), Error> {
    for (source, bytes) in &got.fetched {
        println!("{source}: fetched {}", runs::bytes(*bytes));
    }
    got.prepared.iter().for_each(prepare_cli::print_done);
    Ok(())
}

fn print_review(review: &GetReview, json: bool) -> Result<(), Error> {
    if json {
        return print_json(review);
    }
    println!("review {} of a get for {} ({})", review.id, review.name, review.region);
    let mut rows = Vec::new();
    for work in &review.work {
        let version = work.version.as_deref().unwrap_or("newest");
        let size = work.bytes.map_or("size unknown".into(), runs::bytes);
        let text = match &work.prepare {
            None => {
                let fetches = if work.fetches == 1 { "1 fetch".into() } else { format!("{} fetches", work.fetches) };
                format!("{}@{version}: {fetches}, {size}", work.source)
            }
            Some(prepare) => {
                let cost = &prepare.cost;
                let mut text = format!("{}@{version}: {size} into the store", work.source);
                if let Some(archive) = cost.archive_bytes {
                    text += &format!(", {} into the archive", runs::bytes(archive));
                }
                if let Some(wall_ms) = cost.wall_ms {
                    text += &format!(", about {}", runs::duration(wall_ms));
                }
                text
            }
        };
        let action = match work.action {
            Action::Fetch => "fetch",
            Action::Prepare => "prepare",
        };
        rows.push(vec![format!("  {action}"), text]);
    }
    let machine = match review.machine.refusals.as_slice() {
        [] => "this machine can do it".to_string(),
        refusals => format!("this machine cannot do it: {}", refusals.join("; ")),
    };
    rows.push(vec!["  machine".into(), machine]);
    rows.push(vec!["  start".into(), format!("obc data {}", review.args.join(" "))]);
    print_table(&rows);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::prepare_cli::tests::{setup, Sample, SOURCES};
    use crate::engine::tests::write;
    use crate::product::{Inputs, Pointer, Steps, Unplanned};
    use crate::regions::Regions;
    use crate::release::POINTERS;

    /// Reads `extra` and `sample`, and has no step.
    struct Reads;

    impl Product for Reads {
        fn name(&self) -> &'static str {
            "reads"
        }

        fn steps(&self, _: &Path, inputs: &Inputs, _: &Regions, store: &Store) -> Result<Steps, Unplanned> {
            let mut wanted = Vec::new();
            for id in ["extra", "sample"] {
                wanted.extend(crate::product::version(inputs, store, id, &[]).map_err(Unplanned::Failed)?.err());
            }
            match wanted.is_empty() {
                true => Ok(Vec::new().into()),
                false => Err(Unplanned::NeedsFetch(wanted)),
            }
        }

        fn pointer(&self) -> Pointer {
            Pointer { key: POINTERS[0], step: "reads/a", path: "a" }
        }
    }

    #[test]
    fn a_get_fetches_first_then_prepares_and_starts_only_for_its_review() {
        let (fixture, archive, _) = setup("get-order");
        let (url, _) = crate::fetch::tests::serve(|_, _| crate::fetch::tests::whole(b"extra\n"));
        let declared = url.replacen("http://", "https://", 1);
        let extra = |credential: &str| {
            format!(
                "[[source]]\nid = \"extra\"\nkind = \"data\"\nlicence = \"MIT\"\nfetch = {{ kind = \"http\", url = \"{declared}\" }}\n\
                 version = \"digest\"\nkeep = \"store\"\nredistribute = true\n{credential}"
            )
        };
        let sources =
            |credential| write(&fixture.root().join("data/sources.toml"), &format!("{SOURCES}\n{}", extra(credential)));
        sources("credential = { env = [\"OBC_TEST_GET_TOKEN\"] }\n");
        std::fs::create_dir_all(fixture.root().join("data/archive")).unwrap();
        let (root, http, today) = (fixture.root(), Http::loopback(&url).with_archive(&archive), "2026-10-01");
        let context = Context { root: &root, store: &fixture.store, http: &http, prepared: &[&Sample(1)] };
        let products: [&dyn Product; 1] = [&Reads];
        let asked =
            |expect| Asked { sources: vec!["sample", "extra"], area: (None, Some("0,0,1,1")), chosen: &[], expect };

        let refusals = review(&context, &products, &asked(None), today).unwrap().machine.refusals;
        let refusal = "`extra` needs OBC_TEST_GET_TOKEN, which this machine lacks".to_string();
        assert!(refusals.contains(&refusal), "{refusals:?}");
        sources("");

        let review = review(&context, &products, &asked(None), today).unwrap();
        let work: Vec<_> = review.work.iter().map(|work| (work.source.as_str(), work.action)).collect();
        assert_eq!(work, [("extra", Action::Fetch), ("sample", Action::Prepare)], "the fetches first");
        assert_eq!((review.work[0].fetches, review.work[0].bytes), (1, None), "no size before the fetch");
        assert_eq!(review.work[1].prepare.as_ref().unwrap().version, today);
        let start = ["get", "sample", "extra", "--box", "0,0,1,1", "--expect", &review.id];
        assert_eq!(review.args, start);

        let mut run = runs::Run::create(&fixture.store, start).unwrap();
        let other = get(&context, &products, &asked(Some("000000000000")), today, &mut run);
        assert_eq!(crate::cli::api::finish_run(run, other).unwrap_err().code, Code::Usage, "another review");
        assert!(fixture.store.snapshots("extra").unwrap().is_empty(), "nothing started");

        let mut run = runs::Run::create(&fixture.store, start).unwrap();
        let id = run.id().to_string();
        let got = get(&context, &products, &asked(Some(&review.id)), today, &mut run);
        let got = crate::cli::api::finish_run(run, got).unwrap();
        assert_eq!((got.fetched[0].0.as_str(), got.prepared[0].version.as_str()), ("extra", today));
        let log = std::fs::read_to_string(fixture.store.run(&id).join("log")).unwrap();
        let at = |text: &str| log.find(text).unwrap_or_else(|| panic!("no `{text}` in {log}"));
        assert!(at("extra@newest fetched") < at("phase build"), "{log}");
        let again = super::review(&context, &products, &asked(None), today).unwrap_err();
        assert!(again.message.contains("lacks nothing of `sample`"), "{}", again.message);
    }
}
