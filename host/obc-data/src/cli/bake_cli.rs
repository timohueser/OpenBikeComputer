//! A foreground build with a local result. It never opens a target.

use std::fs;
use std::path::{Path, PathBuf};

use super::{api, listing, print_json, update_cli, Code, Error, Http, Prepared, Registry, Store};
use crate::engine::{plan, runs};
use crate::product::{Inputs, Steps, Unplanned};
use crate::regions::Regions;
use crate::release::Output;
use crate::settings::Settings;

/// A development build linked by the product binary.
pub struct Bake {
    pub name: &'static str,
    pub prepared: &'static [&'static str],
    pub steps: fn(&Path, &Inputs, &Regions, &Store) -> Result<Steps, Unplanned>,
    pub export: fn(&Store, &[Output], &Path) -> Result<(), String>,
}

#[derive(clap::Args)]
pub struct Args {
    /// What to build: routing or trailview.
    product: String,
    /// Region preset or comma-separated Geofabrik paths.
    #[arg(long, required_unless_present = "bbox", conflicts_with = "bbox")]
    region: Option<String>,
    /// West,south,east,north in degrees.
    #[arg(long = "box", allow_hyphen_values = true)]
    bbox: Option<String>,
    /// New directory for the standalone result.
    #[arg(long)]
    out: PathBuf,
}

#[derive(serde::Serialize, schemars::JsonSchema)]
pub(super) struct Baked {
    run: String,
    out: PathBuf,
}

pub(super) fn command(
    root: &Path,
    bakes: &[Bake],
    producers: &[&dyn Prepared],
    args: Args,
    json: bool,
) -> Result<(), Error> {
    let bake = bakes
        .iter()
        .find(|b| b.name == args.product)
        .ok_or_else(|| Code::Usage.error(format!("unknown bake `{}`", args.product)))?;
    let mut settings = Settings::default();
    update_cli::select(root, (args.region.as_deref(), args.bbox.as_deref()), &mut settings)?;
    let regions = settings.regions().map_err(|e| Code::Usage.error(e))?;
    let out = args.out;
    if out.symlink_metadata().is_ok() {
        return Err(Code::Usage.error(format!("{} already exists; choose a new directory", out.display())));
    }
    if let Some(parent) = out.parent().filter(|path| !path.as_os_str().is_empty()) {
        if !parent.is_dir() {
            return Err(Code::Usage.error(format!("create the parent directory {} first", parent.display())));
        }
    }
    let store = Store::open()?;
    let _using = store.using()?;
    let http = Http::new();
    let mut sources = Registry::load(root).map_err(|e| Code::InvalidData.error(e))?.sources;
    sources.retain(|s| s.fetch.kind != crate::sources::FetchKind::Prepared || bake.prepared.contains(&s.id.as_str()));
    let mut inputs = Inputs::new(settings, Default::default(), &sources);
    crate::prepared::resolve(http.roots(), (&sources, producers), &mut inputs)?;
    runs::stop_on_signals();
    let run = runs::Run::create(&store, std::env::args().skip(1))?;
    let id = run.id().to_owned();
    eprintln!("obc data: run {id}");
    api::work_in(run, |run| {
        let listed = listing::product_steps(
            bake.name,
            &mut inputs,
            |inputs| (bake.steps)(root, inputs, &regions, &store),
            &mut listing::fetcher(root, &store, &http, &sources, Some(run), true),
            false,
        )?
        .map_err(|e| Code::Blocked.error(e))?;
        if let Some(blocked) = listed.blocked.first() {
            return Err(Code::Blocked.error(blocked.reason.clone()));
        }
        let steps = listed.steps;
        crate::prepared::named(&steps, &sources)?;
        let plan = plan::plan(&store, &steps)?;
        let context = runs::Context {
            store: &store,
            root,
            sources: &sources,
            http: &http,
            kept: &Default::default(),
            served: &Default::default(),
            limits: runs::Limits::machine(),
        };
        run.build(&context, &steps, &plan).map_err(|e| Code::RunFailed.error(e))?;
        let outputs = plan::outputs(&store, &steps, context.kept)?
            .ok_or_else(|| Code::Failed.error("missing output after build"))?;
        run.check_stop(&store)?;
        fs::create_dir(&out).map_err(|e| Code::Failed.error(format!("{}: {e}", out.display())))?;
        if let Err(e) = (bake.export)(&store, &outputs, &out) {
            let _ = fs::remove_dir_all(&out);
            return Err(Code::Failed.error(format!("{}: {e}", out.display())));
        }
        Ok(())
    })?;
    if json {
        print_json(&Baked { run: id, out })
    } else {
        println!("{}: {}", bake.name, out.display());
        Ok(())
    }
}
