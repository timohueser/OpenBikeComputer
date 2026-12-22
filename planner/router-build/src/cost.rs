//! Compile source attributes and terrain into additive routing costs.
use crate::{
    base::{narrow, Dictionary, Topology},
    column::{split_mut, Column},
    junction::{self, Junctions, Passage},
    risk::{self, Risk},
    road_bike,
    source::{signs, Way},
    suitability, town, traffic, walking, Graph, CHUNK,
};
use planner_router::{
    closures::{Closure, Kind},
    cost::CostBasis,
    model::{Profile, Road, Weighting, BIKE, FOOT, PUSH},
};
use rayon::prelude::*;

/// A road that the tags ask the mode to leave for the way beside it costs three times its length.
const BESIDE: f64 = 3.0;
/// Fast traffic with no lane costs up to this much more than the same road without it. Riders of a
/// road bike disagree about big roads, so theirs costs a tenth of it: a quiet road wins, and a big
/// one stays in reach.
const EXPOSURE: f64 = 4.0;
const ROAD_BIKE_EXPOSURE: f64 = 0.4;
/// The share of the exposure that a signed route keeps: its makers looked for a calm way, and the
/// cars are still there. Where a national route takes a main road, the valley has no better way.
const SIGNED_EXPOSURE: f64 = 0.5;
const NATIONAL_EXPOSURE: f64 = 0.15;
/// The rank of a national route (`osm::route_ranks`).
const NATIONAL: u8 = 4;
/// Boarding a boat costs as much as 1000 km, so a route takes one only where no land way leads on
/// or where the rider puts a point on it.
const BOARD_M: f64 = 1_000_000.0;
/// What a metre of signed mountain-bike route costs the `mtb` profiles.
const MTB_ROUTE: f64 = 0.75;

/// The modes that a closure sends to the way beside this one. Nothing shuts the road itself; a
/// closure that may shut it has a `Risk`.
pub fn doubts(closures: &[(u8, Closure)]) -> u8 {
    let beside = closures.iter().filter(|(_, closure)| matches!(closure.kind, Kind::Sidepath | Kind::Discouraged));
    beside.fold(0, |all, (modes, _)| all | modes)
}

/// The cost basis of each way, direction and profile, before the shape of a road adds its curve.
pub struct WayBases {
    profiles: Vec<String>,
    /// For each profile, entry `2 × row + direction` holds the ID in `values`, 0 for none. A basis
    /// has one ID for each chunk of ways that uses it.
    columns: Vec<Column<u32>>,
    /// They are not checked: the package dictionary checks each basis that a road uses.
    values: Vec<CostBasis>,
}

impl WayBases {
    pub(crate) fn id(&self, profile: usize, way_row: u32, reversed: bool) -> u32 {
        self.columns[profile].values()[2 * way_row as usize + usize::from(reversed)]
    }

    /// The basis of `id`; `id` 0 is no basis.
    pub(crate) fn value(&self, id: u32) -> Option<CostBasis> {
        Some(self.values[id.checked_sub(1)? as usize])
    }

    pub(crate) fn get(&self, profile: usize, way_row: u32, reversed: bool) -> Option<CostBasis> {
        self.value(self.id(profile, way_row, reversed))
    }

    pub(crate) fn profile(&self, name: &str) -> Result<usize, String> {
        Ok(self.profiles.iter().position(|profile| profile == name).ok_or("Profile lacks way bases")?)
    }
}

/// The basis of each routable way, direction with access and profile, from the facts and the tags
/// of the way. The chunks of `CHUNK` ways run in parallel, each with a dictionary of its own; the
/// dictionaries are joined in chunk order, so the IDs do not depend on the thread count.
pub fn way_bases(graph: &Graph, profiles: &[Profile]) -> Result<WayBases, String> {
    let (osm, towns) = (&graph.osm, town::towns(graph));
    let ways = osm.ways.len();
    let mut columns: Vec<Column<u32>> = profiles.iter().map(|_| Column::filled(2 * ways, 0)).collect();
    let mut parts: Vec<Vec<&mut [u32]>> = (0..ways.div_ceil(CHUNK)).map(|_| Vec::new()).collect();
    for column in &mut columns {
        parts.iter_mut().zip(column.values_mut().chunks_mut(2 * CHUNK)).for_each(|(part, ids)| part.push(ids));
    }
    let dictionaries = parts
        .into_par_iter()
        .enumerate()
        .map(|(chunk, mut parts)| {
            let mut dictionary = Dictionary::default();
            let start = chunk * CHUNK;
            for (row, &town) in towns.iter().enumerate().skip(start).take(CHUNK) {
                let way = osm.ways.row(row);
                for reversed in [false, true] {
                    let entry = 2 * (row - start) + usize::from(reversed);
                    for (profile, ids) in profiles.iter().zip(&mut parts) {
                        let mut basis = way_basis(&way, reversed, profile);
                        if let Some(basis) = basis.as_mut().filter(|basis| !basis.ferry) {
                            basis.factor *= town::factor(town, profile);
                        }
                        ids[entry] = basis.map(|basis| dictionary.intern(basis)).transpose()?.unwrap_or(0);
                    }
                }
            }
            Ok(dictionary.into_values())
        })
        .collect::<Vec<Result<_, String>>>();
    let dictionaries = in_order(dictionaries)?;
    u32::try_from(dictionaries.iter().map(Vec::len).sum::<usize>()).map_err(|_| "Too many cost factors")?;
    let offsets: Vec<u32> = dictionaries
        .iter()
        .scan(0, |offset, values| {
            let start = *offset;
            *offset += values.len() as u32;
            Some(start)
        })
        .collect();
    for column in &mut columns {
        column.values_mut().par_chunks_mut(2 * CHUNK).zip(&offsets).for_each(|(ids, &offset)| {
            ids.iter_mut().filter(|id| **id != 0).for_each(|id| *id += offset);
        });
    }
    let profiles = profiles.iter().map(|profile| profile.name.clone()).collect();
    Ok(WayBases { profiles, columns, values: dictionaries.concat() })
}

/// The basis of `way` in one direction, or `None` where the profile excludes it.
pub(crate) fn way_basis(way: &Way, reversed: bool, profile: &Profile) -> Option<CostBasis> {
    let facts = way.facts;
    let access = facts.access[usize::from(reversed)];
    let road = Road {
        way: way.id,
        reversed,
        surface: facts.surface(),
        class: facts.class,
        access,
        difficulty: facts.difficulty,
        hiking_difficulty: facts.hiking_difficulty(),
        structure: facts.structure(),
        ..Road::default()
    };
    (facts.routable() && access != 0).then(|| basis(&road, way, profile)).flatten()
}

/// The results of the chunks of a parallel pass, or the first error in chunk order: the same
/// error for each thread count.
pub(crate) fn in_order<T>(results: Vec<Result<T, String>>) -> Result<Vec<T>, String> {
    results.into_iter().collect()
}

/// The basis of `road`, a direction of `way` with an empty shape.
fn basis(road: &Road, way: &Way, profile: &Profile) -> Option<CostBasis> {
    let (facts, mode, side) = (way.facts, profile.mode(road), usize::from(road.reversed));
    let signed = facts.signs[side] & signs::of(profile) != 0;
    // A signed trail stays open one grade above the limit: it often is the only way to a hut.
    let above = profile.walking
        && signed
        && road.access & FOOT != 0
        && road.hiking_difficulty == Some(profile.max_difficulty + 1);
    if !above && !profile.permits(road) {
        return None;
    }
    let beside = if facts.doubts[side] & mode != 0 { BESIDE } else { 1.0 };
    let doubtful = beside * risk::length_factor(Risk(facts.risks[side]).steps(mode, signed));
    if profile.walking {
        let mut cost = walking::way(road, &way.tags, signed, profile)?;
        cost.factor *= doubtful;
        return Some(cost);
    }
    let suitability = match &profile.weighting {
        Weighting::RoadBike(_) => road_bike::way(road, &way.tags, facts.country(), mode == PUSH),
        Weighting::Weighted { .. } => suitability::way(road, &way.tags, facts.country(), profile),
    }?;
    let (mut cost, mut minimum_factor) = (suitability.basis, suitability.minimum_factor);
    let rank = facts.ranks[side];
    if mode == BIKE && !cost.ferry {
        // A signed route in the direction of the road, or a way made for cycling, vouches for the
        // surface.
        if rank != 0 || suitability::made_for_cycling(&way.tags) {
            cost.factor *= suitability.relief;
            minimum_factor *= suitability.relief;
        }
        // A signed route takes away only the preference above the physical and traffic floor: a
        // share of it for each level, and all of it at most.
        if rank != 0 {
            let preference = (cost.factor - minimum_factor).max(0.0);
            let kept = 1.0 - f64::from(rank) * profile.route_bonus;
            cost.factor = minimum_factor + preference * kept.max(0.0);
        }
        let exposure = match profile.weighting {
            Weighting::RoadBike(_) => ROAD_BIKE_EXPOSURE,
            Weighting::Weighted { .. } => EXPOSURE,
        } * match rank {
            0 => 1.0,
            NATIONAL.. => NATIONAL_EXPOSURE,
            _ => SIGNED_EXPOSURE,
        };
        cost.factor *= 1.0 + exposure * traffic::exposure(&way.tags, road.reversed, facts.country());
        if signs::of(profile) & facts.signs[side] & signs::MTB != 0 {
            cost.factor *= MTB_ROUTE;
        }
    }
    cost.factor *= doubtful;
    Some(cost)
}

/// The total cost of road `id`, which `road` holds with its shape, and the way-bases ID of its
/// basis for profile `index` of `bases`: `u32::MAX` and 0 where the profile excludes it.
pub(crate) fn road_cost(
    graph: &Graph,
    profile: &Profile,
    (bases, index): (&WayBases, usize),
    id: usize,
    road: &Road,
) -> Result<(u32, u32), String> {
    if road.shape.len() < 2 {
        return Err("Road has no geometry".into());
    }
    let basis_id = bases.id(index, graph.roads.way_row(id), road.reversed);
    let total = bases.value(basis_id).map(|basis| basis.compile(road, profile)).transpose()?.map(|cost| cost.total());
    Ok((narrow(total)?, basis_id))
}

/// Fails where the graph lacks a column that the costs read.
pub(crate) fn check_nodes(graph: &Graph) -> Result<(), String> {
    let points = graph.points.len();
    if [graph.node_access.len(), graph.node_ids.len(), graph.signals.len(), graph.node_risks.len()]
        .iter()
        .any(|&len| len != points)
    {
        return Err("Graph nodes lack source identities or access".into());
    }
    Ok(())
}

/// The cost of the turn from road `before` to road `after`, whose bases are `wa` and `wb`, or
/// `None` where the profile may not take it: that of the junction (`Passage::cost`) and that of a
/// stretch that may be shut.
pub(crate) fn transition(
    graph: &Graph,
    profile: &Profile,
    (wa, wb): (Option<CostBasis>, Option<CostBasis>),
    before: u32,
    after: u32,
    passage: &Passage,
) -> Option<u64> {
    let roads = &graph.roads;
    let (a, b) = (&roads.attributes(before as usize), &roads.attributes(after as usize));
    if a.to != b.from || !graph.permits_turn(before, after, profile.walking) {
        return None;
    }
    // A U-turn onto the reverse of the same road does not pass the node, so a closed gate at
    // the end of a spur still lets the rider turn back; its access and doubt do not apply.
    let passes = !junction::back(roads, before, after);
    let node = b.from as usize;
    let access = if passes { graph.node_access.values()[node] } else { BIKE | FOOT | PUSH };
    if access & profile.modes() == 0 {
        return None;
    }
    let (wa, wb) = (wa?, wb?);
    let pushing = |road: &Road| profile.mode(road) == PUSH;
    if (pushing(a) || pushing(b) || access & BIKE == 0) && !graph.permits_turn(before, after, true) {
        return None;
    }
    let mut cost = passage.cost(profile);
    if passes {
        let steps = |road: u32, mode: u8| {
            let facts = graph.osm.ways.row(roads.way_row(road as usize) as usize).facts;
            let side = usize::from(roads.reversed(road as usize));
            Risk(facts.risks[side]).steps(mode, facts.signs[side] & signs::of(profile) != 0)
        };
        // A rider gets off at a node that lets nobody ride.
        let crossing = if profile.mode(b) == BIKE && access & BIKE == 0 { PUSH } else { profile.mode(b) };
        let gate = Risk(graph.node_risks.values()[node]).steps(crossing, false);
        cost += risk::entry(steps(before, profile.mode(a)), steps(after, profile.mode(b)), gate);
    }
    if wb.ferry && !wa.ferry {
        cost += BOARD_M;
    }
    if matches!(profile.weighting, Weighting::RoadBike(_)) && !pushing(a) && (pushing(b) || access & BIKE == 0) {
        cost += 300.0;
    }
    Some(cost.round() as u64)
}

/// The costs of one profile, with the IDs of `WayBases`.
pub(crate) struct RoadCosts {
    /// The total cost of each road; `u32::MAX` where the profile excludes it.
    pub totals: Column<u32>,
    /// The way-bases ID of each road's basis; 0 where the profile excludes it.
    pub bases: Column<u32>,
    /// The cost of each arc of the topology; `u32::MAX` where the profile may not turn.
    pub turns: Column<u32>,
}

/// The costs of `profiles`, `group` profiles at a time. The chunks of `CHUNK` roads run in
/// parallel; a chunk reads each road and its shape and computes each passage of a junction once for
/// the group, and writes its own range of each column.
pub(crate) fn road_pass(
    graph: &Graph,
    topology: &Topology,
    profiles: &[Profile],
    bases: &WayBases,
    junctions: &Junctions,
    group: usize,
) -> Result<Vec<RoadCosts>, String> {
    let (roads, (first, head)) = (&graph.roads, (topology.first.values(), topology.head.values()));
    if (0..roads.len()).any(|id| roads.way_row(id) as usize >= graph.osm.ways.len()) {
        return Err("Road lacks source OSM way".into());
    }
    let mut costs: Vec<RoadCosts> = profiles
        .iter()
        .map(|_| RoadCosts {
            totals: Column::filled(roads.len(), 0),
            bases: Column::filled(roads.len(), 0),
            turns: Column::filled(head.len(), 0),
        })
        .collect();
    let starts: Vec<usize> = (0..roads.len()).step_by(CHUNK).chain([roads.len()]).collect();
    let road_lengths = starts.windows(2).map(|ends| ends[1] - ends[0]);
    let arc_lengths = starts.windows(2).map(|ends| (first[ends[1]] - first[ends[0]]) as usize);
    let indices = profiles.iter().map(|profile| bases.profile(&profile.name)).collect::<Result<Vec<_>, _>>()?;
    for ((members, profiles), indices) in costs.chunks_mut(group).zip(profiles.chunks(group)).zip(indices.chunks(group))
    {
        let mut parts: Vec<Vec<[&mut [u32]; 3]>> = starts.windows(2).map(|_| Vec::new()).collect();
        for costs in members {
            let totals = split_mut(costs.totals.values_mut(), road_lengths.clone());
            let ids = split_mut(costs.bases.values_mut(), road_lengths.clone());
            let turns = split_mut(costs.turns.values_mut(), arc_lengths.clone());
            for (part, ((totals, ids), turns)) in parts.iter_mut().zip(totals.into_iter().zip(ids).zip(turns)) {
                part.push([totals, ids, turns]);
            }
        }
        let results = parts.into_par_iter().enumerate().map(|(chunk, mut outputs)| {
            let (start, end) = (starts[chunk], starts[chunk + 1]);
            let (mut road, mut passages) = (Road::default(), Vec::new());
            for id in start..end {
                roads.get(id, &mut road);
                let arcs = first[id] as usize..first[id + 1] as usize;
                let onward = junction::onward(graph, topology, id as u32);
                passages.clear();
                passages
                    .extend(head[arcs.clone()].iter().map(|&after| junctions.passage(graph, id as u32, after, onward)));
                for ((profile, &index), [totals, ids, turns]) in profiles.iter().zip(indices).zip(&mut outputs) {
                    let (total, basis) = road_cost(graph, profile, (bases, index), id, &road)?;
                    (totals[id - start], ids[id - start]) = (total, basis);
                    let wa = bases.value(basis);
                    for (arc, passage) in arcs.clone().zip(&passages) {
                        let after = head[arc];
                        let wb = bases.get(index, roads.way_row(after as usize), roads.reversed(after as usize));
                        let cost = transition(graph, profile, (wa, wb), id as u32, after, passage);
                        turns[arc - first[start] as usize] = narrow(cost)?;
                    }
                }
            }
            Ok::<_, String>(())
        });
        // The first error in chunk order; rayon skips the chunks after it that have not started.
        if let Some(Err(error)) = results.find_first(Result::is_err) {
            return Err(error);
        }
    }
    Ok(costs)
}

/// Gives each way-bases ID of `costs` the ID of its basis in `dictionary`: each new basis in
/// profile order and road order.
pub(crate) fn renumber(costs: &mut [RoadCosts], bases: &WayBases, dictionary: &mut Dictionary) -> Result<(), String> {
    for costs in costs {
        for id in costs.bases.values_mut() {
            if let Some(basis) = bases.value(*id) {
                *id = dictionary.insert(basis)?;
            }
        }
    }
    Ok(())
}

/// The costs of one profile from the passes of the bake, for a test.
pub struct Costing<'a> {
    graph: &'a Graph,
    profile: &'a Profile,
    dictionary: &'a Dictionary,
    topology: Topology,
    junctions: Junctions,
    /// The total cost of each road; `u32::MAX` where the profile excludes it.
    pub totals: Column<u32>,
    /// The dictionary index of the exact factors that each road's curve compiles from; 0 where
    /// the profile excludes it.
    pub bases: Column<u32>,
}

impl<'a> Costing<'a> {
    /// Each road takes the basis of its way and direction from `bases`. Adds each new cost basis
    /// to `dictionary`, in road order.
    pub fn new(
        graph: &'a Graph,
        profile: &'a Profile,
        bases: &WayBases,
        dictionary: &'a mut Dictionary,
    ) -> Result<Self, String> {
        profile.validate()?;
        check_nodes(graph)?;
        let topology = Topology::new(&graph.roads, graph.points.len())?;
        let junctions = Junctions::new(graph);
        let mut costs = road_pass(graph, &topology, std::slice::from_ref(profile), bases, &junctions, 1)?;
        renumber(&mut costs, bases, dictionary)?;
        let RoadCosts { totals, bases, .. } = costs.pop().expect("one profile");
        Ok(Self { graph, profile, dictionary, topology, junctions, totals, bases })
    }

    /// The exact factors of `road`, or `None` where the profile excludes it.
    pub fn basis(&self, road: u32) -> Option<CostBasis> {
        self.dictionary.get(self.bases.values()[road as usize])
    }

    pub fn transition(&self, before: u32, after: u32) -> Option<u64> {
        let onward = junction::onward(self.graph, &self.topology, before);
        let passage = self.junctions.passage(self.graph, before, after, onward);
        transition(self.graph, self.profile, (self.basis(before), self.basis(after)), before, after, &passage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{Builder, Id, Relations, Table, Tags, WayFacts, Ways};
    use planner_router::{
        cost::RoadCost,
        model::{Point, Road, Surface, NO_ELEVATION},
    };

    fn road(shape: Vec<Point>) -> Road {
        Road {
            from: 0,
            to: 1,
            way: 1,
            reversed: false,
            length_m: shape.windows(2).map(|p| p[0].distance(p[1])).sum::<f64>().round() as u32,
            ascent_m: 0,
            descent_m: 0,
            surface: Surface::Paved,
            class: 1,
            access: BIKE,
            difficulty: 255,
            hiking_difficulty: None,
            structure: false,
            shape,
        }
    }
    fn cost(road: &Road, name: &str) -> RoadCost {
        let profile = Profile::presets().into_iter().find(|p| p.name == name).unwrap();
        CostBasis { factor: 1.0, fall: 0.0, ferry: false }.compile(road, &profile).unwrap()
    }
    fn point(lon: i32, elevation: f32) -> Point {
        Point { lat: 0, lon, elevation }
    }

    /// Way 1.
    fn way(nodes: &[i64], tags: &[(&str, &str)]) -> Table<Ways> {
        ways(&[(1, nodes)], tags)
    }

    fn ways(ways: &[(i64, &[i64])], tags: &[(&str, &str)]) -> Table<Ways> {
        let mut builder = Builder::<Ways>::default();
        for &(id, nodes) in ways {
            builder.push(id, nodes, &Tags::from_pairs(tags.iter().copied()));
        }
        builder.finish().0
    }

    /// `graph` with each road linked to its way, and the cycle route ranks of its relations.
    fn linked(graph: &Graph) -> Graph {
        let mut graph = graph.clone();
        graph.link_ways();
        let ranks = signs::ROUTES.map(|kinds| crate::osm::route_ranks(&graph.osm.relations, kinds).collect::<Vec<_>>());
        let facts = graph.osm.ways.iter().map(|way| {
            let mut facts = way.facts;
            for (bit, ranks) in ranks.iter().enumerate() {
                if let Some((_, ranks)) = ranks.iter().find(|(id, _)| *id == way.id) {
                    facts.sign(1 << bit, *ranks);
                }
            }
            facts
        });
        let facts = facts.collect();
        graph.osm.ways.set_facts(facts);
        graph
    }

    fn costing<'a>(graph: &'a Graph, profile: &'a Profile, dictionary: &'a mut Dictionary) -> Costing<'a> {
        let bases = way_bases(graph, std::slice::from_ref(profile)).unwrap();
        Costing::new(graph, profile, &bases, dictionary).unwrap()
    }

    type Route<'a> = (i64, Vec<(&'a str, &'a str)>, Vec<(Id, &'a str)>);

    fn relations(routes: &[&Route]) -> Table<Relations> {
        let mut relations = Builder::<Relations>::default();
        for (id, tags, members) in routes {
            relations.push(*id, &Tags::from_pairs(tags.iter().copied()), members.iter().copied());
        }
        relations.finish().0
    }

    #[test]
    fn a_signed_cycle_route_takes_the_class_preference_away_only_where_the_rider_cycles() {
        let shape = vec![point(0, 0.0), point(1000, 0.0)];
        let template = Road { access: BIKE | FOOT | PUSH, ..road(shape.clone()) };
        let mut graph = Graph {
            points: shape.iter().copied().collect(),
            node_ids: [0, 1].into_iter().collect(),
            node_access: Column::filled(2, BIKE | FOOT | PUSH),
            roads: [template.clone()].into_iter().collect(),
            ..Graph::default()
        };
        let set = |graph: &mut Graph, road: Road| graph.roads = [road].into_iter().collect();
        graph.osm.ways = way(&[0, 1], &[("highway", "residential")]);
        let profiles = Profile::presets();
        let cost = |graph: &Graph, name: &str| {
            let profile = profiles.iter().find(|p| p.name == name).unwrap();
            costing(&linked(graph), profile, &mut Dictionary::default()).totals.values()[0]
        };
        let ordinary = cost(&graph, "touring");
        let walking = cost(&graph, "hiking");
        // The same road with the class of a cycleway has no class preference.
        set(&mut graph, Road { class: 0, ..template.clone() });
        let floor = cost(&graph, "touring");
        set(&mut graph, template.clone());
        let mut previous = cost(&graph, "gravel");
        let route = |network| vec![("type", "route"), ("route", "bicycle"), ("network", network)];
        let mut local: Route = (10, route(""), vec![(Id::Way(1), "")]);
        for network in ["", "lcn", "rcn", "ncn", "icn"] {
            local.1 = route(network);
            graph.osm.relations = relations(&[&local]);
            // Touring pays no class preference at any level; gravel pays less of it at each level.
            assert!(floor < ordinary);
            assert_eq!(cost(&graph, "touring"), floor);
            let preferred = cost(&graph, "gravel");
            assert!(preferred < previous);
            assert_eq!(cost(&graph, "hiking"), walking);
            previous = preferred;
        }
        let parent =
            (20, vec![("type", "superroute"), ("route", "bicycle"), ("network", "icn")], vec![(Id::Relation(10), "")]);
        local.1 = route("lcn");
        local.2.push((Id::Relation(20), ""));
        graph.osm.relations = relations(&[&local, &parent]);
        assert_eq!(cost(&graph, "gravel"), previous);
        let gravel = profiles.iter().find(|p| p.name == "gravel").unwrap();
        let tags = Tags::from_pairs([("highway", "residential")]);
        let least = suitability::way(&template, &tags, Default::default(), gravel).unwrap().minimum_factor;
        assert!(f64::from(previous) > least * f64::from(template.length_m));
        local.1.push(("state", "proposed"));
        graph.osm.relations = relations(&[&local, &parent]);
        assert_eq!(cost(&graph, "touring"), ordinary);
        local.1.pop();
        for role in ["forward", "backward"] {
            local.2[0].1 = role;
            graph.osm.relations = relations(&[&local, &parent]);
            for reversed in [false, true] {
                set(&mut graph, Road { reversed, ..template.clone() });
                let against = role == if reversed { "forward" } else { "backward" };
                assert_eq!(cost(&graph, "touring") == ordinary, against, "{role}, reversed {reversed}");
            }
        }
        set(&mut graph, template.clone());
        local.2[0].1 = "";
        graph.osm.relations = relations(&[&local, &parent]);
        // The sign takes no traffic away: a signed main road costs more than a quiet road with no
        // route, so touring leaves the main road for it. A national route has a good reason for one.
        set(&mut graph, Road { class: 2, ..template.clone() });
        graph.osm.ways = way(&[0, 1], &[("highway", "primary"), ("maxspeed", "90")]);
        let national = cost(&graph, "touring");
        graph.osm.relations = relations(&[&local]);
        let main = cost(&graph, "touring");
        assert!(main > 2 * ordinary && cost(&graph, "road") > floor);
        assert!(ordinary < national && 3 * national < 2 * main);
        graph.osm.ways = way(&[0, 1], &[("highway", "residential")]);
        set(&mut graph, Road { access: FOOT | PUSH, ..template });
        let pushing = cost(&graph, "touring");
        graph.osm.relations = Table::default();
        assert_eq!(cost(&graph, "touring"), pushing);
    }

    #[test]
    fn touring_pays_a_tenth_of_the_surface_on_a_signed_route_or_a_way_made_for_cycling() {
        let factor = |tags: &[(&str, &str)], class, rank, name: &str| {
            let ways = way(&[0, 1], tags);
            let surface = crate::source::surface_byte(Surface::Gravel);
            let access = [BIKE | FOOT | PUSH; 2];
            let facts = WayFacts {
                routable: 1,
                class,
                surface,
                access,
                difficulty: 255,
                ranks: [rank, 0],
                ..ways.row(0).facts
            };
            let profile = Profile::presets().into_iter().find(|p| p.name == name).unwrap();
            let way = Way { facts, ..ways.row(0) };
            [false, true].map(|reversed| way_basis(&way, reversed, &profile).unwrap().factor)
        };
        let near = |found: f64, expected: f64| (found - expected).abs() < 1e-9;
        let path = [("highway", "path"), ("bicycle", "designated"), ("surface", "gravel")];
        let track = [("highway", "track"), ("surface", "gravel")];
        // A designated path has the class of a cycleway, so only the surface is left: 1 + 0.6 × 0.1.
        assert!(factor(&path, 4, 0, "touring").into_iter().all(|found| near(found, 1.06)));
        assert!(factor(&path, 4, 2, "touring").into_iter().all(|found| near(found, 1.06)));
        // A signed route vouches for a track in its direction only; 1.92 is gravel times the class.
        let [along, against] = factor(&track, 3, 2, "touring");
        assert!(near(along, 1.06) && near(against, 1.6 * 1.2));
        assert!(factor(&track, 3, 0, "touring").into_iter().all(|found| near(found, 1.6 * 1.2)));
        // A designated track and a cycleway are made for cycling too; the track keeps its class.
        let designated = [&track[..], &[("bicycle", "designated")]].concat();
        assert!(factor(&designated, 3, 0, "touring").into_iter().all(|found| near(found, 1.06 * 1.2)));
        let cycleway = [("highway", "cycleway"), ("surface", "gravel")];
        assert!(factor(&cycleway, 0, 0, "touring").into_iter().all(|found| near(found, 1.06)));
        // Gravel is the surface of the gravel profile: only the class of a cycleway costs it.
        assert!(factor(&path, 4, 0, "gravel").into_iter().all(|found| near(found, 1.1)));
        assert!(factor(&track, 3, 0, "gravel").into_iter().all(|found| near(found, 1.0)));
        assert!(near(factor(&track, 3, 2, "gravel")[0], 1.0));
        // A rough surface on a signed route still costs the gravel profile in full.
        let rough = [("highway", "track"), ("surface", "gravel"), ("smoothness", "very_bad")];
        assert!(near(factor(&rough, 3, 2, "gravel")[0], 1.8));
        assert!(near(factor(&rough, 3, 2, "touring")[0], 1.0 + (1.6 * 2.5 - 1.0) * 0.1));
    }

    #[test]
    fn elevation_threshold_is_directional_and_invariant_to_linear_sampling() {
        let gentle = road(vec![point(0, 100.0), point(10_000, 90.0)]);
        assert_eq!(cost(&gentle, "road").total(), gentle.length_m as u64);
        let descent = road(vec![point(0, 100.0), point(10_000, 0.0)]);
        let expected = (descent.length_m as f64 + (100.0 - 1111.95 * 0.015) * 60.0).round() as u64;
        assert_eq!(cost(&descent, "road").total(), expected);
        let dense = road((0..=100).map(|i| point(i * 100, 100.0 - i as f32)).collect());
        assert_eq!(cost(&dense, "road").total(), expected);
        let ascent = road(descent.shape.iter().rev().copied().collect());
        assert_eq!(cost(&ascent, "road").total(), ascent.length_m as u64);
        assert_eq!(cost(&ascent, "road/less-climbing").total(), expected);
        let unknown = road(vec![point(0, NO_ELEVATION), point(10_000, 0.0)]);
        assert_eq!(cost(&unknown, "road").total(), unknown.length_m as u64);
    }

    #[test]
    fn pushing_obeys_pedestrian_turn_restrictions_on_roads_and_at_crossings() {
        let points = [point(0, 0.0), point(1000, 0.0), point(2000, 0.0)];
        let roads = [road(points[..2].to_vec()), Road { from: 1, to: 2, way: 2, ..road(points[1..].to_vec()) }];
        let mut graph = Graph {
            node_ids: [0, 1, 2].into_iter().collect(),
            node_access: Column::filled(3, BIKE | FOOT | PUSH),
            roads: roads.iter().cloned().collect(),
            points: points.iter().copied().collect(),
            forbidden_foot: [crate::Turn { from: 0, to: 1 }].into_iter().collect(),
            ..Graph::default()
        };
        graph.osm.ways = ways(&[(1, &[0, 1]), (2, &[1, 2])], &[("highway", "residential")]);
        for profile in Profile::presets().into_iter().filter(|p| ["road", "touring"].contains(&p.name.as_str())) {
            let transition =
                |graph: &Graph| costing(&linked(graph), &profile, &mut Dictionary::default()).transition(0, 1);
            assert!(transition(&graph).is_some());
            for edge in 0..2 {
                let mut pushed = roads.clone();
                pushed[edge].access = FOOT | PUSH;
                graph.roads = pushed.into_iter().collect();
                assert!(transition(&graph).is_none());
            }
            graph.roads = roads.iter().cloned().collect();
            graph.node_access.values_mut()[1] = FOOT | PUSH;
            assert!(transition(&graph).is_none());
            graph.node_access.values_mut()[1] = BIKE | FOOT | PUSH;
        }
    }

    #[test]
    fn a_way_that_may_be_shut_costs_an_entry_and_the_walk_back() {
        let points = [point(0, 0.0), point(1000, 0.0), point(2000, 0.0), point(3000, 0.0)];
        let roads = [0, 1, 2].map(|i| Road {
            from: i,
            to: i + 1,
            way: i64::from(i) + 1,
            access: BIKE | FOOT | PUSH,
            ..road(points[i as usize..i as usize + 2].to_vec())
        });
        let graph = |tags: [&[(&str, &str)]; 3], signed: bool| {
            let mut graph = Graph {
                node_ids: [0, 1, 2, 3].into_iter().collect(),
                node_access: Column::filled(4, BIKE | FOOT | PUSH),
                roads: roads.iter().cloned().collect(),
                points: points.iter().copied().collect(),
                ..Graph::default()
            };
            let mut ways = Builder::<Ways>::default();
            for (i, more) in (0..).zip(tags) {
                let tags = [&[("highway", "residential")], more].concat();
                ways.push(i + 1, &[i, i + 1], &Tags::from_pairs(tags));
            }
            graph.osm.ways = ways.finish().0;
            if signed {
                let route = |kind| vec![("type", "route"), ("route", kind)];
                let members: Vec<_> = [1, 2, 3].map(|way| (Id::Way(way), "")).into();
                let routes = [(10, route("bicycle"), members.clone()), (11, route("hiking"), members)];
                graph.osm.relations = relations(&routes.each_ref());
            }
            linked(&graph)
        };
        let private: &[_] = &[("access", "private")];
        for name in ["touring", "road", "hiking"] {
            let profile = Profile::presets().into_iter().find(|p| p.name == name).unwrap();
            // The cost of each road, and of the two turns.
            let priced = |graph: &Graph| {
                let mut dictionary = Dictionary::default();
                let costing = costing(graph, &profile, &mut dictionary);
                let totals = costing.totals.values().to_vec();
                (totals, [(0, 1), (1, 2)].map(|(a, b)| costing.transition(a, b).unwrap()))
            };
            let near = |found: u32, expected: f64| (f64::from(found) - expected).abs() <= 1.0;
            for (signed, entry, factor) in [(false, 1750, 1.7), (true, 250, 1.1)] {
                let (open, _) = priced(&graph([&[]; 3], signed));
                // Two private ways in a row are one stretch, and leaving it costs nothing.
                let (totals, turns) = priced(&graph([&[], private, private], signed));
                assert!(near(totals[1], f64::from(open[1]) * factor), "{name}, signed {signed}");
                assert_eq!((totals[0], turns), (open[0], [entry, 0]), "{name}, signed {signed}");
                assert_eq!(priced(&graph([private, &[], &[]], signed)).1, [0, 0]);
            }
            // A farm road is open, and `use_sidepath` sends the mode to the way beside the road.
            let (open, _) = priced(&graph([&[]; 3], false));
            let farm: &[_] = &[("access", "agricultural;forestry")];
            assert_eq!(priced(&graph([&[], farm, &[]], false)), (open.clone(), [0, 0]), "{name}");
            let beside: &[_] = &[("bicycle", "use_sidepath"), ("foot", "use_sidepath")];
            let (totals, turns) = priced(&graph([&[], beside, &[]], false));
            assert!(near(totals[1], f64::from(open[1]) * 3.0) && turns == [0, 0], "{name}");
            let mut gated = graph([&[]; 3], false);
            gated.node_risks.values_mut()[1] =
                Risk::of(&[(BIKE | FOOT, Closure { kind: Kind::Locked, condition: String::new() })]).0;
            assert_eq!(priced(&gated), (open, [3000, 0]), "{name}");
        }
        // Each way has the chance of the mode that the rider uses on it: riding is open, pushing private.
        let walk: &[_] = &[("bicycle", "yes"), ("foot", "private")];
        let mut mixed = graph([walk, walk, &[]], false);
        mixed.roads.access.values_mut()[1] = FOOT | PUSH;
        let touring = Profile::presets().into_iter().find(|p| p.name == "touring").unwrap();
        assert_eq!(costing(&mixed, &touring, &mut Dictionary::default()).transition(0, 1), Some(1750));
        // A rider gets off at a gate that is locked for riding alone.
        let mut gate = graph([&[]; 3], false);
        gate.node_access.values_mut()[1] = FOOT | PUSH;
        gate.node_risks.values_mut()[1] =
            Risk::of(&[(BIKE, Closure { kind: Kind::Locked, condition: String::new() })]).0;
        assert_eq!(costing(&gate, &touring, &mut Dictionary::default()).transition(0, 1), Some(0));
    }

    #[test]
    fn a_signed_trail_stays_open_one_grade_above_the_limit() {
        let shape = vec![point(0, 0.0), point(1000, 0.0)];
        let costs = |grade: u8, signed: bool| {
            let access = BIKE | FOOT | PUSH;
            let trail = Road { class: 4, access, hiking_difficulty: Some(grade), ..road(shape.clone()) };
            let mut graph = Graph {
                points: shape.iter().copied().collect(),
                node_ids: [0, 1].into_iter().collect(),
                node_access: Column::filled(2, BIKE | FOOT | PUSH),
                roads: [trail].into_iter().collect(),
                ..Graph::default()
            };
            graph.osm.ways = way(&[0, 1], &[("highway", "path")]);
            if signed {
                let route = (10, vec![("type", "route"), ("route", "hiking")], vec![(Id::Way(1), "")]);
                graph.osm.relations = relations(&[&route]);
            }
            let profile = Profile::presets().into_iter().find(|p| p.name == "hiking").unwrap();
            costing(&linked(&graph), &profile, &mut Dictionary::default()).totals.values()[0]
        };
        assert_eq!(costs(3, true), costs(2, true));
        assert_eq!([costs(3, false), costs(4, true)], [u32::MAX; 2]);
    }

    #[test]
    fn a_signed_route_halves_the_cost_of_fast_traffic_and_an_mtb_route_draws_the_mtb_only() {
        let cost = |tags: &[(&str, &str)], class, kind, name: &str| {
            let shape = vec![point(0, 0.0), point(1000, 0.0)];
            let mut graph = Graph {
                points: shape.iter().copied().collect(),
                node_ids: [0, 1].into_iter().collect(),
                node_access: Column::filled(2, BIKE | FOOT | PUSH),
                roads: [Road { class, ..road(shape) }].into_iter().collect(),
                ..Graph::default()
            };
            graph.osm.ways = way(&[0, 1], tags);
            let route = (10, vec![("type", "route"), ("route", kind)], vec![(Id::Way(1), "")]);
            graph.osm.relations = relations(&[&route]);
            let profile = Profile::presets().into_iter().find(|p| p.name == name).unwrap();
            costing(&linked(&graph), &profile, &mut Dictionary::default()).totals.values()[0]
        };
        let main = |speed, kind| cost(&[("highway", "primary"), ("maxspeed", speed)], 2, kind, "touring");
        let extra = |kind| f64::from(main("90", kind)) / f64::from(main("50", kind));
        assert!(extra("bicycle") > 2.0 && extra("hiking") > 1.5 * extra("bicycle"), "{}", extra("hiking"));
        let laned = [("highway", "primary"), ("maxspeed", "90"), ("cycleway:both", "lane")];
        assert!(cost(&laned, 2, "bicycle", "touring") < main("90", "bicycle") / 2);
        let track = [("highway", "track")];
        assert!(cost(&track, 3, "mtb", "mtb") < cost(&track, 3, "hiking", "mtb"));
        assert_eq!(cost(&track, 3, "mtb", "gravel"), cost(&track, 3, "hiking", "gravel"));
    }

    #[test]
    fn a_hiking_trail_that_falls_steeply_costs_a_rider_the_fall_beyond_the_slope() {
        let slope = |far: f32| road(vec![point(0, 100.0), point(1000, 100.0 - far)]);
        let extra = |road: &Road, name: &str, tags: &[(&str, &str)]| {
            let mut graph = Graph {
                points: road.shape.iter().copied().collect(),
                node_ids: [0, 1].into_iter().collect(),
                node_access: Column::filled(2, BIKE | FOOT | PUSH),
                roads: [road.clone()].into_iter().collect(),
                ..Graph::default()
            };
            graph.osm.ways = way(&[0, 1], tags);
            let profile = Profile::presets().into_iter().find(|p| p.name == name).unwrap();
            let total =
                |graph: &Graph| costing(&linked(graph), &profile, &mut Dictionary::default()).totals.values()[0];
            let steep = total(&graph);
            graph.roads = [Road { shape: slope(0.0).shape, ..road.clone() }].into_iter().collect();
            graph.points = graph.roads.iter().next().unwrap().shape.iter().copied().collect();
            steep - total(&graph)
        };
        let trail = Road { class: 4, surface: Surface::Gravel, access: BIKE | FOOT | PUSH, ..slope(26.7) };
        let path = [("highway", "path"), ("surface", "gravel")];
        // 26.7 m over 111 m: 10 m beyond the slope.
        for (name, asphalt) in [("touring", 1.0), ("gravel", 1.6), ("gravel/more-gravel", 2.8)] {
            let price = |found: u32| (f64::from(found) / asphalt - 1200.0).abs() < 5.0;
            let found = extra(&trail, name, &path);
            assert!(price(found), "{name}: {found}");
            assert_eq!(extra(&Road { shape: slope(16.0).shape, ..trail.clone() }, name, &path), 0);
            assert_eq!(extra(&Road { difficulty: 0, ..trail.clone() }, name, &path), 0);
            let pushed = extra(&Road { access: FOOT | PUSH, ..trail.clone() }, name, &path);
            assert!(price(pushed), "{name}: {pushed}");
            for graded in [("tracktype", "grade2"), ("bicycle", "designated")] {
                assert_eq!(extra(&trail, name, &[&path[..], &[graded]].concat()), 0, "{graded:?}");
            }
            assert_eq!(extra(&Road { class: 3, ..trail.clone() }, name, &[("highway", "track")]), 0);
        }
        assert_eq!(extra(&trail, "mtb", &path), 0);
    }

    #[test]
    fn road_pays_the_turn_of_touring_and_nothing_for_a_bend_inside_a_road() {
        // Junction 1 joins 0 in the west, 2 in the east, and 3 by a road that leaves to the north
        // and bends to the east at 4.
        use crate::junction::tests::{graph, road};
        let points = [[0, 0], [0, 1000], [0, 2000], [1000, 2000], [1000, 1000]];
        let street: &[(&str, &str)] = &[("highway", "service")];
        let graph = graph(&points, &[(1, &[0, 1], street), (2, &[1, 2], street), (3, &[1, 4, 3], street)]);
        let (before, bent) = (road(&graph, 0, 1), road(&graph, 1, 3));
        let turns = ["road", "touring"].map(|name| {
            let profile = Profile::presets().into_iter().find(|p| p.name == name).unwrap();
            let mut dictionary = Dictionary::default();
            let costing = costing(&graph, &profile, &mut dictionary);
            if name == "road" {
                assert_eq!(costing.totals.values()[bent as usize], graph.roads.length_m.values()[bent as usize]);
            }
            costing.transition(before, bent)
        });
        assert_eq!(turns, [Some(130); 2]);
    }
}
