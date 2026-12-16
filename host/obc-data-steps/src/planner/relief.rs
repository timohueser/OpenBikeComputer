use obc_data::engine::{Client, Input, Layer, Step};
use planner_router_build::grid::cells_in;
use serde_json::json;

use super::{layer_files, whole, WEB_PLANNER};
use crate::python;

static RELIEF: Layer = Layer { revision: 2, ..whole("planner/relief", 1, &[&WEB_PLANNER]) };

/// Only the detail squares touching the region produce tiles. The terrain margin supplies their halo.
pub(super) fn append(steps: &mut Vec<Step>, bounds: [f64; 4], areas: &[[f64; 4]]) {
    let terrain = steps.iter().find(|step| step.name == "planner/terrain").unwrap();
    let mut blocks = Vec::new();
    let mut block = |id: &str, inputs: Vec<Input>, local: &[[f64; 4]]| {
        blocks.push(Step {
            client: Client::None,
            ..python(
                &RELIEF,
                &format!("planner/relief/packs/{id}"),
                inputs,
                json!({"square": id, "areas": local, "packing": super::grids::PACKING}),
                ("tools.planner_relief", Some("planner-relief")),
                &["shade", "contours"],
            )
        });
    };
    if let Some(parts) = terrain.options["parts"].as_object() {
        for (cell, b) in cells_in(bounds, areas, 7) {
            let id = cell.strip_prefix("7-").unwrap();
            let (x, y) = id.split_once('-').unwrap();
            let (x, y) = (x.parse::<i32>().unwrap(), y.parse::<i32>().unwrap());
            let mut inputs = Vec::new();
            for row in y - 1..=y + 1 {
                for col in x - 1..=x + 1 {
                    let key = format!("{col}-{row}");
                    if parts.contains_key(&key) {
                        inputs.push(layer_files(&format!("planner/terrain/detail/{key}"), &["terrain.mbtiles"]));
                    }
                }
            }
            let local: Vec<_> =
                areas.iter().filter(|a| a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1]).copied().collect();
            block(id, inputs, &local);
        }
    } else {
        block("whole", vec![layer_files(&terrain.name, &["terrain.mbtiles"])], areas);
    }
    let joins = ["shade", "contours"].map(|kind| {
        let inputs = blocks
            .iter()
            .map(|step| layer_files(&step.name, &[&format!("{kind}/")]))
            .chain([layer_files("planner/terrain/grid", &["index.json"])])
            .collect();
        python(
            &RELIEF,
            &format!("planner/relief/{kind}/grid"),
            inputs,
            json!({"kind":kind, "bounds":bounds, "packing": super::grids::PACKING}),
            ("tools.planner_grid_maps", Some("planner-maps")),
            &["objects", "index.json"],
        )
    });
    steps.extend(blocks);
    steps.extend(joins);
}
