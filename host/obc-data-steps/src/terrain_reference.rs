//! The producer of `terrain`: the national terrain models `dtm-<key>` as blocks of 4 × 4 tiles of
//! the reference archive (`specs/obct-terrain.md` §10), `18/<bi>/<bj>.tif` of the maximum
//! and `mean/18/<bi>/<bj>.tif` of the mean, and one `index.json`. A version makes each block of its
//! region from every model with a tile in it near land, so the pixels of a block do not depend on
//! the region, and keeps every other block of the version before without a copy. The index states
//! the GLO-30 bias of each model (`crate::terrain_bias`).

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use obc_bake::coverage::Coverage;
use obc_data::engine::LayerFile;
use obc_data::prepared::{day, Job, Manifest, Plan, Prepared, Scope};
use obc_data::product::Wanted;
use obc_data::regions::Bbox;
use obc_data::sources::Source;
use obc_dem::reference::TILE_LOG2;
use obc_map_core::grid::{cells_intersecting, CellId, GRID_ORIGIN};

use crate::device::{box_poly, EXTRACTS};
use crate::prepared_tiles::{
    self, held, outlines, pinned, poly, read_on_day, regions, reuse, Tile, BATCH, IN_A_ROW, RUNNING,
};
use crate::terrain_bias::Made;

/// The id of the prepared source.
pub const ID: &str = "terrain";
pub(crate) const FORMAT: u32 = 4;
/// The side of a block as `log2(µdeg)`: 4 × 4 archive tiles.
const BLOCK_LOG2: u32 = TILE_LOG2 as u32 + 2;
/// The largest file of a block of the Europe version, with a margin. A block has two files.
const FILE_BYTES: u64 = 24_000_000;

pub struct TerrainReference {
    /// `ingest.py` of the reference archive, as a command in the repository root.
    pub ingest: fn(&Path) -> Result<Command, String>,
    /// The GLO-30 squares that the bias of a model reads.
    pub(crate) glo30: crate::terrain_bias::Glo30,
    /// The boxes of the land polygons that the fetched tiles are near.
    pub(crate) land: Land,
}

/// `(west, south, east, north)` in degrees.
type Degrees = (f64, f64, f64, f64);
pub(crate) type Land = fn(&mut Job) -> Result<Vec<Degrees>, String>;

pub const TERRAIN_REFERENCE: TerrainReference =
    TerrainReference { ingest, glo30: crate::terrain_bias::fetch, land: land_boxes };

fn land_boxes(job: &mut Job) -> Result<Vec<Degrees>, String> {
    let land = obc_bake::step::LAND;
    let zip = pinned(job, land, |version| Wanted { source: land.into(), version, params: Vec::new() })?;
    obc_draw::land::land_boxes(&zip, &obc_map_core::progress::Progress::silent())
}

fn ingest(root: &Path) -> Result<Command, String> {
    let mut command = Command::new("uv");
    command.args(["run", "--locked", "--offline", "--no-default-groups", "--no-python-downloads"]);
    command.args(["--group", "terrain-reference", "python", "host/obc-dem/reference/ingest.py"]);
    command.env("UV_PYTHON", obc_data::engine::python_executable(root)?).env("UV_NO_SYNC", "0");
    Ok(command)
}

impl Prepared for TerrainReference {
    fn name(&self) -> &'static str {
        ID
    }

    fn format(&self) -> u32 {
        FORMAT
    }

    fn revision(&self) -> u32 {
        2
    }

    fn reads(&self, source: &Source) -> bool {
        source.id.starts_with("dtm-")
    }

    /// The models with a tile in a block that the boxes of the region meet, else those of its
    /// countries and each model whose `extent` meets one of theirs, the polygons of their areas,
    /// the extracts that hold the borders of their countries, and the land polygons.
    /// The two pools of the blocks that the boxes meet, and `index.json`, are the files at most.
    fn plan(
        &self,
        planning: &obc_data::prepared::Planning,
        _: &Source,
        scope: Option<&Scope>,
        _: &[String],
    ) -> Result<Plan, String> {
        let (boxes, countries) = area(scope)?;
        let met = match &boxes {
            Some(boxes) => {
                let mut met = BTreeSet::new();
                for bbox in boxes {
                    met.extend(Coverage::parse_poly(&box_poly(bbox))?.cells(BLOCK_LOG2));
                }
                Some(met)
            }
            None => None,
        };
        let extents: Vec<[f64; 4]> = models(planning.sources)
            .filter(|model| countries.contains(&country(model)))
            .filter_map(|model| model.extent)
            .collect();
        let (mut inputs, mut blocks, mut bordered) = (Vec::new(), BTreeSet::new(), BTreeSet::new());
        for model in models(planning.sources) {
            if met.is_some() {
                let tiles = model_tiles(model, met.as_ref())?;
                if tiles.is_empty() {
                    continue;
                }
                blocks.extend(tiles.iter().map(block));
            } else if !countries.is_empty() && !extents.iter().any(|extent| model.meets(*extent)) {
                continue;
            }
            inputs.push(Wanted { source: model.id.clone(), version: None, params: Vec::new() });
            for area in &model.areas {
                inputs.push(held(planning.store, poly(area, None))?);
            }
            if !model.areas.is_empty() {
                bordered.insert(prefix(model));
            }
        }
        for country in bordered {
            for area in border_areas(planning.sources, country) {
                inputs.push(held(planning.store, extract(&area, None))?);
            }
        }
        if !inputs.is_empty() {
            inputs.push(Wanted { source: obc_bake::step::LAND.into(), version: None, params: Vec::new() });
        }
        let inputs = inputs.into_iter().map(|wanted| (wanted, None).into()).collect();
        // The files of each program, and a batch that waits for its move into the home.
        let work_bytes = (RUNNING + BATCH) as u64 * 2 * FILE_BYTES;
        Ok(Plan { inputs, files: met.map(|_| 2 * blocks.len() as u64 + 1), work_bytes })
    }

    /// Each block of the region: the models of each of its tiles fetched once and folded, then its
    /// two pools moved into the home with the batch of the block. `state/tiles/` keeps the pixel
    /// digests and the tiles of a made block, or `.none` for a block without a height, so a resume
    /// fetches neither again.
    fn prepare(&self, job: &mut Job) -> Result<(), String> {
        let previous = job.extend(FORMAT)?;
        // The blocks that the outlines of the region meet; every block for a version of everything.
        let met: Option<BTreeSet<CellId>> =
            outlines(job)?.map(|outlines| outlines.iter().flat_map(|outline| outline.cells(BLOCK_LOG2)).collect());
        // The models of each tile of those blocks, in the order of `data/sources.toml`, and the
        // polygon files of the areas of each model, which the fetch cuts the model to.
        let mut keys: BTreeMap<CellId, Vec<String>> = BTreeMap::new();
        let mut polygons: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
        for model in models(job.sources()) {
            let mut tiles = model_tiles(model, met.as_ref())?;
            if tiles.is_empty() {
                continue;
            }
            if !model.areas.is_empty() {
                let mut inside = BTreeSet::new();
                for area in &model.areas {
                    let path = pinned(job, area, |version| poly(area, version))?;
                    let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
                    inside.extend(Coverage::parse_poly(&text)?.cells(TILE_LOG2.into()));
                    polygons.entry(key(model).into()).or_default().push(path);
                }
                tiles.retain(|tile| inside.contains(tile));
            }
            for tile in tiles {
                keys.entry(tile).or_default().push(key(model).into());
            }
        }
        let name = |block: &CellId| format!("{:04}-{:04}", block.i, block.j);
        if !keys.is_empty() {
            let near = near_land(&(self.land)(job)?, &keys);
            // A block that a run made keeps its tiles, so the index names their sources.
            let marks = job.state.join("tiles");
            let made = |tile: &CellId| marks.join(format!("{}.tiles", name(&block(tile)))).exists();
            keys.retain(|tile, _| near.contains(tile) || made(tile));
        }
        // The border of the country of each model with areas, made once per prepare.
        let mut borders: BTreeMap<&str, PathBuf> = BTreeMap::new();
        for model in keys.values().flatten().filter(|model| polygons.contains_key(*model)) {
            let country = model.split('-').next().unwrap_or_default();
            if !borders.contains_key(country) {
                borders.insert(country, border(job, self.ingest, country)?);
            }
        }
        let region: BTreeSet<CellId> = keys.keys().map(block).collect();
        let mut sources = sources(job.sources(), &keys);
        let tiles: Vec<Tile> = region
            .iter()
            .map(|at| {
                let (name, (ti, tj)) = (name(at), (4 * at.i, 4 * at.j));
                let files = vec![
                    (block_file("mean/", ti, tj), format!("{name}.mean.sha256")),
                    (block_file("", ti, tj), format!("{name}.sha256")),
                ];
                let sources = sources.remove(at).unwrap_or_default().into_iter().collect();
                Tile { name: name.clone(), files, marks: vec![format!("{name}.tiles")], sources }
            })
            .collect();
        let mut of: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut models_of: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
        for (tile, models) in &keys {
            of.entry(name(&block(tile))).or_default().push(format!("{:04}-{:04}={}", tile.i, tile.j, models.join(",")));
            models_of.entry(name(&block(tile))).or_default().extend(models.iter().map(String::as_str));
        }
        let digests = prepared_tiles::make(job, &tiles, RUNNING, IN_A_ROW, |job, name| {
            let mut command = (self.ingest)(job.root)?;
            command.arg("fetch").args(&of[name]).args(["--block", name, "--work"]);
            // A folder per block: `fetch` removes its `--work` at the end, and blocks run at once.
            command.arg(job.state.join("raw").join(name)).arg("--out").arg(&job.work);
            // The summit check of each model, once per prepare, and a file a whole region is in.
            command.arg("--shared").arg(job.state.join("shared"));
            let mut countries = BTreeSet::new();
            for &model in &models_of[name] {
                for path in polygons.get(model).into_iter().flatten() {
                    let mut outline = OsString::from(format!("{model}="));
                    outline.push(path);
                    command.arg("--outline").arg(outline);
                    countries.insert(model.split('-').next().unwrap_or_default());
                }
            }
            for country in countries {
                let mut border = OsString::from(format!("{country}="));
                border.push(&borders[country]);
                command.arg("--border").arg(border);
            }
            Ok(command)
        })?;
        // A block outside the region is the block of the version before.
        let remade: BTreeSet<&str> = tiles.iter().flat_map(|tile| &tile.files).map(|(path, _)| path.as_str()).collect();
        reuse(job, previous.as_ref(), |path| path.ends_with(".tif") && !remade.contains(path))?;
        let marks = job.state.join("tiles");
        let mut made: BTreeMap<String, Made> = BTreeMap::new();
        for tile in tiles.iter().filter(|tile| digests.contains_key(&tile.files[1].0)) {
            let path = marks.join(&tile.marks[0]);
            let bytes = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let tiles: BTreeMap<String, Made> =
                serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
            made.extend(tiles);
        }
        let before = previous.as_ref().map(|manifest| index(job, manifest)).transpose()?;
        let biases =
            crate::terrain_bias::measure(job, (previous.as_ref(), before.as_ref()), &made, &remade, self.glo30)?;
        let fetched: BTreeSet<&String> = keys.values().flatten().collect();
        let fetched: Vec<&str> = fetched.into_iter().map(String::as_str).collect();
        // A model has no versions of its own: the day of the prepare names what it read.
        let version = day(&job.version).to_string();
        // A tile with only a missing file has no source, so the index does not name it as held.
        let sources: BTreeMap<&String, &Vec<String>> = made
            .iter()
            .filter(|(_, made)| !made.sources.is_empty())
            .map(|(tile, made)| (tile, &made.sources))
            .collect();
        let missing: BTreeMap<&String, &Vec<String>> = made
            .iter()
            .filter(|(_, made)| !made.missing.is_empty())
            .map(|(tile, made)| (tile, &made.missing))
            .collect();
        let blocks: Vec<String> = region.iter().map(|block| format!("{:04}/{:04}", block.i, block.j)).collect();
        // Only the models of a block whose files differ from the version before take the day of this one.
        let before: BTreeMap<&str, &str> = previous.iter().flat_map(|manifest| &manifest.files).map(by_path).collect();
        let now: BTreeMap<&str, &str> = job.files().map(by_path).collect();
        let changed: Vec<&String> = blocks
            .iter()
            .zip(&tiles)
            .filter(|(_, tile)| tile.files.iter().any(|(path, _)| before.get(path.as_str()) != now.get(path.as_str())))
            .map(|(block, _)| block)
            .collect();
        let mut command = (self.ingest)(job.root)?;
        command.args(["index-terrain", "--fetched", &version, "--models", &fetched.join(",")]);
        for (flag, file, json) in [
            ("--keys", "keys.json", serde_json::to_vec(&sources)),
            ("--blocks", "blocks.json", serde_json::to_vec(&blocks)),
            ("--changed", "changed.json", serde_json::to_vec(&changed)),
            ("--biases", "biases.json", serde_json::to_vec(&biases)),
            ("--missing", "missing.json", serde_json::to_vec(&missing)),
        ] {
            let path = job.state.join(file);
            obc_data::store::write_atomic(&path, &json.expect("the index inputs serialize"))?;
            command.arg(flag).arg(path);
        }
        if let Some(previous) = &previous {
            command.arg("--base").arg(job.earlier_file(previous, "index.json")?);
        }
        job.program(command.arg("--out").arg(job.work.join("index.json")))?;
        let path = job.work.join("index.json");
        let written: Index = serde_json::from_slice(&fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        for (tile, files) in &written.missing {
            eprintln!("missing in tile {tile}: {}", files.join(", "));
        }
        // The sources of the tiles of each block that the run made, by the path of its maximum.
        let mut held: BTreeMap<String, BTreeSet<&str>> = BTreeMap::new();
        for (tile, made) in &made {
            let (ti, tj) = tile
                .split_once('/')
                .and_then(|(i, j)| Some((i.parse::<i64>().ok()?, j.parse::<i64>().ok()?)))
                .ok_or_else(|| format!("a mark names the tile `{tile}`"))?;
            held.entry(block_file("", ti, tj)).or_default().extend(made.sources.iter().map(String::as_str));
        }
        for model in &fetched {
            let read: BTreeMap<String, String> = tiles
                .iter()
                .filter(|tile| held.get(&tile.files[1].0).is_some_and(|sources| sources.contains(model)))
                .flat_map(|tile| &tile.files)
                .filter_map(|(path, _)| Some((path.clone(), digests.get(path)?.clone())))
                .collect();
            read_on_day(job, &format!("dtm-{model}"), read)?;
        }
        job.finish(&["index.json".into()])
    }
}

/// The file of the pool `prefix` (`""` or `"mean/"`) of the block that holds tile `(ti, tj)`.
pub(crate) fn block_file(prefix: &str, ti: impl Into<i64>, tj: impl Into<i64>) -> String {
    format!("{prefix}18/{:04}/{:04}.tif", ti.into() >> 2, tj.into() >> 2)
}

/// The path and the SHA-256 of `file`.
fn by_path(file: &LayerFile) -> (&str, &str) {
    (&file.path, &file.sha256)
}

/// The block that holds `tile`.
fn block(tile: &CellId) -> CellId {
    CellId { log2: BLOCK_LOG2, i: tile.i >> 2, j: tile.j >> 2 }
}

/// The box of each leaf of the region of `scope` and its countries; no boxes for a version of
/// everything or a region with a Geofabrik leaf. A region that names no countries has those of its
/// leaves, and none when a leaf names none: that leaf reads every country.
pub(crate) fn area(scope: Option<&Scope>) -> Result<(Option<Vec<Bbox>>, Vec<String>), String> {
    let Some((regions, id)) = scope.map(regions).transpose()? else { return Ok((None, Vec::new())) };
    let own = regions.get(&id).map(|region| region.countries.clone()).unwrap_or_default();
    if !own.is_empty() {
        return Ok((regions.boxes(&id), own));
    }
    let mut countries = Vec::new();
    for leaf in regions.leaves(&id)? {
        let named = &regions.get(leaf).expect("a leaf is a region").countries;
        if named.is_empty() {
            countries.clear();
            break;
        }
        countries.extend(named.iter().cloned());
    }
    countries.sort();
    countries.dedup();
    Ok((regions.boxes(&id), countries))
}

/// The tiles of `keys` within a tile's height, about 7 km, of the box of a land polygon. A
/// national model has no height over open sea, so a tile farther out is not fetched. The margin
/// keeps the coast that the land polygons leave out, such as tidal flats.
fn near_land(boxes: &[Degrees], keys: &BTreeMap<CellId, Vec<String>>) -> BTreeSet<CellId> {
    let side = 1i64 << TILE_LOG2;
    let mut near = BTreeSet::new();
    let (Some(first), Some(last)) = (keys.keys().next(), keys.keys().next_back()) else { return near };
    let (j0, j1) = keys.keys().fold((first.j, first.j), |(lo, hi), tile| (lo.min(tile.j), hi.max(tile.j)));
    let edge = |index: i64| GRID_ORIGIN + index * side;
    let region = (edge(j0), edge(first.i), edge(j1 + 1) - 1, edge(last.i + 1) - 1);
    let udeg = |degrees: f64| (degrees * 1e6).floor() as i64;
    for &(west, south, east, north) in boxes {
        // A degree of longitude shrinks toward the pole, so the margin grows in it to keep its length.
        let poleward = south.abs().max(north.abs()).min(85.0).to_radians();
        let across = (side as f64 / poleward.cos()).ceil() as i64;
        let grown = (udeg(west) - across, udeg(south) - side, udeg(east) + across, udeg(north) + side);
        let clipped = (grown.0.max(region.0), grown.1.max(region.1), grown.2.min(region.2), grown.3.min(region.3));
        near.extend(cells_intersecting(TILE_LOG2.into(), clipped).into_iter().filter(|tile| keys.contains_key(tile)));
    }
    near
}

/// The national models of `sources` that may be given to others.
/// The sources that the tiles of each block read.
fn sources(sources: &[Source], keys: &BTreeMap<CellId, Vec<String>>) -> BTreeMap<CellId, BTreeSet<String>> {
    let ids: BTreeMap<&str, &str> = models(sources).map(|model| (key(model), model.id.as_str())).collect();
    let mut read: BTreeMap<CellId, BTreeSet<String>> = BTreeMap::new();
    for (tile, models) in keys {
        for &id in models.iter().filter_map(|model| ids.get(model.as_str())) {
            read.entry(block(tile)).or_default().insert(id.into());
        }
    }
    read
}

fn models(sources: &[Source]) -> impl Iterator<Item = &Source> {
    sources.iter().filter(|source| source.id.starts_with("dtm-") && source.redistribute)
}

/// The archive tiles that the `extent` of `model` meets in the blocks `met`; all of them without
/// `met`.
fn model_tiles(model: &Source, met: Option<&BTreeSet<CellId>>) -> Result<BTreeSet<CellId>, String> {
    let [west, south, east, north] = model.extent.ok_or_else(|| format!("`{}` has no `extent`", model.id))?;
    let extent = Coverage::parse_poly(&box_poly(&Bbox { west, south, east, north }))?;
    let Some(met) = met else { return Ok(extent.cells(TILE_LOG2.into())) };
    // A model far from the region costs one pass over its blocks, not over its tiles.
    if extent.cells(BLOCK_LOG2).is_disjoint(met) {
        return Ok(BTreeSet::new());
    }
    let mut tiles = extent.cells(TILE_LOG2.into());
    tiles.retain(|tile| met.contains(&block(tile)));
    Ok(tiles)
}

/// The country of a national model: the first part of its key is the ISO 3166-1 code, so
/// `dtm-de-by` is of `DE`.
fn country(model: &Source) -> String {
    prefix(model).to_uppercase()
}

/// The first part of the key of a national model: `dtm-de-by` gives `de`.
fn prefix(model: &Source) -> &str {
    key(model).split('-').next().unwrap_or_default()
}

/// The fetch of the Geofabrik extract of `area`.
fn extract(area: &str, version: Option<String>) -> Wanted {
    Wanted { source: EXTRACTS.into(), version, params: vec![("area".into(), area.into())] }
}

/// The Geofabrik areas whose extracts hold the border of `country` (`de`): the country level of the
/// areas of its models, so `europe/germany/bayern` is read as `europe/germany`.
fn border_areas(sources: &[Source], country: &str) -> BTreeSet<String> {
    models(sources)
        .filter(|model| prefix(model) == country)
        .flat_map(|model| &model.areas)
        .map(|area| area.split('/').take(2).collect::<Vec<_>>().join("/"))
        .collect()
}

/// The border of `country` (`de`), which `ingest.py border` writes once per prepare into the state
/// from the extracts of [`border_areas`]: the blocks read it and never an extract.
fn border(job: &mut Job, ingest: fn(&Path) -> Result<Command, String>, country: &str) -> Result<PathBuf, String> {
    let path = job.state.join("borders").join(format!("{country}.poly"));
    if path.exists() {
        return Ok(path);
    }
    let mut command = ingest(job.root)?;
    command.args(["border", "--country", &country.to_uppercase(), "--out"]).arg(&path);
    for area in border_areas(job.sources(), country) {
        let file = pinned(job, &format!("{EXTRACTS} {area}"), |version| extract(&area, version))?;
        command.arg("--extract").arg(file);
    }
    job.program(&mut command)?;
    Ok(path)
}

/// The key of a national model: `dtm-ch` is `ch`.
fn key(model: &Source) -> &str {
    &model.id["dtm-".len()..]
}

/// The sources of each tile of the index of the version before, and the facts of each source.
#[derive(serde::Deserialize)]
pub(crate) struct Index {
    pub contributors: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub sources: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub missing: BTreeMap<String, Vec<String>>,
}

fn index(job: &Job, manifest: &Manifest) -> Result<Index, String> {
    let path = job.earlier_file(manifest, "index.json")?;
    serde_json::from_slice(&fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?)
        .map_err(|e| format!("{}@{} index.json: {e}", job.id, manifest.version))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device::tests::{temp, Temp};
    use crate::prepared_tiles::RUNNING;
    use obc_data::engine::runs::Run;
    use obc_data::fetch::http::Http;
    use obc_data::prepared::Manifest;
    use obc_data::prepared::Opening;
    use obc_data::sources::Registry;
    use obc_data::store::Store;
    use obc_dem::fetch::TileId;
    use std::path::PathBuf;

    const SOURCES: &str = r#"
        [[source]]
        id = "dtm-xx"
        kind = "data"
        licence = "CC0-1.0"
        attribution = "Test"
        fetch = { kind = "dtm", url = "https://example.org/xx" }
        extent = [8.0, 46.0, 9.1, 46.9]
        version = "date"
        keep = "prepared"
        redistribute = true

        [[source]]
        id = "terrain"
        kind = "data"
        licence = "CC0-1.0"
        attribution = "Test"
        fetch = { kind = "prepared" }
        version = "date"
        keep = "prepared"
        redistribute = true
    "#;

    /// `ingest.py` as a script that logs each call to `calls`, and the `--work` of a fetch to
    /// `works` once it holds a raw file there. A block with a file `none-<block>` has no height, one
    /// with `fail-<block>` fails, and one with `once-<block>` fails once. One with `wait-<block>` waits until `works` has as many lines
    /// as that file says, and one with `hold-<block>` runs until a signal stops it. Each tile of a
    /// block gets its models as sources, and a fetch with a `--border` logs them to `borders`. `border`
    /// writes its `--out`. `index-terrain` writes the sources that it gets and a bias of `xx`, and logs
    /// `over` with a `--base`, unless `fail-index` exists.
    const INGEST: &str = r#"case "$1" in
fetch)
    shift; tiles=""; while [ "$1" != --block ]; do tiles="$tiles $1"; shift; done
    b="$2"; work="$4"; out="$6"
    echo "fetch $b$tiles" >> calls
    borders="$(printf ' %s' "$@" | grep -o -- ' --border [^ ]*' | tr -d '\n')"
    [ -n "$borders" ] && echo "$b$borders" >> borders
    # As `ingest.py fetch` does, it removes its `--work` when it ends, also on SIGTERM.
    trap 'rm -rf "$work"' EXIT && trap 'exit 143' TERM
    mkdir -p "$work" && touch "$work/raw.tif" && echo "$work" >> works
    if [ -e "wait-$b" ]; then
        n=0; until [ "$(wc -l < works)" -ge "$(cat "wait-$b")" ]; do n=$((n + 1)); [ $n -gt 1000 ] && exit 2; sleep 0.01; done
    fi
    if [ -e "hold-$b" ]; then while :; do sleep 0.01; done; fi
    [ -e "fail-$b" ] && exit 1
    if [ -e "once-$b" ]; then rm "once-$b"; exit 1; fi
    if [ -e "none-$b" ]; then touch "$out/$b.none"; exit 0; fi
    for pool in "" mean/; do mkdir -p "$out/${pool}18/${b%-*}" && echo "$pool$b$tiles" > "$out/${pool}18/${b%-*}/${b#*-}.tif"; done
    samples="$(yes 15000 | head -n 256 | tr '\n' ' ')"; sep=""; printf '{' > "$out/$b.tiles"
    for t in $tiles; do
        id="$(echo "${t%%=*}" | tr - /)"; keys="$(echo "${t#*=}" | sed 's/,/","/g')"
        lacks=""; [ -e "missing-$b" ] && lacks=', "missing": ["xx a.tif"]'
        held="\"$keys\""; [ -e "hole-$b" ] && held=""
        printf '%s"%s": {"sources": [%s], "samples": "%s"%s}' "$sep" "$id" "$held" "$samples" "$lacks" >> "$out/$b.tiles"; sep=","
    done
    echo '}' >> "$out/$b.tiles"
    echo "mean of $b" > "$out/$b.mean.sha256" && echo "pixels of $b" > "$out/$b.sha256" ;;
border)
    echo "border $3" >> calls
    while [ $# -gt 0 ]; do case "$1" in --out) out="$2" ;; esac; shift; done
    mkdir -p "$(dirname "$out")" && echo border > "$out" ;;
index-terrain)
    over=""; case " $* " in *" --base "*) over=" over" ;; esac
    echo "$1$over" >> calls
    [ -e fail-index ] && exit 1
    while [ $# -gt 0 ]; do case "$1" in --keys) keys="$2" ;; --missing) cp "$2" missing-seen ;; --changed) cp "$2" changed-seen ;; --out) out="$2" ;; esac; shift; done
    printf '{"contributors": %s, "sources": {"xx": {"glo30_bias_m": 0.5}}}' "$(cat "$keys")" > "$out" ;;
esac
"#;

    fn script(_: &Path) -> Result<Command, String> {
        let mut command = Command::new("sh");
        command.arg("ingest.sh");
        Ok(command)
    }

    /// GLO-30 as all sea: it logs the squares that it is asked for to `squares`.
    fn sea(job: &mut Job, squares: &BTreeSet<TileId>) -> Result<BTreeMap<TileId, PathBuf>, String> {
        let names: Vec<String> = squares.iter().map(|tile| tile.stem()).collect();
        fs::write(job.root.join("squares"), names.join("\n")).map_err(|e| e.to_string())?;
        Ok(BTreeMap::new())
    }

    fn everywhere(_: &mut Job) -> Result<Vec<Degrees>, String> {
        Ok(vec![(-180.0, -90.0, 180.0, 90.0)])
    }

    fn nowhere(_: &mut Job) -> Result<Vec<Degrees>, String> {
        Ok(Vec::new())
    }

    /// A repository with [`INGEST`], a store and an archive root for `terrain`.
    struct Fixture {
        temp: Temp,
        sources: Vec<obc_data::sources::Source>,
        store: Store,
        archive: PathBuf,
        /// The blocks of the extent, in the order of the prepare.
        blocks: Vec<String>,
        cells: Vec<CellId>,
        /// The tiles of the extent in each block.
        tiles: BTreeMap<String, Vec<String>>,
        land: std::cell::Cell<Land>,
    }

    impl Fixture {
        fn new(name: &str) -> Fixture {
            Fixture::with(name, "")
        }

        /// A fixture whose sources have the rows `more` too.
        fn with(name: &str, more: &str) -> Fixture {
            let temp = temp(name);
            let root = temp.0.join("repository");
            fs::create_dir_all(root.join("data")).unwrap();
            fs::write(root.join("data/sources.toml"), format!("{SOURCES}\n{more}")).unwrap();
            fs::write(root.join("ingest.sh"), INGEST).unwrap();
            let sources = Registry::load(&root).unwrap().sources;
            let extent = model_tiles(sources.iter().find(|source| source.id == "dtm-xx").unwrap(), None).unwrap();
            let cells: Vec<CellId> = extent.iter().map(block).collect::<BTreeSet<_>>().into_iter().collect();
            let blocks: Vec<String> = cells.iter().map(|block| format!("{:04}-{:04}", block.i, block.j)).collect();
            assert!(blocks.len() > RUNNING + 2, "{blocks:?}");
            let mut tiles: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for tile in &extent {
                let at = block(tile);
                tiles
                    .entry(format!("{:04}-{:04}", at.i, at.j))
                    .or_default()
                    .push(format!("{:04}-{:04}", tile.i, tile.j));
            }
            let (store, archive) = (Store::at(temp.0.join("store")), temp.0.join("archive"));
            Fixture { temp, sources, store, archive, blocks, cells, tiles, land: std::cell::Cell::new(everywhere) }
        }

        fn root(&self) -> PathBuf {
            self.temp.0.join("repository")
        }

        fn state(&self) -> PathBuf {
            self.store.root().join("prepared/terrain/2026-10-01/state")
        }

        /// Write the file `<what>-<block k>` that changes what [`INGEST`] does.
        fn mark(&self, what: &str, k: usize, text: &str) {
            fs::write(self.root().join(format!("{what}-{}", self.blocks[k])), text).unwrap();
        }

        /// A run of the prepare, and the calls of the script, sorted: fetches run at once.
        fn prepare(&self) -> (Result<(), String>, Vec<String>) {
            let (done, calls, _, _) = self.version("2026-10-01", None);
            (done, calls)
        }

        /// A run of the prepare of `version` for `scope`: its end, the calls of the script, sorted,
        /// the reused files, complete in the archive when the run ended well, and the status of the run.
        fn version(
            &self,
            version: &str,
            scope: Option<Scope>,
        ) -> (Result<(), String>, Vec<String>, Vec<String>, serde_json::Value) {
            let root = self.root();
            let _ = fs::remove_file(root.join("calls"));
            let _ = fs::remove_file(root.join("squares"));
            let (producer, http) =
                (TerrainReference { ingest: script, glo30: sea, land: self.land.get() }, Http::new());
            let mut run = Run::create(&self.store, ["source", "prepare", ID]).unwrap();
            let opening =
                Opening { root: &root, store: &self.store, http: &http, sources: &self.sources, home: &self.archive };
            let mut reused = Vec::new();
            let done = Job::open(opening, (ID, version), scope, &[], &mut run).and_then(|mut job| {
                producer.prepare(&mut job)?;
                reused = job.reused().keys().cloned().collect();
                let manifest = Manifest {
                    source: ID.into(),
                    version: version.into(),
                    format: producer.format(),
                    revision: producer.revision(),
                    inputs: Vec::new(),
                    files: job.files().cloned().collect(),
                    reused: job.reused().clone(),
                    scope: job.scope.clone(),
                    extends: job.extends().to_vec(),
                    languages: Vec::new(),
                    publish_text: None,
                    licence: None,
                    attribution: None,
                    machine: "test".into(),
                    time: format!("{version}T00:00:00Z"),
                    cost: obc_data::prepared::Cost { wall_ms: 0, peak_rss_bytes: None },
                };
                obc_data::prepared::complete(&obc_data::prepared::folder(&self.archive, ID), &manifest).map(|_| ())
            });
            let mut calls: Vec<String> =
                fs::read_to_string(root.join("calls")).unwrap_or_default().lines().map(String::from).collect();
            calls.sort();
            run.flush().unwrap();
            let status = serde_json::from_slice(&fs::read(run.status_file()).unwrap()).unwrap();
            (done, calls, reused, status)
        }

        /// The call of the fetch of block `k`, with each of its tiles.
        fn fetch(&self, k: usize) -> String {
            let tiles: Vec<String> = self.tiles[&self.blocks[k]].iter().map(|tile| format!("{tile}=xx")).collect();
            format!("fetch {} {}", self.blocks[k], tiles.join(" "))
        }

        /// The calls of the fetches of blocks `k`, sorted.
        fn fetches(&self, k: impl Iterator<Item = usize>) -> Vec<String> {
            let mut calls: Vec<String> = k.map(|k| self.fetch(k)).collect();
            calls.sort();
            calls
        }
    }

    #[test]
    fn a_failed_block_is_set_aside_tried_once_more_and_fetched_on_a_resume() {
        let fixture = Fixture::new("terrain-reference");
        let blocks = &fixture.blocks;
        // Block 2 fails each time and block 3 once: the run builds the others, tries both once more,
        // and ends with an error that names block 2 only.
        fixture.mark("none", 0, "");
        fixture.mark("fail", 2, "");
        fixture.mark("once", 3, "");
        let (done, calls) = fixture.prepare();
        let error = done.unwrap_err();
        assert!(error.ends_with(&format!("1 set-aside tiles wait for a resume: {}", blocks[2])), "{error}");
        let mut twice = [fixture.fetches(0..blocks.len()), fixture.fetches([2, 3].into_iter())].concat();
        twice.sort();
        assert_eq!(calls, twice);
        let kept = |k: usize| fixture.state().join(format!("tiles/{}.sha256", blocks[k])).exists();
        assert!(!kept(2) && kept(3), "only the block that failed twice has no mark");

        // The version is incomplete, so a resume fetches only block 2.
        fs::remove_file(fixture.root().join(format!("fail-{}", blocks[2]))).unwrap();
        fs::write(fixture.root().join("fail-index"), "").unwrap();
        let (done, calls) = fixture.prepare();
        assert!(done.is_err());
        assert_eq!(calls, [fixture.fetch(2), "index-terrain".into()]);

        fs::remove_file(fixture.root().join("fail-index")).unwrap();
        // A mark of a block that is not in the version.
        fs::write(fixture.state().join("tiles/9999-9999.sha256"), "pixels of 9999-9999\n").unwrap();
        // Land that leaves every tile at sea keeps the blocks that the run made in the index.
        fixture.land.set(nowhere);
        let (done, calls) = fixture.prepare();
        done.unwrap();
        assert_eq!(calls, ["index-terrain"], "a resume fetches no block that the archive has");
        let ledger: serde_json::Value =
            serde_json::from_slice(&fs::read(fixture.root().join("missing-seen")).unwrap()).unwrap();
        assert_eq!(ledger, serde_json::json!({}), "no block lacks a file");
        let version = fixture.archive.join("prepared/terrain/2026-10-01");
        let index: serde_json::Value = serde_json::from_slice(&fs::read(version.join("index.json")).unwrap()).unwrap();
        let index: BTreeMap<String, Vec<String>> = serde_json::from_value(index["contributors"].clone()).unwrap();
        let tiles: Vec<String> =
            blocks[1..].iter().flat_map(|block| &fixture.tiles[block]).map(|t| t.replace('-', "/")).collect();
        assert_eq!(index.keys().cloned().collect::<Vec<_>>(), {
            let mut tiles = tiles;
            tiles.sort();
            tiles
        });
        assert!(index.values().all(|sources| sources == &["xx"]), "the sources of each tile of the made blocks");
        for (k, block) in fixture.cells.iter().enumerate() {
            for prefix in ["", "mean/"] {
                let file = version.join(block_file(prefix, 4 * block.i, 4 * block.j));
                assert_eq!(file.exists(), k > 0, "{}", file.display());
            }
        }
        let file = version.join(block_file("mean/", 4 * fixture.cells[1].i, 4 * fixture.cells[1].j));
        assert!(fs::read_to_string(file)
            .unwrap()
            .starts_with(&format!("mean/{}", &fixture.fetch(1)["fetch ".len()..])));
    }

    #[test]
    fn fetches_at_once_have_a_raw_folder_each_which_they_remove() {
        let fixture = Fixture::new("terrain-reference-raw");
        // Block 0 ends only once block 1 runs beside it. Block 2 fails, also when it runs once more.
        fixture.mark("wait", 0, "2");
        fixture.mark("fail", 2, "");
        let (done, calls) = fixture.prepare();
        assert!(done.is_err());
        let mut fetched: Vec<usize> = (0..fixture.blocks.len()).chain([2]).collect();
        assert_eq!(calls, fixture.fetches(fetched.iter().copied()));
        let mut works: Vec<String> =
            fs::read_to_string(fixture.root().join("works")).unwrap().lines().map(String::from).collect();
        works.sort();
        let raw = fixture.state().join("raw");
        fetched.sort();
        let folders: Vec<String> =
            fetched.iter().map(|k| raw.join(&fixture.blocks[*k]).display().to_string()).collect();
        assert_eq!(works, folders);
        assert_eq!(fs::read_dir(&raw).unwrap().count(), 0, "each fetch removed its folder before the end");
    }

    #[test]
    fn failures_in_a_row_end_the_run_at_once_and_a_tile_that_ends_well_resets_them() {
        let fixture = Fixture::new("prepared-tiles-in-a-row");
        let (root, http) = (fixture.root(), Http::new());
        let mut run = Run::create(&fixture.store, ["source", "prepare", ID]).unwrap();
        let opening = Opening {
            root: &root,
            store: &fixture.store,
            http: &http,
            sources: &fixture.sources,
            home: &fixture.archive,
        };
        let mut job = Job::open(opening, (ID, "2026-10-01"), None, &[], &mut run).unwrap();
        let tile = |name: &str| Tile {
            name: name.into(),
            files: vec![(format!("{name}.txt"), format!("{name}.sha256"))],
            marks: Vec::new(),
            sources: Vec::new(),
        };
        // A tile ends well when its name is in `well`.
        let program = |well: &'static str| {
            move |job: &Job, name: &str| {
                let work = job.work.display();
                let made = format!("echo {name} > {work}/{name}.txt && echo digest > {work}/{name}.sha256");
                let mut command = Command::new("sh");
                command
                    .arg("-c")
                    .arg(format!("echo {name} >> calls; case {well} in *{name}*) {made} ;; *) exit 1 ;; esac"));
                Ok(command)
            }
        };
        let tiles: Vec<Tile> = ["a", "b", "c", "d", "e"].map(tile).into();
        // One at a time: `a` fails, `b` ends well, then `c` and `d` fail in a row.
        let error = prepared_tiles::make(&mut job, &tiles, 1, 2, program("b")).unwrap_err();
        assert!(error.starts_with("2 tiles failed in a row; 3 set-aside tiles wait for a resume: a, c, d"), "{error}");
        assert_eq!(fs::read_to_string(root.join("calls")).unwrap(), "a\nb\nc\nd\n");
        let made = job.state.join("tiles/b.sha256").exists() && job.work.join("b.txt").exists();
        assert!(made, "the tile that ended well waits to move into the home on a resume");

        // The second pass runs only tiles that failed, so two in a row there do not end it early.
        fs::remove_file(root.join("calls")).unwrap();
        let tiles: Vec<Tile> = ["f", "g", "h", "i"].map(tile).into();
        let error = prepared_tiles::make(&mut job, &tiles, 1, 2, program("g,i")).unwrap_err();
        assert_eq!(error, "the set-aside tiles failed again; 2 set-aside tiles wait for a resume: f, h");
        assert_eq!(fs::read_to_string(root.join("calls")).unwrap(), "f\ng\nh\ni\nf\nh\n");

        // A run started again begins with the tiles that no run has tried, and keeps the tiles that
        // an earlier run set aside for its last pass, where failures in a row do not end it.
        fs::remove_file(root.join("calls")).unwrap();
        let tiles: Vec<Tile> = ["f", "h", "j", "k"].map(tile).into();
        let error = prepared_tiles::make(&mut job, &tiles, 1, 2, program("j,k")).unwrap_err();
        assert_eq!(error, "the set-aside tiles failed again; 2 set-aside tiles wait for a resume: f, h");
        assert_eq!(fs::read_to_string(root.join("calls")).unwrap(), "j\nk\nf\nh\n");
        assert_eq!(fs::read_to_string(job.state.join("set-aside")).unwrap(), "f\nh\n");
    }

    #[test]
    fn a_block_that_ends_frees_its_slot_while_an_older_block_runs() {
        let fixture = Fixture::new("terrain-reference-slots");
        // Block 0 ends only once one block more than there are slots has started, so the younger
        // blocks that end must free their slots while it runs.
        fixture.mark("wait", 0, &(RUNNING + 1).to_string());
        let (done, calls) = fixture.prepare();
        done.unwrap();
        assert!(calls.contains(&fixture.fetch(RUNNING)), "{calls:?}");
    }

    /// `dtm-ww` lies south of `dtm-xx`, so its blocks come first, and one of its programs runs at a time.
    const SLOW: &str = r#"
        [[source]]
        id = "dtm-ww"
        kind = "data"
        licence = "CC0-1.0"
        attribution = "Test"
        fetch = { kind = "dtm", url = "https://example.org/ww", at_once = 1 }
        extent = [8.0, 45.4, 8.6, 45.9]
        version = "date"
        keep = "prepared"
        redistribute = true
    "#;

    #[test]
    fn a_block_of_a_source_at_its_limit_waits_and_blocks_of_other_sources_take_the_free_slots() {
        let fixture = Fixture::with("terrain-at-once", SLOW);
        let ww = fixture.sources.iter().find(|source| source.id == "dtm-ww").unwrap();
        let slow: BTreeSet<String> =
            model_tiles(ww, None).unwrap().iter().map(block).map(|at| format!("{:04}-{:04}", at.i, at.j)).collect();
        let others: Vec<&String> = fixture.blocks.iter().filter(|block| !slow.contains(*block)).collect();
        assert!(slow.len() > 1 && others.len() > RUNNING, "{slow:?}");
        // The first slow block ends only once every other block has started beside it.
        let first = slow.first().unwrap();
        assert!(fixture.blocks.iter().all(|block| block > first), "the slow blocks come first");
        fs::write(fixture.root().join(format!("wait-{first}")), (1 + others.len()).to_string()).unwrap();
        let (done, _) = fixture.prepare();
        done.unwrap();
        let works = fs::read_to_string(fixture.root().join("works")).unwrap();
        let started: Vec<&str> = works.lines().map(|work| work.rsplit('/').next().unwrap()).collect();
        let beside: Vec<&str> =
            started[..=others.len()].iter().copied().filter(|block| slow.contains(*block)).collect();
        assert_eq!(beside, [first.as_str()], "{started:?}");
        assert_eq!(started.len(), slow.len() + others.len());
    }

    #[test]
    fn a_source_holds_its_at_once_slots_and_four_without_one() {
        let fixture = Fixture::with("terrain-limits", SLOW);
        let tile = |id: &str| {
            let model = fixture.sources.iter().find(|source| source.id == id).unwrap();
            model_tiles(model, None).unwrap().into_iter().next().unwrap()
        };
        let keys = BTreeMap::from([(tile("dtm-xx"), vec!["xx".to_string()]), (tile("dtm-ww"), vec!["ww".to_string()])]);
        let read = sources(&fixture.sources, &keys);
        assert_eq!(read[&block(&tile("dtm-xx"))], BTreeSet::from(["dtm-xx".to_string()]));
        assert_eq!(read[&block(&tile("dtm-ww"))], BTreeSet::from(["dtm-ww".to_string()]));
        let at_once = |id| prepared_tiles::at_once(&fixture.sources, id);
        assert_eq!((at_once("dtm-xx"), at_once("dtm-ww")), (4, 1));
    }

    #[test]
    fn a_version_makes_the_whole_blocks_of_its_region_again_and_keeps_the_others_of_the_version_before() {
        let fixture = Fixture::new("terrain-extend");
        let (done, _, _, _) = fixture.version("2026-10-01", None);
        done.unwrap();
        // The model has no bias yet, so its samples ask GLO-30 for the squares under them.
        let squares = fs::read_to_string(fixture.root().join("squares")).unwrap();
        assert!(squares.lines().any(|square| square == "Copernicus_DSM_COG_10_N46_00_E008_00_DEM"), "{squares}");
        // A box inside one tile of a full block, in a region of another country.
        let k = fixture.blocks.iter().position(|block| fixture.tiles[block].len() == 16).expect("a full block");
        let first = fixture.cells[k];
        let (west, south, east, north) =
            CellId::new(TILE_LOG2.into(), 4 * first.i + 1, 4 * first.j + 1).unwrap().square();
        let inner = |a: i64, b: i64| (a + (b - a) / 4) as f64 / 1e6;
        let definition = format!(
            "name = \"Box\"\nkind = \"box\"\nbox = [{}, {}, {}, {}]\ncountries = [\"DE\"]\n",
            inner(west, east),
            inner(south, north),
            inner(east, west),
            inner(north, south)
        );
        let scope = Scope { region: "box".into(), definitions: [("box".to_string(), definition)].into() };
        let (done, calls, reused, status) = fixture.version("2026-10-02", Some(scope));
        done.unwrap();
        // The run shows the block that it made as a step of `terrain`, with its time.
        assert_eq!(
            (&status["layers"][0]["layer"], &status["layers"][0]["done"], &status["layers"][0]["total"]),
            (&"terrain".into(), &1.into(), &1.into())
        );
        let step = &status["steps"][0];
        assert_eq!(step["step"], format!("terrain/{}", fixture.blocks[k]));
        assert!(step["wall_ms"].is_u64() && step["bytes_out"].as_u64() > Some(0), "{step}");
        assert_eq!(calls, [fixture.fetch(k), "index-terrain over".into()], "the whole block, from every model");
        let mut kept: Vec<String> = (0..fixture.blocks.len())
            .filter(|other| *other != k)
            .flat_map(|other| {
                let block = fixture.cells[other];
                ["", "mean/"].map(|prefix| block_file(prefix, 4 * block.i, 4 * block.j))
            })
            .collect();
        kept.sort();
        assert_eq!(reused, kept, "every other block stays where the version before has it");
        let version = fixture.archive.join("prepared/terrain/2026-10-02");
        assert!(version.join(block_file("", 4 * first.i, 4 * first.j)).is_file());
        assert!(!version.join(&kept[0]).exists());
    }

    /// A box region in the extent of `dtm-xx`, of Germany.
    fn boxed(west: f64, south: f64, east: f64, north: f64) -> Option<Scope> {
        let text =
            format!("name = \"Box\"\nkind = \"box\"\nbox = [{west}, {south}, {east}, {north}]\ncountries = [\"DE\"]\n");
        Some(Scope { region: "box".into(), definitions: [("box".to_string(), text)].into() })
    }

    /// `dtm-yy` lies east of `dtm-xx`, from 9.1° E. Block 1200/1058, 8.913° to 9.175° E and 46.147°
    /// to 46.410° N, holds tiles of both.
    const EAST: &str = r#"
        [[source]]
        id = "dtm-yy"
        kind = "data"
        licence = "CC0-1.0"
        attribution = "Test"
        fetch = { kind = "dtm", url = "https://example.org/yy" }
        extent = [9.1, 46.0, 9.5, 46.9]
        version = "date"
        keep = "prepared"
        redistribute = true
    "#;

    #[test]
    fn a_block_reads_each_model_with_a_tile_in_it_also_one_that_misses_the_region() {
        let fixture = Fixture::with("terrain-neighbour", EAST);
        // A block that lacks a file states it in its mark, and the index gets it.
        fs::write(fixture.root().join("missing-1200-1058"), "").unwrap();
        // The box meets only block 1200/1058 and does not reach the extent of `dtm-yy`.
        let (done, calls, _, _) = fixture.version("2026-10-01", boxed(8.95, 46.30, 9.00, 46.35));
        done.unwrap();
        let [fetch, index] = &calls[..] else { panic!("{calls:?}") };
        assert_eq!(index, "index-terrain");
        assert!(fetch.starts_with("fetch 1200-1058 "), "{fetch}");
        let tiles: Vec<&str> = fetch.split(' ').skip(2).collect();
        assert!(tiles.iter().any(|tile| tile.ends_with("=xx,yy")), "a tile of both models: {fetch}");
        assert!(tiles.iter().any(|tile| tile.ends_with("=yy")), "a tile of `dtm-yy` alone: {fetch}");
        let changed = || -> Vec<String> {
            serde_json::from_slice(&fs::read(fixture.root().join("changed-seen")).unwrap()).unwrap()
        };
        assert_eq!(changed(), ["1200/1058"], "the version before has no such block");

        // Another region in the same block makes it again from the same models, with the same
        // files: the index keeps the day of each model.
        let (done, again, _, _) = fixture.version("2026-10-02", boxed(8.92, 46.20, 8.94, 46.25));
        done.unwrap();
        assert_eq!(again, [fetch.clone(), "index-terrain over".into()]);
        assert!(changed().is_empty());
        let ledger: BTreeMap<String, Vec<String>> =
            serde_json::from_slice(&fs::read(fixture.root().join("missing-seen")).unwrap()).unwrap();
        assert!(!ledger.is_empty() && ledger.values().all(|files| files == &["xx a.tif"]), "{ledger:?}");

        // A block with only a hole states it, and the index names none of its tiles as held.
        fs::write(fixture.root().join("hole-1200-1058"), "").unwrap();
        let (done, _, _, _) = fixture.version("2026-10-03", boxed(8.92, 46.20, 8.94, 46.25));
        done.unwrap();
        let index = fixture.archive.join("prepared/terrain/2026-10-03/index.json");
        let index: serde_json::Value = serde_json::from_slice(&fs::read(index).unwrap()).unwrap();
        assert_eq!(index["contributors"], serde_json::json!({}));
        let ledger: BTreeMap<String, Vec<String>> =
            serde_json::from_slice(&fs::read(fixture.root().join("missing-seen")).unwrap()).unwrap();
        assert!(!ledger.is_empty(), "the ledger keeps the tiles of the hole");
    }

    #[test]
    fn bias_omits_old_tiles_when_the_remade_block_has_no_heights() {
        let fixture = Fixture::with("terrain-bias-empty-block", EAST);
        let scope = || boxed(8.95, 46.30, 9.00, 46.35);
        fixture.version("2026-10-01", scope()).0.unwrap();
        let index = fixture.archive.join("prepared/terrain/2026-10-01/index.json");
        let index: Index = serde_json::from_slice(&fs::read(index).unwrap()).unwrap();
        assert!(index.contributors.values().any(|sources| sources.first().is_some_and(|key| key == "yy")));
        assert!(index.sources.get("yy").and_then(|source| source.get("glo30_bias_m")).is_none());

        fs::write(fixture.root().join("none-1200-1058"), "").unwrap();
        fixture.version("2026-10-02", scope()).0.unwrap();
        assert!(!fixture.root().join("squares").exists(), "the empty block contributes no bias samples");
    }

    /// `dtm-zz` has an area and a tile in block 1200/1058 too; `dtm-far` is far from the block.
    const MORE: &str = r#"
        [[source]]
        id = "dtm-zz"
        kind = "data"
        licence = "CC0-1.0"
        attribution = "Test"
        fetch = { kind = "dtm", url = "https://example.org/zz" }
        extent = [9.15, 46.2, 9.3, 46.3]
        areas = ["europe/zz"]
        version = "date"
        keep = "prepared"
        redistribute = true

        [[source]]
        id = "dtm-far"
        kind = "data"
        licence = "CC0-1.0"
        attribution = "Test"
        fetch = { kind = "dtm", url = "https://example.org/far" }
        extent = [20.0, 60.0, 21.0, 61.0]
        version = "date"
        keep = "prepared"
        redistribute = true
    "#;

    #[test]
    fn the_review_names_the_models_of_the_blocks_of_the_boxes_the_polygons_and_extracts_of_their_areas_and_land() {
        let fixture = Fixture::with("terrain-plan", &format!("{EAST}\n{MORE}"));
        let (store, http) = (Store::at(fixture.temp.0.join("plan-store")), Http::new());
        let planning = obc_data::prepared::Planning { store: &store, http: &http, sources: &fixture.sources };
        let terrain = fixture.sources.iter().find(|source| source.id == ID).unwrap();
        let producer = TerrainReference { ingest: script, glo30: sea, land: everywhere };
        // The box meets only block 1200/1058, which holds tiles of `xx`, `yy` and `zz`.
        let plan = producer.plan(&planning, terrain, boxed(8.95, 46.30, 9.00, 46.35).as_ref(), &[]).unwrap();
        let named: Vec<String> = plan
            .inputs
            .iter()
            .map(|input| {
                let params: Vec<String> =
                    input.wanted.params.iter().map(|(key, value)| format!("{key}={value}")).collect();
                [input.wanted.source.clone(), params.join(",")].join(" ").trim().to_string()
            })
            .collect();
        assert_eq!(
            named,
            [
                "dtm-xx",
                "dtm-yy",
                "dtm-zz",
                "geofabrik-poly area=europe/zz",
                "geofabrik-extracts area=europe/zz",
                "land-polygons"
            ]
        );
        assert_eq!(plan.files, Some(3), "the two pools of one block and the index");
        // Without boxes, the run reads the polygons of the region: the review cannot count the files.
        let geofabrik = "name = \"G\"\nkind = \"geofabrik\"\nareas = [\"europe/zz\"]\n".to_string();
        let scope = Scope { region: "g".into(), definitions: [("g".to_string(), geofabrik)].into() };
        assert_eq!(producer.plan(&planning, terrain, Some(&scope), &[]).unwrap().files, None);
    }

    #[test]
    fn a_country_border_is_made_once_from_its_stored_extract_and_given_to_each_block_of_its_models() {
        let geofabrik = ["poly", "extracts"].map(|kind| {
            format!(
                "[[source]]\nid = \"geofabrik-{kind}\"\nkind = \"data\"\nlicence = \"ODbL-1.0\"\n\
                 attribution = \"Test\"\nversion = \"date\"\nkeep = \"store\"\nredistribute = true\n\
                 fetch = {{ kind = \"geofabrik\", url = \"https://example.org/{{area}}.{kind}\" }}\n"
            )
        });
        let fixture = Fixture::with("terrain-border", &format!("{EAST}\n{MORE}\n{}", geofabrik.join("\n")));
        let area = [("area".to_string(), "europe/zz".to_string())];
        let poly = box_poly(&Bbox { west: 9.15, south: 46.2, east: 9.3, north: 46.3 });
        let stored = |source: &str, version: &str, name: &str, bytes: &str| {
            crate::device::tests::fetched(&fixture.store, source, version, &area, &[(name.into(), bytes.into())])
        };
        stored(crate::device::POLY, "2026-09-30", "zz.poly", &poly);
        stored(EXTRACTS, "2026-09-29", "zz.osm.pbf", "pbf");
        // A newer record whose file was cleaned out: the run reads the older one and asks no server.
        stored(EXTRACTS, "2026-09-30", "zz.osm.pbf", "cleaned");
        let cleaned = fixture.store.snapshot(EXTRACTS, "2026-09-30").unwrap().unwrap();
        fs::remove_file(fixture.store.object(&cleaned.files[0].sha256)).unwrap();
        let (done, calls, _, _) = fixture.version("2026-10-01", boxed(8.9, 46.1, 9.4, 46.5));
        done.unwrap();
        let pins = fs::read_to_string(fixture.state().join("polygons.json")).unwrap();
        assert!(pins.contains(r#""geofabrik-extracts europe/zz":"2026-09-29""#), "{pins}");
        assert_eq!(calls.iter().filter(|call| call.starts_with("border")).collect::<Vec<_>>(), ["border ZZ"]);
        let with_zz: BTreeSet<&str> = calls
            .iter()
            .filter(|call| call.starts_with("fetch ") && call.contains("zz"))
            .map(|call| call.split(' ').nth(1).unwrap())
            .collect();
        let path = fixture.state().join("borders/zz.poly");
        let logged = fs::read_to_string(fixture.root().join("borders")).unwrap();
        let given: BTreeSet<&str> = logged
            .lines()
            .map(|line| line.strip_suffix(&format!(" --border zz={}", path.display())).expect(line))
            .collect();
        assert!(!with_zz.is_empty() && calls.iter().any(|call| call.starts_with("fetch ") && !call.contains("zz")));
        assert_eq!(given, with_zz, "the blocks of `zz` and no other get its border");
    }

    #[test]
    fn a_union_has_its_own_countries_else_those_of_its_parts_and_none_when_a_part_names_none() {
        let region = |text: &str| text.to_string();
        let definitions = |box_countries: &str| -> BTreeMap<String, String> {
            [
                ("both".to_string(), region("name = \"Both\"\nkind = \"union\"\nunion = [\"swiss\", \"east\"]\n")),
                ("swiss".to_string(), region("name = \"Swiss\"\nkind = \"geofabrik\"\nareas = [\"europe/switzerland\"]\ncountries = [\"CH\", \"LI\"]\n")),
                ("east".to_string(), region(&format!("name = \"East\"\nkind = \"box\"\nbox = [9.5, 46.8, 10.2, 47.6]\n{box_countries}"))),
            ]
            .into()
        };
        let scope = |box_countries: &str| Scope { region: "both".into(), definitions: definitions(box_countries) };
        let (_, countries) = area(Some(&scope("countries = [\"AT\", \"CH\"]\n"))).unwrap();
        assert_eq!(countries, ["AT", "CH", "LI"]);
        let (_, countries) = area(Some(&scope(""))).unwrap();
        assert!(countries.is_empty(), "a part without countries reads every country: {countries:?}");
        let mut named = scope("");
        named.definitions.insert(
            "both".into(),
            region("name = \"Both\"\nkind = \"union\"\nunion = [\"swiss\", \"east\"]\ncountries = [\"CH\", \"AT\"]\n"),
        );
        let (_, countries) = area(Some(&named)).unwrap();
        assert_eq!(countries, ["CH", "AT"], "the union's own list wins, as in the planner");
    }

    #[test]
    fn the_models_of_gb_are_those_of_england_scotland_and_wales() {
        let read: Vec<&str> =
            models(obc_data::sources::all()).filter(|model| country(model) == "GB").map(key).collect();
        assert_eq!(read, ["gb-eng", "gb-sct", "gb-wls"]);
    }

    #[test]
    fn a_tile_is_fetched_near_land_and_not_over_open_sea() {
        let side = 1i64 << TILE_LOG2;
        let tile = |i: i64, j: i64| CellId { log2: TILE_LOG2.into(), i, j };
        // Row 5164 is at 70°N, where a tile's height is about three tiles of longitude.
        let keys: BTreeMap<CellId, Vec<String>> =
            (5161..=5167).flat_map(|i| (3996..=4008).map(move |j| (tile(i, j), vec!["xx".into()]))).collect();
        let degrees = |index: i64, part: f64| (GRID_ORIGIN as f64 + (index as f64 + part) * side as f64) / 1e6;
        let island = [(degrees(4002, 0.2), degrees(5164, 0.7), degrees(4002, 0.25), degrees(5164, 0.75))];
        let near: Vec<(i64, i64)> = near_land(&island, &keys).iter().map(|tile| (tile.i, tile.j)).collect();
        let around: Vec<(i64, i64)> = (5163..=5165).flat_map(|i| (3999..=4005).map(move |j| (i, j))).collect();
        assert_eq!(
            near, around,
            "one row and about 7 km of longitude around the island; the open sea beyond is left out"
        );
        assert!(near_land(&[], &keys).is_empty());
    }
}
