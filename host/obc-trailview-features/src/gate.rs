//! The census gate of a bake: the heights of the ways on the ground and of the rivers and streams
//! against the terrain that the bake reads, which TrailView draws.

use std::collections::HashSet;

use serde_json::{json, Value};

use crate::geometry::abreast;
use crate::{Part, Terrain};

/// Chosen by the owner: a way or water this far off the terrain shows as a wall or a gorge that is
/// not there.
pub const GATE_M: f64 = 10.0;
/// The census counts the offsets in bins of BIN_M up to BINS × BIN_M; the last bin holds all past it.
const BIN_M: f64 = 0.05;
const BINS: usize = 2000;
/// The places that the census names: the worst of each side, one per square of about 100 m.
const WORST: usize = 10;
const PLACE_DEG: f64 = 0.001;

/// The offsets of a set of vertices from the terrain, height less terrain.
pub struct Census {
    vertices: u64,
    bins: Vec<u64>,
    over: u64,
    under: u64,
    /// The positions of the vertices more than GATE_M off the terrain under their centre line, which the gate
    /// does not count (a vertex that several ways share is one), and the largest such distance.
    off_centre: HashSet<[u64; 2]>,
    off_centre_max_m: f64,
    /// (offset, latitude and longitude, kind), the largest above and below.
    highest: Vec<(f64, [f64; 2], String)>,
    lowest: Vec<(f64, [f64; 2], String)>,
}

impl Default for Census {
    fn default() -> Self {
        Census {
            vertices: 0,
            bins: vec![0; BINS + 1],
            over: 0,
            under: 0,
            off_centre: HashSet::new(),
            off_centre_max_m: 0.0,
            highest: Vec::new(),
            lowest: Vec::new(),
        }
    }
}

impl Census {
    /// Counts the vertices of `parts` with a height, a known terrain and a `top`. The offset of a vertex is how far
    /// it lies past the terrain across its way, at it and at ± `half` square to the way, and up to its top: the band
    /// of the road solver. The way runs along the tangent of its alignment, as the tiles draw it, else along the
    /// chord of its neighbours: at the end of a tight bend the last chord can turn tens of degrees off the road.
    pub fn add(
        &mut self,
        kind: &str,
        parts: &[Part],
        half: f64,
        terrain: &dyn Terrain,
        top: &dyn Fn([f64; 2]) -> Option<f64>,
    ) {
        for part in parts {
            let Some(z) = &part.z else { continue };
            let p = &part.points;
            let line = |j: usize| match part.plan.as_ref().and_then(|plan| plan.get(j)) {
                Some(plan) => [[0.0; 2], [plan.tangent.cos(), plan.tangent.sin()]],
                None => [p[j.saturating_sub(1)], p[(j + 1).min(p.len() - 1)]],
            };
            let edges: Vec<[f64; 2]> =
                (0..p.len()).filter(|_| half > 0.0).flat_map(|j| abreast(p[j], line(j), half)).collect();
            let sides = terrain.heights(&edges);
            for (j, ((&point, &z), ground)) in p.iter().zip(z).zip(terrain.heights(p)).enumerate() {
                let Some(top) = top(point).filter(|_| (z - ground).is_finite()) else { continue };
                let [low, high] = sides
                    .get(2 * j..2 * j + 2)
                    .unwrap_or_default()
                    .iter()
                    .filter(|h| h.is_finite())
                    .fold([ground, ground.max(top)], |[low, high], &h| [low.min(h), high.max(h)]);
                let dz = z - z.clamp(low, high);
                self.vertices += 1;
                self.bins[((dz.abs() / BIN_M) as usize).min(BINS)] += 1;
                self.over += u64::from(dz > GATE_M);
                self.under += u64::from(dz < -GATE_M);
                if (z - ground).abs() > GATE_M {
                    self.off_centre.insert(point.map(f64::to_bits));
                }
                self.off_centre_max_m = self.off_centre_max_m.max((z - ground).abs());
                let at = crate::degrees(point);
                keep(&mut self.highest, (dz, at, kind), |a, b| a > b);
                keep(&mut self.lowest, (dz, at, kind), |a, b| a < b);
            }
        }
    }

    pub fn over(&self) -> u64 {
        self.over
    }

    pub fn under(&self) -> u64 {
        self.under
    }

    /// The positions more than GATE_M off the terrain under their centre line, and the largest distance.
    pub fn off_centre(&self) -> (usize, f64) {
        (self.off_centre.len(), self.off_centre_max_m)
    }

    /// The worst places past the gate above (`high`) or below the terrain, as text.
    pub fn places(&self, high: bool) -> String {
        let list = if high { &self.highest } else { &self.lowest };
        let past = list.iter().filter(|(dz, _, _)| if high { *dz > GATE_M } else { *dz < -GATE_M });
        past.map(|(dz, [lat, lon], kind)| format!("{lat:.5},{lon:.5} {kind} {dz:+.1} m")).collect::<Vec<_>>().join("; ")
    }

    pub fn metrics(&self) -> Value {
        let share = |past: u64| past as f64 / self.vertices.max(1) as f64;
        let percentile = |p: f64| {
            let wanted = (p / 100.0 * self.vertices as f64).ceil() as u64;
            let mut seen = 0;
            let bin = self.bins.iter().position(|&n| {
                seen += n;
                seen >= wanted.max(1)
            });
            (bin.unwrap_or(BINS) as f64 + 1.0) * BIN_M
        };
        let over_5 = self.bins[(5.0 / BIN_M) as usize..].iter().sum::<u64>();
        json!({"vertices": self.vertices, "over_m": self.over, "under_m": self.under,
               "p50_m": percentile(50.0), "p90_m": percentile(90.0), "p99_m": percentile(99.0),
               "share_past_5m": (share(over_5) * 1e5).round() / 1e5,
               "off_centre_past_gate": self.off_centre.len(), "off_centre_max_m": (self.off_centre_max_m * 10.0).round() / 10.0,
               "highest": self.places(true), "lowest": self.places(false)})
    }
}

/// Keeps the WORST entries of `list` that come first by `before`, one per place of about PLACE_DEG.
fn keep(list: &mut Vec<(f64, [f64; 2], String)>, (dz, at, kind): (f64, [f64; 2], &str), before: fn(f64, f64) -> bool) {
    let same = |p: [f64; 2]| (p[0] - at[0]).abs() < PLACE_DEG && (p[1] - at[1]).abs() < PLACE_DEG;
    if let Some(k) = list.iter().position(|e| same(e.1)) {
        if !before(dz, list[k].0) {
            return;
        }
        list.remove(k);
    }
    if list.len() == WORST && !before(dz, list[WORST - 1].0) {
        return;
    }
    let at_index = list.iter().position(|e| before(dz, e.0)).unwrap_or(list.len());
    list.insert(at_index, (dz, at, kind.to_string()));
    list.truncate(WORST);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_census_counts_the_vertices_past_the_gate_on_each_side_and_names_the_worst() {
        let flat = |_: f64, _: f64| 500.0;
        let line = |z: Vec<f64>| Part {
            outer: false,
            points: (0..z.len()).map(|i| [0.53 + i as f64 * 1e-5, 0.36]).collect(),
            z: Some(z),
            plan: None,
        };
        let mut census = Census::default();
        let road = || line(vec![500.5, 512.0, 499.0, f64::NAN, 470.0, 520.0]);
        let top = |rim: f64| move |p: [f64; 2]| (p[0] < 0.530045).then_some(rim);
        census.add("road", &[road()], 0.0, &flat, &top(f64::NEG_INFINITY));
        assert_eq!((census.vertices, census.over(), census.under()), (4, 1, 1));
        assert!(census.places(true).ends_with("road +12.0 m"), "{}", census.places(true));
        assert!(census.places(false).ends_with("road -30.0 m"), "{}", census.places(false));
        assert_eq!(census.metrics()["p50_m"], 1.05);
        // Over a pit, the band reaches up to the rim of the pit.
        let mut pit = Census::default();
        pit.add("road", &[road()], 0.0, &flat, &top(503.0));
        assert_eq!((pit.over(), pit.under()), (0, 1));
    }

    #[test]
    fn the_census_measures_across_the_tangent_of_the_alignment() {
        // On terrain that rises 1:1 to the east, a road ends heading east after a last chord that runs north. Across
        // the chord, the low side lies its half-width down the slope; across the road, it is the terrain at the end.
        let east = |x: f64, y: f64| 500.0 + (x - 0.53) * crate::metres(y);
        let end = |plan: Option<Vec<crate::Plan>>| Part {
            outer: false,
            points: vec![[0.53, 0.36 + 1e-6], [0.53, 0.36]],
            z: Some(vec![500.0, 489.5]),
            plan,
        };
        let under = |part: Part| {
            let mut census = Census::default();
            census.add("road", &[part], 3.0, &east, &|_| Some(f64::NEG_INFINITY));
            census.under()
        };
        assert_eq!(under(end(None)), 0);
        assert_eq!(under(end(Some(vec![crate::Plan::default(); 2]))), 1);
    }
}
