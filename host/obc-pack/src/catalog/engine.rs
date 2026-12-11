//! Catalog documents from selected engine receipts. Payload identities come from the receipts;
//! only headers and small metadata are read here.

use std::collections::BTreeMap;
use std::path::Path;

use obc_data::engine::Request;
use serde::{Deserialize, Serialize};

use super::coverage::CoverageIndex;
use super::schema::{parse_schema_doc, skin_styles};
use super::write::{write, Gathered, GatheredTerrain};
use super::*;
use obc_map_core::grid::BandTable;

#[derive(Debug, Serialize, Deserialize)]
pub struct Options {
    pub extracts: Vec<CellSource>,
    /// Band and cell id to whether the source coverage is partial.
    pub coverage: BTreeMap<String, BTreeMap<String, bool>>,
    pub picks: Vec<Pick>,
    pub terrain_cell_log2: u8,
    pub posting_log2: u8,
    pub dataset_version: String,
    pub credits: Credits,
}

/// The credits that the catalog publishes. The step reads them from its options, so an edit of
/// them in `data/sources.toml` changes its key.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Credits {
    pub source: SourceEntry,
    pub terrain: String,
    pub articles: String,
}

impl Credits {
    /// The credits of `data/sources.toml`.
    pub fn of_sources() -> Credits {
        Credits {
            source: osm_source(),
            terrain: obc_data::sources::attribution("copernicus-glo-30").into(),
            articles: crate::landmarks::attribution(),
        }
    }
}

pub fn build(request: &Request) -> Result<(), String> {
    let options: Options = serde_json::from_value(request.options.clone()).map_err(|e| e.to_string())?;
    let mut schema: serde_json::Value =
        serde_json::from_str(obc_map_core::config::CELL_SCHEMA).map_err(|e| e.to_string())?;
    schema["_meta"]["bands"] = serde_json::to_value(BandTable::recommended().bands).map_err(|e| e.to_string())?;
    let schema_body = document_json(&schema);
    let schema = parse_schema_doc(&schema_body, Path::new(SCHEMA_DOC))?;
    let core_log2 =
        schema.bands.iter().find(|band| band.role == BandRole::Core).ok_or("schema has no core band")?.cell_log2;
    let mut bands: BTreeMap<String, (Vec<CellEntry>, Vec<KnownEmptyRun>)> =
        schema.bands.iter().map(|band| (band.id.clone(), Default::default())).collect();
    let mut terrain_cells = Vec::new();
    let mut terrain_empty = Vec::new();
    let mut references = BTreeMap::new();
    let mut articles: BTreeMap<String, ArticleCellEntry> = BTreeMap::new();
    for (layer, metadata) in &request.layer_files {
        let paths = request.layers.get(layer).ok_or_else(|| format!("missing paths for layer `{layer}`"))?;
        if paths.len() != metadata.len() || metadata.iter().any(|file| !paths.contains_key(&file.path)) {
            return Err(format!("paths and receipt metadata differ for `{layer}`"));
        }
        for file in metadata {
            let path = &paths[&file.path];
            // A map layer lists its empty cells in `cells/<band>/`; a terrain layer, in `metadata/`.
            let logical = match file.path.strip_prefix("metadata/") {
                Some(name) => format!("terrain/{name}"),
                None => file.path.clone(),
            };
            let pin = ArtifactRef { bytes: file.size, sha256: file.sha256.clone() };
            if let Some(tail) = logical.strip_prefix("cells/") {
                let (band, tail) = tail.split_once('/').ok_or("invalid cell path")?;
                let definition = schema.bands.iter().find(|b| b.id == band).ok_or("unknown cell band")?;
                let (cells, empty) = bands.get_mut(band).expect("every schema band is gathered");
                if tail == "empty.json" {
                    for id in ids(path)? {
                        let id = parse_strict_id(&id)?;
                        if id.log2 != u32::from(definition.cell_log2)
                            || options.coverage.get(band).and_then(|cells| cells.get(&id.to_string())) != Some(&false)
                        {
                            return Err("invalid or partial empty cell".into());
                        }
                        empty.push(KnownEmptyRun { start: id.to_string(), end: id.to_string() });
                    }
                } else {
                    let tail = tail.strip_suffix(".obcm").ok_or("invalid map artifact path")?;
                    let id = parse_strict_id(&format!("{}/{tail}", definition.cell_log2))?;
                    let header = read_obcm_header(path)?;
                    if header.version != obc_formats::obcm::VERSION || header.bbox != id.square() {
                        return Err(format!("cell `{id}` has another format or coverage"));
                    }
                    let partial = options
                        .coverage
                        .get(band)
                        .and_then(|cells| cells.get(&id.to_string()))
                        .copied()
                        .ok_or("cell has no source coverage")?;
                    cells.push(CellEntry { id: id.to_string(), bytes: pin.bytes, sha256: pin.sha256, partial });
                }
            } else if let Some(tail) = logical.strip_prefix("terrain/") {
                match tail {
                    "empty.json" => {
                        for id in ids(path)? {
                            let id = parse_strict_id(&id)?;
                            if id.log2 != u32::from(options.terrain_cell_log2) {
                                return Err("invalid empty terrain cell".into());
                            }
                            terrain_empty.push(KnownEmptyRun { start: id.to_string(), end: id.to_string() });
                        }
                    }
                    "credits.json" => {
                        let credits: Vec<ReferenceEntry> = json_file(path)?;
                        for credit in credits {
                            if let Some(previous) = references.insert(credit.key.clone(), credit.clone()) {
                                if previous != credit {
                                    return Err("terrain reference credits disagree".into());
                                }
                            }
                        }
                    }
                    _ => {
                        let tail = tail.strip_suffix(".obcd").ok_or("invalid terrain artifact path")?;
                        let id = parse_strict_id(&format!("{}/{tail}", options.terrain_cell_log2))?;
                        let header = terrain::read_cell_header(path)?;
                        if (header.posting_log2, header.cell_log2, i64::from(header.ci), i64::from(header.cj))
                            != (options.posting_log2, options.terrain_cell_log2, id.i, id.j)
                        {
                            return Err(format!("terrain cell `{id}` has another lattice or coverage"));
                        }
                        terrain_cells.push(TerrainCellEntry {
                            id: id.to_string(),
                            bytes: pin.bytes,
                            sha256: pin.sha256,
                        });
                    }
                }
            } else {
                let (kind, tail) = logical.split_once('/').ok_or("invalid article path")?;
                if !["landmarks", "peaks"].contains(&kind) {
                    return Err(format!("unexpected catalog input `{}`", file.path));
                }
                let tail = tail.strip_suffix(".bin").ok_or("invalid article artifact path")?;
                let id = parse_strict_id(&format!("{core_log2}/{tail}"))?.to_string();
                if !options.coverage.values().any(|cells| cells.contains_key(&id)) {
                    return Err("article cell lies outside source coverage".into());
                }
                let entry = articles.entry(id.clone()).or_insert(ArticleCellEntry { id, landmarks: None, peaks: None });
                let slot = if kind == "landmarks" { &mut entry.landmarks } else { &mut entry.peaks };
                if slot.replace(pin).is_some() {
                    return Err("duplicate article cell".into());
                }
            }
        }
    }
    // Every cell the selection covers is an artifact or known empty.
    for (band, (cells, empty)) in &bands {
        let index = CoverageIndex::new(
            cells.iter().map(|cell| (cell.id.as_str(), cell)),
            empty.iter().map(|run| (run.start.as_str(), run.end.as_str())),
        )?;
        for id in options.coverage.get(band).ok_or("missing band coverage")?.keys() {
            if index.get(id)?.is_none() {
                return Err(format!("band `{band}` has no coverage for `{id}`"));
            }
        }
    }
    let skins = skins(&schema)?;
    let (root, satellites) = write(Gathered {
        schema: SchemaEntry {
            id: schema.id,
            sha256: schema.sha256,
            name: schema.name,
            description: schema.description,
            obcm_version: obc_formats::obcm::VERSION,
            grid: GridEntry { origin_udeg: GRID_ORIGIN_UDEG, world_side_udeg: WORLD_SIDE_UDEG },
            lods: schema.lods,
            bands: schema.bands,
            styles: schema.styles,
            routing: schema.routing,
            chunk_size: schema.chunk_size,
        },
        source: options.credits.source.clone(),
        extracts: options.extracts,
        bands,
        terrain: Some(GatheredTerrain {
            dataset_id: "copernicus-glo-30".into(),
            dataset_version: options.dataset_version,
            posting_log2: options.posting_log2,
            cell_log2: options.terrain_cell_log2,
            attribution: options.credits.terrain.clone(),
            references: references.into_values().collect(),
            cells: terrain_cells,
            known_empty: terrain_empty,
        }),
        picks: options.picks,
        skins,
        landmarks: None,
        articles: Some(articles.into_values().collect()),
    })?;
    let pool = request.output.join("objects");
    fs::create_dir_all(&pool).map_err(|e| e.to_string())?;
    for satellite in &satellites {
        fs::write(pool.join(&satellite.sha256), &satellite.body).map_err(|e| e.to_string())?;
        if satellite.rel_path.starts_with("regions/") {
            write_named(request, &satellite.rel_path, satellite.body.clone())?;
        }
    }
    write_named(request, SCHEMA_DOC, schema_body)?;
    write_named(request, "terrain.json", document_json(root.terrain.as_ref().expect("terrain is published")))?;
    write_named(request, LICENSE_NAME, license_txt(&root, &options.credits.articles))?;
    write_named(request, DEFAULT_MANIFEST_NAME, root_json(&root))
}

fn json_file<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, String> {
    serde_json::from_slice(&fs::read(path).map_err(|e| e.to_string())?).map_err(|e| format!("{}: {e}", path.display()))
}

fn ids(path: &Path) -> Result<Vec<String>, String> {
    json_file(path)
}

fn write_named(request: &Request, name: &str, body: String) -> Result<(), String> {
    let path = request.output.join(name);
    fs::create_dir_all(path.parent().ok_or("document has no parent")?).map_err(|e| e.to_string())?;
    fs::write(path, body).map_err(|e| e.to_string())
}

fn skins(schema: &schema::SchemaDoc) -> Result<Vec<SkinEntry>, String> {
    [
        include_str!("../../../../builder/presets/skins/default.json"),
        include_str!("../../../../builder/presets/skins/dusk.json"),
    ]
    .into_iter()
    .map(|body| {
        let doc: serde_json::Value = serde_json::from_str(body).map_err(|e| e.to_string())?;
        let text =
            |name: &str| doc["_meta"][name].as_str().map(str::to_string).ok_or_else(|| format!("skin has no `{name}`"));
        let id = text("id")?;
        check_skin_document(body, &id)?;
        let config = Config::parse(body)?;
        Ok(SkinEntry {
            id: id.clone(),
            name: text("name")?,
            description: text("description")?,
            version: doc["_meta"]["version"].as_u64().ok_or("skin has no version")? as u32,
            marker_color: config.marker_color,
            styles: skin_styles(&config, schema, Path::new(&id))?,
            preview: None,
        })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use obc_data::engine::LayerFile;
    use obc_map_core::grid::CellId;

    #[test]
    fn empty_metadata_requires_full_source_coverage() {
        let dir = obcm_testkit::scratch::scratch_dir("catalog", "empty-coverage");
        let id = CellId::new(18, 1204, 1052).unwrap().to_string();
        let body = serde_json::to_vec(&vec![id.clone()]).unwrap();
        let path = dir.join("empty.json");
        fs::write(&path, &body).unwrap();
        let mut options = Options {
            extracts: vec![CellSource { extract_id: "test".into(), snapshot: "2026-10-01".into() }],
            coverage: BandTable::recommended().bands.into_iter().map(|band| (band.id, BTreeMap::new())).collect(),
            picks: Vec::new(),
            terrain_cell_log2: 19,
            posting_log2: 9,
            dataset_version: "1".into(),
            credits: Credits::of_sources(),
        };
        options.coverage.get_mut("fine").unwrap().insert(id.clone(), false);
        let mut request = Request {
            step: "maps/catalog".into(),
            snapshots: BTreeMap::new(),
            layers: BTreeMap::from([(
                "device/map/leaf".into(),
                BTreeMap::from([("cells/fine/empty.json".into(), path)]),
            )]),
            layer_files: BTreeMap::from([(
                "device/map/leaf".into(),
                vec![LayerFile {
                    path: "cells/fine/empty.json".into(),
                    size: body.len() as u64,
                    sha256: obc_data::store::sha256_hex(&body),
                }],
            )]),
            options: serde_json::to_value(&options).unwrap(),
            output: dir.join("output"),
            metrics: dir.join("metrics"),
            memory_bytes: None,
        };
        build(&request).unwrap();
        let root: Catalog = serde_json::from_slice(&fs::read(request.output.join("catalog.json")).unwrap()).unwrap();
        let fine = root.cell_index.iter().find(|band| band.band == "fine").unwrap();
        assert_eq!((fine.cell_count, fine.known_empty_count), (0, 1));
        options.coverage.get_mut("fine").unwrap().insert(id, true);
        request.options = serde_json::to_value(options).unwrap();
        assert!(build(&request).unwrap_err().contains("partial"));
    }
}
