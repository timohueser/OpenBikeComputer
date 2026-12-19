//! The crossings of the road solver: two ways, or a bridge and water, that cross and do not meet. Each one says what
//! became of the rule that keeps the two apart. The solver and the at-grade pass set it where they decide it; the bake
//! measures the room on the curves of the tiles and reports every crossing (`report`).

use serde_json::{json, Map, Value};

use crate::parts::{distance, lat_lon};
use crate::roads::{self, crossing};
use crate::{degrees, metres, Part};

/// A room this much under the one that its rule asks is short.
pub(crate) const SHORT_M: f64 = 0.01;
/// The curves of two ways cross within this far of the crossing of their lines.
const REACH_M: f64 = 20.0;
/// The report names this many places per rule.
const PLACES: usize = 10;

/// What became of the rule of a crossing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// The heights of the solve hold it, or miss it by more than SHORT_M.
    Met,
    Short,
    /// The bridge is a culvert, where the rule costs nothing.
    Culvert,
    /// A segment leaves a bed.
    BedEnd,
    /// The bridge ends within the outer half-width of the way under it.
    Tip,
    /// The bridge lands too near at a height that it cannot move.
    Landed,
    /// A height is unknown.
    Unknown,
    /// Two tunnels with no independent lower line that can dip at the crossing.
    Tunnels,
    /// A way is `indoor`.
    Indoor,
    /// Two bridges of one structure, not on two tagged layers.
    Structure,
    /// Two ways on the ground of one layer that the at-grade pass does not join.
    OneLayer,
    /// The water has no level.
    WaterLevel,
}

impl Rule {
    const ALL: [Rule; 12] = [
        Rule::Met,
        Rule::Short,
        Rule::Culvert,
        Rule::BedEnd,
        Rule::Tip,
        Rule::Landed,
        Rule::Unknown,
        Rule::Tunnels,
        Rule::Indoor,
        Rule::Structure,
        Rule::OneLayer,
        Rule::WaterLevel,
    ];

    /// Its state, and the reason of a rule that does not act.
    fn names(self) -> (&'static str, Option<&'static str>) {
        match self {
            Rule::Met => ("met", None),
            Rule::Short => ("short", None),
            Rule::Culvert => ("inactive", Some("culvert")),
            Rule::BedEnd => ("dropped", Some("bed_end")),
            Rule::Tip => ("dropped", Some("tip")),
            Rule::Landed => ("dropped", Some("landed")),
            Rule::Unknown => ("dropped", Some("unknown")),
            Rule::Tunnels => ("not_made", Some("tunnels")),
            Rule::Indoor => ("not_made", Some("indoor")),
            Rule::Structure => ("not_made", Some("structure")),
            Rule::OneLayer => ("not_made", Some("one_layer")),
            Rule::WaterLevel => ("not_made", Some("water_level")),
        }
    }
}

/// What lies at a crossing: a way of the solve, or one of its rivers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    Way(usize),
    River(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Crossing {
    /// Where the lines of OSM cross, in world coordinates.
    pub place: [f64; 2],
    pub upper: On,
    pub lower: On,
    /// What puts the upper way on top: it is a `bridge`, the lower one is a `tunnel`, its `layer`, its `class`, or
    /// its later place in the input (`order`).
    pub by: &'static str,
    /// The height of the upper way over the lower one that the rule asks, and the deck's part of it.
    pub asked: f64,
    pub deck: f64,
    pub rule: Rule,
    /// That height in the solve, NaN where it is unknown.
    pub solved: f64,
}

/// A way or a river of a crossing as the tiles hold it, `class` the row of the class table.
pub(crate) struct Side<'a> {
    pub osm: i64,
    pub class: &'a str,
    pub grade: f64,
    /// `ground`, `deck`, `tunnel` or `water`.
    pub level: &'static str,
    pub layer: i64,
    /// The depth that its deck draws.
    pub deck: Option<f64>,
    /// None where another way has absorbed it.
    pub line: Option<Part>,
}

/// The metrics of the crossings, and a record per crossing in the order of their ids. For the `ways` and the `water`
/// under them, and per rule with a crossing, the metrics hold the count, how many have less room on the curves of the
/// tiles than asked, and the places that lack the most.
pub(crate) fn report<'a>(crossings: &[Crossing], side: impl Fn(On) -> Side<'a>) -> (Value, Vec<Value>) {
    // No −0.
    let mm = |v: f64| (v * 1000.0).round() / 1000.0 + 0.0;
    let mut records: Vec<((&str, Rule), f64, String, Value)> = Vec::with_capacity(crossings.len());
    for c in crossings {
        let (upper, lower) = (side(c.upper), side(c.lower));
        let (drawn, bound) = room(&upper, &lower, c.place).unwrap_or((f64::NAN, None));
        let [lat, lon] = degrees(c.place);
        // The same for either order of the two, so that it stays when a change turns them round.
        let id = format!("{}-{}@{lat:.7},{lon:.7}", upper.osm.min(lower.osm), upper.osm.max(lower.osm));
        let (state, reason) = c.rule.names();
        let named = |s: &Side| json!({"osm": s.osm, "class": s.class, "level": s.level, "layer": s.layer});
        let short = c.asked - drawn;
        let text = format!("{} {} over {} {short:.2} m", lat_lon(c.place), upper.class, lower.class);
        let mut record = json!({
            "id": id, "lat": lat, "lon": lon, "upper": named(&upper), "lower": named(&lower), "by": c.by,
            "state": state, "reason": reason, "asked_m": mm(c.asked), "solved_m": mm(c.solved), "drawn_m": mm(drawn),
            "deck_asked_m": c.deck, "deck_drawn_m": upper.deck,
        });
        if let Some(limit) = bound {
            record["fixed_end_room_max_m"] = json!(mm(limit));
        }
        let under = if matches!(c.lower, On::River(_)) { "water" } else { "ways" };
        records.push(((under, c.rule), short, text, record));
    }
    records.sort_by(|a, b| a.3["id"].as_str().cmp(&b.3["id"].as_str()));
    let group = |under: &str| {
        let mut metrics = Map::new();
        for rule in Rule::ALL {
            let mut of: Vec<_> = records.iter().filter(|r| r.0 == (under, rule)).collect();
            if of.is_empty() {
                continue;
            }
            let (state, reason) = rule.names();
            let name = reason.unwrap_or(state);
            metrics.insert(name.into(), of.len().into());
            of.retain(|r| r.1 > SHORT_M);
            of.sort_by(|a, b| b.1.total_cmp(&a.1));
            let places: Vec<&str> = of.iter().take(PLACES).map(|r| r.2.as_str()).collect();
            metrics.insert(format!("{name}_low"), of.len().into());
            metrics.insert(format!("{name}_low_places"), places.join("; ").into());
        }
        metrics
    };
    let metrics = json!({"ways": group("ways"), "water": group("water")});
    (metrics, records.into_iter().map(|r| r.3).collect())
}

/// A point of a curve and its height.
type Point = ([f64; 2], f64);

/// The height of the upper curve over the lower one where they cross nearest to `place`, None where they do not cross
/// within REACH_M of it. For two tunnels, also bound the room if only the lower way bends.
fn room(upper: &Side, lower: &Side, place: [f64; 2]) -> Option<(f64, Option<f64>)> {
    let r = REACH_M / metres(place[1]);
    let points = |side: &Side| -> Option<Vec<Point>> {
        let curve = roads::polyline(side.line.as_ref()?);
        Some(curve.points.into_iter().zip(curve.z?).collect())
    };
    let near = |line: &[Point]| {
        line.windows(2)
            .enumerate()
            .filter(|(_, s)| {
                (0..2).all(|k| s[0].0[k].min(s[1].0[k]) <= place[k] + r && s[0].0[k].max(s[1].0[k]) >= place[k] - r)
            })
            .map(|(i, s)| (i, [s[0], s[1]]))
            .collect::<Vec<_>>()
    };
    let line = points(lower)?;
    let (above, below) = (near(&points(upper)?), near(&line));
    let pairs = above.iter().flat_map(|(_, a)| below.iter().map(move |b| (a, b)));
    let crossings = pairs.filter_map(|([a, b], &(i, [c, d]))| {
        let (u, t) = crossing(a.0, b.0, c.0, d.0)?;
        let at = [a.0[0] + u * (b.0[0] - a.0[0]), a.0[1] + u * (b.0[1] - a.0[1])];
        let z = a.1 + u * (b.1 - a.1);
        Some((distance(at, place), z - c.1 - t * (d.1 - c.1), z, i, at))
    });
    let (_, drawn, z, i, at) = crossings.filter(|c| c.0 <= REACH_M).min_by(|x, y| x.0.total_cmp(&y.0))?;
    let bound = if upper.level == "tunnel" && lower.level == "tunnel" && lower.grade.is_finite() {
        // Even a sharp V cannot descend faster from either end. Measure along the curve, including
        // the chords outside the crossing search, and leave the upper line where it is.
        let length = |p: &[Point]| p.windows(2).map(|w| distance(w[0].0, w[1].0)).sum::<f64>();
        let a = length(&line[..=i]) + distance(line[i].0, at);
        let b = length(&line[i + 1..]) + distance(line[i + 1].0, at);
        let (start, end) = (line[0].1, line.last()?.1);
        ((start - end).abs() <= lower.grade * (a + b)).then(|| z - (start - lower.grade * a).max(end - lower.grade * b))
    } else {
        None
    };
    Some((drawn, bound))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tunnel_room_is_bounded_from_both_ends_along_the_lower_curve() {
        let place = [0.53, 0.3218];
        let at = |e: f64, n: f64| [place[0] + e / metres(place[1]), place[1] - n / metres(place[1])];
        let tunnel = |points, z, grade| Side {
            osm: 1,
            class: "road",
            level: "tunnel",
            grade,
            layer: 0,
            deck: None,
            line: Some(Part { points, z: Some(z), ..Part::default() }),
        };
        let upper = tunnel(vec![at(-5., 0.), at(5., 0.)], vec![500., 510.], 0.2);
        // The first end is 60 m away around a bend. The other end is 40 m away.
        let limit = |end, grade| {
            let lower = tunnel(vec![at(-30., 30.), at(0., 30.), at(0., -40.)], vec![502., 500., end], grade);
            room(&upper, &lower, place).unwrap().1
        };
        assert!((limit(499., 0.1).unwrap() - 9.).abs() < 0.001);
        assert!((limit(502., 0.1).unwrap() - 7.).abs() < 0.001);
        assert_eq!(limit(520., 0.1), None);
        assert_eq!(limit(502., f64::INFINITY), None);
    }

    #[test]
    fn a_crossing_has_one_id_whichever_way_is_on_top_and_is_low_by_the_room_of_the_curves() {
        let place = [0.53, 0.3218];
        let at = |east: f64, north: f64| [place[0] + east / metres(place[1]), place[1] - north / metres(place[1])];
        // The second line crosses 2 m east of the place, where the first one has climbed to 504.2 m.
        let lines = [(at(-40.0, 0.0), at(40.0, 0.0), [500.0, 508.0]), (at(2.0, -40.0), at(2.0, 40.0), [500.0, 500.0])];
        let side = |on: On| {
            let On::Way(n) = on else { unreachable!() };
            let (a, b, z) = lines[n];
            let line = Some(Part { points: vec![a, b], z: Some(z.to_vec()), ..Part::default() });
            Side { osm: 7 - n as i64, class: "road", level: "ground", grade: 0.1, layer: 0, deck: None, line }
        };
        let crossing = |upper: usize, rule: Rule| Crossing {
            place,
            upper: On::Way(upper),
            lower: On::Way(1 - upper),
            by: "order",
            asked: 5.5,
            deck: 1.0,
            rule,
            solved: f64::NAN,
        };
        let (metrics, records) = report(&[crossing(0, Rule::Met), crossing(1, Rule::Tip)], side);
        assert_eq!(records[0]["id"], records[1]["id"]);
        let drawn: Vec<f64> = records.iter().map(|r| r["drawn_m"].as_f64().unwrap()).collect();
        assert_eq!(drawn, [4.2, -4.2]);
        assert!(records[0]["solved_m"].is_null());
        assert!(records[0].get("fixed_end_room_max_m").is_none());
        let ways = &metrics["ways"];
        assert_eq!((&ways["met_low"], &ways["tip_low"]), (&json!(1), &json!(1)));
        assert!(ways["tip_low_places"].as_str().unwrap().ends_with("road over road 9.70 m"));
    }
}
