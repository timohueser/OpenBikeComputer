//! Edition dates of the selected ground surveys for the archive credit.
use std::collections::BTreeSet;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

use obc_data::engine::{snapshot_records, Input};
use obc_data::product::{Unplanned, Wanted};
use obc_data::store::Store;

pub(super) fn dates(store: &Store, material: &[Input], wanted: &mut Vec<Wanted>) -> Result<String, Unplanned> {
    let mut credits = Vec::new();
    for input in material {
        let Input::Snapshot { source, version, params, files } = input else { continue };
        if !matches!(source.as_str(), "lpis-pl" | "cadastre-hr") || version.is_empty() {
            continue;
        }
        let Some(records) = snapshot_records(store, source, version, params, files).map_err(Unplanned::Failed)? else {
            wanted.push(Wanted { source: source.clone(), version: Some(version.clone()), params: params.clone() });
            continue;
        };
        if source == "cadastre-hr" {
            let mut days = BTreeSet::new();
            for record in &records {
                let day = record
                    .name
                    .rsplit('/')
                    .next()
                    .and_then(|name| name.split_once("_ko-"))
                    .map(|(day, _)| day)
                    .filter(|day| obc_data::date::parse(day).is_some())
                    .ok_or_else(|| Unplanned::Failed(format!("missing DKP edition date in {}", record.name)))?;
                days.insert(day);
            }
            if !days.is_empty() {
                credits.push(format!("DKP last modified {}", days.into_iter().collect::<Vec<_>>().join(", ")));
            }
            continue;
        }
        for file in records {
            let survey = generated(&store.object(&file.sha256))
                .map_err(|error| Unplanned::Failed(format!("{}: {error}", file.url)))?;
            credits.push(format!("{survey}, acquired {} ({})", file.retrieved, file.url));
        }
    }
    Ok(credits.join("; "))
}

/// ARiMR dates the generated Shapefile inside the weekly package. Portal item dates refer to its catalogue entry.
fn generated(path: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let archive = zip::ZipArchive::new(BufReader::new(File::open(path)?))?;
    for index in 0..archive.len() {
        let entry = archive.by_index_data(index)?;
        let name = entry.name()?;
        if name.ends_with(".shp") {
            let day = entry.last_modified().ok_or("missing Shapefile generation date")?;
            return Ok(format!("{name} generated {:04}-{:02}-{:02}", day.year(), day.month(), day.day()));
        }
    }
    Err("missing LPIS Shapefile".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::tests::{stored, temp};
    use std::io::Cursor;
    use zip::write::SimpleFileOptions;

    #[test]
    fn credits_each_dkp_package_day_once() {
        let tmp = temp("dkp-credit");
        let store = Store::at(tmp.0.join("store"));
        let selected = vec![("bbox".into(), "16,43,17,44".into())];
        let version = "2026-12-01";
        let files = [
            "2026-11-29_ko-305570_230002.gpkg",
            "2026-11-29_ko-305812_235441.gpkg",
            "2026-11-30_ko-305847_030856.gpkg",
        ]
        .map(|name| (format!("#box/{name}"), vec![1]));
        stored(&store, "cadastre-hr", version, &selected, &files);
        let material = [Input::Snapshot {
            source: "cadastre-hr".into(),
            version: version.into(),
            params: selected,
            files: vec![],
        }];
        assert_eq!(dates(&store, &material, &mut Vec::new()).unwrap(), "DKP last modified 2026-11-29, 2026-11-30");
    }

    #[test]
    fn credits_only_the_selected_province_with_its_generation_and_acquisition_dates() {
        let tmp = temp("lpis-credit");
        let store = Store::at(tmp.0.join("store"));
        let selected = vec![("part".into(), "west".into())];
        let version = "2026-07-07";
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let date = zip::DateTime::from_date_and_time(2026, 7, 5, 6, 0, 0).unwrap();
        archive
            .start_file("pz_pow_woj_02_akt_public.shp", SimpleFileOptions::default().last_modified_time(date))
            .unwrap();
        let bytes = archive.finish().unwrap().into_inner();
        stored(&store, "lpis-pl", version, &selected, &[("west/data".into(), bytes)]);
        stored(&store, "lpis-pl", version, &[("part".into(), "east".into())], &[("east/data".into(), vec![])]);
        let mut record = store.snapshot("lpis-pl", version).unwrap().unwrap();
        record.files[0].retrieved = "2026-08-03T14:00:00Z".into();
        store.put_snapshot(&record).unwrap();
        let material =
            [Input::Snapshot { source: "lpis-pl".into(), version: version.into(), params: selected, files: vec![] }];
        assert_eq!(dates(&store, &material, &mut Vec::new()).unwrap(),
                   "pz_pow_woj_02_akt_public.shp generated 2026-07-05, acquired 2026-08-03T14:00:00Z (https://example.org/west/data)");
    }
}
