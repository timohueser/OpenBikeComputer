use obc_bake::coverage::Coverage;
use obc_data::engine::{Client, Input, Layer, Step};
use obc_data::prepared::Manifest;
use obc_data::product::{Inputs, Unplanned, Wanted};
use obc_data::sources::{attribution, embedded};
use obc_data::store::Store;
use serde_json::json;

use super::{prepared, whole};
use crate::python;
use crate::readers::WEB_PLANNER;

/// The snow archives of `specs/planner-snow-tiles.md`.
pub static PLANNER_SNOW: Layer = whole("planner/snow", 2, &[&WEB_PLANNER]);

/// The archives of `planner/snow`; each has a grid of its own, of the kind of its name.
const SNOW_ARCHIVES: [&str; 3] = ["snow", "snow-levels", "snow-seasons"];

/// The snow layer of the region of `outline`: the files of `snow` of its blocks for each season.
/// None while the store lacks the manifest; then `wanted` has its fetch.
fn snow(
    inputs: &Inputs,
    store: &Store,
    (bounds, outline): ([f64; 4], &Coverage),
    [first, last]: [u16; 2],
    wanted: &mut Vec<Wanted>,
) -> Result<Option<Step>, Unplanned> {
    use crate::snow_reference::{blocks, files, FORMAT, ID};
    let needed = files(&blocks(outline).map_err(Unplanned::Failed)?, first..=last);
    let held = |manifest: &Manifest| Ok(manifest.files.iter().map(|file| file.path.clone()).collect());
    let Some((pinned, files)) = prepared(inputs, store, (ID, FORMAT), &needed, held, wanted)? else { return Ok(None) };
    let mut credit = format!("{}; tree canopy: {}", attribution("modis-snow"), attribution("hansen-gfc"));
    if embedded("hr-wsi").meets(bounds) {
        credit = format!("{}; {credit}", attribution("hr-wsi"));
    }
    // The credit of HR-WSI names a year: the year of the version.
    let year = obc_data::prepared::day(&pinned).get(..4).and_then(|year| year.parse::<u16>().ok());
    let outputs = SNOW_ARCHIVES.map(|archive| format!("{archive}.pmtiles"));
    Ok(Some(python(
        &PLANNER_SNOW,
        "planner/snow",
        vec![Input::Snapshot { source: ID.into(), version: pinned, params: Vec::new(), files }],
        json!({"bounds": bounds, "seasons": [first, last], "year": year, "attribution": credit}),
        ("tools.planner_snow", Some("planner-snow")),
        &outputs.iter().map(String::as_str).collect::<Vec<_>>(),
    )))
}

pub(super) fn steps(
    inputs: &Inputs,
    store: &Store,
    region: ([f64; 4], &Coverage),
    seasons: [u16; 2],
    wanted: &mut Vec<Wanted>,
) -> Result<Vec<Step>, Unplanned> {
    let Some(step) = snow(inputs, store, region, seasons, wanted)? else { return Ok(Vec::new()) };
    let grids = SNOW_ARCHIVES.map(|archive| super::grids::map_grid(&step, archive, Some(archive), region.0));
    Ok(std::iter::once(Step { client: Client::None, ..step }).chain(grids).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::tests::{fetched, root, temp};
    use crate::planner::fixtures::{inputs, regions, resolved, snow_manifest, store, AREA};
    use crate::planner::Planner;
    use obc_data::prepared::MANIFEST;
    use obc_data::product::Product;
    use obc_data::regions::Bbox;

    #[test]
    fn snow_reads_the_seasons_of_the_blocks_of_the_region_and_credits_hr_wsi_inside_its_extent() {
        use obc_data::store::sha256_hex;

        let temp = temp("planner-snow-files");
        let store = Store::at(temp.0.join("store"));
        let mut inputs = Inputs::default();
        let mut pin = |manifest: &Manifest| {
            let bytes = manifest.canonical();
            let pinned = format!("2026-10-01/{}", sha256_hex(&bytes));
            inputs.resolved.insert(("snow".into(), Vec::new()), pinned.clone());
            fetched(&store, "snow", &pinned, &[], &[(MANIFEST.into(), String::from_utf8(bytes).unwrap())]);
            inputs.clone()
        };
        let read = |inputs: &Inputs, [west, south, east, north]: [f64; 4]| {
            let outline = Coverage::parse_poly(&crate::device::box_poly(&Bbox { west, south, east, north })).unwrap();
            snow(inputs, &store, ([west, south, east, north], &outline), [2016, 2025], &mut Vec::new())
        };
        let format = crate::snow_reference::FORMAT;

        // A box across 11.25° E reads the blocks 33, 22 and 34, 22, and not 34, 21.
        let inputs = pin(&snow_manifest(format, &[(33, 22), (34, 22), (34, 21)], &[]));
        let step = read(&inputs, [11.0, 47.0, 11.5, 47.5]).unwrap().unwrap();
        let [Input::Snapshot { files, .. }] = &step.inputs[..] else { panic!("one snapshot") };
        let both = crate::snow_reference::files(&[(33, 22), (34, 22)].into(), 2016..=2025);
        assert_eq!(files, &both.into_iter().collect::<Vec<_>>());
        assert_eq!(step.options["year"], 2026);
        assert!(step.options["attribution"].as_str().unwrap().starts_with("© European Union"));

        let inputs = pin(&snow_manifest(format, &[(33, 22)], &["2025/33/22.pmtiles"]));
        let Err(Unplanned::Invalid(message)) = read(&inputs, [11.0, 47.0, 11.1, 47.1]) else {
            panic!("a version without a season refuses")
        };
        assert!(message.contains("does not cover") && message.contains("obc data source prepare snow"), "{message}");

        // Colorado is outside the extent of HR-WSI.
        let inputs = pin(&snow_manifest(format, &[(13, 24)], &[]));
        let step = read(&inputs, [-106.0, 39.5, -105.5, 40.0]).unwrap().unwrap();
        assert!(step.options["attribution"].as_str().unwrap().starts_with("MODIS"));
    }

    #[test]
    fn snow_has_a_grid_for_each_archive() {
        let temp = temp("planner-snow-grids");
        let store = store(&temp, &["2026-10-01"]);
        let inputs = resolved(inputs(AREA, &["snow"]), &regions(), &store);
        let steps = Planner.steps(&root(), &inputs, &regions(), &store).unwrap().steps;
        let get = |name: &str| steps.iter().find(|step| step.name == name).unwrap();
        let snow = get("planner/snow");
        assert_eq!(snow.outputs, ["snow.pmtiles", "snow-levels.pmtiles", "snow-seasons.pmtiles"]);
        assert_eq!(snow.client, Client::None);
        for kind in SNOW_ARCHIVES {
            let grid = get(&format!("planner/snow/{kind}/grid"));
            let [Input::Step { name, files }] = &grid.inputs[..] else { panic!("{} reads one step", grid.name) };
            assert_eq!((name.as_str(), &files[..]), ("planner/snow", &[format!("{kind}.pmtiles")][..]));
            assert_eq!((&grid.options["kind"], &grid.options["step"]), (&json!(kind), &json!("planner/snow")));
        }
        let index = get("planner/index");
        let reads =
            |grid: &str| index.inputs.iter().any(|input| matches!(input, Input::Step { name, .. } if name == grid));
        assert!(SNOW_ARCHIVES.iter().all(|kind| reads(&format!("planner/snow/{kind}/grid"))));
    }
}
