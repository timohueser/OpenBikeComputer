//! How much town lies around a way, from the streets of the graph alone. A route planner is for
//! getting outside: a rider who wants the city puts a point into it.
use crate::{source::Tags, Graph};
use planner_router::{
    geometry::METRES_PER_UDEG,
    model::{Point, Profile},
};
use rayon::prelude::*;
use std::collections::HashMap;

const CELL_M: f64 = 200.0;
/// The neighbourhood of a way is a square of 5 cells: 1 km².
const REACH: i32 = 2;
/// The km of residential street for each km² where a village ends and where a city begins. A
/// village has 3 to 5, a small town 9 to 12 and the centre of a city 17.
const VILLAGE: f64 = 5.0;
const CITY: f64 = 13.0;
/// The steps between them, so that few cost factors differ.
const STEPS: f64 = 8.0;

/// The cell of a point in the row of cells `row`.
fn column(lon: i32, row: i32) -> i32 {
    let lat = (f64::from(row) + 0.5) * CELL_M / METRES_PER_UDEG * 1e-6;
    (f64::from(lon) * lat.to_radians().cos() * METRES_PER_UDEG / CELL_M).floor() as i32
}

fn row(point: Point) -> i32 {
    (f64::from(point.lat) * METRES_PER_UDEG / CELL_M).floor() as i32
}

fn street(tags: &Tags) -> bool {
    matches!(tags.get("highway"), Some("residential" | "living_street" | "pedestrian"))
}

/// From 0 in the country to 1 in a city, for each way of the graph.
pub fn towns(graph: &Graph) -> Vec<f32> {
    let roads = &graph.roads;
    let middle = |road: usize| {
        let shape = roads.shape(road);
        let (a, b) = (shape[(shape.len() - 1) / 2], shape[shape.len() / 2]);
        Point { lat: a.lat.midpoint(b.lat), lon: a.lon.midpoint(b.lon), ..a }
    };
    let mut cells: HashMap<(i32, i32), f64> = HashMap::new();
    for road in 0..roads.len() {
        let way = graph.osm.ways.row(roads.way_row(road) as usize);
        // Each piece once: a piece that is open backward only has no forward road.
        if (!roads.reversed(road) || way.facts.access[0] == 0) && street(&way.tags) {
            let at = middle(road);
            *cells.entry((row(at), column(at.lon, row(at)))).or_default() += f64::from(roads.length_m.values()[road]);
        }
    }
    let around = |road: usize| {
        let at = middle(road);
        let rows = row(at) - REACH..=row(at) + REACH;
        let cells = rows.flat_map(|row| {
            let column = column(at.lon, row);
            (column - REACH..=column + REACH).filter_map({
                let cells = &cells;
                move |column| cells.get(&(row, column))
            })
        });
        let side = f64::from(2 * REACH + 1) * CELL_M;
        // Metres for each m², so 1000 × km for each km².
        cells.sum::<f64>() / (side * side) * 1000.0
    };
    let densities: Vec<f64> = (0..roads.len()).into_par_iter().map(around).collect();
    let mut sums = vec![(0.0, 0.0); graph.osm.ways.len()];
    for (road, density) in densities.into_iter().enumerate() {
        let (sum, length) = &mut sums[roads.way_row(road) as usize];
        let metres = f64::from(roads.length_m.values()[road].max(1));
        *sum += density * metres;
        *length += metres;
    }
    let share = |(sum, length): (f64, f64)| {
        let density = if length > 0.0 { sum / length } else { 0.0 };
        let share = ((density - VILLAGE) / (CITY - VILLAGE)).clamp(0.0, 1.0);
        ((share * STEPS).round() / STEPS) as f32
    };
    sums.into_iter().map(share).collect()
}

/// What a metre in a `town` costs beside a metre outside.
pub fn factor(town: f32, profile: &Profile) -> f64 {
    1.0 + if profile.walking { 0.2 } else { 0.3 } * f64::from(town)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::junction::tests::{graph, Piece};

    #[test]
    fn a_city_costs_more_than_a_village_and_the_country_costs_nothing() {
        // Parallel streets of 890 m, 56, 100 and 500 m apart, around a track; the lane is 11 km away.
        let street: &[(&str, &str)] = &[("highway", "residential")];
        for (apart, expected) in [(500, 1.0), (900, 0.5), (4_500, 0.0)] {
            let mut points = vec![[0, 0], [0, 8000], [100_000, 0], [100_000, 8000]];
            let rows = 9_000 / apart;
            for row in 0..=rows {
                points.extend([[row * apart - 4_500, 0], [row * apart - 4_500, 8000]]);
            }
            let mut pieces: Vec<Piece> =
                vec![(1, &[0, 1], &[("highway", "track")]), (2, &[2, 3], &[("highway", "unclassified")])];
            let ends: Vec<[u32; 2]> = (0..=rows as u32).map(|row| [4 + 2 * row, 5 + 2 * row]).collect();
            pieces.extend(ends.iter().enumerate().map(|(i, ends)| (3 + i as i64, &ends[..], street)));
            let towns = towns(&graph(&points, &pieces));
            assert!((towns[0] - expected).abs() <= 0.25, "{apart}: {}", towns[0]);
            assert_eq!(towns[1], 0.0);
        }
    }
}
