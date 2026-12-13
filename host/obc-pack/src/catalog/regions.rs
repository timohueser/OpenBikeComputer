//! Region-tree scanning: the curated selections of a bake tree, as picks for the writer.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::model::Boundary;
use super::schema::SchemaDoc;
use super::validate::{parse_strict_id, validate_id};
use super::write::Pick;
use super::{boundary, file_name, sorted_entries, SCHEMA_DOC};

/// A boundary bigger than this is worth a warning: the budget is a few KB per region, and the root
/// carries one per region before a consumer knows anything else about the catalog.
const BOUNDARY_WARN_BYTES: usize = 16 * 1024;

pub(super) const REGIONS_DIR: &str = "regions";
pub(super) const REGION_DOC: &str = "region.json";
pub(super) const REGION_POLY: &str = "boundary.poly";
const REGION_CELLS_NAME: &str = "cells.json";

/// The curated selection, as the tree states it. `parent` is **not** a field: it is
/// the nearest ancestor directory that is itself a region, so the curation cannot
/// declare a nesting the tree contradicts.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RegionDoc {
    name: String,
    /// Band id to the cell ids this region selects in that band. Stored, not derived from the
    /// boundary: a simplification error must not be able to drop an edge cell, and two consumers
    /// with different point-in-polygon edge handling must not be able to disagree about a region.
    cells: BTreeMap<String, Vec<String>>,
    /// The terrain cell ids this region selects, by the same intersect rule applied to the terrain
    /// grid. Empty or absent for a terrain-less catalog.
    #[serde(default)]
    terrain: Vec<String>,
}

pub(super) fn read_regions(
    tree: &Path,
    schema: &SchemaDoc,
    has_terrain: bool,
    warnings: &mut Vec<String>,
) -> Result<Vec<Pick>, String> {
    let root = tree.join(REGIONS_DIR);
    if !root.is_dir() {
        return Ok(Vec::new());
    }
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    collect_region_dirs(&root, &mut Vec::new(), &mut found)?;

    let ids: BTreeSet<&str> = found.iter().map(|(id, _)| id.as_str()).collect();
    let mut out = Vec::new();
    for (id, dir) in &found {
        // The nearest enclosing *region* — not merely the parent directory, which for
        // `europe/switzerland` is the uncurated `europe`.
        let parent = ancestors(id).find(|a| ids.contains(*a)).map(str::to_string);
        out.push(read_region(id, parent, dir, schema, has_terrain, warnings)?);
    }
    Ok(out)
}

/// `europe/germany/bayern` → `europe/germany`, `europe`.
fn ancestors(id: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(id);
    std::iter::from_fn(move || {
        let current = rest?;
        let cut = current.rfind('/')?;
        rest = Some(&current[..cut]);
        Some(&current[..cut])
    })
}

fn collect_region_dirs(dir: &Path, segments: &mut Vec<String>, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    let mut subdirs = Vec::new();
    let mut is_region = false;
    for entry in sorted_entries(dir)? {
        let name = file_name(&entry)?;
        if name.starts_with('.') {
            continue;
        }
        if entry.is_dir() {
            validate_id(&name).map_err(|e| format!("{}: region path segment {e}", entry.display()))?;
            subdirs.push((name, entry));
        } else if name == REGION_DOC {
            is_region = true;
        } else if name == REGION_POLY || name == REGION_CELLS_NAME {
            // The outline's source, and this generator's own output.
        } else {
            return Err(format!(
                "{}: unexpected entry in a region tree (expected `{REGION_DOC}`, `{REGION_POLY}`, the generated \
                 `{REGION_CELLS_NAME}`, or a sub-region directory)",
                entry.display()
            ));
        }
    }
    if is_region {
        if segments.is_empty() {
            return Err(format!("{}: a region must live in a directory under `{REGIONS_DIR}/`", dir.display()));
        }
        out.push((segments.join("/"), dir.to_path_buf()));
    }
    for (name, path) in subdirs {
        segments.push(name);
        collect_region_dirs(&path, segments, out)?;
        segments.pop();
    }
    Ok(())
}

/// One region's pick. The writer checks that each id is in its index and prices the selection.
fn read_region(
    id: &str,
    parent: Option<String>,
    dir: &Path,
    schema: &SchemaDoc,
    has_terrain: bool,
    warnings: &mut Vec<String>,
) -> Result<Pick, String> {
    let doc_path = dir.join(REGION_DOC);
    let text = std::fs::read_to_string(&doc_path).map_err(|e| format!("{}: {e}", doc_path.display()))?;
    let doc: RegionDoc = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", doc_path.display()))?;
    if doc.name.trim().is_empty() {
        return Err(format!("{}: name is empty", doc_path.display()));
    }
    for band in doc.cells.keys() {
        if !schema.bands.iter().any(|b| &b.id == band) {
            return Err(format!("{}: band `{band}` is not in `{SCHEMA_DOC}`'s band table", doc_path.display()));
        }
    }

    let mut cells: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for band in &schema.bands {
        let listed = doc.cells.get(&band.id).map_or(&[][..], Vec::as_slice);
        let mut ids = Vec::new();
        for text in listed {
            let cell = parse_strict_id(text).map_err(|e| format!("{}: {e}", doc_path.display()))?;
            if cell.log2 != u32::from(band.cell_log2) {
                return Err(format!(
                    "{}: cell `{text}` is 2^{} µdeg but band `{}` is 2^{}",
                    doc_path.display(),
                    cell.log2,
                    band.id,
                    band.cell_log2
                ));
            }
            ids.push(cell.to_string());
        }
        if ids.is_empty() {
            warnings.push(format!(
                "region `{id}` names no cells in band `{}` — that band's content will be missing from every assembly \
                 of this region",
                band.id
            ));
        }
        cells.insert(band.id.clone(), ids);
    }

    let terrain = doc
        .terrain
        .iter()
        .map(|text| parse_strict_id(text).map(|cell| cell.to_string()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("{}: terrain: {e}", doc_path.display()))?;
    if has_terrain && terrain.is_empty() {
        warnings.push(format!(
            "region `{id}` selects no terrain cells, but this catalog publishes terrain — a rider choosing this \
             region gets a map with no elevation anywhere in it"
        ));
    }

    let poly_path = dir.join(REGION_POLY);
    let poly = std::fs::read_to_string(&poly_path).map_err(|e| {
        format!(
            "{}: {e} — a region's outline comes from its Geofabrik `.poly` (`https://download.geofabrik.de/{id}/{}.poly`)",
            poly_path.display(),
            id.rsplit('/').next().unwrap_or(id)
        )
    })?;
    // One tolerance, [`boundary::DEFAULT_TOLERANCE_UDEG`], published in the document beside the
    // rings it produced, so a consumer reads what it was simplified at rather than assuming.
    let rings = boundary::simplified_rings(&poly, boundary::DEFAULT_TOLERANCE_UDEG)
        .map_err(|e| format!("{}: {e}", poly_path.display()))?;
    let boundary = Boundary { tolerance_udeg: boundary::DEFAULT_TOLERANCE_UDEG, rings };
    let boundary_bytes = serde_json::to_string(&boundary).map_or(0, |json| json.len());
    if boundary_bytes > BOUNDARY_WARN_BYTES {
        warnings.push(format!(
            "region `{id}`: its outline is {boundary_bytes} bytes at a {} µdeg tolerance — §7 budgets a few KB per \
             region, and every one of them is in the root a consumer reads first",
            boundary::DEFAULT_TOLERANCE_UDEG
        ));
    }
    Ok(Pick { id: id.to_string(), name: doc.name, parent, boundary, cells, terrain })
}
