//! Source-area resolution shared by the device maps and the planner.

use std::collections::{BTreeMap, BTreeSet};

use obc_bake::coverage::Coverage;
use obc_data::engine::{Client, Input, Layer, Run, Shape, Step};
use obc_data::product::{version, Inputs, Unplanned, Wanted};
use obc_data::regions::{geofabrik, Area, Regions};
use obc_data::store::Store;
use serde_json::json;

use crate::device::{box_poly, text, EXTRACTS, POLY};

const INDEX: &str = "geofabrik-index";

/// The OSM of a region, from its source areas: the steps of the layers that read OSM read it. A
/// release keeps the layers made from it, not it.
pub static OSM: Layer = Layer { name: "osm", shape: Shape::Whole, format: 1, revision: 2, readers: &[], cache: true };

pub struct Source {
    pub id: String,
    pub extract: String,
    pub poly: String,
    pub coverage: Coverage,
}

impl Source {
    pub fn input(&self, source: &str) -> Input {
        Input::Snapshot {
            source: source.into(),
            version: if source == EXTRACTS { self.extract.clone() } else { self.poly.clone() },
            params: vec![("area".into(), self.id.clone())],
            files: Vec::new(),
        }
    }
}

pub struct Selection {
    pub sources: Vec<Source>,
    pub outlines: Vec<Coverage>,
    pub coverage: Coverage,
    /// Single-area catalogs and held captures retain their existing names.
    pub direct: bool,
    pub index: Option<String>,
}

pub fn resolve(
    inputs: &Inputs,
    regions: &Regions,
    store: &Store,
    wanted: &mut Vec<Wanted>,
) -> Result<Option<Selection>, Unplanned> {
    let mut ids = BTreeSet::new();
    let mut boxes = Vec::new();
    for id in regions.leaves(&inputs.settings.region).map_err(Unplanned::Failed)? {
        let region = regions.get(id).expect("region leaf exists");
        match &region.area {
            Area::Geofabrik { areas } => ids.extend(areas.iter().cloned()),
            Area::Box { bbox } => boxes.push(Coverage::parse_poly(&box_poly(bbox)).map_err(Unplanned::Failed)?),
            Area::Union { .. } => unreachable!("region leaf is not a union"),
        }
    }
    let mut index_version = None;
    let index = if boxes.is_empty() {
        None
    } else {
        let Some(body) = text(inputs, store, INDEX, &[], wanted)? else { return Ok(None) };
        index_version = Some(
            version(inputs, store, INDEX, &[])
                .map_err(Unplanned::Failed)?
                .map_err(|fetch| Unplanned::NeedsFetch(vec![fetch]))?,
        );
        Some(geofabrik::parse(body.as_bytes()).map_err(Unplanned::Failed)?)
    };
    let mut box_ids = BTreeSet::new();
    if let Some(index) = &index {
        let shapes = index
            .iter()
            .map(|(id, area)| {
                Coverage::parse_poly(&crate::device::catalog::poly(area)).map(|coverage| (id.clone(), coverage))
            })
            .collect::<Result<BTreeMap<_, _>, _>>()
            .map_err(Unplanned::Failed)?;
        for requested in &boxes {
            box_ids.extend(select_box(&shapes, requested).map_err(Unplanned::Invalid)?);
        }
    }
    // Index shapes only choose candidates. The full fetched polygons establish coverage.
    loop {
        let selected = ids.union(&box_ids).cloned().collect::<Vec<_>>();
        let mut sources = Vec::new();
        let mut missing = false;
        for id in selected {
            let params = vec![("area".to_string(), id.clone())];
            let Some(poly) = text(inputs, store, POLY, &params, wanted)? else {
                missing = true;
                continue;
            };
            let poly_version = version(inputs, store, POLY, &params)
                .map_err(Unplanned::Failed)?
                .map_err(|fetch| Unplanned::NeedsFetch(vec![fetch]))?;
            sources.push(Source {
                id,
                coverage: Coverage::parse_poly(&poly).map_err(Unplanned::Failed)?,
                poly: poly_version,
                extract: String::new(),
            });
        }
        if missing {
            return Ok(None);
        }
        let coverage = Coverage::union(&sources.iter().map(|source| &source.coverage).collect::<Vec<_>>())
            .ok_or_else(|| Unplanned::Failed("cannot union region source coverage".into()))?;
        let complete = boxes
            .iter()
            .map(|requested| coverage.covers_coverage(requested))
            .collect::<Result<Vec<_>, _>>()
            .map_err(Unplanned::Failed)?
            .into_iter()
            .all(|covered| covered);
        if !complete {
            let index = index.as_ref().expect("boxes have an index");
            let parents = box_ids
                .iter()
                .map(|id| index[id].parent.clone().unwrap_or_else(|| id.clone()))
                .collect::<BTreeSet<_>>();
            if parents == box_ids {
                return Err(Unplanned::Invalid(
                    "Geofabrik source polygons do not cover the complete box; change its bounds".into(),
                ));
            }
            box_ids = parents;
            continue;
        }
        for source in &mut sources {
            let params = [("area".to_string(), source.id.clone())];
            match version(inputs, store, EXTRACTS, &params).map_err(Unplanned::Failed)? {
                Ok(version) => source.extract = version,
                Err(fetch) => {
                    wanted.push(fetch);
                    missing = true;
                }
            }
        }
        if missing {
            return Ok(None);
        }
        let mut outlines = boxes;
        outlines.extend(sources.iter().filter(|source| ids.contains(&source.id)).map(|source| source.coverage.clone()));
        let direct = regions.get(&inputs.settings.region).is_some_and(|region| region.source_area().is_some());
        return Ok(Some(Selection { sources, outlines, coverage, direct, index: index_version }));
    }
}

/// The areas of `shapes` that together cover `requested`: of the areas that meet it, each area that
/// the others cover drops out, largest first. So neighbours cover a sliver before their parent does.
fn select_box(shapes: &BTreeMap<String, Coverage>, requested: &Coverage) -> Result<BTreeSet<String>, String> {
    let mut selected = BTreeSet::new();
    for (id, shape) in shapes {
        if shape.intersection(requested)?.is_some() {
            selected.insert(id.clone());
        }
    }
    let covers = |ids: &BTreeSet<String>| -> Result<bool, String> {
        let union = Coverage::union(&ids.iter().map(|id| &shapes[id]).collect::<Vec<_>>());
        Ok(union.map(|union| union.covers_coverage(requested)).transpose()?.unwrap_or(false))
    };
    if !covers(&selected)? {
        return Err("Geofabrik index does not cover the complete box; change its bounds".into());
    }
    let mut largest = selected.iter().cloned().collect::<Vec<_>>();
    largest.sort_by(|a, b| shapes[b].area_km2().total_cmp(&shapes[a].area_km2()));
    for id in largest {
        selected.remove(&id);
        if !covers(&selected)? {
            selected.insert(id);
        }
    }
    Ok(selected)
}

/// The OSM of the region, which both products read.
pub const MERGED: &str = "planner/osm";

/// The OSM chain that both products list: a `planner/source/<area>` step per area, each request
/// with its exact source version and files in its own receipt, then [`MERGED`], which passes on
/// the extract of one area or merges those of more. Without Osmium, a merge is invalid.
pub fn chain(selection: &Selection, osmium: &Result<(), String>) -> Result<Vec<Step>, Unplanned> {
    let mut steps = sources(selection);
    let merged = match &steps[..] {
        [area] => Step {
            layer: &OSM,
            name: MERGED.into(),
            inputs: vec![Input::Step { name: area.name.clone(), files: vec!["source.osm.pbf".into()] }],
            options: json!({"path": "osm.pbf"}),
            outputs: vec!["osm.pbf".into()],
            run: Run::Rust(&obc_data::engine::PASS),
            client: Client::None,
        },
        areas => {
            osmium.clone().map_err(Unplanned::Invalid)?;
            combined(MERGED, areas)
        }
    };
    steps.push(merged);
    Ok(steps)
}

fn sources(selection: &Selection) -> Vec<Step> {
    selection
        .sources
        .iter()
        .map(|source| Step {
            layer: &OSM,
            name: format!("planner/source/{}", source.id),
            inputs: [source.input(EXTRACTS), source.input(POLY)]
                .into_iter()
                .chain(selection.index.iter().map(|version| Input::Snapshot {
                    source: INDEX.into(),
                    version: version.clone(),
                    params: Vec::new(),
                    files: Vec::new(),
                }))
                .collect(),
            options: json!({}),
            outputs: vec!["source.osm.pbf".into(), "source.poly".into()],
            run: Run::Rust(&crate::functions::AREA),
            client: Client::None,
        })
        .collect()
}

pub fn combined(name: &str, inputs: &[Step]) -> Step {
    let mut step = crate::python(
        &OSM,
        name,
        inputs
            .iter()
            .map(|step| Input::Step { name: step.name.clone(), files: vec!["source.osm.pbf".into()] })
            .collect(),
        json!({}),
        ("tools.region_osm", None),
        &["osm.pbf"],
    );
    step.client = Client::None;
    step
}

#[cfg(test)]
mod tests;
