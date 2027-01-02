use super::geometry::{polygons, rings};
use super::join::{Join, Node};
use super::store::{Blobs, Features, Sources};
use geo::Intersects;
use geo::{Geometry, Point, Polygon};
use obc_bake_work::Column;
use obc_data::engine::stage;
use osmpbfreader::{OsmId, OsmObj, Relation, Tags, WayId};
use rayon::prelude::*;
use rstar::RTree;
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    path::Path,
};

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Feature {
    pub source: OsmId,
    pub tags: Tags,
    pub geometry: Geometry,
}

impl Feature {
    pub fn tag(&self, name: &str) -> &str {
        self.tags.get(name).map(|s| s.as_str()).unwrap_or("")
    }
    pub fn name(&self) -> &str {
        self.tag("name")
    }
    pub fn road(&self) -> bool {
        matches!(self.source, OsmId::Way(_))
            && !(self.tag("highway") == "footway" && matches!(self.tag("footway"), "sidewalk" | "crossing" | "link"))
            && (!self.name().is_empty()
                || matches!(
                    self.tag("highway"),
                    "motorway"
                        | "trunk"
                        | "primary"
                        | "secondary"
                        | "tertiary"
                        | "unclassified"
                        | "residential"
                        | "road"
                        | "living_street"
                        | "pedestrian"
                ))
            && matches!(
                self.tag("highway"),
                "service"
                    | "cycleway"
                    | "path"
                    | "footway"
                    | "steps"
                    | "bridleway"
                    | "motorway_link"
                    | "primary_link"
                    | "trunk_link"
                    | "secondary_link"
                    | "tertiary_link"
                    | "residential"
                    | "track"
                    | "unclassified"
                    | "tertiary"
                    | "secondary"
                    | "primary"
                    | "living_street"
                    | "trunk"
                    | "motorway"
                    | "pedestrian"
                    | "road"
            )
    }
    pub fn address_tags(&self) -> bool {
        self.tags.keys().any(|k| k.starts_with("addr:"))
    }
}

pub fn poi(tags: &Tags) -> bool {
    let named = tags.keys().any(|k| k.as_str() == "name" || k.starts_with("name:"));
    obc_places::subtype(|key| tags.get(key).map_or("", |v| v.as_str()), true).is_some()
        || tags.iter().any(|(key, value)| match (key.as_str(), value.as_str()) {
            (_, "no") => false,
            ("amenity", "parking_space" | "parking_entrance" | "waste_disposal" | "hunting_stand") => false,
            (
                "highway",
                "turning_circle" | "mini_roundabout" | "noexit" | "crossing" | "give_way" | "stop" | "turning_loop"
                | "passing_place",
            ) => false,
            ("highway", "street_lamp" | "traffic_signals") => named,
            ("emergency", "yes" | "fire_hydrant")
            | ("healthcare" | "historic" | "military" | "tourism", "yes")
            | ("aerialway", "pylon") => false,
            ("tourism", "information") => !tags.contains_key("information"),
            ("information", "yes" | "route_marker" | "trail_blaze") => false,
            ("information", _) => tags.get("tourism").is_some_and(|v| v == "information"),
            ("leisure", "nature_reserve" | "swimming_pool" | "garden" | "common") => named,
            (
                "railway",
                "rail" | "abandoned" | "disused" | "razed" | "level_crossing" | "switch" | "signal" | "buffer_stop",
            ) => false,
            ("railway" | "building" | "natural" | "waterway", _) => named,
            (
                "amenity" | "shop" | "tourism" | "craft" | "office" | "emergency" | "historic" | "leisure" | "club"
                | "military" | "healthcare" | "aerialway" | "aeroway" | "highway" | "place" | "mountain_pass",
                _,
            ) => true,
            ("man_made", "pier" | "tower" | "bridge" | "water_tower" | "lighthouse" | "watermill" | "tunnel") => true,
            ("man_made", "works" | "dyke" | "adit") => named,
            ("addr:housename", name) => !name.trim().is_empty(),
            _ => false,
        })
}

fn wanted(tags: &Tags) -> bool {
    tags.keys().any(|k| k.starts_with("addr:"))
        || ["postal_code", "postcode", "tiger:zip_left", "tiger:zip_right"].iter().any(|k| tags.contains_key(*k))
        || poi(tags)
        || tags.contains_key("name")
        || tags.contains_key("highway")
        || tags.get("boundary").is_some_and(|v| v == "postal_code")
}

fn address_tags(mut tags: Tags) -> Tags {
    if poi(&tags) {
        tags.insert("_poi".into(), "yes".into());
    }
    if let Some(code) = ["postal_code", "postcode", "addr:postcode", "tiger:zip_left", "tiger:zip_right"]
        .into_iter()
        .find_map(|key| tags.get(key).filter(|value| !value.is_empty()).cloned())
    {
        tags.insert("addr:postcode".into(), code);
    }
    tags.into_inner()
        .into_iter()
        .filter(|(k, _)| {
            k.starts_with("contact:")
                || k.starts_with("description")
                || k.starts_with("wikipedia:")
                || k.starts_with("addr:")
                || k.starts_with("name:")
                || matches!(
                    k.as_str(),
                    "name"
                        | "alt_name"
                        | "loc_name"
                        | "int_name"
                        | "short_name"
                        | "official_name"
                        | "place"
                        | "boundary"
                        | "admin_level"
                        | "highway"
                        | "area"
                        | "building"
                        | "wikidata"
                        | "wikipedia"
                        | "postal_code"
                        | "landuse"
                        | "capital"
                        | "ISO3166-1"
                        | "ISO3166-1:alpha2"
                        | "ref"
                        | "footway"
                        | "_poi"
                        | "leisure"
                        | "natural"
                        | "water"
                        | "waterway"
                        | "mountain_pass"
                        | "historic"
                        | "amenity"
                        | "shop"
                        | "tourism"
                        | "office"
                        | "craft"
                        | "railway"
                        | "emergency"
                        | "healthcare"
                        | "club"
                        | "military"
                        | "aerialway"
                        | "aeroway"
                        | "man_made"
                        | "information"
                        | "opening_hours"
                        | "website"
                        | "phone"
                        | "cuisine"
                        | "population"
                        | "ele"
                        | "tents"
                        | "shelter_type"
                        | "drinking_water"
                        | "drinking_water:legal"
                        | "automated"
                        | "access"
                )
        })
        .collect()
}

fn line<'a>(nodes: impl ExactSizeIterator<Item = &'a Option<Node>>) -> Option<geo::LineString> {
    let mut points = Vec::with_capacity(nodes.len());
    for &node in nodes {
        let (_, [x, y]) = node?;
        points.push(geo::Coord { x: f64::from(x) / 1e7, y: f64::from(y) / 1e7 });
    }
    Some(geo::LineString(points))
}

fn relation_geometry(r: &Relation, ways: &BTreeMap<WayId, Range<usize>>, nodes: &[Option<Node>]) -> Option<Geometry> {
    let mut outer = Vec::new();
    let mut inner = Vec::new();
    for member in &r.refs {
        if let OsmId::Way(id) = member.member {
            let parts = match member.role.as_str() {
                "" | "outer" => &mut outer,
                "inner" => &mut inner,
                _ => continue,
            };
            parts.push(nodes[ways.get(&id)?.clone()].iter().collect());
        } else if member.role == "outer" || member.role == "inner" {
            return None;
        }
    }
    let convert = |parts| rings(parts)?.into_iter().map(|ring| line(ring.into_iter())).collect::<Option<Vec<_>>>();
    polygons(convert(outer)?, convert(inner)?)
}

#[derive(Default)]
pub struct Input {
    pub features: Features,
    pub associated: BTreeMap<OsmId, Vec<OsmId>>,
    pub labels: BTreeMap<OsmId, Vec<OsmId>>,
    pub incomplete_geometries: usize,
    pub nodes: usize,
    pub way_refs: usize,
}

pub fn read(path: &Path) -> Result<Input, Box<dyn std::error::Error>> {
    // Leave half of the step allowance for indexes, worker buffers and file pages.
    let budget = obc_bake_work::work::page_budget()?.0 / 2;
    let mut input = Input { features: Features::new(budget as usize), ..Input::default() };
    let run_bytes = obc_bake_work::work::sort_run_bytes()?;
    let mut join = Join::default();
    let mut relations = Vec::new();
    let mut needed = BTreeSet::new();
    // `wanted` and `address_tags` run on the decoding cores; a relation keeps its tags for the type test.
    let prepare = |object| match object {
        OsmObj::Node(mut n) => {
            let wanted = wanted(&n.tags);
            n.tags = if wanted { address_tags(n.tags) } else { Tags::new() };
            Some((OsmObj::Node(n), wanted))
        }
        OsmObj::Way(_) => None,
        OsmObj::Relation(r) => {
            let wanted = wanted(&r.tags);
            Some((OsmObj::Relation(r), wanted))
        }
    };
    super::input::read(path, prepare, |(object, wanted)| match object {
        OsmObj::Node(n) => {
            join.nodes.push((n.id.0, [n.decimicro_lon, n.decimicro_lat]));
            if wanted {
                input.features.push(Feature {
                    source: OsmId::Node(n.id),
                    geometry: Point::new(f64::from(n.decimicro_lon) / 1e7, f64::from(n.decimicro_lat) / 1e7).into(),
                    tags: n.tags,
                });
            }
        }
        OsmObj::Relation(r) if r.tags.get("type").is_some_and(|v| v == "associatedStreet") => {
            let streets: Vec<_> = r.refs.iter().filter(|m| m.role == "street").map(|m| m.member).collect();
            for m in r.refs.iter().filter(|m| m.role == "house" || m.role == "address") {
                input.associated.entry(m.member).or_default().extend(&streets);
            }
        }
        OsmObj::Relation(mut r)
            if wanted && r.tags.get("type").is_some_and(|v| v == "multipolygon" || v == "boundary") =>
        {
            input
                .labels
                .insert(OsmId::Relation(r.id), r.refs.iter().filter(|m| m.role == "label").map(|m| m.member).collect());
            for m in &r.refs {
                if let OsmId::Way(id) = m.member {
                    needed.insert(id);
                }
            }
            r.tags = address_tags(r.tags);
            relations.push(r);
        }
        _ => {}
    })?;
    input.nodes = join.nodes.len();
    stage("members");
    let mut ways = Column::default();
    let mut way_tags = Blobs::default();
    let mut members = BTreeMap::new();
    super::input::read(
        path,
        |object| {
            let OsmObj::Way(w) = object else { return None };
            let member = needed.contains(&w.id);
            let tags = wanted(&w.tags).then(|| address_tags(w.tags));
            (member || tags.is_some()).then_some((w.id, w.nodes, tags, member))
        },
        |(id, nodes, tags, member)| {
            let range = join.way(nodes.into_iter().map(|n| n.0));
            if member {
                members.insert(id, range.clone());
            }
            if let Some(tags) = tags {
                input.way_refs += range.len();
                ways.push((id, way_tags.push(&tags), range.start, range.end));
            }
        },
    )?;
    drop(needed);
    let joined = join.finish(run_bytes);
    let nodes = joined.values();
    stage("geometry");
    let endpoints = Sources::new(&input.features, |row| row.numbered);
    for chunk in ways.values().chunks(1 << 16) {
        let built: Vec<_> = chunk
            .par_iter()
            .map(|&(id, offset, start, end)| {
                let source = OsmId::Way(id);
                let refs = &nodes[start..end];
                let tags: Tags = way_tags.get(offset);
                let geometry = line(refs.iter()).filter(|l| l.0.len() >= 2).map(|l| {
                    if refs.len() >= 4
                        && refs.first() == refs.last()
                        && (!tags.contains_key("highway") || tags.get("area").is_some_and(|v| v == "yes"))
                    {
                        Geometry::Polygon(Polygon::new(l, vec![]))
                    } else {
                        Geometry::LineString(l)
                    }
                })?;
                let mut ranges = Vec::new();
                if let Geometry::LineString(line) = &geometry {
                    if tags.contains_key("addr:interpolation") {
                        let numbered: Vec<_> = refs
                            .iter()
                            .enumerate()
                            .filter_map(|(i, node)| {
                                endpoints
                                    .get(&OsmId::Node(osmpbfreader::NodeId(node.as_ref()?.0)))
                                    .map(|&j| (i, input.features.get(j)))
                            })
                            .collect();
                        let tags_at: Vec<_> = numbered.iter().map(|(i, f)| (*i, &f.tags)).collect();
                        ranges = super::interpolation::ranges(source, line, &tags, &tags_at);
                    }
                }
                Some((ranges, Feature { source, tags, geometry }))
            })
            .collect();
        for features in built {
            match features {
                Some((ranges, way)) => {
                    for range in ranges {
                        input.features.push(range);
                    }
                    input.features.push(way);
                }
                None => input.incomplete_geometries += 1,
            }
        }
    }
    drop(ways);
    drop(way_tags);
    drop(endpoints);
    for r in relations {
        if let Some(geometry) = relation_geometry(&r, &members, nodes) {
            input.features.push(Feature { source: OsmId::Relation(r.id), tags: r.tags, geometry });
        } else {
            input.incomplete_geometries += 1;
        }
    }
    drop(members);
    drop(joined);
    stage("filter");
    // A place node may also be a POI that inherits a building address.
    for i in 0..input.features.len() {
        let row = input.features.rows()[i];
        if !matches!(row.source, OsmId::Node(_)) || !row.place {
            continue;
        }
        let f = input.features.get(i);
        if ["amenity", "shop", "tourism", "office", "craft"].iter().any(|key| !f.tag(key).is_empty()) {
            let mut poi = f.into_owned();
            poi.tags.remove("place");
            input.features.push(poi);
        }
    }
    mark_lift_stations(&mut input.features);
    input.features.sort();
    let buildings = super::spatial::Spatial::new(
        input
            .features
            .rows()
            .iter()
            .enumerate()
            .filter(|(_, row)| row.address && row.polygon)
            .map(|(index, _)| super::geometry::Entry {
                index,
                envelope: super::geometry::envelope(&input.features.get(index).geometry),
            })
            .collect(),
    );
    input.features.retain(|features, i| {
        let row = &features.rows()[i];
        if row.poi || row.address || row.road || row.place || row.keep {
            return true;
        }
        if !matches!(row.source, OsmId::Node(_)) {
            return false;
        }
        let f = features.get(i);
        buildings
            .locate_in_envelope_intersecting(&super::geometry::envelope(&f.geometry))
            .any(|e| features.get(e.index).geometry.intersects(&f.geometry))
    });
    Ok(input)
}

/// Tag each `aerialway=station` on a lift that riders take with `_lift=yes`: a station node of the line, or a station
/// area that a node of the line lies in.
fn mark_lift_stations(features: &mut Features) {
    let mut points = Vec::new();
    for (i, _) in features.rows().iter().enumerate().filter(|(_, r)| r.aerialway) {
        let f = features.get(i);
        if obc_places::kind::rider_lift(|key| f.tag(key)) {
            if let Geometry::LineString(line) = &f.geometry {
                points.extend(line.0.iter().map(|c| [c.x, c.y]));
            }
        }
    }
    let lifts = RTree::bulk_load(points);
    for i in 0..features.len() {
        if !features.rows()[i].aerialway {
            continue;
        }
        let f = features.get(i);
        if f.tag("aerialway") != "station" {
            continue;
        }
        let envelope = super::geometry::envelope(&f.geometry);
        if lifts.locate_in_envelope_intersecting(&envelope).any(|&[x, y]| f.geometry.intersects(&Point::new(x, y))) {
            features.mark_lift(i);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo::{line_string, polygon};
    use osmpbfreader::{NodeId, WayId};

    fn feature(source: OsmId, tags: &[(&str, &str)], geometry: Geometry) -> Feature {
        let mut all = Tags::new();
        for (key, value) in tags {
            all.insert((*key).into(), (*value).into());
        }
        Feature { source, tags: all, geometry }
    }

    #[test]
    fn a_way_and_its_relations_share_references_without_reordering_them() {
        use osmpbfreader::{Ref, RelationId};
        let mut join = Join::default();
        join.nodes.extend(&[(1, [0, 0]), (2, [10, 0]), (3, [0, 10]), (4, [0, 0])]);
        let members = BTreeMap::from([
            (WayId(1), join.way([1, 2, 3].into_iter())),
            (WayId(2), join.way([1, 3].into_iter())),
            (WayId(3), join.way([1, 99, 3].into_iter())),
            (WayId(4), join.way([4, 3].into_iter())),
        ]);
        let joined = join.finish(32);
        let nodes = joined.values();
        let geometry = |first, second| {
            relation_geometry(
                &Relation {
                    id: RelationId(1),
                    tags: Tags::new(),
                    refs: [first, second].map(|id| Ref { member: OsmId::Way(WayId(id)), role: "outer".into() }).into(),
                },
                &members,
                nodes,
            )
        };
        assert!(geometry(1, 2).is_some());
        assert!(geometry(2, 1).is_some());
        assert!(geometry(1, 3).is_none());
        assert!(geometry(1, 4).is_none(), "coincident endpoints have different IDs");
        let way = |id| line(nodes[members[&WayId(id)].clone()].iter());
        assert_eq!(way(1).unwrap(), line_string![(x:0., y:0.), (x:1e-6, y:0.), (x:0., y:1e-6)]);
        assert!(way(3).is_none());
    }

    #[test]
    fn stations_on_a_lift_that_riders_take_are_marked() {
        let station =
            |id, x: f64| feature(OsmId::Node(NodeId(id)), &[("aerialway", "station")], Point::new(x, 0.).into());
        let mut features: Features = vec![
            feature(
                OsmId::Way(WayId(1)),
                &[("aerialway", "chair_lift")],
                line_string![(x: 0., y: 0.), (x: 1., y: 1.)].into(),
            ),
            feature(
                OsmId::Way(WayId(2)),
                &[("aerialway", "t-bar")],
                line_string![(x: 5., y: 0.), (x: 6., y: 1.)].into(),
            ),
            station(1, 0.),
            station(2, 5.),
            station(3, 0.5),
            feature(
                OsmId::Way(WayId(3)),
                &[("aerialway", "station")],
                polygon![(x: 0.9, y: 0.9), (x: 1.1, y: 0.9), (x: 1.1, y: 1.1), (x: 0.9, y: 1.1)].into(),
            ),
        ]
        .into();
        mark_lift_stations(&mut features);
        let marked: Vec<_> = features.iter().map(|f| f.tag("_lift") == "yes").collect();
        assert_eq!(marked, [false, false, true, false, false, true]);
    }
}
