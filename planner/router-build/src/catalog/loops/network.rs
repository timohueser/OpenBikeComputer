//! A circuit closes a non-tree edge with the two paths back to the trailhead.
use super::*;
use crate::{extract::Shape, risk::Risk, source::Way};
use planner_router::model::{Surface, FOOT};
use std::{cmp::Reverse, collections::BinaryHeap};

const ACCESS_M: f64 = 100.;
const SEARCH_CM: u32 = 1_250_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Access {
    Parking,
    Rail,
    Lift,
    Valley,
    Bus,
}

impl Access {
    /// Extra approach metres when choosing between nearby starts.
    pub fn penalty(self) -> u32 {
        match self {
            Self::Parking | Self::Rail => 0,
            Self::Lift => 15,
            Self::Bus | Self::Valley => 55,
        }
    }
}

#[derive(Clone)]
pub(super) struct Start {
    pub id: Id,
    pub label: String,
    pub access: Access,
    pub path: Vec<i64>,
    pub gap: f64,
}

pub(super) fn wanted(tags: &Tags) -> bool {
    places::wanted(tags)
        || tags.contains("highway", "bus_stop")
        || rail(tags)
        || matches!(tags.get("place"), Some("town" | "village" | "hamlet"))
        || tags.contains("natural", "saddle")
        || tags.contains("tourism", "viewpoint")
}

fn rail(tags: &Tags) -> bool {
    !tags.contains("station", "funicular")
        && !tags.contains("funicular", "yes")
        && (matches!(tags.get("railway"), Some("station" | "halt"))
            || (tags.contains("railway", "platform") && tags.contains("train", "yes")))
}

fn access(tags: &Tags) -> Option<(&'static str, Access)> {
    if !matches!(tags.get("access"), None | Some("yes" | "public" | "permissive"))
        || tags.iter().any(|(key, _)| key.ends_with(":conditional"))
        || !matches!(tags.get("foot"), None | Some("yes" | "public" | "designated" | "permissive"))
    {
        return None;
    }
    if tags.contains("amenity", "parking")
        && matches!(tags.get("access"), Some("public" | "yes"))
        && ["motorcar", "motor_vehicle", "vehicle"].iter().all(|k| matches!(tags.get(k), None | Some("yes" | "public")))
    {
        let label = match tags.get("fee") {
            Some("yes") => "Paid parking",
            Some("no") => "Free parking",
            _ => "Public parking",
        };
        Some((label, Access::Parking))
    } else if matches!(tags.get("aerialway"), Some("cable_car" | "gondola")) {
        Some(("Upper lift station", Access::Lift))
    } else if rail(tags) {
        Some(("Railway station", Access::Rail))
    } else if tags.contains("highway", "bus_stop") {
        Some(("Bus stop", Access::Bus))
    } else {
        None
    }
}

pub(super) fn inputs(
    pbf: &Path,
    height: &mut dyn FnMut(P) -> Result<Option<f64>, String>,
) -> Result<(Extract, Places, Vec<Start>), String> {
    let mut ids = HashMap::new();
    let mut stations = HashMap::new();
    let station = |relation: &osmpbfreader::Relation| {
        if !relation.tags.contains("public_transport", "stop_area") {
            return;
        }
        let Some(name) = relation.tags.get("name") else { return };
        for member in &relation.refs {
            if let (osmpbfreader::OsmId::Way(way), "platform") = (member.member, member.role.as_str()) {
                stations.insert(Id::Way(way.0), name.to_string());
            }
        }
    };
    let extract = crate::extract::read_with_members(pbf, &wanted, station, |id, t, ns| {
        if access(t).is_some() {
            ids.insert(id, ns.to_vec());
        }
    })?;
    let places = Places::new(&extract, height)?;
    let mut starts = Vec::new();
    let public_parking = |id| {
        extract
            .objects
            .binary_search_by_key(&id, |o| o.id)
            .ok()
            .is_some_and(|i| matches!(access(&extract.objects[i].tags), Some((_, Access::Parking))))
    };
    for object in &extract.objects {
        let Some((kind, access)) = access(&object.tags) else { continue };
        let name = tag(&object.tags, "name");
        let name = if name.is_empty() && access == Access::Rail {
            stations.get(&object.id).map_or("", String::as_str)
        } else {
            name
        };
        let mut add = |id, kind: &str, access, n| {
            let label = if name.is_empty() { kind.to_owned() } else { format!("{kind} · {name}") };
            starts.push(Start { id, label, access, path: vec![n], gap: 0. });
        };
        let nodes = match (&object.id, &object.shape) {
            (Id::Node(id), _) if access != Access::Lift => vec![*id],
            // A station marker is often on the tracks. Only shared walking nodes can start a walk.
            (Id::Way(id), _) if access == Access::Rail && object.tags.contains("railway", "platform") => {
                ids[id].clone()
            }
            (Id::Way(id), Shape::Area(_)) if access == Access::Parking => ids[id].clone(),
            (Id::Way(id), Shape::Line(line)) if access == Access::Lift => {
                let Some(top) = places.get(object.id) else { continue };
                let ns = &ids[id];
                if ns.len() != line.len() {
                    continue;
                }
                let (upper, lower) =
                    if top.at == line[0] { (ns[0], ns[ns.len() - 1]) } else { (ns[ns.len() - 1], ns[0]) };
                if top.lift.as_ref().and_then(|lift| lift.parking).is_some_and(public_parking) {
                    add(Id::Node(lower), "Valley station", Access::Valley, lower);
                }
                vec![upper]
            }
            _ => continue,
        };
        for n in nodes {
            add(object.id, kind, access, n);
        }
    }
    Ok((extract, places, starts))
}

fn regional_mark(operator: &str, symbol: &str) -> bool {
    let shape = symbol.split(':').nth(2).unwrap_or("");
    if matches!(operator, "Schwarzwaldverein" | "Schwarzwaldverein e.V.") {
        return matches!(
            shape,
            "yellow_diamond"
                | "blue_diamond"
                | "red_diamond"
                | "white_red_diamond"
                | "green_diamond"
                | "green_diamond_line"
        );
    }
    if !operator.eq_ignore_ascii_case("Club Vosgien") {
        return false;
    }
    matches!(
        shape.split_once('_'),
        Some(("red" | "blue" | "green" | "yellow", "circle" | "dot" | "triangle" | "cross" | "x" | "bar"))
    ) || (shape == "white_stripe" && symbol.ends_with("_frame"))
}

// A waymarked link between signposts can supply ways even when it is not a standalone hike.
fn marked(tags: &Tags) -> bool {
    let network = tag(tags, "network");
    if !matches!(tag(tags, "type"), "route" | "superroute")
        || !matches!(tag(tags, "route"), "foot" | "hiking")
        || !matches!(network, "lwn" | "rwn" | "nwn")
        || !tag(tags, "state").is_empty()
        || tags.contains("signed", "no")
    {
        return false;
    }
    let symbol = tag(tags, "osmc:symbol");
    let numbered = symbol
        .strip_prefix("green:green::")
        .or_else(|| symbol.strip_prefix("black:green::"))
        .and_then(|s| s.strip_suffix(":white"))
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()));
    (network == "lwn" && matches!(symbol, "yellow::yellow_diamond" | "red:white:red_bar" | "blue:white:blue_bar"))
        || numbered
        || regional_mark(tag(tags, "operator"), symbol)
}

pub(super) fn markings(osm: &Data) -> HashMap<i64, Vec<i64>> {
    let mut owners = HashMap::<_, Vec<_>>::new();
    for r in osm.relations.iter().filter(|r| marked(&r.tags)) {
        for (member, role) in r.members() {
            if let (Id::Way(id), "" | "first" | "last") = (member, role) {
                owners.entry(id).or_default().push(r.id);
            }
        }
    }
    owners
}

#[test]
fn network_links_need_a_recognized_mark() {
    let link = [("type", "route"), ("route", "hiking"), ("network", "lwn"), ("network:type", "basic_network")];
    let accepts = |extra: &[(&str, &str)]| marked(&Tags::from_pairs(link.into_iter().chain(extra.iter().copied())));
    assert!(accepts(&[("osmc:symbol", "yellow::yellow_diamond")]));
    assert!(accepts(&[("operator", "Club Vosgien"), ("osmc:symbol", "blue:white:blue_triangle")]));
    assert!(accepts(&[("operator", "Club Vosgien"), ("osmc:symbol", "red:red:white_stripe:red_frame")]));
    assert!(!accepts(&[("operator", "Schwarzwaldverein")]));
    assert!(!accepts(&[("osmc:symbol", "yellow:white:yellow_diamond")]));
    assert!(!accepts(&[("operator", "Club Vosgien"), ("osmc:symbol", "blue:white:blue_triangle"), ("signed", "no")]));
    assert!(!accepts(&[("osmc:symbol", "yellow::yellow_diamond"), ("state", "proposed")]));
}

fn walkable(w: &Way) -> bool {
    let t = &w.tags;
    w.facts.routable()
        && w.facts.access.iter().all(|m| m & FOOT != 0)
        && w.facts.doubts.iter().all(|m| m & FOOT == 0)
        && w.facts.risks.iter().all(|&risk| Risk(risk).none(FOOT))
        && matches!(
            tag(t, "highway"),
            "path"
                | "footway"
                | "track"
                | "steps"
                | "pedestrian"
                | "living_street"
                | "residential"
                | "service"
                | "unclassified"
                | "tertiary"
                | "cycleway"
        )
        && matches!(
            t.get("foot").or_else(|| t.get("access")),
            None | Some("yes" | "designated" | "permissive" | "public")
        )
        && !t.contains("area", "yes")
        && !t.contains("locked", "yes")
        && !t.iter().any(|(k, _)| {
            matches!(
                k,
                "via_ferrata_scale"
                    | "construction"
                    | "foot:conditional"
                    | "access:conditional"
                    | "oneway:foot"
                    | "foot:backward"
                    | "foot:forward"
            )
        })
}

#[derive(Clone, Copy)]
pub(super) struct Edge {
    pub to: i64,
    pub way: i64,
    pub metres: f64,
    pub surface: Surface,
    pub alpine: bool,
    pub road: bool,
}

#[derive(Default)]
pub(super) struct Graph {
    pub edges: HashMap<i64, Vec<Edge>>,
    pub points: HashMap<i64, P>,
}

impl Graph {
    /// Unsigned approaches need only the neighbourhood of marked paths.
    pub fn build(osm: &Data, owners: &HashMap<i64, Vec<i64>>, starts: Vec<Start>) -> (Self, Vec<Start>) {
        let mut graph = Self::default();
        for &id in owners.keys() {
            if let Some(way) = osm.ways.get(id).filter(walkable) {
                graph.add(&way, |_| true);
            }
        }
        for edges in graph.edges.values_mut() {
            edges.sort_unstable_by_key(|e| (e.to, e.way));
            edges.dedup_by_key(|e| e.to);
        }
        if graph.points.is_empty() {
            return (graph, vec![]);
        }
        let tile = |[x, y]: P| (x.div_euclid(2000), y.div_euclid(2000));
        let mut near = HashSet::new();
        for &p in graph.points.values() {
            let [lo, hi] = crate::facts::geometry::around(&[p], ACCESS_M);
            let ((x, y), (u, v)) = (tile(lo), tile(hi));
            for i in x..=u {
                for j in y..=v {
                    near.insert((i, j));
                }
            }
        }
        let mut links = Self::default();
        for way in osm.ways.iter() {
            if !owners.contains_key(&way.id) && walkable(&way) {
                links.add(&way, |p| near.contains(&tile(p)));
            }
        }
        let mut connected = BTreeMap::new();
        for mut start in starts {
            if !links.connect(&mut start, &graph) {
                continue;
            }
            let rank = |s: &Start| ((s.gap * 100.).round() as u32 + s.access.penalty() * 100, s.id, s.path[0]);
            let nearest = connected.entry(*start.path.last().unwrap()).or_insert_with(|| start.clone());
            if rank(&start) < rank(nearest) {
                *nearest = start;
            }
        }
        for start in connected.values() {
            for &n in &start.path {
                graph.points.entry(n).or_insert_with(|| links.points[&n]);
            }
        }
        (graph, connected.into_values().collect())
    }

    fn add(&mut self, w: &Way, keep: impl Fn(P) -> bool) {
        for (pair, ns) in w.points.windows(2).zip(w.nodes.windows(2)) {
            if pair.iter().any(|v| !v.present() || v.access & FOOT == 0 || v.closures != u32::MAX) {
                continue;
            }
            let (a, b) = ([pair[0].lon, pair[0].lat], [pair[1].lon, pair[1].lat]);
            if a == b || !keep(a) || !keep(b) {
                continue;
            }
            self.points.extend([(ns[0], a), (ns[1], b)]);
            let edge = Edge {
                to: ns[1],
                way: w.id,
                metres: distance(a, b),
                surface: w.facts.surface(),
                alpine: matches!(w.facts.hiking_difficulty(), Some(4..=6)),
                road: w.tags.contains("highway", "tertiary"),
            };
            self.edges.entry(ns[0]).or_default().push(edge);
            self.edges.entry(ns[1]).or_default().push(Edge { to: ns[0], ..edge });
        }
    }

    fn connect(&self, start: &mut Start, marked: &Graph) -> bool {
        let mut q = BinaryHeap::from([Reverse((0u32, start.path.clone()))]);
        let mut seen = HashSet::new();
        while let Some(Reverse((_, path))) = q.pop() {
            let n = *path.last().unwrap();
            if !seen.insert(n) {
                continue;
            }
            if marked.edges.contains_key(&n) {
                start.gap = path.windows(2).map(|p| distance(self.points[&p[0]], self.points[&p[1]])).sum();
                start.path = path;
                return start.gap <= ACCESS_M;
            }
            for e in self.edges.get(&n).into_iter().flatten() {
                if seen.contains(&e.to) {
                    continue;
                }
                let mut next = path.clone();
                next.push(e.to);
                let d = next.windows(2).map(|p| distance(self.points[&p[0]], self.points[&p[1]])).sum::<f64>();
                if d <= ACCESS_M {
                    q.push(Reverse(((d * 1000.) as u32, next)));
                }
            }
        }
        false
    }

    pub fn edge(&self, a: i64, b: i64) -> Edge {
        *self.edges[&a].iter().find(|e| e.to == b).unwrap()
    }

    pub fn circuits(&self, root: i64, mut visit: impl FnMut(Vec<i64>)) {
        let mut q = BinaryHeap::from([Reverse((0u32, root))]);
        let mut tree = HashMap::from([(root, (0, root))]);
        let mut nodes = vec![];
        while let Some(Reverse((cost, n))) = q.pop() {
            if tree[&n].0 != cost {
                continue;
            }
            nodes.push(n);
            for e in &self.edges[&n] {
                let weight = match e.surface {
                    Surface::Paved => 1.8,
                    Surface::Unknown => 1.16,
                    _ => 1.,
                };
                let next = cost.saturating_add((e.metres * weight * 100.).ceil() as u32);
                if next <= SEARCH_CM && tree.get(&e.to).is_none_or(|t| t.0 > next) {
                    tree.insert(e.to, (next, n));
                    q.push(Reverse((next, e.to)));
                }
            }
        }
        let arm = |n| std::iter::successors(Some(n), |&v| (v != root).then(|| tree[&v].1));
        for n in nodes {
            for e in &self.edges[&n] {
                if e.to <= n || tree[&n].1 == e.to || tree.get(&e.to).is_none_or(|t| t.1 == n) {
                    continue;
                }
                let mut path: Vec<_> = arm(n).collect();
                path.reverse();
                path.extend(arm(e.to));
                visit(path);
            }
        }
    }
}
