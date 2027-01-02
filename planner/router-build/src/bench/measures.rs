//! The numbers of one route of the route bench.
use super::net::Net;
use crate::junction;
use crate::traffic::{self, Protection};
use planner_router::model::BIKE;

const TURN_DEGREES: f64 = 45.0;
/// A route that is on the same name, ref or route relation again within this length left it and
/// joined it again.
const REJOIN_M: f64 = 2_000.0;
/// A shorter piece of exposed road crosses it or joins two ways, and does not follow it.
const CROSSING_M: f64 = 100.0;
/// A shorter break, such as a village or a piece of cycle lane, does not end an exposed
/// stretch.
const BREAK_M: f64 = 500.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measures {
    pub length_m: f64,
    pub ascent_m: f64,
    pub turns: u32,
    /// Leave-and-rejoin events.
    pub events: u32,
    /// The signalled junctions that the route enters inside, not at its two ends
    /// (`Junctions::enters`).
    pub signalled: u32,
    /// On a main road with a limit over `traffic::SLOW_KMH` or no tagged limit, and no cycle track.
    pub fast_main_m: f64,
    /// On a main road with a tagged limit up to `traffic::SLOW_KMH`.
    pub slow_main_m: f64,
    /// Riding on an exposed main road (`traffic::exposed`).
    pub exposed_m: f64,
    /// The exposed metres of the longest stretch of one route.
    pub longest_exposed_m: f64,
    /// On a signed route of the activity of the profile.
    pub signed_m: f64,
    /// By `Surface`, from `Unknown`.
    pub surface_m: [f64; 6],
}

impl Measures {
    pub fn add(&mut self, other: &Measures) {
        self.length_m += other.length_m;
        self.ascent_m += other.ascent_m;
        self.turns += other.turns;
        self.events += other.events;
        self.signalled += other.signalled;
        self.fast_main_m += other.fast_main_m;
        self.slow_main_m += other.slow_main_m;
        self.exposed_m += other.exposed_m;
        self.longest_exposed_m = self.longest_exposed_m.max(other.longest_exposed_m);
        self.signed_m += other.signed_m;
        for (sum, metres) in self.surface_m.iter_mut().zip(other.surface_m) {
            *sum += metres;
        }
    }

    /// The measures against the length: a count for each km or 100 km, a length as a percentage.
    pub fn rates(&self) -> Vec<(&'static str, f64)> {
        let km = self.length_m / 1000.0;
        let percent = |metres: f64| metres / km / 10.0;
        let surfaces = ["unknown surface %", "paved %", "compacted %", "gravel %", "dirt %", "rough %"];
        let mut rates = vec![
            ("turns per km", f64::from(self.turns) / km),
            ("leave-and-rejoin events per 100 km", 100.0 * f64::from(self.events) / km),
            ("signalled junctions per 100 km", 100.0 * f64::from(self.signalled) / km),
            ("fast main road %", percent(self.fast_main_m)),
            ("slow main road %", percent(self.slow_main_m)),
            ("exposed main road %", percent(self.exposed_m)),
            ("longest exposed stretch km", self.longest_exposed_m / 1000.0),
            ("signed route %", percent(self.signed_m)),
            ("ascent m per km", self.ascent_m / km),
        ];
        rates.extend(surfaces.into_iter().zip(self.surface_m.map(percent)));
        rates
    }
}

/// The name, the ref and the signed routes of a road.
type Label<'a> = (Option<&'a str>, Option<&'a str>, &'a [i64]);

fn shares(a: &Label, b: &Label) -> bool {
    a.0.is_some() && a.0 == b.0 || a.1.is_some() && a.1 == b.1 || a.2.iter().any(|route| b.2.contains(route))
}

/// The exposed metres of the longest stretch of a route of `pieces`, each a length and whether it is
/// exposed. Only whole runs of exposed pieces count against the two limits, so the result does not
/// depend on where a way is split.
fn longest_exposed(pieces: impl IntoIterator<Item = (f64, bool)>) -> f64 {
    let (mut longest, mut stretch, mut run, mut gap) = (0f64, 0.0, 0.0, 0.0);
    // The last piece ends a run at the finish.
    for (length, exposed) in pieces.into_iter().chain([(0.0, false)]) {
        if exposed {
            run += length;
            continue;
        }
        if run >= CROSSING_M {
            stretch = if gap <= BREAK_M { stretch + run } else { run };
            longest = longest.max(stretch);
            gap = 0.0;
        } else {
            gap += run;
        }
        run = 0.0;
        gap += length;
    }
    longest
}

/// Whether the route turns from road `before` onto road `after`: a change of heading over
/// `TURN_DEGREES` at a junction of three or more road ends.
fn turns(net: &Net, before: u32, after: u32) -> bool {
    net.ends[net.to(before) as usize] >= 3
        && junction::cosine(net.graph, before, after) < TURN_DEGREES.to_radians().cos()
}

/// The measures of the route `roads`.
pub fn measure(net: &Net, roads: &[u32]) -> Measures {
    let (graph, all) = (net.graph, &net.graph.roads);
    let row = |i: usize| all.way_row(roads[i] as usize);
    let ways: Vec<_> = (0..roads.len()).map(|i| graph.osm.ways.row(row(i) as usize)).collect();
    let mut measures = Measures::default();
    let (mut labels, mut starts) = (Vec::<Label>::new(), Vec::new());
    let mut exposed = Vec::new();
    for (i, (&road, way)) in roads.iter().zip(&ways).enumerate() {
        let (id, length, reversed) = (road as usize, net.length(road), all.reversed(road as usize));
        starts.push(measures.length_m);
        measures.length_m += length;
        measures.ascent_m += f64::from(all.ascent_m.values()[id]);
        if let Some(&next) = roads.get(i + 1) {
            measures.signalled += u32::from(net.junctions.enters(graph, road));
            measures.turns += u32::from(turns(net, road, next));
        }
        if all.class(id) == 2 {
            let track = traffic::protection(&way.tags, reversed, way.facts.country()) == Protection::Track;
            match traffic::limit(&way.tags, reversed) {
                Some(limit) if limit <= traffic::SLOW_KMH => measures.slow_main_m += length,
                _ if !track => measures.fast_main_m += length,
                _ => {}
            }
        }
        let rides = !net.profile.walking && all.access.values()[id] & BIKE != 0;
        exposed.push((length, rides && traffic::exposed(&way.tags, reversed, way.facts.country()).is_some()));
        let text = |key: &str| way.tags.get(key).filter(|value| !value.is_empty());
        let routes = net.routes.get(&row(i)).map_or(&[][..], Vec::as_slice);
        if !routes.is_empty() {
            measures.signed_m += length;
        }
        measures.surface_m[all.surface(id) as usize] += length;
        labels.push((text("name"), text("ref"), routes));
    }
    measures.exposed_m = exposed.iter().filter(|(_, exposed)| *exposed).map(|(length, _)| length).sum();
    measures.longest_exposed_m = longest_exposed(exposed);
    // An event: the next road shares nothing with road `i`, and a road that starts within
    // `REJOIN_M` of that leave shares again. A road with no name, no ref and no route shares
    // nothing, so it starts no event.
    for i in 0..roads.len().saturating_sub(1) {
        let mut ahead = (i + 2..roads.len()).take_while(|&j| starts[j] - starts[i + 1] <= REJOIN_M);
        let left = !shares(&labels[i], &labels[i + 1]);
        measures.events += u32::from(left && ahead.any(|j| shares(&labels[i], &labels[j])));
    }
    measures
}
