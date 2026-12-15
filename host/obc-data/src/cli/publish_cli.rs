//! `obc data publish TARGET`: give TARGET the release that `local`, this computer, serves, as it
//! is: the same id, manifest and files. Nothing bakes. The review says what changes for riders
//! against what TARGET serves; the run uploads what TARGET lacks, waits until the follower of an R2
//! target serves the planner release, and switches. It lists no target and deletes no key.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use clap::Args;
use schemars::JsonSchema;
use serde::Serialize;

use super::update_cli::{self, AfterUpdate};
use super::{print_json, print_table, Code, Error};
use crate::engine::runs::{Phase, Run};
use crate::fetch::http::Http;
use crate::product::Product;
use crate::release::{self, Release, Serving};
use crate::store::{sha256_hex, Store};
use crate::target::{Tag, Target};

/// The target whose release a publish gives: this computer.
pub const FROM: &str = "local";

#[derive(Args)]
pub struct PublishArgs {
    /// The target, as `data/targets.toml` names it.
    target: String,
    /// Review without publishing. This is the default for an R2 target.
    #[arg(long, conflicts_with_all = ["yes", "accept_format_change"])]
    dry_run: bool,
    /// Start only when the review has this id, as `--dry-run` showed it.
    #[arg(long, value_name = "ID", conflicts_with = "dry_run")]
    expect: Option<String>,
    /// Publish also when the format of a layer changes: its readers need new data.
    #[arg(long)]
    accept_format_change: bool,
    /// Do not ask before a publish to an R2 target. Required without a terminal.
    #[arg(long)]
    yes: bool,
}

impl PublishArgs {
    fn review_only(&self, target: &Target) -> bool {
        self.dry_run
            || (matches!(target, Target::R2(_)) && self.expect.is_none() && !self.yes && !self.accept_format_change)
    }
}

/// The review of a publish.
#[derive(Debug, Serialize, JsonSchema)]
pub struct PublishReview {
    /// The first 12 hex digits of the SHA-256 of the canonical JSON of the target, the tag of its
    /// `release.json` and the release.
    pub id: String,
    pub target: String,
    /// The release that `local` serves: what the target serves after the publish.
    pub release: String,
    /// The release that the target serves now; `null` while it serves nothing.
    pub serving: Option<String>,
    /// The name of the region of the target now, `null` while it serves nothing, and of the release;
    /// its id when the registry has no such region.
    pub area: Change<Option<String>>,
    /// The countries that the regions name, which riders gain and lose.
    pub countries: Gained,
    /// Each layer of either release that the publish changes for riders, in byte order.
    pub layers: Vec<LayerMove>,
    /// Each source whose versions differ between the two releases, in byte order.
    pub sources: Vec<SourceMove>,
    /// The keys of the release that the target lacks, the manifest among them, and their size.
    pub upload: Upload,
    /// Why the publish refuses, each with its fix: what the target needs and the release lacks, and
    /// for `prod` a follower that cannot read the manifest or a tiles Worker that cannot read the grid.
    pub refusals: Vec<String>,
    /// For `prod`: what else its follower or its tiles Worker lacks to serve the release, each with
    /// its fix. The run of the publish waits at router-ready for the follower.
    pub services: Vec<String>,
    pub after: AfterUpdate,
    /// The arguments after `obc data` that start the publish of this review.
    pub args: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct Change<T> {
    pub from: T,
    pub to: T,
}

#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct Gained {
    pub gained: Vec<String>,
    pub lost: Vec<String>,
}

/// A layer that the publish changes.
#[derive(Debug, Serialize, JsonSchema)]
pub struct LayerMove {
    pub layer: String,
    pub change: Moved,
    /// The format of the target and of the release, when it changes. Old readers keep what they
    /// have and get no new data until they update.
    pub format: Option<Change<u32>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Moved {
    /// The target has no output of the layer.
    New,
    Changed,
    /// The release has no output of the layer.
    Gone,
}

#[derive(Debug, Serialize, JsonSchema)]
pub struct SourceMove {
    pub source: String,
    /// The versions that the target's release reads, sorted; empty while it reads none.
    pub from: Vec<String>,
    pub to: Vec<String>,
}

#[derive(Debug, Default, Serialize, JsonSchema)]
pub struct Upload {
    pub keys: u64,
    pub bytes: u64,
}

/// What a publish did.
#[derive(Debug)]
pub struct Published {
    pub target: String,
    pub review: String,
    /// The release that the target serves now.
    pub serving: String,
    /// Its rollback; `null` when it has none.
    pub rollback: Option<String>,
}

pub fn command(root: &Path, products: &[&dyn Product], args: PublishArgs, json: bool) -> Result<(), Error> {
    let store = Store::open()?;
    let find = |name: &str| crate::target::find(root, name, &store).map_err(|e| Code::Usage.error(e));
    let (from, target) = (find(FROM)?, find(&args.target)?);
    if args.target == FROM {
        return Err(Code::Usage
            .error(format!("`{FROM}` is the target whose release a publish gives"))
            .fix("Name the target that gets it, such as `prod`."));
    }
    super::api::writable(&args.target, &target, true)?;
    let store = store.reading(&from);
    let (http, name) = (Http::new(), args.target.as_str());
    let work = |run: &mut Run| {
        publish(
            root,
            &store,
            &http,
            ((name, &target), &from),
            products,
            (args.expect.as_deref(), args.accept_format_change),
            run,
        )
    };
    if let Some(done) = super::api::detached(&store, work, print) {
        return done;
    }
    let review = review(root, &store, &http, ((name, &target), &from), products)?.review;
    if args.review_only(&target) {
        return print_review(&review, json, &target);
    }
    check(&review, args.expect.as_deref(), args.accept_format_change)?;
    let what = format!("a publish to `{name}`");
    let dry_run = format!("obc data publish {name} --dry-run`");
    let question = format!("Publish release {} to `{name}`, which serves riders", &review.release[..12]);
    super::api::approved(&target, (args.expect.is_some(), args.yes), (&what, &dry_run, &question))?;
    super::api::start(&store, &review.args, Some(&review.id), json)
}

/// The conditional switch must use the exact target tag that went into the review ID.
#[derive(Debug)]
struct Reviewed {
    review: PublishReview,
    base: Option<(Serving, Tag)>,
    serving: Option<Release>,
    next: Release,
    /// The keys of `next` that the target lacks, each with its size.
    lacks: BTreeMap<String, u64>,
}

/// The release of `from` and the target `name` as they are now, and what a publish changes. It asks
/// the services of prod whether they can serve the release.
fn review(
    root: &Path,
    store: &Store,
    http: &Http,
    ((name, target), from): ((&str, &Target), &Target),
    products: &[&dyn Product],
) -> Result<Reviewed, Error> {
    let given = release::serving(from)?.ok_or_else(|| {
        Code::Usage
            .error(format!("`{FROM}` serves no release; nothing to publish"))
            .fix(format!("Bake one first: `obc data update {FROM} --region ID`."))
    })?;
    let id = given.0.serving.id;
    let next = update_cli::read(FROM, from, &id)?;
    if sha256_hex(&next.canonical()) != id {
        return Err(Code::Usage
            .error(format!("release {} of `{FROM}` has an older manifest format; nothing changed", &id[..12]))
            .fix(format!("Write it again in this format: `obc data update {FROM}`.")));
    }
    let files = next.load(release::in_store(store))?;
    let base = release::serving(target)?;
    let serving = base.as_ref().map(|(base, _)| update_cli::read(name, target, &base.serving.id)).transpose()?;
    let rollback = match base.as_ref().and_then(|(base, _)| base.rollback.as_ref()) {
        Some(role) => Some((role.id.as_str(), update_cli::read(name, target, &role.id)?)),
        None => None,
    };
    // A bucket is asked only for the keys of the releases that it serves and keeps.
    let kept = match target {
        Target::R2(_) => {
            let at_target = store.reading(target);
            let roles = base.iter().map(|(base, _)| base.serving.id.as_str()).zip(&serving);
            let mut kept = BTreeSet::new();
            for (role, release) in roles.chain(rollback.iter().map(|(role, release)| (*role, release))) {
                kept.insert(release::manifest_key(role));
                kept.extend(release.keys(&release.load(release::in_store(&at_target))?).into_keys());
            }
            Some(kept)
        }
        Target::Dir(_) => None,
    };
    let on: Vec<&dyn Product> = products.iter().copied().filter(|product| product.on(&next.settings)).collect();
    let lacks = release::lacks(target, &next, &files, kept.as_ref(), &files.brotli_keys(&on))?;
    // A target that serves the release gets the keys of it that are gone, and its pointers
    // written again when one drifted.
    let repairs = base.as_ref().is_some_and(|(base, _)| base.serving.id == id);
    if repairs && lacks.is_empty() && release::drift(target, &next)?.is_empty() {
        return Err(Code::Usage
            .error(format!("`{name}` serves release {} already; nothing to publish", &id[..12]))
            .fix(format!("Bake a new release on this computer first: `obc data update {FROM}`.")));
    }
    let decisions = serde_json::json!({ "target": name, "base": base.as_ref().map(|(_, tag)| &tag.0), "release": id });
    let canonical = serde_json::to_vec(&crate::engine::sorted(decisions)).expect("the decisions are JSON");
    let review_id = sha256_hex(&canonical)[..12].to_string();
    let upload = Upload { keys: lacks.len() as u64, bytes: lacks.values().sum() };
    let after = AfterUpdate {
        rollback: match repairs {
            true => rollback.as_ref().map(|(rollback_id, _)| rollback_id.to_string()),
            false => base.as_ref().map(|(base, _)| base.serving.id.clone()),
        },
        collects: None,
    };
    let regions = |release: &Release| release.settings.regions().ok();
    let countries = |release: &Release| -> BTreeSet<String> {
        let Some(regions) = regions(release) else { return BTreeSet::new() };
        let leaves = regions.leaves(&release.settings.region).unwrap_or_default();
        leaves.iter().filter_map(|leaf| regions.get(leaf)).flat_map(|region| region.countries.clone()).collect()
    };
    let area_name = |release: &Release| Some(super::overview::area_name(release));
    let (now, then) = (serving.as_ref().map(countries).unwrap_or_default(), countries(&next));
    let mut args: Vec<String> = ["publish", name, "--expect", &review_id].map(String::from).into();
    let layers = layer_moves(serving.as_ref(), &next);
    if layers.iter().any(|layer| layer.format.is_some()) {
        args.push("--accept-format-change".into());
    }
    let [blocking, services] = services(root, http, target, &next);
    let review = PublishReview {
        id: review_id,
        target: name.into(),
        release: id,
        serving: base.as_ref().map(|(base, _)| base.serving.id.clone()),
        area: Change { from: serving.as_ref().and_then(area_name), to: area_name(&next) },
        countries: Gained {
            gained: then.difference(&now).cloned().collect(),
            lost: now.difference(&then).cloned().collect(),
        },
        layers,
        sources: source_moves(serving.as_ref(), &next),
        upload,
        refusals: refusals(root, name, products, &next).into_iter().chain(blocking).collect(),
        services,
        after,
        args,
    };
    Ok(Reviewed { review, base, serving, next, lacks })
}

/// The outputs of a layer, as step and digest, and the format of the layer.
type LayerOutputs<'a> = (BTreeSet<(&'a str, &'a str)>, u32);

/// The outputs of each layer of `release`.
fn outputs(release: Option<&Release>) -> BTreeMap<&str, LayerOutputs<'_>> {
    let mut layers: BTreeMap<&str, LayerOutputs> = BTreeMap::new();
    for output in release.iter().flat_map(|release| &release.outputs) {
        let layer = layers.entry(output.layer.as_str()).or_insert((BTreeSet::new(), output.format));
        layer.0.insert((output.step.as_str(), output.digest.as_str()));
    }
    layers
}

/// Each layer whose outputs differ between `serving` and `next`, with a change of its format.
fn layer_moves(serving: Option<&Release>, next: &Release) -> Vec<LayerMove> {
    let (old, new) = (outputs(serving), outputs(Some(next)));
    let names: BTreeSet<&str> = old.keys().chain(new.keys()).copied().collect();
    names
        .into_iter()
        .filter_map(|layer| {
            let (change, format) = match (old.get(layer), new.get(layer)) {
                (None, _) => (Moved::New, None),
                (_, None) => (Moved::Gone, None),
                (Some(old), Some(new)) if old == new => return None,
                (Some(old), Some(new)) => {
                    (Moved::Changed, (old.1 != new.1).then_some(Change { from: old.1, to: new.1 }))
                }
            };
            Some(LayerMove { layer: layer.into(), change, format })
        })
        .collect()
}

/// Each source whose versions differ between `serving` and `next`.
fn source_moves(serving: Option<&Release>, next: &Release) -> Vec<SourceMove> {
    let versions = |release: Option<&Release>| {
        let mut sources: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for fetched in release.iter().flat_map(|release| &release.sources) {
            sources.entry(fetched.source.clone()).or_default().insert(fetched.version.clone());
        }
        sources
    };
    let (old, new) = (versions(serving), versions(Some(next)));
    let names: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
    let none = BTreeSet::new();
    names
        .into_iter()
        .filter_map(|source| {
            let (from, to) = (old.get(source).unwrap_or(&none), new.get(source).unwrap_or(&none));
            (from != to).then(|| SourceMove {
                source: source.clone(),
                from: from.iter().cloned().collect(),
                to: to.iter().cloned().collect(),
            })
        })
        .collect()
}

/// What the target `name` needs that `release` lacks, each with its fix: the pointer and the
/// required parts of each product that it needs.
pub(super) fn refusals(root: &Path, name: &str, products: &[&dyn Product], release: &Release) -> Vec<String> {
    let mut refusals = Vec::new();
    for product in update_cli::needed(root, name, products) {
        let key = product.pointer().key;
        if !release.pointers.iter().any(|pointer| pointer.key == key) {
            let remedy = if key == release::POINTERS[0] {
                "Include device maps in the local bake"
            } else {
                "Bake the planner locally"
            };
            refusals.push(format!("{remedy} before publishing to {name}. The release lacks {key}."));
        } else {
            for part in product.missing_parts(&release.settings) {
                refusals.push(format!("Bake the required part `{part}` on {FROM} before publishing to {name}."));
            }
        }
    }
    refusals
}

/// For a publish to prod, the root of an R2 bucket, of a release with planner layers: why its
/// follower or its tiles Worker cannot serve the release, as [`super::deploy_cli::problems`].
fn services(root: &Path, http: &Http, target: &Target, release: &Release) -> [Vec<String>; 2] {
    let formats: Vec<(&str, u32)> =
        outputs(Some(release)).into_iter().map(|(layer, (_, format))| (layer, format)).collect();
    let prod = matches!(target, Target::R2(remote) if remote.prefix.is_empty());
    if !prod || !formats.iter().any(|(layer, _)| layer.starts_with("planner/")) {
        return [Vec::new(), Vec::new()];
    }
    super::deploy_cli::review(root, http, &formats)
}

/// Refuse a publish whose review is not `expect`, that changes a format without
/// `accept_format_change`, or that the review refuses.
fn check(review: &PublishReview, expect: Option<&str>, accept_format_change: bool) -> Result<(), Error> {
    update_cli::expect(&review.target, &review.id, expect)?;
    let formats: Vec<String> = review
        .layers
        .iter()
        .filter_map(|layer| {
            layer.format.as_ref().map(|format| format!("{} {} → {}", layer.layer, format.from, format.to))
        })
        .collect();
    if !formats.is_empty() && !accept_format_change {
        return Err(Code::Usage
            .error(format!(
                "the publish changes the format of {}: old readers keep what they have and get no new data until \
                 they update; nothing changed",
                formats.join("; ")
            ))
            .fix("Start it with `--accept-format-change` when the readers can read the new format."));
    }
    if !review.refusals.is_empty() {
        return Err(Code::Blocked
            .error(format!("{} Nothing changed.", review.refusals.join(" ")))
            .fix(format!("Then review it again: `obc data publish {} --dry-run`.", review.target)));
    }
    Ok(())
}

/// Publish the release of `from` to the target `name` while the run holds the lock of the target:
/// review again, verify, upload, wait for the follower of an R2 target and switch.
fn publish(
    root: &Path,
    store: &Store,
    http: &Http,
    ((name, target), from): ((&str, &Target), &Target),
    products: &[&dyn Product],
    (expect, accept_format_change): (Option<&str>, bool),
    run: &mut Run,
) -> Result<Published, Error> {
    update_cli::locked(store, (name, target), run, |run, held| {
        let Reviewed { review, base, serving, next, lacks } =
            review(root, store, http, ((name, target), from), products)?;
        check(&review, expect, accept_format_change)?;
        let again = format!("obc data publish {name}");
        let on: Vec<&dyn Product> = products.iter().copied().filter(|product| product.on(&next.settings)).collect();
        if let Some((current, _)) = base.as_ref().filter(|(base, _)| base.serving.id == review.release) {
            // The target serves the release: it gets the keys that are gone, and a switch writes
            // its pointers again.
            update_cli::enter_as((run, held), (&format!("target `{name}`"), &again), Phase::Upload)?;
            release::publish(target, store, &next, Some(&lacks), &on)?;
            update_cli::switch_to((name, target, &again), base.as_ref(), &review.release, http, None, (run, held))?;
            let rollback = current.rollback.as_ref().map(|role| role.id.clone());
            return Ok(Published { target: name.into(), review: review.id, serving: review.release, rollback });
        }
        // Verify reads the files of what the target serves, and of the release from `local`.
        let store = store.reading(target);
        let serving_now = update_cli::deliver(
            (root, &store, http),
            (name, target, &again),
            &on,
            (serving.as_ref(), &next, base.as_ref()),
            Some(&lacks),
            (run, held),
        )?;
        Ok(Published {
            target: name.into(),
            review: review.id,
            serving: serving_now,
            rollback: base.map(|(base, _)| base.serving.id),
        })
    })
}

/// Write what a publish did.
fn print(published: &Published) {
    match &published.rollback {
        Some(rollback) => {
            println!("{} serves release {}; rollback {}", published.target, &published.serving[..12], &rollback[..12])
        }
        None => println!("{} serves release {}", published.target, &published.serving[..12]),
    }
    println!("review {}", published.review);
}

/// Write `review` to standard output.
fn print_review(review: &PublishReview, json: bool, target: &Target) -> Result<(), Error> {
    if json {
        return print_json(review);
    }
    let short = |id: &str| id[..12].to_string();
    println!("review {} of a publish to {}", review.id, review.target);
    let mut rows = vec![vec!["  release".to_string(), short(&review.release)]];
    rows.push(vec!["  serving".into(), review.serving.as_deref().map_or("nothing".into(), short)]);
    let area = |name: &Option<String>| name.clone().unwrap_or_else(|| "none".into());
    rows.push(vec!["  area".into(), format!("{} → {}", area(&review.area.from), area(&review.area.to))]);
    for (label, countries) in [("  gains", &review.countries.gained), ("  loses", &review.countries.lost)] {
        if !countries.is_empty() {
            rows.push(vec![label.into(), countries.join(", ")]);
        }
    }
    for layer in &review.layers {
        let format = layer.format.as_ref().map(|format| format!(", format {} → {}", format.from, format.to));
        let change = match layer.change {
            Moved::New => "new",
            Moved::Changed => "changed",
            Moved::Gone => "gone",
        };
        rows.push(vec![format!("  {}", layer.layer), format!("{change}{}", format.unwrap_or_default())]);
    }
    let versions = |versions: &[String]| if versions.is_empty() { "none".to_string() } else { versions.join(", ") };
    for source in &review.sources {
        rows.push(vec![
            format!("  {}", source.source),
            format!("{} → {}", versions(&source.from), versions(&source.to)),
        ]);
    }
    rows.push(vec!["  upload".into(), format!("{} keys, {} bytes", review.upload.keys, review.upload.bytes)]);
    if let Some(rollback) = &review.after.rollback {
        rows.push(vec!["  rollback".into(), short(rollback)]);
    }
    print_table(&rows);
    for line in review.refusals.iter().chain(&review.services) {
        println!("  ! {line}");
    }
    if review.refusals.is_empty() {
        let command = review.args.join(" ");
        if matches!(target, Target::R2(_)) {
            println!("After the owner approves review {}, run\n  obc data {command} --yes", review.id);
        } else {
            println!("Run\n  obc data {command}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::update_cli::tests::{region, update, Counter, Pipeline};
    use crate::engine::tests::{fixture, write, Fixture};

    #[test]
    fn only_a_bare_bucket_publish_defaults_to_review() {
        use clap::Parser;
        let bucket = Target::R2(crate::r2::Remote {
            public: "https://example.org".into(),
            bucket: "maps".into(),
            prefix: String::new(),
        });
        let dir = Target::Dir("copy".into());
        let parse = |flags: &[&str]| {
            let cli = crate::cli::Cli::try_parse_from(
                ["obc-data", "publish", "prod"].into_iter().chain(flags.iter().copied()),
            )
            .unwrap();
            let Some(crate::cli::Command::Publish(args)) = cli.command else { unreachable!() };
            args
        };
        assert!(parse(&[]).review_only(&bucket));
        assert!(!parse(&[]).review_only(&dir));
        assert!(parse(&["--dry-run"]).review_only(&dir));
        for flags in [&["--yes"][..], &["--accept-format-change"], &["--expect", "123456789abc"]] {
            assert!(!parse(flags).review_only(&bucket));
        }
    }

    const PRODUCTS: [&dyn Product; 2] = [&Pipeline, &Counter];

    /// Publish what `local` of `fixture` serves to `target`, with `expect` and `accept`.
    fn publish_to(
        fixture: &Fixture,
        target: &Target,
        (expect, accept): (Option<&str>, bool),
    ) -> Result<Published, Error> {
        let from = Target::Dir(fixture.scratch.0.join(FROM));
        let store = fixture.store.reading(&from);
        let mut run = Run::create(&fixture.store, ["publish", "copy"]).unwrap();
        let root = fixture.root();
        let published =
            publish(&root, &store, &Http::new(), (("copy", target), &from), &PRODUCTS, (expect, accept), &mut run);
        crate::cli::api::finish_run(run, published)
    }

    fn review_of(fixture: &Fixture, target: &Target) -> PublishReview {
        let from = Target::Dir(fixture.scratch.0.join(FROM));
        let http = Http::new();
        review(&fixture.root(), &fixture.store.reading(&from), &http, (("copy", target), &from), &PRODUCTS)
            .unwrap()
            .review
    }

    #[test]
    fn a_publish_gives_the_target_the_release_of_local_as_it_is_and_keeps_the_one_before() {
        let fixture = fixture("publish-copy");
        fixture.with_sources(&[]);
        let local = Target::Dir(fixture.scratch.0.join(FROM));
        let copy = Target::Dir(fixture.scratch.0.join("copy"));
        let first = update(&fixture, &local, region).unwrap().serving;

        let review = review_of(&fixture, &copy);
        assert_eq!((review.release.as_str(), review.serving.as_deref()), (first.as_str(), None));
        assert!(review.layers.iter().all(|layer| layer.change == Moved::New), "{:?}", review.layers);
        assert!(review.upload.keys > 1 && review.refusals.is_empty(), "{review:?}");
        let refused = publish_to(&fixture, &copy, (Some("000000000000"), false)).unwrap_err();
        assert_eq!(refused.code, Code::Usage, "another review id");
        assert_eq!(publish_to(&fixture, &copy, (Some(&review.id), false)).unwrap().serving, first);
        let manifest =
            |dir: &str| std::fs::read(fixture.scratch.0.join(dir).join(release::manifest_key(&first))).unwrap();
        assert_eq!(manifest("copy"), manifest(FROM), "the same manifest, so the same id");
        assert_eq!(release::serving(&copy).unwrap().unwrap().0.serving.id, first);
        let from = fixture.store.reading(&local);
        let again =
            super::review(&fixture.root(), &from, &Http::new(), (("copy", &copy), &local), &PRODUCTS).unwrap_err();
        assert!(again.message.contains("serves release"), "{}", again.message);
        for key in release::POINTERS {
            assert!(copy.get(key).unwrap().is_none(), "local catalogues come from the manifest");
        }

        // The same publish gives the target a key of the release that is gone.
        let objects = fixture.scratch.0.join("copy/objects");
        let gone = std::fs::read_dir(&objects).unwrap().next().unwrap().unwrap().path();
        std::fs::remove_file(&gone).unwrap();
        let review = review_of(&fixture, &copy);
        assert!(review.upload.keys == 1 && review.after.collects.is_none(), "{review:?}");
        assert_eq!(publish_to(&fixture, &copy, (Some(&review.id), false)).unwrap().serving, first);
        assert!(gone.is_file());

        write(&fixture.root().join("revised"), "test/upper");
        let second = update(&fixture, &local, |_| Ok(())).unwrap().serving;
        let review = review_of(&fixture, &copy);
        assert_eq!(review.serving.as_deref(), Some(first.as_str()));
        assert_eq!(review.after.rollback.as_deref(), Some(first.as_str()));
        assert!(review.layers.iter().any(|layer| layer.change == Moved::Changed), "{:?}", review.layers);
        let published = publish_to(&fixture, &copy, (None, false)).unwrap();
        assert_eq!((published.serving, published.rollback), (second, Some(first)));
    }

    #[test]
    fn a_format_change_is_asked_at_the_publish_and_a_release_without_what_the_target_needs_is_refused() {
        let fixture = fixture("publish-format");
        fixture.with_sources(&[]);
        let local = Target::Dir(fixture.scratch.0.join(FROM));
        let copy = Target::Dir(fixture.scratch.0.join("copy"));
        update(&fixture, &local, region).unwrap();
        publish_to(&fixture, &copy, (None, false)).unwrap();
        write(&fixture.root().join("format-2"), "");
        let next = update(&fixture, &local, |_| Ok(())).unwrap().serving;
        let review = review_of(&fixture, &copy);
        let format =
            review.layers.iter().find_map(|layer| layer.format.as_ref().map(|format| (format.from, format.to)));
        assert_eq!(format, Some((1, 2)));
        assert!(review.args.ends_with(&["--accept-format-change".into()]), "{:?}", review.args);
        let refused = publish_to(&fixture, &copy, (None, false)).unwrap_err();
        assert!(refused.message.contains("test 1 → 2"), "{}", refused.message);
        assert_eq!(publish_to(&fixture, &copy, (None, true)).unwrap().serving, next);

        let mut release = update_cli::read(FROM, &local, &next).unwrap();
        release.pointers.retain(|pointer| pointer.key != release::POINTERS[0]);
        let root = fixture.root();
        let lacks = refusals(&root, "copy", &PRODUCTS, &release);
        assert!(matches!(&lacks[..], [one] if one.contains(release::POINTERS[0])), "{lacks:?}");
        write(&root.join("data/targets.toml"), "[copy]\nkind = \"dir\"\ndevice = false\n");
        assert!(refusals(&root, "copy", &PRODUCTS, &release).is_empty(), "a target that needs no device catalogue");
    }
}
