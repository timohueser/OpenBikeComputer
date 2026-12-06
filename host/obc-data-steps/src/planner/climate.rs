use obc_bake::coverage::Coverage;
use obc_data::engine::{Input, Layer, Step};
use obc_data::prepared::Manifest;
use obc_data::product::{Inputs, Unplanned, Wanted};
use obc_data::sources::attribution;
use obc_data::store::Store;
use serde_json::json;

use super::{prepared, whole};
use crate::python;
use crate::readers::WEB_PLANNER;

pub static PLANNER_CLIMATE: Layer = whole("planner/climate", 1, &[&WEB_PLANNER]);

/// The climate layer of the region of `outline`: the files of `climate` of its blocks for the ten
/// years from `first_year`. None while the store lacks the manifest; then `wanted` has its fetch.
pub(super) fn step(
    inputs: &Inputs,
    store: &Store,
    (bounds, outline): ([f64; 4], &Coverage),
    first_year: u16,
    wanted: &mut Vec<Wanted>,
) -> Result<Option<Step>, Unplanned> {
    use crate::climate_reference::{blocks, files, FORMAT, ID};
    let needed = files(&blocks(outline).map_err(Unplanned::Failed)?, first_year);
    let held = |manifest: &Manifest| Ok(manifest.files.iter().map(|file| file.path.clone()).collect());
    let Some((pinned, files)) = prepared(inputs, store, (ID, FORMAT), &needed, held, wanted)? else { return Ok(None) };
    // `{year}` of the credit is the year after the ten years; the archive names the version that it read.
    let options =
        json!({"bounds": bounds, "first_year": first_year, "attribution": attribution("era5-land"), "climate": pinned});
    Ok(Some(python(
        &PLANNER_CLIMATE,
        "planner/climate",
        vec![Input::Snapshot { source: ID.into(), version: pinned, params: Vec::new(), files }],
        options,
        ("tools.planner_climate", Some("planner-climate")),
        &["climate.pmtiles"],
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::tests::{fetched, root, temp};
    use crate::planner::fixtures::{climate_manifest, inputs, regions, resolved, store, AREA};
    use crate::planner::Planner;
    use obc_data::prepared::MANIFEST;
    use obc_data::product::Product;
    use obc_data::regions::Bbox;

    #[test]
    fn the_climate_reads_the_files_of_the_blocks_of_the_region_and_refuses_a_version_that_lacks_one() {
        use obc_data::store::sha256_hex;

        let temp = temp("planner-climate-files");
        let store = Store::at(temp.0.join("store"));
        let mut inputs = Inputs::default();
        let mut pin = |manifest: &Manifest| {
            let bytes = manifest.canonical();
            let pinned = format!("2026-10-01/{}", sha256_hex(&bytes));
            inputs.resolved.insert(("climate".into(), Vec::new()), pinned.clone());
            fetched(&store, "climate", &pinned, &[], &[(MANIFEST.into(), String::from_utf8(bytes).unwrap())]);
            (inputs.clone(), pinned)
        };
        // A box 0.1° from the north edge of block 19, 21 also reads block 19, 22.
        let bounds = [8.0, 50.5, 8.1, 50.6];
        let outline =
            Coverage::parse_poly(&crate::device::box_poly(&Bbox { west: 8.0, south: 50.5, east: 8.1, north: 50.6 }))
                .unwrap();
        let read = |inputs: &Inputs| step(inputs, &store, (bounds, &outline), 2016, &mut Vec::new());

        let format = crate::climate_reference::FORMAT;
        let (inputs, pinned) = pin(&climate_manifest(format, &[(19, 21), (19, 22), (20, 21)], &[]));
        let step = read(&inputs).unwrap().unwrap();
        let [Input::Snapshot { source, version, files, .. }] = &step.inputs[..] else { panic!("one snapshot") };
        assert_eq!((source.as_str(), version), ("climate", &pinned));
        let both = crate::climate_reference::files(&[(19, 21), (19, 22)].into(), 2016);
        assert_eq!(files, &both.into_iter().collect::<Vec<_>>());
        assert_eq!(step.options["first_year"], 2016);

        let (inputs, _) = pin(&climate_manifest(format, &[(19, 21), (19, 22)], &["2025/19/22.gz"]));
        let Err(Unplanned::Invalid(message)) = read(&inputs) else { panic!("a version without a year refuses") };
        assert!(message.contains("does not cover") && message.contains("obc data source prepare climate"), "{message}");
        let (inputs, _) = pin(&climate_manifest(format + 1, &[(19, 21), (19, 22)], &[]));
        let Err(Unplanned::Invalid(message)) = read(&inputs) else { panic!("another format refuses") };
        assert!(message.contains("is of format"), "{message}");
    }

    #[test]
    fn climate_changes_only_its_steps_and_the_final_index() {
        let temp = temp("planner-climate");
        let store = store(&temp, &["2026-10-01"]);
        let steps = |layers: &[&str]| {
            let inputs = resolved(inputs(AREA, layers), &regions(), &store);
            Planner.steps(&root(), &inputs, &regions(), &store).unwrap().steps
        };
        let (without, with) = (steps(&[]), steps(&["climate"]));
        let changed: Vec<&str> = with
            .iter()
            .filter(|step| {
                without
                    .iter()
                    .find(|before| before.name == step.name)
                    .is_none_or(|before| obc_data::engine::recipe(before) != obc_data::engine::recipe(step))
            })
            .map(|step| step.name.as_str())
            .collect();
        assert_eq!(changed, ["planner/climate", "planner/climate/grid", "planner/index", "planner/catalog"]);
        let index = with.iter().find(|step| step.name == "planner/index").unwrap();
        assert!(index
            .inputs
            .iter()
            .all(|input| matches!(input, Input::Step { files, .. } if files == &["index.json"])));
    }
}
