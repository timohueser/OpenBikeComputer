//! The cell catalog: a cell store, one schema, a set of skins, and named regions that are
//! selections rather than artifacts. [`obcc-catalog.md`](../../../../specs/obcc-catalog.md) is normative
//! and this module is its only sanctioned producer; the grid, band and cell semantics it publishes
//! are [`obca-assembly.md`](../../../../specs/obca-assembly.md).
//!
//! Cells are the artifacts. A cell's coverage is exactly its grid square, so a cell entry carries no
//! bbox: the id determines the square to the microdegree, and this generator verifies that the
//! artifact's own header bbox equals it. A stored copy could only agree, redundantly, or disagree.
//!
//! The document is a root plus digest-pinned satellites. A planet store is far too many cells to
//! list in the root, so the cell lists move out of it, and each satellite is pinned by `bytes` and
//! `sha256` from the root, which preserves the all-or-nothing guarantee per document.
//!
//! A region stores its cell set and carries a drawable boundary. Deriving the set from the outline
//! would let a simplification error silently drop a fine cell, so the outline is presentation only.
//! A skin is stamped onto about 2 KB at assembly time, so changing one invalidates no cell.
//!
//! Cell paths in a bake tree are keyed by band rather than by `log2(S)`, because the recommended band
//! table gives `fine` and `network` the same `2^18` cell size, so a `<log2>`-keyed path is not a
//! function of (band, cell). A published object is at `objects/<sha256>` (§9), so nothing a consumer
//! does depends on the spelling of a tree path.
//!
//! Two scanners gather a store: [`engine`] from the receipts of `obc data`, [`generate`] from a bake
//! tree. One writer, `write`, builds every document from what they gather.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};

use obc_formats::io::rd_i32;
use obc_formats::obcm::{HEADER_LEN, MAGIC};
use obc_map_core::config::Config;
use obc_map_core::grid::UBox;

pub mod boundary;
pub mod engine;

/// This module's envelope version. A consumer MUST reject a `schema_version` it does not implement.
pub const CATALOG_SCHEMA_VERSION: u32 = 4;
pub const DEFAULT_MANIFEST_NAME: &str = "catalog.json";

mod cells;
pub mod coverage;
mod landmarks;
mod model;
mod regions;
mod schema;
mod terrain;
mod validate;
mod write;

pub use landmarks::{artifact_dirs as landmark_artifact_dirs, LANDMARKS_DIR};
pub use model::*;
pub use schema::{
    catalog_schema, catalog_schema_json, CATALOG_EXAMPLE_JSON, CATALOG_SCHEMA_JSON, CELL_INDEX_EXAMPLE_JSON,
    REGION_CELLS_EXAMPLE_JSON, TERRAIN_INDEX_EXAMPLE_JSON,
};
pub use validate::{format_timestamp, now_timestamp, parse_strict_id, validate_date, validate_timestamp};
pub use write::Pick;

use cells::read_cells;
use landmarks::read_landmarks;
use regions::read_regions;
use schema::{read_schema_doc, read_skins};
use terrain::read_terrain;
use write::{write, Gathered, GatheredTerrain};

// --- generation ---------------------------------------------------------------------------

/// A satellite document: its stable path in a bake tree and its exact bytes — the bytes the root's
/// digest pins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Satellite {
    pub rel_path: String,
    pub body: String,
    pub bytes: u64,
    pub sha256: String,
}

/// A digest-pinned file at a stable path in the local bake tree. The publisher uploads it to
/// `objects/<sha256>`, so replacing a catalog root never invalidates a root a consumer fetched a
/// moment earlier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedArtifact {
    pub rel_path: String,
    pub bytes: u64,
    pub sha256: String,
}

/// A generated catalog: the root, the satellites it pins, and non-fatal observations. Warnings are
/// returned rather than printed, so the bakery decides whether a coverage gap is a log line or a
/// failed job.
#[derive(Debug, Clone)]
pub struct GeneratedCatalog {
    pub root: Catalog,
    pub satellites: Vec<Satellite>,
    pub pinned_artifacts: Vec<PinnedArtifact>,
    pub warnings: Vec<String>,
}

const CELLS_DIR: &str = "cells";
const SKINS_DIR: &str = "skins";
const PREVIEWS_DIR: &str = "previews";
const SCHEMA_DOC: &str = "schema.json";
const CELL_INDEX_NAME: &str = "index.json";
/// The reserved directory under `cells/` that holds the terrain artifact class, and therefore a band
/// id no schema may use.
pub const TERRAIN_DIR: &str = "terrain";
/// Local bakery state for cells whose semantic payload is empty. The leading dot keeps it out of
/// publication; its validated ranges are copied into the pinned band satellite instead.
const KNOWN_EMPTY_STATE_NAME: &str = ".known-empty.json";

/// Walk a bake tree and build the root plus its satellites.
///
/// ```text
/// <tree>/
///   schema.json                        the packer config the cells were baked with; `_meta` adds the band table
///   skins/<skin_id>.json               one packer config per skin (same style ids, different values)
///   cells/<band>/<i>/<j>.obcm          a cell artifact
///   cells/<band>/<i>/<j>.obcm.json     its sidecar (schema revision, build time, sources, partial)
///   regions/<a>/…/region.json          the curated selection: display name + its cell ids per band
///   regions/<a>/…/boundary.poly        that region's Geofabrik .poly, simplified into the outline
///   cells/<band>/index.json            generated
///   regions/<a>/…/cells.json           generated
///   catalog.json                       generated root
/// ```
///
/// The generated documents are written *into* the tree, so re-running over a tree the
/// generator has already visited is normal and its own output is skipped by name.
pub fn generate(tree: &Path) -> Result<GeneratedCatalog, String> {
    let schema = read_schema_doc(&tree.join(SCHEMA_DOC))?;
    let mut warnings = Vec::new();

    // Cells first: the schema's `obcm_version` is read out of their headers, so there is no schema
    // entry to publish until every cell has agreed.
    let cells = read_cells(tree, &schema)?;
    // The other artifact class, read on its own terms: nothing above is an input to it and nothing
    // in it is an input to the above.
    let terrain = read_terrain(tree)?;

    let (skins, mut pinned_artifacts) = read_skins(&tree.join(SKINS_DIR), &tree.join(PREVIEWS_DIR), &schema)?;
    pinned_artifacts.extend(cells.pinned_artifacts.iter().cloned());
    if let Some(store) = &terrain {
        pinned_artifacts.extend(store.pinned_artifacts.iter().cloned());
    }
    for band in &schema.bands {
        let empty = |map: Option<&Vec<_>>| map.is_none_or(Vec::is_empty);
        if cells.by_band.get(&band.id).is_none_or(Vec::is_empty) && empty(cells.known_empty_by_band.get(&band.id)) {
            warnings.push(format!(
                "band `{}` has no published or known-empty cells — every assembly at this schema will be missing \
                 what that band carries",
                band.id
            ));
        }
    }

    // The one coupling between the two revision tracks: reported, never silently reconciled. The
    // bake guard turns this into a refusal to publish, while the generator still produces the
    // document so an operator can see what drifted.
    match (terrain.as_ref().map(|store| store.doc.revision), cells.terrain_revision) {
        (Some(t), Some(baked)) if baked != t => warnings.push(format!(
            "the network band was baked against terrain revision {baked}, but this catalog publishes terrain \
             revision {} — the router's baked ascents and the published raster are two different surfaces. Re-bake \
             the network band against the current terrain (obcc-catalog.md §13.4).",
            t
        )),
        (Some(t), None) => warnings.push(format!(
            "this catalog publishes terrain revision {} but the cell store was baked without terrain — every nav \
             edge's ascent is zero, so climb-aware routing is off while the raster the device draws is not",
            t
        )),
        (None, Some(baked)) => warnings.push(format!(
            "the cell store was baked against terrain revision {baked}, but this catalog publishes no terrain — the \
             raster those ascents came from is not being published"
        )),
        _ => {}
    }

    let picks = read_regions(tree, &schema, terrain.is_some(), &mut warnings)?;
    if picks.is_empty() {
        warnings.push(
            "no regions — the catalog offers cells but no named selection, so a builder has nothing to pick from"
                .to_string(),
        );
    }
    // The third artifact class, after the regions because an artifact belongs to one of them.
    let landmarks = read_landmarks(tree, &picks.iter().map(|pick| pick.id.as_str()).collect())?;

    let mut known_empty = cells.known_empty_by_band;
    let gathered = Gathered {
        schema: SchemaEntry {
            id: schema.id,
            sha256: schema.sha256,
            name: schema.name,
            description: schema.description,
            obcm_version: cells.obcm_version,
            grid: GridEntry { origin_udeg: GRID_ORIGIN_UDEG, world_side_udeg: WORLD_SIDE_UDEG },
            lods: schema.lods,
            bands: schema.bands,
            styles: schema.styles,
            routing: schema.routing,
            chunk_size: schema.chunk_size,
        },
        source: osm_source(),
        extracts: cells.extracts.into_iter().collect(),
        bands: cells
            .by_band
            .into_iter()
            .map(|(band, entries)| {
                let runs = known_empty.remove(&band).unwrap_or_default();
                (band, (entries, runs))
            })
            .collect(),
        terrain: terrain.map(|store| GatheredTerrain {
            dataset_id: store.doc.dataset_id,
            dataset_version: store.doc.dataset_version,
            posting_log2: store.doc.posting_log2,
            cell_log2: store.doc.cell_log2,
            attribution: store.doc.attribution,
            references: store.references,
            cells: store.cells,
            known_empty: store.known_empty,
        }),
        picks,
        skins,
        landmarks: landmarks
            .map(|store| LandmarkEntry { attribution: crate::landmarks::attribution(), artifacts: store.artifacts }),
        articles: None,
    };
    let (root, satellites) = write(gathered)?;
    pinned_artifacts.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    Ok(GeneratedCatalog { root, satellites, pinned_artifacts, warnings })
}

/// The root as the catalog publishes it: compact JSON, like every document it writes.
pub fn root_json(root: &Catalog) -> String {
    document_json(root)
}

/// The store's stable-keyed `LICENSE.txt` name.
pub const LICENSE_NAME: &str = "LICENSE.txt";

/// The human-readable twin of the source declaration: the provenance and licence statement
/// published at the store root beside `catalog.json`. Derived from the root's `source` block, and
/// from the terrain block's attribution when one is published, so the machine-readable declaration
/// and the text a person reads can never disagree. `articles` is the credit of the landmark
/// articles, for a root that publishes them.
pub fn license_txt(root: &Catalog, articles: &str) -> String {
    let source = root.source.as_ref().expect("a generated root always carries a source block (§3.1)");
    let mut text = format!(
        "The map cells (*.obcm) and documents in this store are derived from\n\
         OpenStreetMap data.\n\
         \n\
         {attribution}\n\
         \n\
         As a derivative database, the store is made available under the\n\
         {license} license: {url}\n\
         See https://www.openstreetmap.org/copyright for details.\n",
        attribution = source.attribution,
        license = source.license,
        url = source.license_url,
    );
    if root.articles.is_some() {
        text.push_str(&format!("\nThe detached landmark and peak content carries per-record credits.\n{articles}\n"));
    }
    if let Some(landmarks) = &root.landmarks {
        text.push_str(&format!(
            "\nThe landmark content the cells carry is a separate artifact class,\n{attribution}\n",
            attribution = landmarks.attribution,
        ));
        let licenses: std::collections::BTreeSet<&str> =
            landmarks.artifacts.iter().flat_map(|a| a.licenses.iter().map(String::as_str)).collect();
        for license in licenses {
            text.push_str(&format!("  {license}\n"));
        }
    }
    if let Some(terrain) = &root.terrain {
        text.push_str(&format!(
            "\nThe terrain artifacts (*.obcd) are a separate artifact class,\n{attribution}.\n",
            attribution = terrain.attribution,
        ));
        // The obligation covers every listed reference exactly as it covers the dataset's own
        // credit: a crest baked from a national model carries that model's notice too.
        for reference in terrain.references.iter().flatten() {
            text.push_str(&format!(
                "Summit heights in them come from {product}: {attribution}\n({licence}).\n",
                product = reference.product,
                attribution = reference.attribution,
                licence = reference.licence,
            ));
        }
    }
    text
}

fn document_json<T: Serialize>(doc: &T) -> String {
    serde_json::to_string(doc).expect("catalog document serializes")
}

fn hash_str(body: &str) -> (u64, String) {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(body.as_bytes());
    (body.len() as u64, hex(&hasher.finalize()))
}

/// Write the whole catalog into the tree: satellites first, root last.
///
/// That order is the digest pinning made operational. The root is the document that claims a
/// satellite exists with a given digest, so it must not become visible until every satellite it
/// names is on disk with those exact bytes. Each file is written temp-then-rename, so no reader ever
/// sees a half-written document.
pub fn write_all_atomic(tree: &Path, generated: &GeneratedCatalog) -> Result<(), String> {
    for satellite in &generated.satellites {
        let path = tree.join(satellite.rel_path.replace('/', std::path::MAIN_SEPARATOR_STR));
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        write_atomic_bytes(&path, &satellite.body)?;
    }
    // The human-readable licence twin, at its stable key beside the root.
    write_atomic_bytes(&tree.join(LICENSE_NAME), &license_txt(&generated.root, &crate::landmarks::attribution()))?;
    write_atomic_bytes(&tree.join(DEFAULT_MANIFEST_NAME), &root_json(&generated.root))
}

/// A config's canonical `feature_type -> style id` assignment.
///
/// Public because producers must use the same 1-based document order the cell feature headers carry.
pub fn feature_type_ids(config: &Config) -> BTreeMap<String, u8> {
    schema::feature_type_ids(config)
}

/// Prove that `skin` is a presentation-only skin over `schema`: it has exactly
/// the same feature types and style ids.
pub fn check_skin(schema: &Config, skin: &Config) -> Result<(), String> {
    schema::check_skin(schema, skin)
}

/// Refuse schema-producing keys in a skin document before parsing erases the
/// difference between an absent key and a restated default.
pub fn check_skin_document(json: &str, at: &str) -> Result<(), String> {
    schema::check_skin_document(json, at)
}

struct ObcmHeader {
    version: u8,
    /// The header's own bbox, in [`UBox`] order, so it compares directly against [`CellId::square`].
    bbox: UBox,
}

fn read_obcm_header(path: &Path) -> Result<ObcmHeader, String> {
    let mut file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut header = [0u8; HEADER_LEN];
    file.read_exact(&mut header).map_err(|e| {
        format!("{}: {e} — too short to be an OBCM artifact ({HEADER_LEN}-byte header)", path.display())
    })?;
    if header[..4] != MAGIC {
        return Err(format!("{}: not an OBCM file (bad magic)", path.display()));
    }
    let bbox: UBox = (
        i64::from(rd_i32(&header, 9)),
        i64::from(rd_i32(&header, 5)),
        i64::from(rd_i32(&header, 17)),
        i64::from(rd_i32(&header, 13)),
    );
    let (min_lon, min_lat, max_lon, max_lat) = bbox;
    if min_lat > max_lat || min_lon > max_lon {
        return Err(format!("{}: header bbox is inverted ({bbox:?}, lon/lat µdeg)", path.display()));
    }
    let limit = i64::from(-GRID_ORIGIN_UDEG);
    if min_lat < -limit || max_lat > limit || min_lon < -limit || max_lon > limit {
        return Err(format!("{}: header bbox is outside the world ({bbox:?}, lon/lat µdeg)", path.display()));
    }
    Ok(ObcmHeader { version: header[4], bbox })
}

fn hash_file(path: &Path) -> Result<(u64, String), String> {
    let mut file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let declared = file.metadata().map_err(|e| format!("{}: {e}", path.display()))?.len();
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = file.read(&mut buffer).map_err(|e| format!("{}: {e}", path.display()))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        total += read as u64;
    }
    if total != declared {
        return Err(format!(
            "{}: changed while being hashed ({declared} bytes declared, {total} read)",
            path.display()
        ));
    }
    Ok((total, hex(&hasher.finalize())))
}

fn hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(text, "{byte:02x}");
    }
    text
}

fn sorted_entries(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        paths.push(entry.map_err(|e| format!("{}: {e}", dir.display()))?.path());
    }
    paths.sort();
    Ok(paths)
}

fn file_name(path: &Path) -> Result<String, String> {
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_string)
        .ok_or_else(|| format!("{}: non-UTF-8 filename", path.display()))
}

fn rel_url_path(rel: &Path) -> Result<String, String> {
    let mut parts = Vec::new();
    for component in rel.components() {
        match component {
            std::path::Component::Normal(segment) => {
                parts.push(segment.to_str().ok_or_else(|| format!("{}: non-UTF-8 path", rel.display()))?)
            }
            _ => return Err(format!("{}: unexpected path component", rel.display())),
        }
    }
    Ok(parts.join("/"))
}

fn write_atomic_bytes(path: &Path, body: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let tmp = path.with_extension("tmp");
    let result = (|| {
        let mut file = File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
        file.write_all(body.as_bytes()).map_err(|e| format!("{}: {e}", tmp.display()))?;
        file.sync_all().map_err(|e| format!("{}: {e}", tmp.display()))?;
        fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests;
