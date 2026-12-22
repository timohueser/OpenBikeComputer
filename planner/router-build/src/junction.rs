//! The rules of a junction that the costs of each profile and the route bench share: the heading at
//! a junction, the through road, the signal groups and the cost of a turn. Each number
//! comes from the prototype records of the route-quality tracker.
use crate::{
    base::Topology,
    source::{signs, Tags},
    Graph, Roads,
};
use planner_router::{
    geometry::METRES_PER_UDEG,
    model::{Point, Profile, Weighting},
};
use rayon::prelude::*;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

/// A turn off its way costs this times (1 − cosine of the change of heading), so a route leaves
/// its road at a right angle where that saves about 100 m. 150 m gained little more.
pub const TURN_M: f64 = 100.0;
/// A turn onto another way with the same name or signed route costs this share of the turn cost.
/// A half took a tenth of the turns of the prototype routes away; the full cost took 4 points of
/// their signed share.
pub const THROUGH_SHARE: f64 = 0.5;
/// The turn cost of a walker. A trail bends more than a road, so a walker pays less, and nothing
/// along the same signed trail; without it a route zigzags between parallel paths to save metres.
pub const WALK_TURN_M: f64 = 40.0;
/// Taking a way of another name at a junction, at any angle: a rider must look for it there.
pub const HOP_M: f64 = 30.0;
/// Leaving the signed routes costs as much as this way, and changing to another signed route half
/// of it. A route so stays on its signs through each bend where a short cut saves less, and still
/// cuts a loop that is much longer: a share of the length would keep it on the loop too.
pub const LEAVE_M: f64 = 400.0;
/// Riders of a road bike disagree about cycle routes, so they pay a quarter.
const ROAD_BIKE_LEAVES: f64 = 0.25;
/// A signalled junction costs about half a stop. At 30 m the prototype routes rode a little more
/// cycle path than at 60 m, with the same length; 120 m made the routes in a town 3 % longer.
pub const SIGNAL_M: f64 = 30.0;
/// Signal nodes that roads of at most this length in total join are one junction. No group was
/// over 200 m across with it, against six with 60 m.
pub const GROUP_M: u32 = 40;
/// The length of road before and after a junction that gives the heading there.
pub const HEADING_M: f64 = 15.0;

/// The signed routes and the signal groups of a graph, for all profiles. It holds no table of the
/// size of all roads or all junctions.
pub struct Junctions {
    /// (way row, relation ID) for each way that a signed route lists as its own member, sorted, for
    /// each bit of `signs`.
    routes: [Vec<(u32, i64)>; 3],
    /// (junction, group) for each junction of a signal group, sorted. A group is named by its
    /// first signal node.
    groups: Vec<(u32, u32)>,
}

impl Junctions {
    pub fn new(graph: &Graph) -> Self {
        let ways = &graph.osm.ways;
        let routes = signs::ROUTES.map(|kinds| {
            let relations = graph.osm.relations.iter().filter(|relation| signed(&relation.tags, kinds));
            // A way of a route inside a superroute belongs to that route only.
            let mut routes: Vec<(u32, i64)> = relations
                .flat_map(|relation| {
                    let id = relation.id;
                    relation.members().filter_map(move |(member, _)| Some((ways.index(member.way()?)? as u32, id)))
                })
                .collect();
            routes.sort_unstable();
            routes.dedup();
            routes
        });
        Junctions { routes, groups: groups(graph) }
    }

    /// The bytes of the tables.
    pub fn bytes(&self) -> u64 {
        let routes: usize = self.routes.iter().map(|routes| size_of_val(routes.as_slice())).sum();
        (routes + size_of_val(self.groups.as_slice())) as u64
    }

    fn group(&self, junction: u32) -> Option<u32> {
        let at = self.groups.binary_search_by_key(&junction, |&(junction, _)| junction).ok()?;
        Some(self.groups[at].1)
    }

    /// Whether `road` arrives at a junction of a signal group and starts outside that group.
    pub fn enters(&self, graph: &Graph, road: u32) -> bool {
        let roads = &graph.roads;
        self.group(roads.to(road as usize)).is_some_and(|group| self.group(roads.from(road as usize)) != Some(group))
    }

    /// The bits of `signs` whose routes include both ways.
    fn shared(&self, a: u32, b: u32, both: u8) -> u8 {
        let of = |routes: &'_ [(u32, i64)], row: u32| {
            routes.partition_point(|&(r, _)| r < row)..routes.partition_point(|&(r, _)| r <= row)
        };
        let share = |routes: &[(u32, i64)]| {
            let others = &routes[of(routes, b)];
            routes[of(routes, a)].iter().any(|&(_, id)| others.iter().any(|&(_, other)| other == id))
        };
        let bits = self.routes.iter().enumerate().map(|(bit, routes)| (1 << bit, routes));
        bits.filter(|(bit, routes)| both & bit != 0 && share(routes)).fold(0, |all, (bit, _)| all | bit)
    }

    /// The turn from road `before` onto road `after`, where `onward` roads depart where `before`
    /// arrives (`onward`).
    pub fn passage(&self, graph: &Graph, before: u32, after: u32, onward: usize) -> Passage {
        let roads = &graph.roads;
        let (a, b) = (roads.way_row(before as usize), roads.way_row(after as usize));
        let (wa, wb) = (graph.osm.ways.row(a as usize), graph.osm.ways.row(b as usize));
        let sides = [(wa, before), (wb, after)].map(|(way, road)| {
            (way.facts.signs[usize::from(roads.reversed(road as usize))], way.facts.signs[0] | way.facts.signs[1], way)
        });
        let [(left, routed, wa), (joined, onto, wb)] = sides;
        let name = wa.tags.get("name").filter(|name| !name.is_empty());
        let back = back(roads, before, after);
        let through = !back && (onward < 2 || a == b);
        Passage {
            signal: self.enters(graph, before),
            back,
            through,
            named: name.is_some() && name == wb.tags.get("name"),
            shared: if a == b { left & joined } else { self.shared(a, b, routed & onto) },
            before: left,
            after: joined,
            bend: if through { 0.0 } else { 1.0 - cosine(graph, before, after) },
        }
    }
}

/// What a route meets where it turns from one road onto the next, for each profile to price.
pub struct Passage {
    /// The turn enters a signalled junction.
    signal: bool,
    /// The turn is the road back.
    back: bool,
    /// The turn is no choice: the next road of the same way, or the only road onward.
    through: bool,
    /// Both ways have the same name.
    named: bool,
    /// The bits of `signs` whose routes include both ways.
    shared: u8,
    /// The bits of `signs` of the road before the turn and after it, each in its direction.
    before: u8,
    after: u8,
    /// 1 − cosine of the change of heading.
    bend: f64,
}

impl Passage {
    /// The cost in metres for `profile`.
    pub fn cost(&self, profile: &Profile) -> f64 {
        let mine = signs::of(profile);
        let along = self.shared & mine != 0;
        // The road back always pays, or a route goes a few metres into a spur to turn for free.
        let share = match self {
            Passage { back: true, .. } => 1.0,
            Passage { through: true, .. } => 0.0,
            _ if along && profile.walking => 0.0,
            Passage { named, .. } if along || *named => THROUGH_SHARE,
            _ => 1.0,
        };
        let leave = match (self.before & mine != 0, self.after & mine != 0) {
            (true, false) => LEAVE_M,
            (true, true) if !along => LEAVE_M / 2.0,
            _ => 0.0,
        };
        if profile.walking {
            return WALK_TURN_M * share * self.bend + leave;
        }
        let leave = if matches!(profile.weighting, Weighting::RoadBike(_)) { leave * ROAD_BIKE_LEAVES } else { leave };
        let hop = if share == 1.0 && !self.back { HOP_M } else { 0.0 };
        TURN_M * share * self.bend + hop + leave + if self.signal { SIGNAL_M } else { 0.0 }
    }
}

/// Whether `tags` are those of a signed route whose `route` is one of `kinds`: `type=route` or
/// `superroute`, not proposed.
pub fn signed(tags: &Tags, kinds: &[&str]) -> bool {
    tags.get("route").is_some_and(|route| kinds.contains(&route))
        && matches!(tags.get("type"), Some("route" | "superroute"))
        && !tags.contains("state", "proposed")
}

/// Whether `after` is the road back from `before`: the other direction of the same piece of a way.
pub fn back(roads: &Roads, before: u32, after: u32) -> bool {
    let (a, b) = (before as usize, after as usize);
    // Two pieces of a closed way can join the same two junctions; they run in one direction.
    roads.way_row(a) == roads.way_row(b)
        && roads.reversed(a) != roads.reversed(b)
        && roads.from(a) == roads.to(b)
        && roads.to(a) == roads.from(b)
}

/// The roads of each mode that depart where `before` arrives, without the road back.
pub fn onward(graph: &Graph, topology: &Topology, before: u32) -> usize {
    let (first, head) = (topology.first.values(), topology.head.values());
    let arcs = first[before as usize] as usize..first[before as usize + 1] as usize;
    head[arcs].iter().filter(|&&after| !back(&graph.roads, before, after)).count()
}

/// The cosine of the change of heading from the last `HEADING_M` of road `before` to the first
/// `HEADING_M` of road `after`; 1 where a heading has no length.
pub fn cosine(graph: &Graph, before: u32, after: u32) -> f64 {
    let roads = &graph.roads;
    let (arrival, departure) = (roads.shape(before as usize), roads.shape(after as usize));
    let (end, start) = (arrival[arrival.len() - 1], departure[0]);
    let behind = arrival.iter().rev().skip(1).find(|point| point.distance(end) >= HEADING_M).unwrap_or(&arrival[0]);
    let ahead = departure.iter().skip(1).find(|point| point.distance(start) >= HEADING_M);
    // East and north from `a` to `b`, in microdegrees of latitude.
    let vector = |a: Point, b: Point| {
        (f64::from(b.lon - a.lon) * (f64::from(a.lat) * 1e-6).to_radians().cos(), f64::from(b.lat - a.lat))
    };
    let (u, v) = (vector(*behind, end), vector(start, *ahead.unwrap_or(&departure[departure.len() - 1])));
    let lengths = u.0.hypot(u.1) * v.0.hypot(v.1);
    if lengths == 0.0 {
        return 1.0;
    }
    ((u.0 * v.0 + u.1 * v.1) / lengths).clamp(-1.0, 1.0)
}

/// (junction, group) for each junction of a signal group, sorted. Two signal nodes are in one group
/// where roads of at most `GROUP_M` in total join them, in any direction, and so are the junctions
/// on those roads. The joins chain, so a row of signal nodes is one group.
fn groups(graph: &Graph) -> Vec<(u32, u32)> {
    let (roads, points) = (&graph.roads, graph.points.values());
    let signals: Vec<u32> =
        (0..points.len() as u32).filter(|&node| graph.signals.values()[node as usize] != 0).collect();
    if signals.is_empty() {
        return Vec::new();
    }
    // Squares of at least `GROUP_M` on a side at each signal node: a point within `GROUP_M` of a
    // signal node lies in its square or next to it.
    let tall = (f64::from(GROUP_M) / METRES_PER_UDEG).ceil() as i32;
    // Beyond 85° the squares only get wider than they must.
    let poleward = signals.iter().map(|&node| points[node as usize].lat.unsigned_abs()).max().unwrap_or(0);
    let poleward = poleward.min(85_000_000);
    let wide = (f64::from(tall) / (f64::from(poleward) * 1e-6).to_radians().cos()).ceil() as i32;
    let square = |point: Point| [point.lat.div_euclid(tall), point.lon.div_euclid(wide)];
    let mut squares = HashMap::<[i32; 2], Vec<u32>>::new();
    for &node in &signals {
        squares.entry(square(points[node as usize])).or_default().push(node);
    }
    let near = |point: Point| {
        let [lat, lon] = square(point);
        let keys = (lat - 1..=lat + 1).flat_map(|lat| (lon - 1..=lon + 1).map(move |lon| [lat, lon]));
        keys.filter_map(|key| squares.get(&key))
            .flatten()
            .any(|&node| points[node as usize].distance(point) <= f64::from(GROUP_M))
    };
    // The roads that a join can take, as (from, to, metres) in both directions.
    let length = |road: usize| roads.length_m.values()[road];
    let mut edges: Vec<(u32, u32, u32)> = (0..roads.len())
        .into_par_iter()
        .filter(|&road| length(road) <= GROUP_M && near(points[roads.from(road) as usize]))
        .flat_map_iter(|road| {
            let (from, to) = (roads.from(road), roads.to(road));
            [(from, to, length(road)), (to, from, length(road))]
        })
        .collect();
    edges.sort_unstable();
    edges.dedup();
    let index = |node: u32| signals.binary_search(&node).ok().map(|i| i as u32);
    // (junction, metres, signal index) for each junction that a join from a signal node reaches.
    let mut reached: Vec<(u32, u32, u32)> = (0..signals.len())
        .into_par_iter()
        .flat_map_iter(|i| {
            let found = reach(&edges, signals[i], |node| index(node).is_some());
            found.into_iter().map(move |(node, metres)| (node, metres, i as u32))
        })
        .collect();
    reached.sort_unstable();
    // Each set has its smallest signal index as its root.
    let mut parent: Vec<u32> = (0..signals.len() as u32).collect();
    fn root(parent: &mut [u32], mut i: u32) -> u32 {
        while parent[i as usize] != i {
            parent[i as usize] = parent[parent[i as usize] as usize];
            i = parent[i as usize];
        }
        i
    }
    for &(node, _, i) in &reached {
        if let Some(j) = index(node) {
            let (a, b) = (root(&mut parent, i), root(&mut parent, j));
            parent[a.max(b) as usize] = a.min(b);
        }
    }
    let mut groups = Vec::new();
    for run in reached.chunk_by(|a, b| a.0 == b.0) {
        // A junction that is no signal node is in a group where a join of two signal nodes passes
        // it: its two nearest signal nodes, which differ, reach it with `GROUP_M` in total.
        let member = match index(run[0].0) {
            Some(i) => Some(i),
            None => (run.len() >= 2 && run[0].1 + run[1].1 <= GROUP_M).then_some(run[0].2),
        };
        if let Some(i) = member {
            groups.push((run[0].0, signals[root(&mut parent, i) as usize]));
        }
    }
    groups
}

/// The junctions that `edges` join to `start` within `GROUP_M` in total, with the metres of the
/// shortest join. A join ends at the first junction where `ends` holds, so a junction beyond
/// another signal node is not on a join from `start`.
fn reach(edges: &[(u32, u32, u32)], start: u32, ends: impl Fn(u32) -> bool) -> Vec<(u32, u32)> {
    let mut best = vec![(start, 0)];
    let mut queue = BinaryHeap::from([Reverse((0, start))]);
    while let Some(Reverse((metres, node))) = queue.pop() {
        if best.iter().any(|&(known, shorter)| known == node && shorter < metres) || node != start && ends(node) {
            continue;
        }
        let first = edges.partition_point(|edge| edge.0 < node);
        for &(_, next, length) in edges[first..].iter().take_while(|edge| edge.0 == node) {
            let through = metres + length;
            if through > GROUP_M {
                continue;
            }
            match best.iter_mut().find(|(known, _)| *known == next) {
                Some((_, shorter)) if *shorter <= through => continue,
                Some((_, longer)) => *longer = through,
                None => best.push((next, through)),
            }
            queue.push(Reverse((through, next)));
        }
    }
    best
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::source::{Builder, Id, Relations, Tags, Ways};
    use planner_router::model::{Road, BIKE, FOOT, NO_ELEVATION, PUSH};

    /// A way ID, the junctions of the shape of a piece of the way, and the tags of the way.
    pub(crate) type Piece<'a> = (i64, &'a [u32], &'a [(&'a str, &'a str)]);

    /// A graph with a road in each direction of each piece, from its first to its last junction.
    /// Junction `i` lies at `points[i]`, in microdegrees of latitude and longitude. The tags of the
    /// first piece of a way count.
    pub(crate) fn graph(points: &[[i32; 2]], pieces: &[Piece]) -> Graph {
        let points: Vec<_> = points.iter().map(|&[lat, lon]| Point { lat, lon, elevation: NO_ELEVATION }).collect();
        let (mut ways, mut roads) = (Builder::<Ways>::default(), Vec::new());
        for &(way, nodes, tags) in pieces {
            let ids: Vec<i64> = nodes.iter().map(|&node| node.into()).collect();
            ways.push(way, &ids, &Tags::from_pairs(tags.iter().copied()));
            let shape: Vec<_> = nodes.iter().map(|&node| points[node as usize]).collect();
            let length_m = shape.windows(2).map(|p| p[0].distance(p[1])).sum::<f64>().round() as u32;
            let back: Vec<_> = shape.iter().rev().copied().collect();
            let (first, last) = (nodes[0], nodes[nodes.len() - 1]);
            for (reversed, from, to, shape) in [(false, first, last, shape), (true, last, first, back)] {
                let (class, access, difficulty) = (1, BIKE | FOOT | PUSH, 255);
                roads.push(Road {
                    from,
                    to,
                    way,
                    reversed,
                    length_m,
                    class,
                    access,
                    difficulty,
                    shape,
                    ..Road::default()
                });
            }
        }
        let mut graph = Graph {
            node_ids: (0..points.len() as i64).collect(),
            node_access: crate::column::Column::filled(points.len(), BIKE | FOOT | PUSH),
            points: points.into_iter().collect(),
            roads: roads.into_iter().collect(),
            ..Graph::default()
        };
        graph.osm.ways = ways.finish().0;
        graph.link_ways();
        graph
    }

    /// The road from junction `from` to junction `to`.
    pub(crate) fn road(graph: &Graph, from: u32, to: u32) -> u32 {
        let roads = &graph.roads;
        (0..roads.len()).find(|&road| (roads.from(road), roads.to(road)) == (from, to)).unwrap() as u32
    }

    fn price(name: &str) -> impl Fn(&Junctions, &Graph, u32, u32) -> u64 {
        let profile = Profile::presets().into_iter().find(|p| p.name == name).unwrap();
        move |junctions, graph, before, after| {
            let topology = Topology::new(&graph.roads, graph.points.len()).unwrap();
            junctions.passage(graph, before, after, onward(graph, &topology, before)).cost(&profile).round() as u64
        }
    }

    /// The cost for touring and for hiking of the turn over the junctions `nodes`.
    fn turn(graph: &Graph, [a, b, c]: [u32; 3]) -> [u64; 2] {
        let (before, after, junctions) = (road(graph, a, b), road(graph, b, c), Junctions::new(graph));
        ["touring", "hiking"].map(|name| price(name)(&junctions, graph, before, after))
    }

    /// Junction 1 joins 0 in the west, 2 in the east and 3 in the north, about 111 m away.
    const CROSS: [[i32; 2]; 4] = [[0, 0], [0, 1000], [0, 2000], [1000, 1000]];
    const STREET: &[(&str, &str)] = &[("highway", "residential")];

    #[test]
    fn a_turn_costs_where_the_route_leaves_its_road_at_a_choice() {
        let mut ways: Vec<Piece> = vec![(1, &[0, 1], STREET), (2, &[1, 2], STREET), (3, &[1, 3], STREET)];
        assert_eq!(turn(&graph(&CROSS, &ways), [0, 1, 3]), [130, 40]);
        assert_eq!(turn(&graph(&CROSS, &ways), [0, 1, 2]), [30, 0]);
        assert_eq!(turn(&graph(&CROSS, &ways), [0, 1, 0]), [200, 80]);
        // The next road of the same way, with no name.
        ways[2].0 = 1;
        assert_eq!(turn(&graph(&CROSS, &ways), [0, 1, 3]), [0, 0]);
        let named: &[(&str, &str)] = &[("highway", "residential"), ("name", "Main")];
        ways[0] = (1, &[0, 1], named);
        ways[2] = (3, &[1, 3], named);
        assert_eq!(turn(&graph(&CROSS, &ways), [0, 1, 3]), [50, 20]);
        // A bend between two ways with no side road.
        let bend = graph(&CROSS, &[(1, &[0, 1], STREET), (3, &[1, 3], STREET)]);
        assert_eq!(turn(&bend, [0, 1, 3]), [0, 0]);
        // The road back at the end of a spur with one other road.
        assert_eq!(turn(&bend, [0, 1, 0]), [200, 80]);
    }

    #[test]
    fn a_signed_route_is_the_way_on_and_leaving_it_costs() {
        for (route, sign, along, leaving) in
            [("bicycle", signs::CYCLING, [50, 40], [530, 40]), ("hiking", signs::HIKING, [130, 0], [130, 440])]
        {
            let points = [CROSS[0], CROSS[1], CROSS[2], CROSS[3], [0, 3000]];
            let mut graph = graph(
                &points,
                &[(1, &[0, 1], STREET), (2, &[1, 2], STREET), (3, &[1, 3], STREET), (4, &[1, 4], STREET)],
            );
            let tags = Tags::from_pairs([("type", "route"), ("route", route)]);
            let mut relations = Builder::<Relations>::default();
            relations.push(10, &tags, [1, 3].map(|way| (Id::Way(way), "")));
            relations.push(11, &tags, [(Id::Way(4), "")]);
            graph.osm.relations = relations.finish().0;
            let facts = graph.osm.ways.iter().map(|way| {
                let mut facts = way.facts;
                if way.id != 2 {
                    facts.sign(sign, [1, 1]);
                }
                facts
            });
            let facts = facts.collect();
            graph.osm.ways.set_facts(facts);
            assert_eq!(turn(&graph, [0, 1, 3]), along, "{route}");
            assert_eq!(turn(&graph, [2, 1, 3]), [130, 40], "{route}");
            assert_eq!(turn(&graph, [3, 1, 2]), leaving, "{route}");
            // The other signed route starts here, straight on.
            let changing = if route == "bicycle" { [30 + 200, 0] } else { [30, 200] };
            assert_eq!(turn(&graph, [0, 1, 4]), changing, "{route}");
            assert_eq!(turn(&graph, [0, 1, 0]), [200, 80], "{route}");
            // The way back of a way that the route signs forward only leaves the route.
            let mut facts: crate::column::Column<_> = graph.osm.ways.iter().map(|way| way.facts).collect();
            facts.values_mut()[0].signs[1] = 0;
            graph.osm.ways.set_facts(facts);
            let back = if route == "bicycle" { [600, 80] } else { [200, 480] };
            assert_eq!(turn(&graph, [0, 1, 0]), back, "{route}");
        }
    }

    #[test]
    fn signal_nodes_20_m_apart_are_one_junction_that_a_route_pays_once() {
        // A street from 0 to 4 with the signal nodes 1 and 3, each 10 m from junction 2, where a
        // side street from 5 arrives. The streets have one name, so the turn out of the side street
        // costs half.
        let points = [[0, 0], [0, 1000], [0, 1090], [0, 1180], [0, 2180], [-1000, 1090]];
        let main: &[(&str, &str)] = &[("highway", "residential"), ("name", "Main")];
        let pieces: Vec<Piece> =
            vec![(1, &[0, 1], main), (2, &[1, 2], main), (3, &[2, 3], main), (4, &[3, 4], main), (5, &[5, 2], main)];
        let mut graph = graph(&points, &pieces);
        graph.signals = [0, 1, 0, 1, 0, 0].into_iter().collect();
        let junctions = Junctions::new(&graph);
        assert_eq!([0, 1, 2, 3, 4].map(|junction| junctions.group(junction)), [None, Some(1), Some(1), Some(1), None]);
        let touring = price("touring");
        let paid = |nodes: &[u32]| -> u64 {
            let roads: Vec<u32> = nodes.windows(2).map(|ends| road(&graph, ends[0], ends[1])).collect();
            roads.windows(2).map(|pair| touring(&junctions, &graph, pair[0], pair[1])).sum()
        };
        assert_eq!(paid(&[0, 1, 2, 3, 4]), 30);
        assert_eq!(paid(&[5, 2, 3, 4]), 30 + 50);
    }

    #[test]
    fn a_junction_beyond_a_signal_node_is_outside_its_group() {
        // A street from 0 to 4 with the signal nodes 2 and 3, 8 m apart, and the signal node 4
        // far from them. A side street from 5 arrives at junction 1, 12 m before signal node 2.
        let points = [[0, 0], [0, 1000], [0, 1108], [0, 1180], [0, 2180], [-1000, 1000]];
        let main: &[(&str, &str)] = &[("highway", "residential"), ("name", "Main")];
        let pieces: Vec<Piece> =
            vec![(1, &[0, 1], main), (2, &[1, 2], main), (3, &[2, 3], main), (4, &[3, 4], main), (5, &[5, 1], main)];
        let mut graph = graph(&points, &pieces);
        graph.signals = [0, 0, 1, 1, 1, 0].into_iter().collect();
        let junctions = Junctions::new(&graph);
        assert_eq!([1, 2, 3, 4].map(|junction| junctions.group(junction)), [None, Some(2), Some(2), Some(4)]);
        assert!(!junctions.enters(&graph, road(&graph, 5, 1)));
    }

    #[test]
    fn the_other_piece_of_a_closed_way_is_not_the_road_back() {
        // Way 1 is a loop over the junctions 0 and 1, cut at both: one piece runs over point 2 and
        // the other back over point 3.
        let points = [[0, 0], [0, 2000], [1000, 1000], [-1000, 1000]];
        let graph = graph(&points, &[(1, &[0, 2, 1], STREET), (1, &[1, 3, 0], STREET)]);
        let roads = &graph.roads;
        let piece = |from: u32, reversed: bool| {
            (0..roads.len()).find(|&road| roads.from(road) == from && roads.reversed(road) == reversed).unwrap() as u32
        };
        let (out, on, turned) = (piece(0, false), piece(1, false), piece(1, true));
        assert!(back(roads, out, turned) && !back(roads, out, on));
        assert!(Junctions::new(&graph).passage(&graph, out, on, 2).through);
    }
}
