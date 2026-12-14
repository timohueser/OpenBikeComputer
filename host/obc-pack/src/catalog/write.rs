//! The one writer of the catalog documents. A scanner gathers what a store holds (`engine.rs` from
//! receipts, `generate` from a bake tree); this module builds every document from it, serializes
//! each once and pins it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::coverage::{inclusive_run_count, CoverageIndex, IndexedCoverage};
use super::model::*;
use obc_map_core::grid::CellId;

use super::validate::parse_strict_id;
use super::{document_json, hash_str, Satellite, CATALOG_SCHEMA_VERSION, CELLS_DIR, CELL_INDEX_NAME, TERRAIN_DIR};

/// A named selection, as a scanner found it: its cell ids per band and its terrain cell ids.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pick {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
    pub boundary: Boundary,
    pub cells: BTreeMap<String, Vec<String>>,
    pub terrain: Vec<String>,
}

/// Everything the documents state, as a scanner gathered it.
pub(super) struct Gathered {
    pub(super) schema: SchemaEntry,
    pub(super) source: SourceEntry,
    pub(super) extracts: Vec<CellSource>,
    /// Band id to its artifact entries and its empty runs, in any order.
    pub(super) bands: BTreeMap<String, (Vec<CellEntry>, Vec<KnownEmptyRun>)>,
    pub(super) terrain: Option<GatheredTerrain>,
    pub(super) picks: Vec<Pick>,
    pub(super) skins: Vec<SkinEntry>,
    pub(super) landmarks: Option<LandmarkEntry>,
    pub(super) articles: Option<Vec<ArticleCellEntry>>,
}

pub(super) struct GatheredTerrain {
    pub(super) dataset_id: String,
    pub(super) dataset_version: String,
    pub(super) posting_log2: u8,
    pub(super) cell_log2: u8,
    pub(super) attribution: String,
    pub(super) references: Vec<ReferenceEntry>,
    pub(super) cells: Vec<TerrainCellEntry>,
    pub(super) known_empty: Vec<KnownEmptyRun>,
}

/// The root and the satellites it pins, each at its stable path in a bake tree.
pub(super) fn write(gathered: Gathered) -> Result<(Catalog, Vec<Satellite>), String> {
    let Gathered { schema, source, extracts, mut bands, terrain, picks, skins, landmarks, articles } = gathered;
    let extracts: Vec<CellSource> = extracts.into_iter().collect::<BTreeSet<_>>().into_iter().collect();
    if extracts.is_empty() {
        return Err("a store is baked from at least one extract".into());
    }
    let mut satellites = Vec::new();

    let mut indexes = BTreeMap::new();
    let mut cell_index = Vec::new();
    for band in &schema.bands {
        let (mut cells, runs) = bands.remove(&band.id).unwrap_or_default();
        cells.sort_by(|a, b| a.id.cmp(&b.id));
        let known_empty = merge_runs(runs)?;
        check_coverage(&band.id, cells.iter().map(|cell| cell.id.as_str()), &known_empty)?;
        let doc = CellIndexDocument {
            schema_version: CATALOG_SCHEMA_VERSION,
            schema_sha256: schema.sha256.clone(),
            band: band.id.clone(),
            cells,
            known_empty,
        };
        let (bytes, sha256) = pin(&mut satellites, format!("{CELLS_DIR}/{}/{CELL_INDEX_NAME}", band.id), &doc);
        cell_index.push(CellIndexRef {
            band: band.id.clone(),
            cell_log2: band.cell_log2,
            cell_count: doc.cells.len() as u32,
            known_empty_count: run_count(&doc.known_empty)?,
            bytes,
            sha256,
        });
        indexes.insert(band.id.clone(), doc);
    }
    if let Some(band) = bands.keys().next() {
        return Err(format!("cells of band `{band}`, which the schema does not have"));
    }
    // Coarse first. Two bands may share a size, so the band id breaks the tie.
    cell_index.sort_by(|a, b| (b.cell_log2, &a.band).cmp(&(a.cell_log2, &b.band)));

    let terrain = terrain
        .map(|terrain| {
            let mut cells = terrain.cells;
            cells.sort_by(|a, b| a.id.cmp(&b.id));
            let known_empty = merge_runs(terrain.known_empty)?;
            check_coverage(TERRAIN_DIR, cells.iter().map(|cell| cell.id.as_str()), &known_empty)?;
            let doc = TerrainIndexDocument {
                schema_version: CATALOG_SCHEMA_VERSION,
                dataset_id: terrain.dataset_id.clone(),
                dataset_version: terrain.dataset_version.clone(),
                posting_log2: terrain.posting_log2,
                cell_log2: terrain.cell_log2,
                cells,
                known_empty,
            };
            let (bytes, sha256) = pin(&mut satellites, format!("{CELLS_DIR}/{TERRAIN_DIR}/{CELL_INDEX_NAME}"), &doc);
            let entry = TerrainEntry {
                dataset_id: terrain.dataset_id,
                dataset_version: terrain.dataset_version,
                posting_log2: terrain.posting_log2,
                cell_log2: terrain.cell_log2,
                attribution: terrain.attribution,
                references: (!terrain.references.is_empty()).then_some(terrain.references),
                cell_index: TerrainIndexRef {
                    cell_count: doc.cells.len() as u32,
                    known_empty_count: run_count(&doc.known_empty)?,
                    bytes,
                    sha256,
                },
            };
            Ok::<_, String>((entry, doc))
        })
        .transpose()?;

    let articles = articles
        .map(|mut cells| {
            cells.sort_by(|a, b| a.id.cmp(&b.id));
            if cells.windows(2).any(|pair| pair[0].id == pair[1].id) {
                return Err("an article cell is listed twice".to_string());
            }
            Ok(BTreeMap::from_iter(cells.into_iter().map(|cell| (cell.id.clone(), cell))))
        })
        .transpose()?;
    let core = schema.bands.iter().find(|band| band.role == BandRole::Core).ok_or("schema has no core band")?;
    let band_indexes = indexes
        .iter()
        .map(|(band, doc)| Ok((band.as_str(), lookup(&doc.cells, |cell| &cell.id, &doc.known_empty)?)))
        .collect::<Result<BTreeMap<_, _>, String>>()?;
    let terrain_index =
        terrain.as_ref().map(|(_, doc)| lookup(&doc.cells, |cell| &cell.id, &doc.known_empty)).transpose()?;
    let mut regions = Vec::new();
    for pick in picks {
        regions.push(price(
            pick,
            &schema,
            &core.id,
            &band_indexes,
            terrain_index.as_ref(),
            articles.as_ref(),
            &mut satellites,
        )?);
    }
    regions.sort_by(|a, b| a.id.cmp(&b.id));
    if regions.windows(2).any(|pair| pair[0].id == pair[1].id) {
        return Err("two regions share an id".into());
    }

    let articles = articles.map(|cells| {
        let doc = ArticleIndexDocument { schema_version: CATALOG_SCHEMA_VERSION, cells: cells.into_values().collect() };
        let (bytes, sha256) = pin(&mut satellites, "articles/index.json".into(), &doc);
        ArtifactRef { bytes, sha256 }
    });
    let root = Catalog {
        schema_version: CATALOG_SCHEMA_VERSION,
        source: Some(source),
        extracts,
        schema,
        skins,
        regions,
        cell_index,
        terrain: terrain.map(|(entry, _)| entry),
        landmarks,
        articles,
    };
    Ok((root, satellites))
}

/// One region: its satellite, and the root entry that prices it.
fn price(
    pick: Pick,
    schema: &SchemaEntry,
    core: &str,
    indexes: &BTreeMap<&str, CoverageIndex<'_, CellEntry>>,
    terrain: Option<&CoverageIndex<'_, TerrainCellEntry>>,
    articles: Option<&BTreeMap<String, ArticleCellEntry>>,
    satellites: &mut Vec<Satellite>,
) -> Result<RegionEntry, String> {
    let at = |what: String| format!("region `{}`: {what}", pick.id);
    if let Some(band) = pick.cells.keys().find(|band| !indexes.contains_key(band.as_str())) {
        return Err(at(format!("band `{band}` is not in the schema")));
    }
    let (mut cells, mut bytes_by_band, mut cell_count, mut partial_by_band) =
        (BTreeMap::new(), BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let mut article_bytes = 0;
    for band in &schema.bands {
        let index = &indexes[band.id.as_str()];
        let ids = sorted(pick.cells.get(&band.id).cloned().unwrap_or_default()).map_err(&at)?;
        let (mut bytes, mut partial) = (0, 0);
        for id in &ids {
            match index.get(id)? {
                Some(IndexedCoverage::Artifact(cell)) => {
                    bytes += cell.bytes;
                    partial += u32::from(cell.partial);
                }
                Some(IndexedCoverage::KnownEmpty) => {}
                None => return Err(at(format!("selects `{}/{id}`, which the store does not cover", band.id))),
            }
            if band.id == core {
                if let Some(entry) = articles.and_then(|articles| articles.get(id)) {
                    article_bytes += entry.landmarks.iter().chain(entry.peaks.iter()).map(|pin| pin.bytes).sum::<u64>();
                }
            }
        }
        bytes_by_band.insert(band.id.clone(), bytes);
        cell_count.insert(band.id.clone(), ids.len() as u32);
        partial_by_band.insert(band.id.clone(), partial);
        cells.insert(band.id.clone(), ids);
    }
    let terrain_ids = sorted(pick.terrain).map_err(&at)?;
    let footprint = match terrain {
        None if terrain_ids.is_empty() => None,
        None => return Err(at("selects terrain cells, but the store has no terrain".into())),
        Some(index) => {
            let mut footprint = RegionTerrain { cell_count: 0, known_empty_count: 0, bytes: 0 };
            for id in &terrain_ids {
                match index.get(id)? {
                    Some(IndexedCoverage::Artifact(cell)) => {
                        footprint.cell_count += 1;
                        footprint.bytes += cell.bytes;
                    }
                    Some(IndexedCoverage::KnownEmpty) => footprint.known_empty_count += 1,
                    None => return Err(at(format!("selects terrain `{id}`, which the store does not cover"))),
                }
            }
            Some(footprint)
        }
    };
    let doc = RegionCellsDocument {
        schema_version: CATALOG_SCHEMA_VERSION,
        schema_sha256: schema.sha256.clone(),
        region_id: pick.id.clone(),
        cells,
        terrain: terrain_ids,
    };
    let (cells_bytes, cells_sha256) = pin(satellites, format!("regions/{}/cells.json", pick.id), &doc);
    Ok(RegionEntry {
        id: pick.id,
        name: pick.name,
        parent: pick.parent,
        boundary: pick.boundary,
        bytes: bytes_by_band.values().sum(),
        bytes_by_band,
        article_bytes: articles.map(|_| article_bytes),
        cell_count,
        partial_cell_count_by_band: partial_by_band,
        terrain: footprint,
        cells_bytes,
        cells_sha256,
    })
}

/// The artifacts and known-empty runs of one index, for lookups by cell id.
pub(super) fn lookup<'a, T>(
    cells: &'a [T],
    id: impl Fn(&'a T) -> &'a String,
    known_empty: &[KnownEmptyRun],
) -> Result<CoverageIndex<'a, T>, String> {
    CoverageIndex::new(
        cells.iter().map(|cell| (id(cell).as_str(), cell)),
        known_empty.iter().map(|run| (run.start.as_str(), run.end.as_str())),
    )
}

fn pin<T: Serialize>(satellites: &mut Vec<Satellite>, rel_path: String, doc: &T) -> (u64, String) {
    let body = document_json(doc);
    let (bytes, sha256) = hash_str(&body);
    satellites.push(Satellite { rel_path, body, bytes, sha256: sha256.clone() });
    (bytes, sha256)
}

fn sorted(mut ids: Vec<String>) -> Result<Vec<String>, String> {
    ids.sort();
    match ids.windows(2).find(|pair| pair[0] == pair[1]) {
        Some(pair) => Err(format!("selects `{}` twice", pair[0])),
        None => Ok(ids),
    }
}

fn run_count(runs: &[KnownEmptyRun]) -> Result<u32, String> {
    inclusive_run_count(runs.iter().map(|run| (run.start.as_str(), run.end.as_str())))
}

/// Sort the runs and merge the adjacent ones of a row. Overlapping runs are refused.
fn merge_runs(runs: Vec<KnownEmptyRun>) -> Result<Vec<KnownEmptyRun>, String> {
    let mut parsed = runs
        .into_iter()
        .map(|run| {
            let (start, end) = (parse_strict_id(&run.start)?, parse_strict_id(&run.end)?);
            if start.log2 != end.log2 || start.i != end.i || start.j > end.j {
                return Err(format!("`{}..{}` is not one row run", run.start, run.end));
            }
            Ok((start, end))
        })
        .collect::<Result<Vec<_>, String>>()?;
    parsed.sort_by_key(|(start, _)| (start.i, start.j));
    let mut merged: Vec<(CellId, CellId)> = Vec::new();
    for (start, end) in parsed {
        if let Some((_, previous)) = merged.last_mut() {
            if previous.i == start.i && start.j <= previous.j {
                return Err(format!("known-empty runs overlap at `{start}`"));
            }
            if previous.i == start.i && start.j == previous.j + 1 {
                *previous = end;
                continue;
            }
        }
        merged.push((start, end));
    }
    Ok(merged
        .into_iter()
        .map(|(start, end)| KnownEmptyRun { start: start.to_string(), end: end.to_string() })
        .collect())
}

/// Refuse a cell listed twice, or listed both as an artifact and inside a known-empty run.
fn check_coverage<'a>(
    what: &str,
    cells: impl Iterator<Item = &'a str>,
    known_empty: &[KnownEmptyRun],
) -> Result<(), String> {
    let mut seen = BTreeSet::new();
    let empty = CoverageIndex::<()>::new([], known_empty.iter().map(|run| (run.start.as_str(), run.end.as_str())))?;
    for id in cells {
        if !seen.insert(id) {
            return Err(format!("`{what}` lists cell `{id}` twice"));
        }
        if empty.get(id)?.is_some() {
            return Err(format!("`{what}` cell `{id}` is both an artifact and known empty"));
        }
    }
    Ok(())
}
