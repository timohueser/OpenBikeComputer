use obc_data::engine::{Client, Input, Layer, Run, Step};
use obc_data::product::Steps;
use obc_data::sources::attribution;
use serde_json::json;

use super::{layer_files, whole, BOUNDED_OSM};
use crate::readers::{IOS, SEARCH_SERVICE, WEB_PLANNER};
use crate::{functions, python};

/// The search databases and the query model. Its format is the search schema of
/// `specs/planner-release.md`.
pub static PLANNER_SEARCH: Layer = Layer { revision: 5, ..whole("planner/search", 7, &[&SEARCH_SERVICE, &IOS]) };
/// The rider places of the search.
pub static PLANNER_PLACES: Layer = Layer { revision: 2, ..whole("planner/places", 1, &[&WEB_PLANNER]) };

pub(super) fn steps(
    model: Input,
    country_data: Input,
    content: &Steps,
    name: Option<&str>,
    bounds: [f64; 4],
    countries: &[String],
    time_zone: &str,
) -> [Step; 7] {
    let model =
        python(&PLANNER_SEARCH, "planner/model", vec![model], json!({}), ("planner/search/setup.py", None), &["model"]);
    let policy = Step {
        client: Client::None,
        ..python(
            &PLANNER_SEARCH,
            "planner/search/policy",
            vec![country_data],
            json!({}),
            ("host/obc-search-bake/policy.py", Some("planner-search")),
            &["policy.json", "country_osm_grid.sql.gz"],
        )
    };
    let dump = Step {
        layer: &PLANNER_SEARCH,
        name: "planner/search/dump".into(),
        inputs: vec![Input::step(BOUNDED_OSM), Input::step(policy.name.clone())],
        options: json!({"country": countries[0].to_lowercase()}),
        outputs: vec!["search.jsonl.zst".into()],
        run: Run::Rust(&functions::SEARCH),
        client: Client::None,
    };
    let records = Step {
        client: Client::None,
        ..python(
            &PLANNER_SEARCH,
            "planner/search/records",
            vec![Input::step(dump.name.clone())],
            json!({}),
            ("planner/search/split.py", Some("planner-search")),
            &["pois.jsonl.zst", "addresses.jsonl.zst"],
        )
    };
    let content_inputs = || {
        content
            .steps
            .iter()
            .map(|step| step.name.clone())
            .chain(content.blocked.iter().map(|blocked| blocked.step.clone()))
            .map(|name| Input::Step {
                files: vec![if name.contains("landmark-content") {
                    "landmarks/content.json".into()
                } else {
                    "peaks/peaks.json".into()
                }],
                name,
            })
            .collect::<Vec<_>>()
    };
    // One search database per component: the POIs and the addresses.
    let search = |component: &str| {
        python(
            &PLANNER_SEARCH,
            &format!("planner/search/{component}"),
            std::iter::once(layer_files(&records.name, &[&format!("{component}.jsonl.zst")]))
                .chain((component == "pois").then(content_inputs).into_iter().flatten())
                .collect(),
            json!({
                "component": component,
                "region": name,
                "bounds": bounds,
                "countries": countries,
                "time_zone": time_zone,
                "attribution": attribution("osm-planet"),
            }),
            ("planner/search/build.py", Some("planner-search")),
            &[component],
        )
    };
    let (pois, addresses) = (search("pois"), search("addresses"));
    let places = python(
        &PLANNER_PLACES,
        "planner/places",
        vec![Input::step(pois.name.clone())],
        json!({}),
        ("tools.planner_places", Some("planner-maps")),
        &["places.pmtiles"],
    );
    [model, policy, dump, records, pois, addresses, places]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::tests::{root, temp};
    use crate::device::Device;
    use crate::planner::fixtures::{inputs, regions, store, AREA, DAY};
    use crate::planner::Planner;
    use obc_data::product::Inputs;
    use obc_data::product::Product;
    use obc_data::store::Store;

    /// A new version of `wiki` rebuilds the landmarks and what reads them, such as the search of
    /// the planner, and nothing of the maps, the terrain or the routing.
    #[test]
    fn a_new_wiki_version_stales_the_landmarks_and_the_search() {
        use obc_data::engine::state::{state, Environment, Newer, Verdict};
        let temp = temp("planner-wiki");
        let store = store(&temp, &[DAY]);
        crate::device::tests::with_model_areas(&store);
        let mut inputs = inputs(AREA, &[]);
        let listed = |inputs: &Inputs| {
            let mut steps = Planner.steps(&root(), inputs, &regions(), &store).unwrap().steps;
            let device = Device.steps_with_tool(&root(), inputs, &regions(), &store, Ok(())).unwrap().steps;
            // The engine lists a step that both products list once.
            steps.extend(
                device
                    .into_iter()
                    .filter(|step| !step.name.ends_with("-content") && !step.name.starts_with("planner/")),
            );
            steps
        };
        let declared = |step: &Step| (step.name.clone(), crate::device::tests::declared(step, step.layer.format));
        let release = listed(&inputs).iter().map(declared).collect();
        let newer = crate::device::tests::wiki_in(&store, "2026-11-01");
        inputs.resolved.insert((obc_pack::step::WIKI.into(), Vec::new()), newer.clone());
        let environment = Environment { release, newer: Newer::new() };
        let states = state(&Store::at(temp.0.join("empty")), &listed(&inputs), &environment).unwrap();
        let stale: Vec<(&str, &str)> = states
            .iter()
            .filter(|layer| layer.state != Verdict::Ok)
            .map(|layer| (layer.layer.as_str(), layer.text.as_deref().unwrap()))
            .collect();
        let show = obc_data::prepared::show;
        let cause = format!("wiki {} → {}", show(&crate::device::tests::wiki(DAY).0), show(&newer));
        let expected = [
            ("device/landmarks", cause.as_str()),
            ("planner/search", "follows device/landmarks"),
            ("device/catalog", "follows device/landmarks"),
            ("planner/places", "follows planner/search"),
            ("planner/index", "follows planner/places"),
        ];
        assert_eq!(stale, expected);
    }
}
