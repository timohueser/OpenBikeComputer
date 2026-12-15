//! Compile source attributes and terrain into additive routing costs.
use crate::{
    base::{narrow, Dictionary, Topology},
    column::{split_mut, Column},
    junction::{self, Junctions},
    road_bike,
    source::{Data, Way},
    suitability, Graph, CHUNK,
};
use planner_router::{
    closures::{Closure, Kind},
    cost::CostBasis,
    model::{Profile, Road, Weighting, BIKE, FOOT, PUSH},
};
use rayon::prelude::*;

/// A road that the rider may have no access to costs three times its length. An ordinary route
/// takes it only where every other way is more than three times as long as the road; a shaping
/// point on the road still takes the route through it.
const UNCERTAIN_ACCESS: f64 = 3.0;

/// Passing a node that the rider may have no access to, such as a private gate, costs as much as
/// 300 m of good road. A factor on the arriving road would cost nothing where the gate is near a
/// junction.
const UNCERTAIN_NODE: f64 = 300.0;

/// The modes that the closures of a way or a node make doubtful. Seasonal and conditional closures
/// depend on the ride, so they are not doubts. The owner decided that a farm or forest road is open
/// to a rider: its closure is a doubt for pushing and walking only.
pub fn doubts(closures: &[(u8, Closure)]) -> u8 {
    let doubted = |(modes, closure): &(u8, Closure)| match closure.kind {
        Kind::Farm => modes & !BIKE,
        kind if kind.avoided() => *modes,
        _ => 0,
    };
    closures.iter().map(doubted).fold(0, |modes, doubted| modes | doubted)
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
pub fn way_bases(osm: &Data, profiles: &[Profile]) -> Result<WayBases, String> {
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
            for row in start..ways.min(start + CHUNK) {
                let way = osm.ways.row(row);
                for reversed in [false, true] {
                    let entry = 2 * (row - start) + usize::from(reversed);
                    for (profile, ids) in profiles.iter().zip(&mut parts) {
                        let basis = way_basis(&way, reversed, profile);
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
    if !profile.permits(road) {
        return None;
    }
    let (facts, mode) = (way.facts, profile.mode(road));
    let suitability = match &profile.weighting {
        Weighting::RoadBike(_) => road_bike::way(road, &way.tags, facts.country(), mode == PUSH),
        Weighting::Weighted { .. } => suitability::way(road, &way.tags, facts.country(), profile),
    }?;
    let (mut cost, mut minimum_factor) = (suitability.basis, suitability.minimum_factor);
    let side = usize::from(road.reversed);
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
    }
    if facts.doubts[side] & mode != 0 {
        cost.factor *= UNCERTAIN_ACCESS;
    } else if matches!(road.class, 3 | 4)
        && facts.trails[side] & mode != 0
        && (profile.walking || profile.name.split('/').next() == Some("mtb"))
    {
        // Credit only the first metre of cost per metre. Roughness, grade and visibility
        // still add their full penalties, even when several signs share the same trail.
        // Walking gets less credit to limit extra climbing on a marked detour.
        let credit = if profile.walking { 0.05 } else { 0.10 };
        cost.factor -= credit * cost.factor.min(1.0);
    }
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
    if [graph.node_access.len(), graph.node_ids.len(), graph.signals.len(), graph.node_doubts.len()]
        .iter()
        .any(|&len| len != points)
    {
        return Err("Graph nodes lack source identities or access".into());
    }
    Ok(())
}

/// The cost of the turn from road `before` to road `after`, whose bases are `wa` and `wb`, or
/// `None` where the profile may not take it. A cycling profile adds `turn`, the cost of the junction
/// (`Junctions::cost`).
pub(crate) fn transition(
    graph: &Graph,
    profile: &Profile,
    (wa, wb): (Option<CostBasis>, Option<CostBasis>),
    before: u32,
    after: u32,
    turn: u64,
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
    let doubt = passes && graph.node_doubts.values()[node] & profile.mode(b) != 0;
    let mut cost = if doubt { UNCERTAIN_NODE } else { 0.0 };
    if profile.walking {
        return Some(cost as u64);
    }
    cost += turn as f64;
    if matches!(profile.weighting, Weighting::RoadBike(_)) {
        if wb.ferry && !wa.ferry {
            cost += 10_000.0;
        }
        if !pushing(a) && (pushing(b) || access & BIKE == 0) {
            cost += 300.0;
        }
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
/// parallel; a chunk reads each road and its shape and computes the cost of each junction once for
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
            let (mut road, mut junction_costs) = (Road::default(), Vec::new());
            for id in start..end {
                roads.get(id, &mut road);
                let arcs = first[id] as usize..first[id + 1] as usize;
                let onward = junction::onward(graph, topology, id as u32);
                junction_costs.clear();
                junction_costs
                    .extend(head[arcs.clone()].iter().map(|&after| junctions.cost(graph, id as u32, after, onward)));
                for ((profile, &index), [totals, ids, turns]) in profiles.iter().zip(indices).zip(&mut outputs) {
                    let (total, basis) = road_cost(graph, profile, (bases, index), id, &road)?;
                    (totals[id - start], ids[id - start]) = (total, basis);
                    let wa = bases.value(basis);
                    for (arc, &turn) in arcs.clone().zip(&junction_costs) {
                        let after = head[arc];
                        let wb = bases.get(index, roads.way_row(after as usize), roads.reversed(after as usize));
                        let cost = transition(graph, profile, (wa, wb), id as u32, after, turn);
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
        let turn = self.junctions.cost(self.graph, before, after, onward);
        transition(self.graph, self.profile, (self.basis(before), self.basis(after)), before, after, turn)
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
        CostBasis { factor: 1.0, turn: 90.0, ferry: false }.compile(road, &profile).unwrap()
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
        let ranks: Vec<_> = crate::osm::cycle_ranks(&graph.osm.relations).collect();
        let rank = |id| ranks.iter().find(|(way, _)| *way == id).map_or([0, 0], |(_, ranks)| *ranks);
        let facts = graph.osm.ways.iter().map(|way| WayFacts { ranks: rank(way.id), ..way.facts }).collect();
        graph.osm.ways.set_facts(facts);
        graph
    }

    fn costing<'a>(graph: &'a Graph, profile: &'a Profile, dictionary: &'a mut Dictionary) -> Costing<'a> {
        let bases = way_bases(&graph.osm, std::slice::from_ref(profile)).unwrap();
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
        // The traffic floor stays: a signed main road costs more than a signed quiet road. A quiet
        // road with no route pays its class, so touring leaves the signed main road for it only
        // where it is shorter.
        let quiet = cost(&graph, "touring");
        set(&mut graph, Road { class: 2, ..template.clone() });
        graph.osm.ways = way(&[0, 1], &[("highway", "primary"), ("maxspeed", "90")]);
        let main = cost(&graph, "touring");
        assert!(main > quiet && cost(&graph, "road") > quiet);
        assert!(main > quiet * 4 / 3 && main < ordinary && main > ordinary * 9 / 10);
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
    fn an_access_value_costs_a_road_three_times_and_a_node_a_fixed_charge() {
        use planner_router::closures::Kind;
        let points = [point(0, 0.0), point(1000, 0.0), point(2000, 0.0)];
        let mut graph = Graph {
            node_ids: [0, 1, 2].into_iter().collect(),
            node_access: Column::filled(3, BIKE | FOOT | PUSH),
            roads: [road(points[..2].to_vec()), Road { from: 1, to: 2, way: 2, ..road(points[1..].to_vec()) }]
                .into_iter()
                .collect(),
            points: points.iter().copied().collect(),
            ..Graph::default()
        };
        graph.osm.ways = ways(&[(1, &[0, 1]), (2, &[1, 2])], &[("highway", "residential")]);
        let closure = |kind| (BIKE, Closure { kind, condition: String::new() });
        assert_eq!(doubts(&[closure(Kind::Seasonal), closure(Kind::Conditional)]), 0);
        assert_eq!(doubts(&[closure(Kind::Discouraged)]), BIKE);
        // A farm or forest road is open to a rider; pushing and walking keep the doubt.
        let tagged = |key, value| doubts(&crate::source::closures([(key, value)].into_iter(), &["forward"]));
        assert_eq!(tagged("access", "agricultural"), FOOT | PUSH);
        assert_eq!(tagged("access", "forestry;destination"), FOOT | PUSH);
        assert_eq!(tagged("vehicle", "agricultural;forestry"), 0);
        assert_eq!(tagged("access", "private"), BIKE | FOOT | PUSH);
        let graph = linked(&graph);
        let mut doubted_graph = graph.clone();
        let facts = doubted_graph.osm.ways.iter().zip([BIKE, FOOT | PUSH]);
        let facts = facts.map(|(way, modes)| WayFacts { doubts: [modes, 0], ..way.facts }).collect();
        doubted_graph.osm.ways.set_facts(facts);
        doubted_graph.node_doubts.values_mut()[1] = BIKE;
        for name in ["touring", "road"] {
            let profile = Profile::presets().into_iter().find(|p| p.name == name).unwrap();
            let (mut a, mut b) = (Dictionary::default(), Dictionary::default());
            let open = costing(&graph, &profile, &mut a);
            let doubted = costing(&doubted_graph, &profile, &mut b);
            let total = |costing: &Costing, road: usize| costing.totals.values()[road];
            assert!(total(&doubted, 0).abs_diff(3 * total(&open, 0)) <= 2, "{name}");
            assert_eq!(total(&doubted, 1), total(&open, 1), "{name}");
            assert_eq!(doubted.transition(0, 1), open.transition(0, 1).map(|cost| cost + 300), "{name}");
        }
    }

    #[test]
    fn a_bend_coefficient_puts_the_cost_of_a_bend_on_the_curve_where_the_road_bends() {
        let a = point(0, 0.0);
        let b = point(1000, 0.0);
        let c = Point { lat: 1000, ..b };
        let bent = road(vec![a, b, c]);
        let compiled = cost(&bent, "road");
        assert_eq!(compiled.total(), bent.length_m as u64 + 90);
        let before = compiled.prefix(0.49).unwrap();
        let after = compiled.prefix(0.5).unwrap();
        assert!((92..=93).contains(&(after - before)));
        let prefixes: Vec<_> = [0.0, 0.2, 0.49, 0.5, 0.9, 1.0].iter().map(|&f| compiled.prefix(f).unwrap()).collect();
        assert_eq!(prefixes.windows(2).map(|p| p[1] - p[0]).sum::<u64>(), compiled.total());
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
        assert_eq!(turns, [Some(100); 2]);
    }
}
