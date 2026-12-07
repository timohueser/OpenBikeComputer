//! `stability bake PBF WEST SOUTH EAST NORTH OUT` writes the package of the OSM file inside the
//! bounds into OUT, without terrain, with the settings of `data/planner.toml`.
//! `stability compare OLD NEW` counts the objects of NEW that OLD holds, by level and part, and the
//! bytes of a patch of each changed part. `stability.sh` runs both on two OSM states.

use planner_router::cells::Directory;
use planner_router_build::base::Topology;
use planner_router_build::cells::{self, Info, Input};
use planner_router_build::{osm, partition, tables};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

/// A value of `[routing]` in `data/planner.toml`, as JSON: a list may span lines.
fn setting(key: &str) -> serde_json::Value {
    let text = include_str!("../../../data/planner.toml");
    let from = text.find(&format!("\n{key} = ")).expect("a routing setting") + key.len() + 4;
    let value = &text[from..];
    let end = if value.starts_with('[') { value.find(']').unwrap() + 1 } else { value.find('\n').unwrap() };
    let lines: Vec<&str> = value[..end].lines().filter(|line| !line.trim_start().starts_with('#')).collect();
    serde_json::from_str(&lines.join("").replace(",]", "]")).expect("a JSON value")
}

/// Reads the junctions and the cells that `bake` wrote into `dir`.
fn previous(dir: &Path) -> Result<partition::Previous, String> {
    let text = std::fs::read_to_string(dir.join("partition.json")).map_err(|e| e.to_string())?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let list =
        |value: &serde_json::Value| value.as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u32).collect();
    Ok(partition::Previous {
        node_ids: value["node_ids"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect(),
        level1: list(&value["level1"]),
        upper: value["upper"].as_array().unwrap().iter().map(list).collect(),
    })
}

fn bake(pbf: &Path, bounds: [f64; 4], out: &Path, keep: Option<&Path>) -> Result<(), String> {
    if let Some(dir) = keep {
        partition::set_previous(previous(dir)?);
    }
    let sizes: Vec<u32> =
        setting("cell_sizes").as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u32).collect();
    let names: Vec<String> =
        setting("profiles").as_array().unwrap().iter().map(|v| v.as_str().unwrap().into()).collect();
    let source = osm::source(&[pbf.to_path_buf()], bounds)?;
    // A stand-in for the terrain: smooth hills with a fine ripple, the same for each bake.
    let mut height = |point: planner_router::model::Point| {
        let (lat, lon) = (f64::from(point.lat) * 1e-6, f64::from(point.lon) * 1e-6);
        let hills = 900.0 + 500.0 * (lat * 40.0).sin() * (lon * 30.0).cos() + 120.0 * (lat * 700.0 + lon * 500.0).sin();
        Ok(Some(hills + 4.0 * (lat * 9000.0).sin() * (lon * 7000.0).cos()))
    };
    let graph = osm::roads(source, &sizes, Some(&mut height))?;
    let topology = Topology::new(&graph.roads, graph.points.len())?;
    let profiles = planner_router_build::profiles(&names.iter().map(String::as_str).collect::<Vec<_>>())?;
    planner_router_build::check(&graph, &profiles)?;
    let costs = planner_router_build::costs(&graph, &topology, &profiles)?;
    let (first, head) = (topology.first.values(), topology.head.values());
    let started = std::time::Instant::now();
    let tables = tables::build(&graph.cells, first, head, &costs.columns(), tables::COLUMNS_FROM)?;
    eprintln!("tables: {:.1} s on {} threads", started.elapsed().as_secs_f64(), rayon::current_num_threads());
    let info = Info { region: "stability".into(), bounds, source_sha256: vec![], attribution: String::new() };
    let download_level = setting("download_level").as_u64().unwrap() as u8;
    let input = Input {
        graph: &graph,
        topology: &topology,
        costs: &costs,
        tables: &tables,
        download_level,
        info,
        level: cells::LEVEL,
    };
    let summary = cells::write(&input, out)?;
    eprintln!("junctions {} roads {} cells {:?}", graph.points.len(), summary.roads, summary.cells);
    let cells = &graph.cells;
    let level1: Vec<u32> = cells.level1.values().iter().map(|first| first[0]).collect();
    let upper: Vec<Vec<u32>> = (2..=cells.levels())
        .map(|level| {
            (0..cells.counts.values()[level - 1] as usize)
                .map(|cell| cells.level1_cells(level, cell).start as u32)
                .collect()
        })
        .collect();
    let record = serde_json::json!({"node_ids": graph.node_ids.values(), "level1": level1, "upper": upper});
    std::fs::write(out.join("partition.json"), record.to_string()).map_err(|e| e.to_string())?;
    Ok(())
}

/// The uncompressed part of the object `part` in the package folder `dir`.
fn part(dir: &Path, part: &planner_router::cells::Part) -> Result<Vec<u8>, String> {
    let name: String = part.object.iter().map(|b| format!("{b:02x}")).collect();
    let object = std::fs::read(dir.join(&name)).map_err(|e| format!("{name}: {e}"))?;
    zstd::bulk::decompress(&object, part.bytes as usize).map_err(|e| e.to_string())
}

/// The bytes of `new` as one zstd frame that reads `old` as its dictionary.
fn patch(old: &[u8], new: &[u8]) -> Result<usize, String> {
    use zstd::zstd_safe::CParameter;
    let mut compressor = zstd::bulk::Compressor::with_dictionary(19, old).map_err(|e| e.to_string())?;
    let window = (usize::BITS - (old.len() + new.len()).leading_zeros()).clamp(20, 30);
    for parameter in [CParameter::WindowLog(window), CParameter::EnableLongDistanceMatching(true)] {
        compressor.set_parameter(parameter).map_err(|e| e.to_string())?;
    }
    Ok(compressor.compress(new).map_err(|e| e.to_string())?.len())
}

/// With `by_box`, a changed part is a patch on the parts of the old cells of its level whose boxes
/// meet its box, the largest overlap last: for a partition that does not keep its cell IDs.
fn compare(old_dir: &Path, new_dir: &Path, by_box: bool) -> Result<(), String> {
    let read = |dir: &Path| std::fs::read(dir.join(cells::DIRECTORY)).map_err(|e| e.to_string());
    let (old, new) = (read(old_dir)?, read(new_dir)?);
    let (old, new) =
        (Directory::new(&old).map_err(|e| e.to_string())?, Directory::new(&new).map_err(|e| e.to_string())?);
    let mut held = HashMap::new();
    let mut boxes = Vec::new();
    for record in 0..old.len() {
        let cell = old.cell(record).map_err(|e| e.to_string())?;
        boxes.push((cell.level, cell.id, cell.bounds));
        for (index, part) in cell.parts.into_iter().enumerate().filter(|(_, part)| part.object_bytes > 0) {
            held.insert((cell.level, cell.id, index), part);
        }
    }
    let objects: HashSet<[u8; 32]> = held.values().map(|part| part.object).collect();
    // (level, part kind) -> [objects, kept objects, bytes, kept bytes, patch bytes of the changed]
    let mut rows: BTreeMap<(u8, &str), [u64; 5]> = BTreeMap::new();
    for record in 0..new.len() {
        let cell = new.cell(record).map_err(|e| e.to_string())?;
        for (index, new_part) in cell.parts.iter().enumerate().filter(|(_, part)| part.object_bytes > 0) {
            let kind = ["topology", "geometry", "costs"][index.min(2)];
            let row = rows.entry((cell.level, kind)).or_default();
            let kept = u64::from(objects.contains(&new_part.object));
            let bytes = u64::from(new_part.object_bytes);
            // A changed part is fetched as a patch on the part of the same cell, or whole.
            let fetched = match held.get(&(cell.level, cell.id, index)) {
                _ if kept == 1 => 0,
                _ if by_box => {
                    let overlap = |b: &[i32; 4]| {
                        let side = |low: usize| {
                            i64::from(b[low + 2].min(cell.bounds[low + 2])) - i64::from(b[low].max(cell.bounds[low]))
                        };
                        side(0).max(0) * side(1).max(0)
                    };
                    let mut near: Vec<_> =
                        boxes.iter().filter(|(level, _, b)| *level == cell.level && overlap(b) > 0).collect();
                    near.sort_by_key(|(_, _, b)| overlap(b));
                    let mut before = Vec::new();
                    for (level, id, _) in near {
                        if let Some(old_part) = held.get(&(*level, *id, index)) {
                            before.extend(part(old_dir, old_part)?);
                        }
                    }
                    patch(&before, &part(new_dir, new_part)?)?.min(bytes as usize) as u64
                }
                Some(old_part) => {
                    patch(&part(old_dir, old_part)?, &part(new_dir, new_part)?)?.min(bytes as usize) as u64
                }
                None => bytes,
            };
            *row = [row[0] + 1, row[1] + kept, row[2] + bytes, row[3] + kept * bytes, row[4] + fetched];
        }
    }
    // The group parts of the download cells in two pieces, at `slots_at`: the columns of the roads
    // with the class table, and the slots with the cost tables. [bytes, patch bytes] of each.
    let mut pieces = [[0u64; 2]; 2];
    for record in 0..new.downloads() {
        let cell = new.cell(record).map_err(|e| e.to_string())?;
        for (index, new_part) in cell.parts.iter().enumerate().skip(2).filter(|(_, part)| part.object_bytes > 0) {
            let Some(old_part) = held.get(&(cell.level, cell.id, index)) else { continue };
            let (before, after) = (part(old_dir, old_part)?, part(new_dir, new_part)?);
            let at = |bytes: &[u8]| u32::from_le_bytes(bytes[20..24].try_into().unwrap()) as usize;
            let (before, after) = (before.split_at(at(&before)), after.split_at(at(&after)));
            for (piece, (old, new)) in [(before.0, after.0), (before.1, after.1)].into_iter().enumerate() {
                pieces[piece][0] += new.len() as u64;
                pieces[piece][1] += if old == new { 0 } else { patch(old, new)? as u64 };
            }
        }
    }
    println!(
        "costs of the download cells: road columns {:?}, cost tables {:?} [bytes, patch bytes]",
        pieces[0], pieces[1]
    );
    let mut total = [0u64; 5];
    println!("level part      objects    kept      bytes  kept bytes  patch bytes");
    for ((level, kind), row) in &rows {
        println!("{level:5} {kind:9} {:7} {:7} {:10} {:11} {:12}", row[0], row[1], row[2], row[3], row[4]);
        total.iter_mut().zip(row).for_each(|(t, r)| *t += r);
    }
    let share = |part: u64| 100.0 * part as f64 / total[2] as f64;
    println!(
        "all: {} of {} objects kept; fetch whole objects {} B ({:.1} %), fetch patches {} B ({:.2} %)",
        total[1],
        total[0],
        total[2] - total[3],
        share(total[2] - total[3]),
        total[4],
        share(total[4])
    );
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["bake", pbf, w, s, e, n, out] => {
            bake(Path::new(pbf), [w, s, e, n].map(|v| v.parse().expect("a bound")), Path::new(out), None)
        }
        ["bake", pbf, w, s, e, n, out, keep] => bake(
            Path::new(pbf),
            [w, s, e, n].map(|v| v.parse().expect("a bound")),
            Path::new(out),
            Some(Path::new(keep)),
        ),
        ["compare", old, new] => compare(Path::new(old), Path::new(new), false),
        ["compare", old, new, "box"] => compare(Path::new(old), Path::new(new), true),
        _ => Err("usage: stability bake PBF W S E N OUT [KEPT] | stability compare OLD NEW [box]".into()),
    };
    if let Err(error) = result {
        eprintln!("{error}");
        std::process::exit(1);
    }
}
