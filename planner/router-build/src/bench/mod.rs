//! The route bench: the route-quality measures of a region with the cost code of this checkout,
//! and the pairs of routes for a blind comparison of two checkouts.
mod measures;
mod net;
mod pairs;
mod panel;
mod prices;
mod signed;
#[cfg(test)]
mod tests;

use crate::base::Topology;
use crate::junction::Junctions;
use crate::Graph;
use net::Net;
use obc_dem::planner::Terrain;
use panel::{Pair, Panel, Spec};
use planner_router::model::{Profile, Weighting};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

const USAGE: &str = "Usage: route_bench run --pbf FILE --dem DIR --bounds W,S,E,N --out DIR [--town W,S,E,N] \
                     [--profiles NAME,…] [--weights FILE] [--pairs FILE [--pairs-box W,S,E,N]]\n       \
                     route_bench compare A/routes.json B/routes.json --names X,Y --out FILE.html";
const OPTIONS: [&str; 10] =
    ["weights", "pbf", "dem", "bounds", "out", "town", "profiles", "pairs", "pairs-box", "names"];
/// The distance between the points on a signed route.
const STEP_M: f64 = 5_000.0;
/// The set of the pairs file with the pairs of the blind comparison. Each other set is a panel.
const COMPARE: &str = "compare";

/// The cells of one table row of `bench.md` with their column names: one object of `bench.json`.
type Row = Vec<(String, Value)>;

fn round(value: f64, digits: i32) -> f64 {
    let scale = 10f64.powi(digits);
    (value * scale).round() / scale
}

fn row<const N: usize>(cells: [(&str, Value); N]) -> Row {
    cells.into_iter().map(|(name, value)| (name.to_string(), value)).collect()
}

fn objects(rows: &[Row]) -> Value {
    rows.iter().map(|row| Value::Object(row.iter().cloned().collect())).collect()
}

fn text(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_string)
}

fn table(rows: &[Row]) -> String {
    let line = |cells: Vec<String>| format!("| {} |\n", cells.join(" | "));
    let names: Vec<String> = rows[0].iter().map(|(name, _)| name.clone()).collect();
    let rule = line(vec!["---".to_string(); names.len()]);
    let body: String = rows.iter().map(|row| line(row.iter().map(|(_, value)| text(value)).collect())).collect();
    format!("{}{rule}{body}\n", line(names))
}

/// `rows` with a row for each column after the first, and a column for each row.
fn transposed(rows: &[Row]) -> Vec<Row> {
    let column = |k: usize| {
        let cells = rows.iter().map(|row| (text(&row[0].1), row[k].1.clone()));
        row([(rows[0][0].0.as_str(), json!(rows[0][k].0))]).into_iter().chain(cells).collect()
    };
    (1..rows[0].len()).map(column).collect()
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    eprintln!("Wrote {}", path.display());
    Ok(())
}

/// West, south, east and north in degrees.
fn area(text: &str) -> Result<[f64; 4], String> {
    let values: Option<Vec<f64>> = text.split(',').map(|value| value.parse().ok()).collect();
    values.and_then(|values| values.try_into().ok()).ok_or(format!("{text}: not W,S,E,N"))
}

/// The roads of the extract `pbf` inside `bounds`, with the heights of the GLO-30 tiles in `dem`.
fn import(pbf: &Path, dem: &Path, bounds: [f64; 4]) -> Result<Graph, String> {
    let tiles = obc_dem::planner::tiles_in(dem, bounds);
    if tiles.is_empty() {
        return Err(format!("{}: no GLO-30 tile of the bounds", dem.display()));
    }
    let terrain = Terrain::open(&tiles, "", None, bounds)?;
    let heights = crate::terrain::heights(&terrain);
    // The bench reads no cells: the largest cell size makes one cell of a region of up to
    // 2^24 - 1 junctions.
    crate::osm::import(&[pbf.to_path_buf()], bounds, &[(1 << 24) - 1], Some(&heights))
}

fn signed_rows(signed: &signed::Signed, walking: bool) -> [Vec<Row>; 2] {
    let levels = signed::levels(walking).into_iter().zip(signed.levels).chain([("all", signed.total)]);
    let shares = levels.filter(|(level, share)| share.relations > 0 || *level == "all").map(|(level, share)| {
        let percent = |metres: f64| json!(round(100.0 * metres / share.measured_m.max(1.0), 1));
        row([
            ("level", json!(level)),
            ("relations", json!(share.relations)),
            ("measured km", json!(round(share.measured_m / 1000.0, 1))),
            ("near %", percent(share.near_m)),
            ("same road %", percent(share.same_road_m)),
        ])
    });
    let legs = row([
        ("legs", json!(signed.legs)),
        ("legs with no split", json!(signed.legs_with_no_split)),
        ("splits", json!(signed.splits)),
        ("splits with a signed stretch that is not longer", json!(signed.not_longer)),
    ]);
    [shares.collect(), vec![legs]]
}

fn panel_row(name: &str, panel: &Panel) -> Row {
    // A panel with no route has no ratio and no rate.
    let number = |value: f64, digits| if value.is_finite() { json!(round(value, digits)) } else { json!("-") };
    let mut cells = row([
        ("set", json!(name)),
        ("pairs", json!(panel.pairs)),
        ("routes", json!(panel.routes)),
        ("km", json!(round(panel.total.length_m / 1000.0, 1))),
        ("length / shortest, p50", number(panel.detour[0], 3)),
        ("length / shortest, p95", number(panel.detour[1], 3)),
        ("length / shortest, max", number(panel.detour[2], 3)),
    ]);
    cells.extend(panel.total.rates().into_iter().map(|(name, rate)| (name.to_string(), number(rate, 2))));
    cells
}

/// Change only numeric preferences on a copy of the selected presets. The access rules,
/// difficulty limits and profile identities stay the same between runs.
fn weights(profiles: &mut [Profile], overrides: &Value) -> Result<(), String> {
    for (name, changes) in overrides.as_object().ok_or("Expected weights by profile")? {
        let profile =
            profiles.iter_mut().find(|p| &p.name == name).ok_or_else(|| format!("Unselected profile {name}"))?;
        for (key, value) in changes.as_object().ok_or("Expected a weight object")? {
            let number = || value.as_f64().ok_or_else(|| format!("Expected a number for {name} {key}"));
            match (key.as_str(), &mut profile.weighting) {
                ("surface", Weighting::Weighted { surface, .. }) => {
                    *surface = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
                }
                ("road", Weighting::Weighted { road, .. }) => {
                    *road = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
                }
                ("climb", Weighting::Weighted { climb, .. }) => *climb = number()?,
                ("route_bonus", _) if !profile.walking => profile.route_bonus = number()?,
                _ => return Err(format!("Unsupported weight {name} {key}")),
            }
        }
        profile.validate()?;
    }
    Ok(())
}

fn run(options: &HashMap<&str, &str>) -> Result<(), String> {
    let need = |name: &str| options.get(name).copied().ok_or(USAGE);
    let (pbf, dem, out) = (Path::new(need("pbf")?), Path::new(need("dem")?), Path::new(need("out")?));
    let bounds = area(need("bounds")?)?;
    let town = options.get("town").map(|text| area(text)).transpose()?;
    let pairs_box = options.get("pairs-box").map_or(Ok(bounds), |text| area(text))?;
    let names: Vec<&str> = options.get("profiles").map_or(vec!["touring"], |names| names.split(',').collect());
    let mut profiles = crate::profiles(&names)?;
    if let Some(path) = options.get("weights") {
        let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        weights(&mut profiles, &serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))?)?;
    }
    let mut specs = vec![("panel", Spec { classes: panel::PANEL, inside: None })];
    if town.is_some() {
        specs.push(("town", Spec { classes: panel::TOWN, inside: town }));
    }
    specs.push((COMPARE, Spec { classes: pairs::COMPARE, inside: Some(pairs_box) }));
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;

    let clock = Instant::now();
    let graph = import(pbf, dem, bounds)?;
    let topology = Topology::new(&graph.roads, graph.points.len())?;
    crate::check(&graph, &profiles)?;
    let costs = crate::costs(&graph, &topology, &profiles)?;
    let junctions = Junctions::new(&graph);
    eprintln!("Import and costs: {:.0} s", clock.elapsed().as_secs_f64());

    let prices: Vec<Row> = prices::price_list(&profiles)
        .into_iter()
        .map(|price| {
            let factor = |factor: Option<f64>| factor.map_or(json!("-"), |factor| json!(round(factor, 3)));
            let factors = price.factors.into_iter().map(|(column, value)| (column, factor(value)));
            row([("tags", json!(price.tags))]).into_iter().chain(factors).collect()
        })
        .collect();
    let mut text = format!(
        "# Route bench\n\n- OSM: `{}`, bounds `{}`\n- Terrain: `{}`\n\n",
        pbf.display(),
        need("bounds")?,
        dem.display()
    );
    let (mut results, mut routes, mut sets) = (serde_json::Map::new(), serde_json::Map::new(), None);
    let mut overlay = serde_json::Map::new();
    for (index, profile) in profiles.iter().enumerate() {
        let clock = Instant::now();
        let net = Net::new(&graph, &topology, &junctions, &costs, index);
        let [shares, legs] = signed_rows(&signed::signed_share(&net, STEP_M)?, profile.walking);
        if let (Some(path), None) = (options.get("pairs"), &sets) {
            sets = Some(pairs::sets(Path::new(path), &net, &specs)?);
        }
        // The pairs of each set: those of the pairs file, else a draw with this profile.
        let by_set: Vec<(&str, Vec<Pair>)> = match &sets {
            Some(sets) => {
                let snapped = sets.iter().map(|(name, ends)| Ok((name.as_str(), pairs::snap(&net, ends)?)));
                snapped.collect::<Result<_, String>>()?
            }
            None => {
                let panels = specs.iter().filter(|(name, _)| *name != COMPARE);
                panels.map(|(name, spec)| Ok((*name, panel::sample(&net, spec)?))).collect::<Result<_, String>>()?
            }
        };
        let mut panels = Vec::new();
        for (name, pairs) in &by_set {
            if *name == COMPARE {
                routes.insert(profile.name.clone(), pairs::routes(&net, pairs)?);
                overlay.insert(profile.name.clone(), pairs::overlay(&net, pairs));
            } else {
                panels.push(panel_row(name, &panel::panel(&net, pairs)?));
            }
        }
        text += &format!("## `{}`\n\nThe signed routes:\n\n{}{}", profile.name, table(&shares), table(&legs));
        text += &format!("The panels:\n\n{}", table(&transposed(&panels)));
        let result = json!({"signed": objects(&shares), "legs": objects(&legs)[0], "panels": objects(&panels)});
        results.insert(profile.name.clone(), result);
        eprintln!("Profile {}: {:.0} s", profile.name, clock.elapsed().as_secs_f64());
    }
    text += &format!("## Price list\n\nThe cost of 1 m of flat road:\n\n{}", table(&prices));
    let inputs = json!({"pbf": pbf, "dem": dem, "bounds": bounds, "town": town, "pairs": options.get("pairs"), "presets": profiles});
    let bench = json!({"inputs": inputs, "profiles": results, "prices": objects(&prices)});
    write(&out.join("bench.json"), &format!("{bench:#}\n"))?;
    write(&out.join("bench.md"), &text)?;
    if let Some(sets) = sets {
        let routes = json!({"pairs": sets[COMPARE], "routes": routes, "overlay": overlay});
        write(&out.join("routes.json"), &routes.to_string())?;
    }
    Ok(())
}

fn compare(options: &HashMap<&str, &str>, runs: &[&str]) -> Result<(), String> {
    let (Some(names), Some(out), [a, b]) = (options.get("names"), options.get("out"), runs) else {
        return Err(USAGE.into());
    };
    let Some((x, y)) = names.split_once(',') else { return Err(USAGE.into()) };
    let read = |path: &str| -> Result<Value, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))
    };
    let (data, missing) = pairs::compare([&read(a)?, &read(b)?], [x, y])?;
    eprintln!("{missing} pairs have no route in one of the runs");
    write(Path::new(out), &pairs::page(&data))
}

fn command(args: &[String]) -> Result<(), String> {
    let (mut options, mut rest) = (HashMap::new(), Vec::new());
    let mut words = args.iter().map(String::as_str);
    while let Some(word) = words.next() {
        match word.strip_prefix("--") {
            None => rest.push(word),
            Some(name) if OPTIONS.contains(&name) => {
                options.insert(name, words.next().ok_or(USAGE)?);
            }
            Some(_) => return Err(USAGE.into()),
        }
    }
    match rest.split_first() {
        Some((&"run", [])) => run(&options),
        Some((&"compare", runs)) => compare(&options, runs),
        _ => Err(USAGE.into()),
    }
}

/// The command `route_bench`.
pub fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(error) = command(&args) {
        eprintln!("route_bench: {error}");
        std::process::exit(1);
    }
}
