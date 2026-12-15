use std::collections::BTreeMap;
use std::path::Path;

use obc_data::engine::{Client, Function, Input, Layer, Run, Shape, Step};
use obc_data::product::{Inputs, Unplanned, Wanted};
use obc_data::sources::{attribution, embedded};
use obc_data::store::Store;
use obc_dem::step::GLO30;
use planner_router_build::step;
use serde::Deserialize;
use serde_json::json;

use super::{layer_files, snapshot, whole, Routing, BOUNDED_OSM, PLANNER_BASEMAP};
use crate::device::invalid;
use crate::readers::{IOS_OFFLINE_ROUTER, ROUTER_SERVICE, WEB_PLANNER};
use crate::{functions, python};

/// The work layers of the routing bake, each of the step of its name: the source, the roads and the
/// costs of `planner_router_build::step`. A change of their bytes changes their format (`work`), a
/// change of their content their revision: of the import rules the source, of the split, the order
/// or the terrain the roads, of the cost code the costs. `cost::doubts` gives the source the doubts
/// of its ways and the roads those of their junctions, so a change of it raises both.
pub static PLANNER_ROUTING_SOURCE: Layer = Layer { revision: 4, ..work(step::SOURCE) };
pub static PLANNER_ROUTING_ROADS: Layer = Layer { revision: 3, ..work(step::ROADS) };
pub static PLANNER_ROUTING_COSTS: Layer = Layer { revision: 6, ..work(step::COSTS) };
/// `ways.sqlite` holds no router types: its format is its `user_version`.
pub static PLANNER_ROUTING_WAYS: Layer = Layer { format: 1, ..work(step::WAYS) };
/// The routing package, its grid and the route network overlays.
pub static PLANNER_ROUTING: Layer = Layer {
    revision: 41,
    ..whole("planner/routing", planner_router::cells::FORMAT, &[&ROUTER_SERVICE, &IOS_OFFLINE_ROUTER])
};
/// The facts of the catalog routes for the search of the Explore page, `specs/route-catalog.md`,
/// section "Facts files". Its format is `FORMAT` of `planner_router_build::facts`.
pub static PLANNER_ROUTE_FACTS: Layer =
    Layer { revision: 2, ..whole(step::FACTS, planner_router_build::facts::FORMAT, &[&WEB_PLANNER]) };
/// The steepness and the trail grades of the ways. Its format is `ways_format` of
/// `specs/planner-release.md`.
pub static PLANNER_WAYS: Layer = whole("planner/ways", 1, &[&WEB_PLANNER]);

/// The files of a work layer hold router types: the closure sets, `Point` and the postcard
/// `CostBasis` of the dictionary. Its format only grows, and it does not follow the router
/// `FORMAT`: raise it by hand when the files of a work layer change. The three work layers share
/// this format, so a change of the files of one bakes all three again.
const fn work(name: &'static str) -> Layer {
    Layer { name, shape: Shape::Whole, format: 13, revision: 1, readers: &[], cache: true }
}

pub(super) fn validate(routing: &Routing, id: &str) -> Result<(), Unplanned> {
    let profiles: Vec<&str> = routing.profiles.iter().map(String::as_str).collect();
    planner_router_build::profiles(&profiles)
        .and_then(|profiles| planner_router_build::catalog::check(&profiles))
        .and_then(|()| planner_router_build::partition::check_sizes(&routing.cell_sizes))
        .and_then(|()| planner_router_build::cells::download_level(routing.download_level.into()).map(drop))
        .map_err(|reason| invalid(format!("the routing of region `{id}`: {reason}")))
}

fn work_step(layer: &'static Layer, inputs: Vec<Input>, options: serde_json::Value, run: &'static Function) -> Step {
    Step {
        layer,
        name: layer.name.into(),
        inputs,
        options,
        outputs: vec![step::folder_name(layer.name).into()],
        run: Run::Rust(run),
        client: Client::None,
    }
}

pub(super) fn steps(
    config: &Routing,
    name: Option<&str>,
    bounds: [f64; 4],
    areas: &[[f64; 4]],
    terrain: Vec<Input>,
    route_sources: Option<&Step>,
) -> [Step; 4] {
    let routing_source = work_step(
        &PLANNER_ROUTING_SOURCE,
        vec![Input::step(BOUNDED_OSM)],
        json!({"bounds": bounds}),
        &functions::ROUTING_SOURCE,
    );
    let routing_roads = work_step(
        &PLANNER_ROUTING_ROADS,
        std::iter::once(Input::step(step::SOURCE)).chain(terrain).collect(),
        json!({"bounds": bounds, "terrain_attribution": attribution(GLO30), "cell_sizes": config.cell_sizes}),
        &functions::ROUTING_ROADS,
    );
    let routing_costs = work_step(
        &PLANNER_ROUTING_COSTS,
        vec![Input::step(step::SOURCE), Input::step(step::ROADS)],
        json!({"bounds": bounds, "profiles": config.profiles}),
        &functions::ROUTING_COSTS,
    );
    let routing = Step {
        layer: &PLANNER_ROUTING,
        name: "planner/routing".into(),
        inputs: [step::SOURCE, step::ROADS, step::COSTS]
            .into_iter()
            .chain(route_sources.map(|step| step.name.as_str()))
            .map(Input::step)
            .collect(),
        options: json!({
            "region": name,
            "bounds": bounds,
            "attribution": attribution("osm-planet"),
            "download_level": config.download_level,
            "areas": areas,
        }),
        outputs: vec!["routing".into(), "routes".into(), "cells".into()],
        run: Run::Rust(&functions::ROUTING),
        client: Client::All,
    };
    [routing_source, routing_roads, routing_costs, routing]
}

pub(super) fn overlays() -> Step {
    python(
        &PLANNER_ROUTING,
        "planner/overlays",
        vec![Input::step(PLANNER_ROUTING.name), Input::step(PLANNER_BASEMAP.name)],
        json!({"attribution": attribution("osm-planet")}),
        ("tools.planner_overlays", Some("planner-maps")),
        &["overlays.pmtiles"],
    )
}

pub(super) fn ways(bounds: [f64; 4]) -> [Step; 2] {
    let roads = vec![Input::step(step::SOURCE), Input::step(step::ROADS)];
    let source = work_step(&PLANNER_ROUTING_WAYS, roads, json!({}), &functions::ROUTING_WAYS);
    let ways = python(
        &PLANNER_WAYS,
        "planner/ways",
        vec![Input::step(step::WAYS)],
        json!({"bounds": bounds, "attribution": attribution("osm-planet")}),
        ("tools.planner_ways", Some("planner-maps")),
        &["ways.pmtiles"],
    );
    [source, ways]
}

/// A route source of `data/routes/`: its id, the countries of its routes and the text of its
/// description.
pub(super) struct RouteSource {
    pub(super) id: String,
    countries: Vec<String>,
    text: String,
}

/// The route sources of `data/routes/`, in the order of their rows in `data/sources.toml`. A
/// description without a row fails.
pub(super) fn route_sources(root: &Path) -> Result<Vec<RouteSource>, String> {
    #[derive(Deserialize)]
    struct Description {
        countries: Vec<String>,
    }
    let folder = root.join("data/routes");
    let mut found = BTreeMap::new();
    for entry in std::fs::read_dir(&folder).map_err(|e| format!("{}: {e}", folder.display()))? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let Some(id) =
            path.file_stem().and_then(|stem| stem.to_str()).filter(|_| path.extension() == Some("toml".as_ref()))
        else {
            continue;
        };
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let countries = toml::from_str::<Description>(&text).map_err(|e| format!("{}: {e}", path.display()))?.countries;
        found.insert(id.to_string(), RouteSource { id: id.into(), countries, text });
    }
    let sources = obc_data::sources::all().iter().filter_map(|row| found.remove(&row.id)).collect();
    match found.into_keys().next() {
        Some(id) => Err(format!("data/routes/{id}.toml has no row in data/sources.toml")),
        None => Ok(sources),
    }
}

/// The step `planner/route-sources`: it reads the route sources whose `countries` share a code
/// with those of the region and whose extent meets its bounds. `None` when no source does.
pub(super) fn route_source_step(
    root: &Path,
    inputs: &Inputs,
    store: &Store,
    (countries, bounds): (&[String], [f64; 4]),
    wanted: &mut Vec<Wanted>,
) -> Result<Option<Step>, Unplanned> {
    let read = |source: &RouteSource| {
        source.countries.iter().any(|code| countries.contains(code)) && embedded(&source.id).meets(bounds)
    };
    let sources: Vec<RouteSource> = route_sources(root).map_err(Unplanned::Failed)?.into_iter().filter(read).collect();
    if sources.is_empty() {
        return Ok(None);
    }
    let snapshots = sources.iter().map(|source| snapshot(inputs, store, &source.id, Vec::new(), wanted));
    let snapshots: Vec<Input> = snapshots.collect::<Result<_, _>>()?;
    let options: Vec<_> = sources
        .iter()
        .zip(&snapshots)
        .map(|(source, input)| {
            // `{year}` is the year of the version that the step reads.
            let year = match input {
                Input::Snapshot { version, .. } => version.get(..4).unwrap_or_default(),
                Input::Step { .. } => "",
            };
            let credit = attribution(&source.id).replace("{year}", year);
            json!({"id": source.id, "credit": credit, "description": source.text})
        })
        .collect();
    Ok(Some(Step {
        client: Client::None,
        ..python(
            &PLANNER_ROUTING,
            step::ROUTE_SOURCES,
            snapshots,
            json!({"bounds": bounds, "sources": options}),
            ("tools.planner_route_sources", Some("route-sources")),
            &[planner_router_build::catalog::sources::FILE],
        )
    }))
}

/// Walk selection and the facts use the same places, terrain and optional canopy.
pub(super) fn walks(steps: &mut [Step], terrain: Vec<Input>, canopy: bool) {
    let routing = steps.iter_mut().find(|step| step.name == PLANNER_ROUTING.name).unwrap();
    routing.inputs.push(Input::step(BOUNDED_OSM));
    routing.inputs.extend(terrain);
    if canopy {
        routing.inputs.push(layer_files("planner/trailview-canopy", &["trailview-canopy.pmtiles"]));
    }
    routing.options["terrain_attribution"] = json!(attribution(GLO30));
}

/// The route facts and their grid. The facts read the canopy and the `snow-seasons` archive when
/// `listed` says that their steps are in the list.
pub(super) fn route_facts(
    bounds: [f64; 4],
    areas: &[[f64; 4]],
    terrain: Vec<Input>,
    [canopy, snow]: [bool; 2],
) -> [Step; 2] {
    let reads = [BOUNDED_OSM, step::SOURCE, "planner/routing"].map(Input::step);
    let canopy = canopy.then(|| layer_files("planner/trailview-canopy", &["trailview-canopy.pmtiles"]));
    let snow = snow.then(|| layer_files("planner/snow", &["snow-seasons.pmtiles"]));
    let facts = Step {
        layer: &PLANNER_ROUTE_FACTS,
        name: step::FACTS.into(),
        inputs: reads.into_iter().chain(terrain).chain(canopy).chain(snow).collect(),
        options: json!({"bounds": bounds, "areas": areas, "terrain_attribution": attribution(GLO30)}),
        outputs: vec!["facts".into()],
        run: Run::Rust(&functions::ROUTE_FACTS),
        client: Client::None,
    };
    let grid = Step {
        client: Client::Paths(vec!["objects".into(), "index.json".into()]),
        ..python(
            &PLANNER_ROUTE_FACTS,
            &format!("{}/grid", step::FACTS),
            vec![Input::step(step::FACTS)],
            json!({"kind": "facts"}),
            ("tools.planner_grid_pack", None),
            &["objects", "index.json"],
        )
    };
    [facts, grid]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::tests::{fetched, root, temp};
    use crate::planner::fixtures::{inputs, regions, store, AREA};
    use crate::planner::Planner;
    use obc_data::product::Product;
    use obc_data::regions::{parse_region, Regions};

    #[test]
    fn the_profiles_are_an_option_of_the_costs_step_alone() {
        let temp = temp("planner-routing-steps");
        let store = store(&temp, &["2026-10-01"]);
        let steps = Planner.steps(&root(), &inputs(AREA, &[]), &regions(), &store).unwrap().steps;
        let get = |name: &str| steps.iter().find(|step| step.name == name).unwrap();
        let options = |name: &str| {
            let mut keys: Vec<String> = get(name).options.as_object().unwrap().keys().cloned().collect();
            keys.sort();
            keys
        };
        let reads = |name: &str| {
            let names = get(name).inputs.iter().filter_map(|input| match input {
                Input::Step { name, .. } => Some(name.clone()),
                Input::Snapshot { .. } => None,
            });
            names.collect::<Vec<_>>()
        };
        // The key holds the options and the digests of the inputs: a new profile list changes the
        // key of the costs, and so of the package, and no other.
        assert_eq!(options(step::SOURCE), ["bounds"]);
        assert_eq!(options(step::ROADS), ["bounds", "cell_sizes", "terrain_attribution"]);
        assert_eq!(options(step::COSTS), ["bounds", "profiles"]);
        assert_eq!(options("planner/routing"), ["areas", "attribution", "bounds", "download_level", "region"]);
        assert_eq!(reads(step::SOURCE), ["planner/osm/bounds"]);
        assert_eq!(reads(step::ROADS), [step::SOURCE]);
        assert_eq!(reads(step::COSTS), [step::SOURCE, step::ROADS]);
        assert_eq!(reads("planner/routing"), [step::SOURCE, step::ROADS, step::COSTS]);
        for name in [step::SOURCE, step::ROADS, step::COSTS] {
            assert!(get(name).layer.cache && get(name).client.is_none(), "{name}");
        }
        assert!(!get("planner/routing").layer.cache);
    }

    /// With the part `route-sources`, a region reads the route sources of its countries whose extent
    /// meets its bounds, in the order of `data/sources.toml`, and the catalog reads them. A region of
    /// another country reads none, and so does a region without the part. `{year}` of a credit is
    /// the year of the version that the step reads.
    #[test]
    fn the_routing_reads_the_route_sources_of_the_countries_of_its_region() {
        let temp = temp("planner-route-sources");
        let store = store(&temp, &["2026-10-01"]);
        // A box in Switzerland, south of the box of `AREA`, and one in Saarland.
        for (area, [west, south]) in [("swiss", [7.79, 47.80]), ("saar", [6.95, 49.25])] {
            let (east, north) = (west + 0.03, south + 0.03);
            let poly = format!(
                "{area}\n1\n {west} {south}\n {east} {south}\n {east} {north}\n {west} {north}\n {west} {south}\nEND\nEND\n"
            );
            let params = [("area".to_string(), format!("europe/{area}"))];
            fetched(&store, "geofabrik-poly", "2026-10-01", &params, &[(format!("europe/{area}.poly"), poly)]);
            let name = format!("europe/{area}-2026-10-01.osm.pbf");
            crate::device::tests::extracted(&store, "2026-10-01", &params, &name);
        }
        let region = |id: &str, area: &str, country: &str| {
            let text = format!(
                "name = \"{id}\"\nkind = \"geofabrik\"\nareas = [\"europe/{area}\"]\ncountries = [\"{country}\"]\n"
            );
            parse_region(id, &text).unwrap()
        };
        let regions = Regions::new(vec![
            region("swiss", "swiss", "CH"),
            region("tyrol", "swiss", "AT"),
            region("saar", "saar", "DE"),
        ])
        .unwrap();
        let ids = ["schweizmobil-hiking", "schweizmobil-cycling", "schweizmobil-mtb"];
        let steps = |region: &str, parts: &[&str]| {
            let mut inputs = inputs(region, parts);
            for id in ids {
                inputs.resolved.insert((id.into(), Vec::new()), "2026-02-25".into());
            }
            inputs.resolved.insert(("saarland-premiumwanderwege".into(), Vec::new()), "2026-11-20".into());
            Planner.steps_with_tool(&root(), &inputs, &regions, &store, Ok(())).unwrap().steps
        };
        let names = |inputs: &[Input]| -> Vec<String> {
            let name = |input: &Input| match input {
                Input::Snapshot { source, .. } => source.clone(),
                Input::Step { name, .. } => name.clone(),
            };
            inputs.iter().map(name).collect()
        };
        let swiss = steps("swiss", &["route-sources"]);
        let read = swiss.iter().find(|step| step.name == step::ROUTE_SOURCES).unwrap();
        assert_eq!(names(&read.inputs), ids);
        let options: Vec<&str> =
            read.options["sources"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
        assert_eq!(options, ids);
        let routing = swiss.iter().find(|step| step.name == "planner/routing").unwrap();
        assert_eq!(names(&routing.inputs), [step::SOURCE, step::ROADS, step::COSTS, step::ROUTE_SOURCES]);
        for steps in [steps("tyrol", &["route-sources"]), steps("swiss", &[])] {
            assert!(!steps.iter().any(|step| step.name == step::ROUTE_SOURCES));
            let routing = steps.iter().find(|step| step.name == "planner/routing").unwrap();
            assert_eq!(names(&routing.inputs), [step::SOURCE, step::ROADS, step::COSTS]);
        }
        let saar = steps("saar", &["route-sources"]);
        let read = saar.iter().find(|step| step.name == step::ROUTE_SOURCES).unwrap();
        assert_eq!(names(&read.inputs), ["saarland-premiumwanderwege"]);
        assert_eq!(read.options["sources"][0]["credit"], "© GDI-SL (2026)");
    }
}
