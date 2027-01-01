//! The place metadata and the routable ways of OSM objects, independent of drawing and graph
//! algorithms: the parts of the device ingest that the place rules own.

use crate::hours;
use crate::metadata::{self as poi, Poi};
use crate::routing::access::{self, Barrier};
use crate::routing::{RoutableWay, NO_RIDE_BACKWARD, NO_RIDE_FORWARD};
use obc_formats::obcm::{subtype_of_kind, SourceId};
use obc_pbf::bbox::to_deg;
use obc_pbf::scan::Keyed;
use std::collections::HashMap;

/// Capture a routable way's node-id sequences and µdeg coords for the nav graph. Routability is
/// tag-based ([`crate::routing::classify`]) and independent of styling. `coords` is snapped here to
/// the µdeg grid POIs and the serializer use, so edge lengths and later serialization agree.
pub fn push_routable_way(
    id: i64,
    w: &osmpbf::Way,
    refs: &[i64],
    coords: &[(f64, f64)],
    nodes: &NodeCoords,
    out: &mut Keyed<RoutableWay>,
) {
    // This is the only place tags exist, so the kind and the riding directions are captured here
    // or never.
    for way in routable_runs(w.tags(), refs, coords, nodes) {
        out.push(id, way);
    }
}

/// The routable pieces of one way. A segment that touches a [`Barrier::FootOnly`] node stays out
/// of the graph, so the way splits into the runs of segments around it and no route passes the
/// barrier.
fn routable_runs<'a>(
    tags: impl Iterator<Item = (&'a str, &'a str)> + Clone,
    refs: &[i64],
    coords: &[(f64, f64)],
    nodes: &NodeCoords,
) -> Vec<RoutableWay> {
    let Some(kind) = crate::routing::classify(tags.clone()) else { return Vec::new() };
    let no_ride = crate::routing::no_ride(|key| tags.clone().find(|&(k, _)| k == key).map(|(_, v)| v));
    if no_ride == NO_RIDE_FORWARD | NO_RIDE_BACKWARD {
        return Vec::new();
    }
    let open = |i: usize| !nodes.is_foot_only(refs[i]) && !nodes.is_foot_only(refs[i + 1]);
    let mut runs = Vec::new();
    let mut i = 0;
    while i + 1 < refs.len() {
        if !open(i) {
            i += 1;
            continue;
        }
        let start = i;
        while i + 1 < refs.len() && open(i) {
            i += 1;
        }
        let coords = coords[start..=i].iter().map(|&(x, y)| (crate::to_udeg(x), crate::to_udeg(y))).collect();
        runs.push(RoutableWay { node_ids: refs[start..=i].to_vec(), coords, kind, no_ride });
    }
    runs
}

/// Classify one node's tags; push a candidate on match.
pub fn push_node_poi<'a, I>(id: i64, tags: I, decimicro_lon: i32, decimicro_lat: i32, out: &mut Keyed<Poi>)
where
    I: IntoIterator<Item = (&'a str, &'a str)>,
{
    let tags: Vec<_> = tags.into_iter().collect();
    if tags.is_empty() {
        return;
    }
    if let Some(poi::Classification { subtype, name, raw_hours, elevation_m, population }) =
        poi::classify_linked(tags.iter().copied())
    {
        out.push(
            id,
            Poi {
                metadata: obc_formats::obcm::PoiMetadata {
                    source: obc_formats::obcm::SourceId::osm(1, id as u64),
                    approach: None,
                },
                access_nodes: vec![id],
                wikidata: tags.iter().find(|(k, _)| *k == "wikidata").map(|(_, v)| (*v).into()),
                wikipedia: tags.iter().find(|(k, _)| *k == "wikipedia").map(|(_, v)| (*v).into()),
                subtype,
                lon_udeg: crate::to_udeg(to_deg(decimicro_lon)),
                lat_udeg: crate::to_udeg(to_deg(decimicro_lat)),
                name,
                from_node: true,
                hours: raw_hours.and_then(hours::parse),
                elevation_m,
                population,
            },
        );
    }
}

/// The decimicro `(lon, lat)` of every node of a source, backed by a `Vec` sorted by id: 16 flat
/// bytes per node and a binary search, because this store is the memory floor of a large ingest.
/// A sorted PBF pushes ids in order, so [`NodeCoords::freeze`] sorts nothing there. Lookups on an
/// unfrozen store would silently miss, so freezing is the type's one rule. The few nodes whose
/// barrier a bike cannot pass ([`Barrier::FootOnly`]) are a second sorted list beside it.
#[derive(Default)]
pub struct NodeCoords {
    coords: Vec<(i64, (i32, i32))>,
    foot_only: Vec<i64>,
}

impl NodeCoords {
    #[inline]
    pub fn push<'a>(
        &mut self,
        id: i64,
        decimicro_lon: i32,
        decimicro_lat: i32,
        tags: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) {
        self.coords.push((id, (decimicro_lon, decimicro_lat)));
        let barrier = tags.into_iter().find(|(k, _)| *k == "barrier").map(|(_, v)| v);
        if access::barrier(barrier) == Barrier::FootOnly {
            self.foot_only.push(id);
        }
    }

    /// End the fill phase. On a duplicate id the first location wins.
    pub fn freeze(&mut self) {
        if !self.coords.is_sorted_by_key(|n| n.0) {
            self.coords.sort_by_key(|n| n.0);
        }
        self.coords.dedup_by_key(|n| n.0);
        self.coords.shrink_to_fit();
        self.foot_only.sort_unstable();
        self.foot_only.dedup();
    }

    #[inline]
    pub fn get(&self, id: i64) -> Option<(i32, i32)> {
        self.coords.binary_search_by_key(&id, |n| n.0).ok().map(|i| self.coords[i].1)
    }

    pub fn contains(&self, id: i64) -> bool {
        self.get(id).is_some()
    }

    /// Whether the node is a barrier that a bike cannot pass.
    pub fn is_foot_only(&self, id: i64) -> bool {
        self.foot_only.binary_search(&id).is_ok()
    }

    /// Add a later frozen source's nodes that this one does not have, so the first source wins,
    /// barrier and all.
    pub fn merge(&mut self, mut later: NodeCoords) {
        later.foot_only.retain(|&id| !self.contains(id));
        self.foot_only.extend(later.foot_only);
        self.foot_only.sort_unstable();
        if self.coords.is_empty() {
            self.coords = later.coords;
            return;
        }
        let earlier = std::mem::take(&mut self.coords);
        let mut merged = Vec::with_capacity(earlier.len() + later.coords.len());
        let (mut a, mut b) = (earlier.into_iter().peekable(), later.coords.into_iter().peekable());
        while let (Some(x), Some(y)) = (a.peek(), b.peek()) {
            match x.0.cmp(&y.0) {
                std::cmp::Ordering::Less => merged.extend(a.next()),
                std::cmp::Ordering::Equal => _ = b.next(),
                std::cmp::Ordering::Greater => merged.extend(b.next()),
            }
        }
        merged.extend(a.chain(b));
        self.coords = merged;
    }
}

/// Resolve a way's node refs to degree coordinates. `None` if any node is missing, and the caller
/// then drops the way (osmium's `InvalidLocationError`).
pub fn resolve_coords(refs: &[i64], nodes: &NodeCoords) -> Option<Vec<(f64, f64)>> {
    let mut coords = Vec::with_capacity(refs.len());
    for &r in refs {
        let (dx, dy) = nodes.get(r)?;
        coords.push((to_deg(dx), to_deg(dy)));
    }
    Some(coords)
}

/// Classify a way's place metadata independently of drawing styles.
pub fn push_way_poi(w: &osmpbf::Way, refs: &[i64], coords: &[(f64, f64)], pois: &mut Keyed<Poi>) {
    let tags: HashMap<&str, &str> = w.tags().collect();
    let is_closed = refs.len() >= 2 && refs.first() == refs.last();
    if is_closed || tags.contains_key("wikidata") || tags.contains_key("wikipedia") {
        if let Some(poi::Classification { subtype, name, raw_hours, elevation_m, population }) =
            poi::classify_linked(tags.iter().map(|(&k, &v)| (k, v)))
                .filter(|p| p.subtype != obc_formats::obcm::SUMMIT_SUBTYPE_ID)
        {
            let (cx, cy) = if is_closed { crate::ring_centroid(coords) } else { coords[0] };
            let subtype = if is_closed { subtype } else { 0 };
            pois.push(
                w.id(),
                Poi {
                    metadata: obc_formats::obcm::PoiMetadata {
                        source: obc_formats::obcm::SourceId::osm(2, w.id() as u64),
                        approach: None,
                    },
                    access_nodes: refs.to_vec(),
                    wikidata: tags.get("wikidata").map(|v| (*v).into()),
                    wikipedia: tags.get("wikipedia").map(|v| (*v).into()),
                    subtype,
                    lon_udeg: crate::to_udeg(cx),
                    lat_udeg: crate::to_udeg(cy),
                    name,
                    from_node: false,
                    hours: raw_hours.and_then(hours::parse),
                    elevation_m,
                    population,
                },
            );
        }
    }
}

/// Place metadata on an area relation; summit identity belongs to nodes.
pub fn relation_poi(id: i64, tags: &HashMap<&str, &str>) -> Option<Poi> {
    poi::classify(tags.iter().map(|(&k, &v)| (k, v))).filter(|p| p.subtype != obc_formats::obcm::SUMMIT_SUBTYPE_ID).map(
        |p| Poi {
            metadata: obc_formats::obcm::PoiMetadata {
                source: obc_formats::obcm::SourceId::osm(3, id as u64),
                approach: None,
            },
            access_nodes: Vec::new(),
            wikidata: tags.get("wikidata").map(|v| (*v).into()),
            wikipedia: tags.get("wikipedia").map(|v| (*v).into()),
            subtype: p.subtype,
            lon_udeg: 0,
            lat_udeg: 0,
            name: p.name,
            from_node: false,
            hours: p.raw_hours.and_then(hours::parse),
            elevation_m: p.elevation_m,
            population: p.population,
        },
    )
}

/// The lift lines that riders take and the outlines of the aerialway station areas: what it takes to
/// tell a cable car station from a station of a drag lift or a goods lift.
#[derive(Default)]
pub struct Lifts {
    /// The points of the rider lifts, sorted.
    points: Vec<(i32, i32)>,
    stations: HashMap<SourceId, Vec<Vec<(i32, i32)>>>,
}

/// A way that [`Lifts`] needs: a rider lift, or the ring of a station area.
pub struct LiftWay {
    station: Option<SourceId>,
    points: Vec<(i32, i32)>,
}

const CABLE_CAR_STATION: u8 = subtype_of_kind("cable_car_station");

fn on_grid(coords: &[(f64, f64)]) -> Vec<(i32, i32)> {
    coords.iter().map(|&(x, y)| (crate::to_udeg(x), crate::to_udeg(y))).collect()
}

/// The part of a way in [`Lifts`], if it has one.
pub fn lift_way(w: &osmpbf::Way, refs: &[i64], coords: &[(f64, f64)]) -> Option<LiftWay> {
    let tag = |key: &str| w.tags().find(|&(k, _)| k == key).map_or("", |(_, v)| v);
    let station = tag("aerialway") == "station" && refs.first() == refs.last();
    (station || crate::kind::rider_lift(tag))
        .then(|| LiftWay { station: station.then(|| SourceId::osm(2, w.id() as u64)), points: on_grid(coords) })
}

impl Lifts {
    pub fn new(ways: Vec<LiftWay>) -> Self {
        let mut lifts = Lifts::default();
        for way in ways {
            match way.station {
                Some(source) => lifts.stations.entry(source).or_default().push(way.points),
                None => lifts.points.extend(way.points),
            }
        }
        lifts.points.sort_unstable();
        lifts
    }

    /// Add the rings, outer and inner, of an area relation.
    pub fn add_area<'a>(&mut self, poi: &Poi, rings: impl Iterator<Item = &'a [(f64, f64)]>) {
        if poi.subtype == CABLE_CAR_STATION {
            self.stations.insert(poi.metadata.source, rings.map(on_grid).collect());
        }
    }

    /// Whether `poi` is an aerialway station that no rider lift reaches: no point of a lift is the
    /// station node, or lies in or on the station area.
    pub fn misses(&self, poi: &Poi) -> bool {
        if poi.subtype != CABLE_CAR_STATION {
            return false;
        }
        let Some(rings) = self.stations.get(&poi.metadata.source) else {
            return self.points.binary_search(&(poi.lon_udeg, poi.lat_udeg)).is_err();
        };
        let west = rings.iter().flatten().map(|p| p.0).min();
        let east = rings.iter().flatten().map(|p| p.0).max();
        let (Some(west), Some(east)) = (west, east) else { return true };
        let from = self.points.partition_point(|p| p.0 < west);
        !self.points[from..].iter().take_while(|p| p.0 <= east).any(|&p| covers(rings, p))
    }
}

/// Whether `p` lies inside the even-odd area of closed rings, or on one of them.
fn covers(rings: &[Vec<(i32, i32)>], p: (i32, i32)) -> bool {
    let mut inside = false;
    for edge in rings.iter().flat_map(|ring| ring.windows(2)) {
        let [(ax, ay), (bx, by)] = [edge[0], edge[1]].map(|(x, y)| (i64::from(x - p.0), i64::from(y - p.1)));
        let cross = ax * by - bx * ay;
        if cross == 0 && ax * bx <= 0 && ay * by <= 0 {
            return true;
        }
        if (ay > 0) != (by > 0) && (cross > 0) == (by > ay) {
            inside = !inside;
        }
    }
    inside
}

/// An explicit relation link remains usable even when its place type has no table row.
pub fn relation_link(id: i64, tags: &HashMap<&str, &str>) -> poi::LandmarkLink {
    poi::LandmarkLink {
        metadata: obc_formats::obcm::PoiMetadata {
            source: obc_formats::obcm::SourceId::osm(3, id as u64),
            approach: None,
        },
        wikidata: tags.get("wikidata").map(|value| (*value).into()),
        wikipedia: tags.get("wikipedia").map(|value| (*value).into()),
        hours: tags.get("opening_hours").and_then(|value| hours::parse(value)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_covers_its_inside_and_its_edge_and_not_its_hole() {
        let square = |a: i32, b: i32| vec![(a, a), (b, a), (b, b), (a, b), (a, a)];
        let rings = [square(0, 10), square(4, 6)];
        for p in [(2, 2), (0, 0), (10, 5), (5, 0), (4, 5), (7, 9)] {
            assert!(covers(&rings, p), "{p:?}");
        }
        for p in [(5, 5), (-1, 5), (11, 10), (5, 11), (-3, 0), (12, 0)] {
            assert!(!covers(&rings, p), "{p:?}");
        }
    }

    const STILE: [(&str, &str); 1] = [("barrier", "stile")];

    /// An unsorted source still resolves, and on a duplicate id the first location wins, within a
    /// source and across a merge. A barrier belongs to the location that wins.
    #[test]
    fn node_coords_first_location_wins() {
        let mut first = NodeCoords::default();
        for (id, lon) in [(5, 50), (1, 10), (5, 51), (3, 30)] {
            first.push(id, lon, 0, []);
        }
        first.push(4, 40, 0, STILE);
        first.freeze();
        let mut later = NodeCoords::default();
        for (id, lon) in [(2, 20), (9, 90)] {
            later.push(id, lon, 0, []);
        }
        later.push(3, 31, 0, STILE);
        later.push(8, 80, 0, STILE);
        later.freeze();
        first.merge(later);
        let lons: Vec<_> = (0..10).map(|id| first.get(id).map(|c| c.0)).collect();
        assert_eq!(lons, [None, Some(10), Some(20), Some(30), Some(40), Some(50), None, None, Some(80), Some(90)]);
        assert_eq!((0..10).filter(|&id| first.is_foot_only(id)).collect::<Vec<_>>(), [4, 8]);
    }

    fn runs(tags: &[(&str, &str)], stiles: &[i64]) -> Vec<(Vec<i64>, u8)> {
        let mut nodes = NodeCoords::default();
        for id in 0..5 {
            let tags = if stiles.contains(&id) { &STILE[..] } else { &[] };
            nodes.push(id, 80_000_000 + id as i32 * 10_000, 460_000_000, tags.iter().copied());
        }
        nodes.freeze();
        let refs: Vec<i64> = (0..5).collect();
        let coords = resolve_coords(&refs, &nodes).unwrap();
        routable_runs(tags.iter().copied(), &refs, &coords, &nodes)
            .into_iter()
            .map(|way| (way.node_ids, way.no_ride))
            .collect()
    }

    #[test]
    fn one_way_rules_close_a_direction_and_an_unknown_rule_drops_the_way() {
        let road = ("highway", "residential");
        assert_eq!(runs(&[road], &[]), [((0..5).collect(), 0)]);
        assert_eq!(runs(&[road, ("oneway", "yes")], &[]), [((0..5).collect(), NO_RIDE_BACKWARD)]);
        assert_eq!(runs(&[road, ("oneway", "-1")], &[]), [((0..5).collect(), NO_RIDE_FORWARD)]);
        assert_eq!(runs(&[road, ("oneway", "yes"), ("oneway:bicycle", "no")], &[]), [((0..5).collect(), 0)]);
        assert!(runs(&[road, ("oneway", "sometimes")], &[]).is_empty());
    }

    #[test]
    fn a_foot_only_barrier_removes_the_segments_that_touch_it() {
        let track = ("highway", "track");
        assert_eq!(runs(&[track], &[2]), [(vec![0, 1], 0), (vec![3, 4], 0)]);
        assert_eq!(runs(&[track], &[0]), [(vec![1, 2, 3, 4], 0)]);
        assert_eq!(runs(&[track], &[1, 3]), []);
        let mut nodes = NodeCoords::default();
        for (id, value) in [(1, "kissing_gate"), (2, "gate"), (3, "something_new")] {
            nodes.push(id, 0, 0, [("barrier", value)]);
        }
        nodes.freeze();
        assert_eq!([1, 2, 3].map(|id| nodes.is_foot_only(id)), [true, false, false]);
    }
}
