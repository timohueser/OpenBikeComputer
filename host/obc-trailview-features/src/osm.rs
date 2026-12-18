//! The OSM objects of the step: Osmium cuts the input to the region and to what the kind table can
//! select, assembles the areas and exports the objects; this module reads them.

use obc_formats::geo::M_PER_DEG;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::kinds::{kind_of, selected_by, Entry, Values};
use crate::tiles::{Geometry, Tiles, MAX_ZOOM};
use crate::{world, Part, Tags};

/// A lift can span the tiles of the region with no vertex in them: the near area of the input reaches
/// this far past the tiles, more than the longest aerial lift.
pub const LIFT_REACH_M: f64 = 20000.0;
/// Up to this size, the input is renumbered before the cut. Osmium's extract keeps bit sets up to the
/// largest ID of the file, 3.97 GiB on the Swiss OSM and as much on any file with the IDs of OSM.
/// `osmium renumber` keeps 8 bytes per object in vectors that double, 16 bytes per object while one
/// doubles. The limit assumes at most 0.22 objects per byte of input: then the vectors stay under 4 GiB.
/// Two samples, with Osmium's buffers: the Swiss OSM (549 MB, 0.12 objects per byte) and the Irish OSM
/// (417 MB, 0.15 objects per byte) took 11.8 bytes per object. A denser input can take more.
const RENUMBER_MAX_BYTES: u64 = 1_200_000_000;
/// The landuse areas whose value a building in them keeps as its tag `landuse`. They are not features.
pub const LANDUSE: [&str; 2] = ["farmyard", "industrial"];
/// The Osmium program: `OBC_OSMIUM`, else `osmium` on the path; and its version.
pub fn probe() -> Result<(PathBuf, String), String> {
    let binary = PathBuf::from(std::env::var_os("OBC_OSMIUM").unwrap_or_else(|| "osmium".into()));
    let out = Command::new(&binary)
        .arg("--version")
        .output()
        .map_err(|e| format!("Prepare Osmium, or set OBC_OSMIUM to its executable: {e}"))?;
    if !out.status.success() {
        return Err(format!("{} --version failed", binary.display()));
    }
    Ok((binary, String::from_utf8_lossy(&out.stdout).trim().to_string()))
}

/// Osmium for a test, or None where the machine has none. CI has it, so there its absence fails.
#[cfg(test)]
pub(crate) fn test_osmium() -> Option<PathBuf> {
    match probe() {
        Ok((binary, _)) => Some(binary),
        Err(error) if std::env::var_os("CI").is_some() => panic!("{error}"),
        Err(_) => {
            eprintln!("Osmium is unavailable: the test does not run");
            None
        }
    }
}

fn run(binary: &Path, args: &[&dyn AsRef<std::ffi::OsStr>]) -> Result<(), String> {
    let out = Command::new(binary).args(args.iter().map(|a| a.as_ref())).output().map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("Prepared Osmium failed: {}", String::from_utf8_lossy(&out.stderr)));
    }
    Ok(())
}

/// The box (west, south, east, north) of the tiles of the region at `zoom`, one more tile around them
/// and `reach_m` more.
pub fn reach(tiles: &Tiles, zoom: u8, reach_m: f64) -> [f64; 4] {
    let [c0, r0, c1, r1] = tiles.span(zoom);
    let n = (1u64 << zoom) as f64;
    let lon = |x: i64| x as f64 / n * 360.0 - 180.0;
    let lat = |y: i64| (std::f64::consts::PI * (1.0 - 2.0 * y as f64 / n)).sinh().atan().to_degrees();
    let (west, north, east, south) = (lon(c0 - 1), lat(r0 - 1), lon(c1 + 2), lat(r1 + 2));
    let dlat = reach_m / M_PER_DEG;
    let dlon = dlat / (south.abs().max(north.abs()) + dlat).min(85.0).to_radians().cos();
    [(west - dlon).max(-180.0), (south - dlat).max(-85.0), (east + dlon).min(180.0), (north + dlat).min(85.0)]
}

/// The OSM of `pbf` that the bake can read, in the order of `pbf`: each object that an active kind can
/// select within one zoom-13 tile and LIFT_REACH_M of the region, and each that a kind below zoom 13
/// can select within one tile of its zoom. With `ids` the objects keep the IDs of `pbf`.
pub fn selected(
    entries: &[Entry],
    pbf: &Path,
    binary: &Path,
    tiles: &Tiles,
    work: &Path,
    ids: bool,
) -> Result<PathBuf, String> {
    let active: Vec<&Entry> = entries.iter().filter(|e| e.active).collect();
    let low: Vec<&Entry> = active.iter().copied().filter(|e| e.min_zoom < MAX_ZOOM).collect();
    // A filter that keeps each object that a selector of the entries matches: by its first key.
    let expressions = |entries: &[&Entry]| -> Vec<String> {
        let firsts = entries.iter().flat_map(|e| &e.selectors).map(|s| &s[0]);
        let set: std::collections::BTreeSet<String> = firsts
            .map(|(key, values)| match values {
                Values::Any => format!("nwr/{key}"),
                Values::List(list) => format!("nwr/{key}={}", list.join(",")),
            })
            .collect();
        set.into_iter().collect()
    };
    let area = |zoom: u8, reach_m: f64| reach(tiles, zoom, reach_m).map(|v| format!("{v:.7}")).join(",");
    // Renumbered from 1 in the order of the file, the IDs of the cut take MBs in the bit sets of the extract
    // and of the filter. The tiles hold no IDs, so they stay the same.
    let size = std::fs::metadata(pbf).map_err(|e| format!("{}: {e}", pbf.display()))?.len();
    let numbered = (!ids && size <= RENUMBER_MAX_BYTES).then(|| work.join("numbered.osm.pbf"));
    if let Some(numbered) = &numbered {
        run(binary, &[&"renumber", &pbf, &"-o", numbered])?;
    }
    let input = numbered.as_deref().unwrap_or(pbf);
    // The cut comes first: the filter keeps the nodes of each way that it keeps, so alone it leaves most
    // of a file.
    let cut = |name: &str, bounds: String, entries: &[&Entry], more: &[String]| -> Result<PathBuf, String> {
        let (area_pbf, kept) = (work.join(format!("{name}-area.osm.pbf")), work.join(format!("{name}.osm.pbf")));
        run(binary, &[&"extract", &"-b", &bounds, &"-s", &"smart", &input, &"-o", &area_pbf])?;
        let mut args: Vec<&dyn AsRef<std::ffi::OsStr>> = vec![&"tags-filter", &area_pbf];
        let filters: Vec<String> = expressions(entries).into_iter().chain(more.iter().cloned()).collect();
        args.extend(filters.iter().map(|f| f as &dyn AsRef<std::ffi::OsStr>));
        args.extend([&"-o" as &dyn AsRef<std::ffi::OsStr>, &kept]);
        run(binary, &args)?;
        std::fs::remove_file(&area_pbf).map_err(|e| e.to_string())?;
        Ok(kept)
    };
    // A building of the region keeps the landuse of the area that holds it.
    let more = [format!("nwr/landuse={}", LANDUSE.join(","))];
    let mut paths = vec![cut("near", area(MAX_ZOOM, LIFT_REACH_M), &active, &more)?];
    if let Some(zoom) = low.iter().map(|e| e.min_zoom).min() {
        paths.push(cut("wide", area(zoom, 0.0), &low, &[])?);
    }
    let out = work.join("osm.pbf");
    let mut args: Vec<&dyn AsRef<std::ffi::OsStr>> = vec![&"merge"];
    args.extend(paths.iter().map(|p| p as &dyn AsRef<std::ffi::OsStr>));
    args.extend([&"-o" as &dyn AsRef<std::ffi::OsStr>, &out]);
    run(binary, &args)?;
    for path in paths.iter().chain(&numbered) {
        std::fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// What an exported object becomes: a feature of an entry, or a landuse area that a building takes
/// its `landuse` from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Selected {
    Entry(usize),
    Landuse,
}

/// An exported object: what it becomes, the tags that it keeps, its parts, and its ID in the cut. A ring does not
/// repeat its first point, and each outer ring precedes its holes.
pub type Object = (Selected, Tags, Vec<Part>, i64);

/// The geometry types of an export of Osmium: of the points and the lines, and of the areas.
pub const ALL: [&str; 2] = ["point,linestring", AREAS];
pub const AREAS: &str = "polygon";

/// Each object of an active kind and of the geometry `types` to `each`, in the order of `types`, each in
/// the order of the file. Osmium writes a point or a line as it reads it but buffers the areas, so one
/// export of both would put an area among the lines where its buffer ran full.
pub fn objects(
    entries: &[Entry],
    pbf: &Path,
    binary: &Path,
    types: &[&str],
    mut each: impl FnMut(Object),
) -> Result<(), String> {
    for &types in types {
        let mut child = Command::new(binary)
            .arg("export")
            .arg(pbf)
            .args([
                "-f",
                "geojsonseq",
                "-u",
                "type_id",
                "--geometry-types",
                types,
                "-x",
                "print_record_separator=false",
                "-o",
                "-",
            ])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let read = BufReader::new(child.stdout.take().unwrap()).lines().try_for_each(|line| {
            let line = line.map_err(|e| e.to_string())?;
            let feature: Value = serde_json::from_str(&line).map_err(|e| format!("the export of Osmium: {e}"))?;
            if let Some(found) = object(entries, &feature) {
                each(found);
            }
            Ok::<_, String>(())
        });
        if let Err(error) = read {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        if !child.wait().map_err(|e| e.to_string())?.success() {
            return Err("Prepared Osmium export failed".into());
        }
    }
    Ok(())
}

fn object(entries: &[Entry], feature: &Value) -> Option<Object> {
    let geometry = &feature["geometry"];
    let tags: Tags = feature["properties"]
        .as_object()?
        .iter()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
        .collect();
    let kind = match geometry["type"].as_str()? {
        "Point" => Geometry::Point,
        "LineString" => Geometry::Line,
        "MultiPolygon" => Geometry::Area,
        _ => return None,
    };
    let found = kind_of(entries, kind, &tags).map(|i| (Selected::Entry(i), &entries[i]));
    let (selected, keep): (Selected, Vec<String>) = match found {
        Some((_, entry)) if !entry.active => return None,
        Some((selected, entry)) => (selected, entry.keep.clone()),
        None if kind == Geometry::Area && tags.get("landuse").is_some_and(|l| LANDUSE.contains(&l.as_str())) => {
            (Selected::Landuse, vec!["landuse".to_string()])
        }
        None => return None,
    };
    let point = |v: &Value| -> Option<[f64; 2]> { Some(world(v[0].as_f64()?, v[1].as_f64()?)) };
    let coordinates = &geometry["coordinates"];
    let parts = match kind {
        Geometry::Point => vec![Part { outer: false, points: vec![point(coordinates)?], z: None, plan: None }],
        Geometry::Line => {
            let line = coordinates.as_array()?;
            // Osmium gives a closed way as a line and as an area. When one tag selects it for both, as
            // `waterway=dam` does, it is an area.
            if line.first() == line.last() && tags.get("area").is_none_or(|a| a != "no") {
                if let (Some(area), Selected::Entry(e)) = (kind_of(entries, Geometry::Area, &tags), selected) {
                    if !selected_by(&entries[e], &tags).is_disjoint(&selected_by(&entries[area], &tags)) {
                        return None;
                    }
                }
            }
            vec![Part { outer: false, points: line.iter().map(point).collect::<Option<_>>()?, z: None, plan: None }]
        }
        Geometry::Area => {
            let mut parts = Vec::new();
            for polygon in coordinates.as_array()? {
                for (index, ring) in polygon.as_array()?.iter().enumerate() {
                    let ring = ring.as_array()?;
                    let points = ring[..ring.len().saturating_sub(1)].iter().map(point).collect::<Option<_>>()?;
                    parts.push(Part { outer: index == 0, points, z: None, plan: None });
                }
            }
            parts
        }
    };
    let kept: Tags = keep.iter().filter_map(|k| Some((k.clone(), tags.get(k)?.clone()))).collect();
    // An ID is the letter of its type and the number.
    let id = feature["id"].as_str().and_then(|id| id.get(1..)?.parse().ok()).unwrap_or(0);
    Some((selected, kept, parts, id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tiles::EXTENT;

    /// Longitude and latitude of the point (u, v) in tile units of the zoom-13 tile (column, row).
    fn location(column: u32, row: u32, u: f64, v: f64) -> (f64, f64) {
        let n = (1u64 << MAX_ZOOM) as f64;
        let (x, y) = ((column as f64 + u / EXTENT as f64) / n, (row as f64 + v / EXTENT as f64) / n);
        (x * 360.0 - 180.0, (std::f64::consts::PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees())
    }

    #[test]
    fn the_table_keeps_what_the_road_furniture_needs() {
        let table = serde_json::from_str(include_str!("../../../data/trailview/kinds.json")).unwrap();
        let entries = crate::kinds::validate(&table).unwrap();
        let of = |geometry: Value, properties: Value| {
            let (selected, kept, ..) =
                object(&entries, &serde_json::json!({"geometry": geometry, "properties": properties})).unwrap();
            let Selected::Entry(entry) = selected else { panic!("no entry takes {kept:?}") };
            (entries[entry].kind.clone(), kept)
        };
        let line = || serde_json::json!({"type": "LineString", "coordinates": [[8.0, 46.0], [8.1, 46.1]]});
        let kept = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Tags>();
        let rail = of(line(), serde_json::json!({"barrier": "guard_rail"}));
        assert_eq!(rail, ("guard-rail".to_string(), Tags::new()));
        let wall = of(line(), serde_json::json!({"barrier": "retaining_wall", "height": "2", "material": "stone"}));
        assert_eq!(wall, ("retaining-wall".to_string(), kept(&[("height", "2")])));
        let ring = of(line(), serde_json::json!({"highway": "tertiary", "junction": "roundabout"}));
        assert_eq!(ring, ("road".to_string(), kept(&[("highway", "tertiary"), ("junction", "roundabout")])));
        let walk = serde_json::json!({"highway": "footway", "footway": "crossing", "crossing": "marked"});
        let expected = kept(&[("highway", "footway"), ("footway", "crossing"), ("crossing", "marked")]);
        assert_eq!(of(line(), walk), ("path".to_string(), expected));
        let deck = serde_json::json!({"highway": "footway", "material": "wood", "bridge:material": "wood"});
        let expected = kept(&[("highway", "footway"), ("material", "wood"), ("bridge:material", "wood")]);
        assert_eq!(of(line(), deck), ("path".to_string(), expected));
        let point = serde_json::json!({"type": "Point", "coordinates": [8.0, 46.0]});
        let zebra =
            serde_json::json!({"highway": "crossing", "crossing": "uncontrolled", "crossing:markings": "zebra"});
        let expected = kept(&[("crossing", "uncontrolled"), ("crossing:markings", "zebra")]);
        assert_eq!(of(point, zebra), ("crossing".to_string(), expected));
    }

    #[test]
    fn the_input_holds_what_the_region_can_place_and_nothing_past_it() {
        let Some(binary) = test_osmium() else { return };
        let (column, row) = (4286, 2889);
        let (west, north) = location(column, row, 0.0, 0.0);
        let (east, south) = location(column, row, 2.0 * EXTENT as f64, EXTENT as f64);
        let (lon, lat) = location(column, row, 1000.0, 1000.0);
        // Way 1 is a building near the region, and way 2 one past the near area, which only zoom 13
        // places. Way 3 is a lake there, within one tile of zoom 8, which zoom 8 places; way 4 a lake past
        // that. Way 5 near the region is of no kind.
        let ways = [
            (1, lon, ("building", "yes")),
            (2, lon + 0.6, ("building", "yes")),
            (3, lon + 0.6, ("natural", "water")),
            (4, lon + 4.0, ("natural", "water")),
            (5, lon + 0.002, ("amenity", "parking")),
        ];
        let (mut nodes, mut points, mut lines) = (0, String::new(), String::new());
        for (way, x, (key, value)) in ways {
            let mut refs = String::new();
            for (dx, dy) in [(0.0, 0.0), (0.001, 0.0), (0.001, 0.001), (0.0, 0.001)] {
                nodes += 1;
                refs += &format!("<nd ref=\"{nodes}\"/>");
                points +=
                    &format!("<node id=\"{nodes}\" version=\"1\" lat=\"{:.7}\" lon=\"{:.7}\"/>", lat + dy, x + dx);
            }
            let first = nodes - 3;
            lines += &format!(
                "<way id=\"{}\" version=\"1\">{refs}<nd ref=\"{first}\"/><tag k=\"{key}\" v=\"{value}\"/></way>",
                100 + way
            );
        }
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        std::fs::write(root.join("region.osm"), format!("<osm version=\"0.6\">{points}{lines}</osm>")).unwrap();
        run(&binary, &[&"cat", &root.join("region.osm"), &"-o", &root.join("region.osm.pbf")]).unwrap();
        let table = serde_json::from_str(include_str!("../../../data/trailview/kinds.json")).unwrap();
        let entries = crate::kinds::validate(&table).unwrap();
        let tiles = Tiles::new([west, south, east, north]);
        let chosen = selected(&entries, &root.join("region.osm.pbf"), &binary, &tiles, root, false).unwrap();
        let out = Command::new(&binary).args(["cat", "-f", "opl"]).arg(&chosen).output().unwrap();
        let kept: Vec<u64> = String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .filter_map(|line| line.strip_prefix('w')?.split(' ').next()?.parse().ok())
            .collect();
        // The cut numbers the objects from 1 in the order of the file: ways 101 and 103 are ways 1 and 3.
        assert_eq!(kept, [1, 3]);
    }
}
