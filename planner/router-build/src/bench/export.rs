//! The graph of a region as flat little-endian files, for the cost lab in `tools/route-lab`.
use super::{net::Net, signed};
use crate::junction::{self, Junctions};
use crate::source::Id;
use crate::{base::Topology, Costs, Graph};
use planner_router::model::NO_ELEVATION;
use serde_json::json;
use std::io::{BufWriter, Write};
use std::path::Path;

fn save<T: Copy, const N: usize>(
    dir: &Path,
    name: &str,
    values: impl IntoIterator<Item = T>,
    bytes: impl Fn(T) -> [u8; N],
) -> Result<(), String> {
    let path = dir.join(name);
    let file = std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = BufWriter::with_capacity(1 << 20, file);
    for value in values {
        out.write_all(&bytes(value)).map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())
}

pub fn export(
    dir: &Path,
    graph: &Graph,
    topology: &Topology,
    junctions: &Junctions,
    costs: &Costs,
    step_m: f64,
) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let roads = &graph.roads;
    let all = 0..roads.len();
    let (first, head) = (topology.first.values(), topology.head.values());
    save(dir, "from.u32", all.clone().map(|r| roads.from(r)), u32::to_le_bytes)?;
    save(dir, "to.u32", all.clone().map(|r| roads.to(r)), u32::to_le_bytes)?;
    save(dir, "way.u32", all.clone().map(|r| roads.way_row(r)), u32::to_le_bytes)?;
    save(dir, "reversed.u8", all.clone().map(|r| u8::from(roads.reversed(r))), |v| [v])?;
    save(dir, "length.u32", roads.length_m.values().iter().copied(), u32::to_le_bytes)?;
    save(dir, "class.u8", roads.class.values().iter().copied(), |v| [v])?;
    save(dir, "surface.u8", roads.surface.values().iter().copied(), |v| [v])?;
    save(dir, "access.u8", roads.access.values().iter().copied(), |v| [v])?;
    save(dir, "difficulty.u8", roads.difficulty.values().iter().copied(), |v| [v])?;
    save(dir, "sac.u8", roads.hiking_difficulty.values().iter().copied(), |v| [v])?;
    let mut offset = 0u32;
    let ends = std::iter::once(0).chain(all.clone().map(|r| {
        offset += roads.shape(r).len() as u32;
        offset
    }));
    save(dir, "shape_start.u32", ends, u32::to_le_bytes)?;
    let shape = || all.clone().flat_map(|r| roads.shape(r).iter());
    save(dir, "shape_lat.i32", shape().map(|p| p.lat), i32::to_le_bytes)?;
    save(dir, "shape_lon.i32", shape().map(|p| p.lon), i32::to_le_bytes)?;
    let height = |p: f32| if p == NO_ELEVATION { f32::NAN } else { p };
    save(dir, "shape_ele.f32", shape().map(|p| height(p.elevation)), f32::to_le_bytes)?;
    save(dir, "first.u32", first.iter().copied(), u32::to_le_bytes)?;
    save(dir, "head.u32", head.iter().copied(), u32::to_le_bytes)?;
    let arcs =
        || all.clone().flat_map(|r| head[first[r] as usize..first[r + 1] as usize].iter().map(move |&n| (r as u32, n)));
    save(dir, "arc_cos.f32", arcs().map(|(a, b)| junction::cosine(graph, a, b) as f32), f32::to_le_bytes)?;
    // Bit 0: the road back; bit 1: forbidden to a rider; bit 2: forbidden to a walker.
    let flag = |(a, b): (u32, u32)| {
        u8::from(junction::back(roads, a, b))
            | u8::from(!graph.permits_turn(a, b, false)) << 1
            | u8::from(!graph.permits_turn(a, b, true)) << 2
    };
    save(dir, "arc_flags.u8", arcs().map(flag), |v| [v])?;
    let onward = all.clone().map(|r| junction::onward(graph, topology, r as u32).min(255) as u8);
    save(dir, "onward.u8", onward, |v| [v])?;
    save(dir, "enters_signal.u8", all.clone().map(|r| u8::from(junctions.enters(graph, r as u32))), |v| [v])?;
    let points = graph.points.values();
    save(dir, "node_lat.i32", points.iter().map(|p| p.lat), i32::to_le_bytes)?;
    save(dir, "node_lon.i32", points.iter().map(|p| p.lon), i32::to_le_bytes)?;
    save(dir, "node_id.i64", graph.node_ids.values().iter().copied(), i64::to_le_bytes)?;
    save(dir, "node_access.u8", graph.node_access.values().iter().copied(), |v| [v])?;
    save(dir, "node_risks.u8", graph.node_risks.values().iter().copied(), |v| [v])?;
    let ways = &graph.osm.ways;
    let path = dir.join("ways.jsonl");
    let mut out = BufWriter::new(std::fs::File::create(&path).map_err(|e| e.to_string())?);
    for way in ways.iter() {
        let tags: serde_json::Map<_, _> = way.tags.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
        let f = way.facts;
        let line = json!([way.id, tags, f.routable, f.access, f.doubts, f.ranks, f.left_hand]);
        writeln!(out, "{line}").map_err(|e| e.to_string())?;
    }
    let path = dir.join("relations.jsonl");
    let mut out = BufWriter::new(std::fs::File::create(&path).map_err(|e| e.to_string())?);
    for relation in graph.osm.relations.iter().filter(|relation| relation.tags.get("route").is_some()) {
        let tags: serde_json::Map<_, _> = relation.tags.iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
        let (mut rows, mut parents) = (Vec::new(), Vec::new());
        for (member, role) in relation.members() {
            match member {
                Id::Way(id) => rows.extend(ways.index(id).map(|row| json!([row, role]))),
                Id::Relation(id) => parents.push(id),
                _ => {}
            }
        }
        writeln!(out, "{}", json!([relation.id, tags, rows, parents])).map_err(|e| e.to_string())?;
    }
    for (index, profile) in costs.profiles.iter().enumerate() {
        let net = Net::new(graph, topology, junctions, costs, index);
        let name = profile.name.replace('/', "-");
        save(dir, &format!("total.{name}.u32"), costs.roads[index].totals.values().iter().copied(), u32::to_le_bytes)?;
        save(dir, &format!("turn.{name}.u32"), costs.roads[index].turns.values().iter().copied(), u32::to_le_bytes)?;
        let snap = all.clone().map(|r| u8::from(net.snappable(r as u32)));
        save(dir, &format!("snap.{name}.u8"), snap, |v| [v])?;
        let legs = json!(signed::signed_legs(&net, step_m));
        std::fs::write(dir.join(format!("legs.{name}.json")), legs.to_string()).map_err(|e| e.to_string())?;
    }
    Ok(())
}
