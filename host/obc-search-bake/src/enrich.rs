use super::{
    countries::Codes,
    features::Input,
    geometry::{center, envelope, expanded, Entry},
    spatial::Spatial,
};
use geo::{Distance, Euclidean, Geometry, Intersects, Point};
use obc_bake_work::Column;
use obc_data::engine::stage;
use obc_formats::geo::M_PER_DEG;
use osmpbfreader::{OsmId, Tags};
use rayon::prelude::*;
use rstar::{Envelope, RTree, AABB};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

pub type Address = BTreeMap<String, String>;

fn normalized(s: &str) -> String {
    // Keep distinct parent streets apart even when their names differ only by a vowel mark.
    s.to_lowercase().nfc().filter(|&c| c.is_alphanumeric() || is_combining_mark(c)).collect()
}

fn fuzzy_area(p: Point, search: u8) -> AABB<[f64; 2]> {
    let metres = match search {
        0..=16 => 15000.,
        17..=18 => 4000.,
        19 => 2000.,
        20 => 1000.,
        _ => 500.,
    };
    let dy = metres / M_PER_DEG;
    let dx = dy / p.y().to_radians().cos().abs().max(0.01);
    AABB::from_corners([p.x() - dx, p.y() - dy], [p.x() + dx, p.y() + dy])
}

fn part(rank: u8) -> &'static str {
    match rank {
        4 => "country",
        5..=9 => "state",
        10..=12 => "county",
        13..=16 => "city",
        17..=21 => "district",
        22..=25 => "locality",
        26..=28 => "street",
        _ => "other",
    }
}

pub struct Index<'a> {
    input: &'a Input,
    policy: &'a super::policy::Policy,
    countries: Codes<'a>,
    centers: Column<Point>,
    ranks: Column<(u8, u8)>,
    areas: RTree<Entry>,
    prepared_areas: BTreeMap<usize, super::areas::Area>,
    buildings: Spatial,
    roads: Spatial,
    named_roads: BTreeMap<String, RTree<Entry>>,
    named_places: BTreeMap<String, RTree<Entry>>,
    sources: super::store::Sources,
    linked: BTreeMap<usize, usize>,
    place_boundaries: BTreeMap<usize, usize>,
    postcodes: super::postcodes::Postcodes,
    area_postcodes: HashMap<usize, String>,
    road_contexts: Column<usize>,
    contexts: super::store::Blobs,
    context_count: usize,
    stored_contexts: usize,
}

impl<'a> Index<'a> {
    pub fn new(input: &'a Input, countries: Codes<'a>, policy: &'a super::policy::Policy) -> Self {
        stage("boundary-links");
        let mut positions = Column::filled(input.features.len(), Point::default());
        let mut levels = Column::filled(input.features.len(), (0, 0));
        let centers = positions.values_mut();
        let ranks = levels.values_mut();
        centers.par_iter_mut().zip(ranks.par_iter_mut()).enumerate().for_each(|(i, (p, r))| {
            let f = input.features.get(i);
            *p = center(&f.geometry);
            *r = policy.ranks(&f, countries[i]);
        });
        let sources = super::store::Sources::new(&input.features, |row| {
            row.road || (matches!(row.source, OsmId::Node(_)) && row.place)
        });
        let nodes = RTree::bulk_load(
            input
                .features
                .rows()
                .iter()
                .enumerate()
                .filter(|(i, f)| matches!(f.source, OsmId::Node(_)) && ranks[*i].1 < 26 && f.named)
                .map(|(index, _)| Entry { index, envelope: envelope(&input.features.get(index).geometry) })
                .collect(),
        );
        let mut linked = BTreeMap::new();
        let mut linked_nodes = BTreeSet::new();
        let boundaries = RTree::bulk_load(
            input
                .features
                .rows()
                .iter()
                .enumerate()
                .filter(|(i, f)| f.boundary && (1..26).contains(&ranks[*i].1) && f.polygon)
                .map(|(index, _)| Entry { index, envelope: envelope(&input.features.get(index).geometry) })
                .collect(),
        );
        let boundary_areas: BTreeMap<_, _> = boundaries
            .iter()
            .map(|e| (e.index, super::areas::Area::new(&input.features.get(e.index).geometry)))
            .collect();
        let mut ordered: Vec<_> = input
            .features
            .rows()
            .iter()
            .enumerate()
            .filter(|(i, f)| f.boundary || ((1..26).contains(&ranks[*i].1) && f.polygon))
            .collect();
        ordered.sort_by_key(|(i, f)| (ranks[*i].0, f.source));
        for (i, _) in ordered {
            let f = input.features.get(i);
            let admin = f.tag("admin_level").parse::<u8>().unwrap_or(0);
            let parent_level = if f.tag("boundary") == "administrative" {
                boundaries
                    .locate_in_envelope_intersecting(&expanded(centers[i], 0.))
                    .filter(|e| e.index != i && countries[e.index] == countries[i])
                    .filter_map(|e| {
                        input
                            .features
                            .get(e.index)
                            .tag("admin_level")
                            .parse::<u8>()
                            .ok()
                            .filter(|level| *level > 3 && *level < admin)
                            .map(|level| (level, e.index))
                    })
                    .filter(|(_, j)| boundary_areas[j].contains(centers[i]))
                    .max_by_key(|(level, _)| *level)
                    .map(|(_, j)| ranks[j].1)
                    .unwrap_or(3)
            } else {
                3
            };
            if parent_level >= ranks[i].1 && ranks[i].1 > 0 && f.tag("boundary") == "administrative" {
                ranks[i].1 = (parent_level + 2).min(25);
            }

            let rank = ranks[i].1;
            if rank == 0 || rank >= 26 || !matches!(f.geometry, Geometry::Polygon(_) | Geometry::MultiPolygon(_)) {
                continue;
            }
            let label = input
                .labels
                .get(&f.source)
                .into_iter()
                .flatten()
                .filter_map(|id| sources.get(id))
                .find(|&&j| !input.features.get(j).tag("place").is_empty() && !linked_nodes.contains(&j))
                .copied();
            let name = normalized(f.name());
            let matched = nodes
                .locate_in_envelope_intersecting(&envelope(&f.geometry))
                .filter(|e| {
                    let n = &input.features.get(e.index);
                    // The point test is the expensive one, so it comes last.
                    !linked_nodes.contains(&e.index)
                        && ((!f.tag("wikidata").is_empty() && f.tag("wikidata") == n.tag("wikidata"))
                            || (rank == ranks[e.index].1 && name == normalized(n.name())))
                        && f.geometry.intersects(&centers[e.index])
                })
                .min_by_key(|e| e.index)
                .map(|e| e.index);
            if let Some(j) = label.or(matched) {
                centers[i] = centers[j];
                if ranks[j].1 > parent_level && ranks[j].1 < 26 {
                    ranks[i].1 = ranks[j].1;
                }
                linked.insert(i, j);
                linked_nodes.insert(j);
            } else if f.tag("boundary") == "administrative" && (4..26).contains(&ranks[i].1) {
                let rank = policy.place_rank(f.tag("place"), countries[i]);
                if rank > parent_level && rank < 26 {
                    ranks[i].1 = rank;
                }
            }
        }
        drop(nodes);
        let mut areas = Vec::new();
        for (i, f) in input.features.rows().iter().enumerate() {
            if matches!(f.source, OsmId::Node(_))
                && f.place
                && (16..24).contains(&ranks[i].1)
                && !linked_nodes.contains(&i)
                && boundaries.locate_in_envelope_intersecting(&expanded(centers[i], 0.)).any(|e| {
                    countries[e.index] == countries[i]
                        && ranks[e.index].1 == ranks[i].1
                        && boundary_areas[&e.index].contains(centers[i])
                })
            {
                ranks[i].1 += 2;
            }
        }
        drop(boundaries);
        stage("spatial-indexes");
        let mut buildings = Column::default();
        let mut roads = Column::default();
        let mut named_roads: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut named_places: BTreeMap<String, Vec<Entry>> = BTreeMap::new();
        for (index, f) in input.features.iter().enumerate() {
            let (search, rank) = ranks[index];
            let mut extent = envelope(&f.geometry);
            if (4..26).contains(&rank)
                && !f.name().is_empty()
                && !linked_nodes.contains(&index)
                && matches!(f.geometry, Geometry::Point(_) | Geometry::Polygon(_) | Geometry::MultiPolygon(_))
            {
                if matches!(f.geometry, Geometry::Point(_)) {
                    extent = fuzzy_area(centers[index], search);
                }
                areas.push(Entry { index, envelope: extent });
                if rank >= 16 {
                    for (_, name) in f
                        .tags
                        .iter()
                        .filter(|(k, _)| k.as_str() == "name" || k.starts_with("name:") || k.as_str() == "alt_name")
                    {
                        for alias in name.split(';') {
                            named_places
                                .entry(normalized(alias))
                                .or_default()
                                .push(Entry { index, envelope: envelope(&f.geometry) });
                        }
                    }
                }
            }
            if search == 30
                && ["addr:housenumber", "addr:street", "addr:place"].iter().any(|key| !f.tag(key).is_empty())
                && matches!(f.geometry, Geometry::Polygon(_) | Geometry::MultiPolygon(_))
            {
                buildings.push(Entry { index, envelope: extent });
            }
            if f.road() && (!f.name().is_empty() || !f.tag("ref").is_empty()) {
                roads.push(Entry { index, envelope: extent });
                for (_, name) in f.tags.iter().filter(|(k, _)| {
                    k.as_str() == "name"
                        || k.starts_with("name:")
                        || matches!(
                            k.as_str(),
                            "alt_name" | "official_name" | "short_name" | "loc_name" | "int_name" | "ref"
                        )
                }) {
                    for alias in name.split(';') {
                        named_roads.entry(normalized(alias)).or_default().push(index);
                    }
                }
            }
        }
        let named_roads = named_roads
            .into_iter()
            .map(|(name, roads)| {
                (
                    name,
                    RTree::bulk_load(
                        roads
                            .into_iter()
                            .map(|index| Entry { index, envelope: envelope(&input.features.get(index).geometry) })
                            .collect(),
                    ),
                )
            })
            .collect();
        let mut boundary_areas = boundary_areas;
        let prepared_areas = areas
            .iter()
            .filter(|e| input.features.rows()[e.index].polygon)
            .map(|e| {
                (
                    e.index,
                    boundary_areas
                        .remove(&e.index)
                        .unwrap_or_else(|| super::areas::Area::new(&input.features.get(e.index).geometry)),
                )
            })
            .collect();
        drop(boundary_areas);
        let mut result = Self {
            input,
            policy,
            centers: positions,
            ranks: levels,
            areas: RTree::bulk_load(areas),
            prepared_areas,
            buildings: Spatial::new(buildings),
            roads: Spatial::new(roads),
            named_roads,
            named_places: named_places.into_iter().map(|(name, entries)| (name, RTree::bulk_load(entries))).collect(),
            sources,
            place_boundaries: linked.iter().map(|(&boundary, &place)| (place, boundary)).collect(),
            linked,
            postcodes: {
                stage("postcodes");
                super::postcodes::Postcodes::new(input, &countries, policy)
            },
            countries,
            area_postcodes: HashMap::new(),
            road_contexts: Column::filled(input.features.len(), usize::MAX),
            contexts: Default::default(),
            context_count: 0,
            stored_contexts: 0,
        };
        let mut areas: Vec<_> = result.areas.iter().map(|e| e.index).collect();
        areas.sort_by_key(|&i| result.ranks.values()[i].1);
        for i in areas {
            if let Some(code) = policy
                .postcode(input.features.get(i).tag("addr:postcode"), result.countries[i])
                .or_else(|| result.context(i, false).remove("postcode"))
            {
                result.area_postcodes.insert(i, code);
            }
        }
        stage("road-context");
        // Adjacent road segments often share every address field. Intern a batch at a time
        // so we never hold all the duplicate maps while building the lookup table.
        for start in (0..input.features.len()).step_by(1 << 16) {
            let end = (start + (1 << 16)).min(input.features.len());
            let batch: Vec<_> = (start..end)
                .into_par_iter()
                .filter(|&i| input.features.rows()[i].road || (4..26).contains(&result.ranks.values()[i].1))
                .map(|i| {
                    let f = &input.features.get(i);
                    let mut context = result.context(i, true);
                    if !f.road() {
                        context.insert(part(result.ranks.values()[i].1).into(), f.name().into());
                    }
                    result.overlay(&mut context, &f.tags, result.countries[i]);
                    (i, context)
                })
                .collect();
            let mut unique = HashMap::new();
            result.context_count += batch.len();
            for (i, context) in batch {
                let offset = *unique.entry(context).or_insert_with_key(|a| result.contexts.push(a));
                result.road_contexts.values_mut()[i] = offset;
            }
            result.stored_contexts += unique.len();
        }
        result
    }

    pub fn counts(&self) -> serde_json::Value {
        serde_json::json!({
            "areas": self.areas.size(), "buildings": self.buildings.size(), "roads": self.roads.size(),
            "road_aliases": self.named_roads.values().map(RTree::size).sum::<usize>(),
            "place_aliases": self.named_places.values().map(RTree::size).sum::<usize>(),
            "contexts": self.context_count, "stored_contexts": self.stored_contexts,
        })
    }

    pub fn center(&self, i: usize) -> Point {
        self.centers.values()[i]
    }

    pub fn linked_place(&self, i: usize) -> Option<Cow<'_, super::features::Feature>> {
        self.linked.get(&i).map(|&j| self.input.features.get(j))
    }

    pub fn place_boundary(&self, i: usize) -> Option<Cow<'_, super::features::Feature>> {
        self.place_boundaries.get(&i).map(|&j| self.input.features.get(j))
    }

    pub fn address_type(&self, i: usize) -> &'static str {
        part(self.ranks.values()[i].1)
    }

    pub fn search_rank(&self, i: usize) -> u8 {
        self.ranks.values()[i].0
    }

    pub fn tags(&self, i: usize) -> Cow<'_, Tags> {
        let mut f = self.input.features.get(i);
        if self.ranks.values()[i].0 == 30
            && f.tags.contains_key("_poi")
            && !f.tags.keys().any(|k| k.starts_with("addr:") && k.as_str() != "addr:housename")
            && matches!(f.source, OsmId::Node(_))
        {
            let p = self.centers.values()[i];
            if let Some(building) = self
                .buildings
                .locate_in_envelope_intersecting(&expanded(p, 0.))
                .filter(|e| e.index != i && self.input.features.get(e.index).geometry.intersects(&p))
                .min_by_key(|e| self.input.features.rows()[e.index].source)
            {
                f = self.input.features.get(building.index);
            }
        }
        match f {
            Cow::Borrowed(f) => Cow::Borrowed(&f.tags),
            Cow::Owned(f) => Cow::Owned(f.tags),
        }
    }

    fn road_distance(&self, i: usize, geometry: &Geometry) -> f64 {
        Euclidean.distance(&self.input.features.get(i).geometry, geometry).powi(2)
    }

    fn parent(&self, i: usize, tags: &Tags) -> Option<usize> {
        // The source import has no country partitions. A parent may cross a border.
        let japanese_place = (self.countries[i] == "jp")
            .then(|| {
                ["addr:quarter", "addr:neighbourhood"]
                    .into_iter()
                    .filter_map(|key| tags.get(key))
                    .map(|s| s.as_str())
                    .collect::<String>()
            })
            .filter(|s| !s.is_empty());
        let place = japanese_place.as_deref().or_else(|| tags.get("addr:place").map(|s| s.as_str()));
        let bbox = super::geometry::bounds_geometry(&self.input.features.get(i).geometry);
        let extent = envelope(&bbox);
        let expand = |radius: f64| {
            AABB::from_corners(
                [extent.lower()[0] - radius, extent.lower()[1] - radius],
                [extent.upper()[0] + radius, extent.upper()[1] + radius],
            )
        };
        if let Some(streets) = self.input.associated.get(&self.input.features.rows()[i].source) {
            if let Some(parent) = streets
                .iter()
                .filter_map(|s| self.sources.get(s).copied())
                .filter(|&j| self.input.features.rows()[j].road)
                .min_by(|&a, &b| self.road_distance(a, &bbox).total_cmp(&self.road_distance(b, &bbox)).then(a.cmp(&b)))
            {
                return Some(parent);
            }
        }
        if let Some(name) = tags.get("addr:street") {
            if let Some(roads) = self.named_roads.get(&normalized(name)) {
                if let Some(parent) = roads.locate_in_envelope_intersecting(&expand(0.015)).min_by(|a, b| {
                    self.road_distance(a.index, &bbox)
                        .total_cmp(&self.road_distance(b.index, &bbox))
                        .then(a.index.cmp(&b.index))
                }) {
                    return Some(parent.index);
                }
            }
        }
        if let Some(places) = place.and_then(|name| self.named_places.get(&normalized(name))) {
            if let Some(parent) = places.locate_in_envelope_intersecting(&expand(0.04)).min_by(|a, b| {
                self.road_distance(a.index, &bbox)
                    .total_cmp(&self.road_distance(b.index, &bbox))
                    .then(a.index.cmp(&b.index))
            }) {
                return Some(parent.index);
            }
        }
        if (place.is_some() && !tags.contains_key("addr:street"))
            || (extent.upper()[0] - extent.lower()[0]) * (extent.upper()[1] - extent.lower()[1]) >= 0.005
        {
            let p = center(&bbox);
            return self
                .areas
                .locate_in_envelope_intersecting(&expanded(p, 0.))
                .filter(|e| (5..26).contains(&self.ranks.values()[e.index].1))
                .filter(|e| self.prepared_areas.get(&e.index).is_some_and(|a| a.contains(p)))
                .max_by_key(|e| self.ranks.values()[e.index].1)
                .map(|e| e.index);
        }
        if let Geometry::LineString(line) = &self.input.features.get(i).geometry {
            if tags.contains_key("_interpolation_range") {
                let points = [
                    super::interpolation::point(line, 0.),
                    super::interpolation::point(line, 0.5),
                    super::interpolation::point(line, 1.),
                ];
                let mut radius = 0.0005;
                while radius < 0.01 {
                    let nearest = self
                        .roads
                        .locate_in_envelope_intersecting(&expand(radius))
                        .filter(|e| Euclidean.distance(&self.input.features.get(e.index).geometry, line) <= radius)
                        .map(|e| {
                            (
                                e.index,
                                points
                                    .iter()
                                    .map(|p| Euclidean.distance(&self.input.features.get(e.index).geometry, p))
                                    .sum::<f64>(),
                            )
                        })
                        .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
                    if let Some((index, _)) = nearest {
                        return Some(index);
                    }
                    radius *= 2.;
                }
                return None;
            }
        }
        let mut radius = 0.00005;
        while radius < 0.1 {
            let nearest = self
                .roads
                .locate_in_envelope_intersecting(&expand(radius))
                .map(|e| (e.index, self.road_distance(e.index, &bbox)))
                .filter(|(_, d)| *d <= radius * radius)
                .min_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
            if let Some((index, _)) = nearest {
                return Some(index);
            }
            radius *= 2.;
        }
        None
    }

    fn context(&self, i: usize, infer_postcode: bool) -> Address {
        let f = &self.input.features.get(i);
        let p = self.centers.values()[i];
        let point = Geometry::Point(p);
        let geometry = if matches!(f.geometry, Geometry::LineString(_) | Geometry::MultiLineString(_)) {
            &f.geometry
        } else {
            &point
        };
        let maxrank = self.ranks.values()[i].1;
        let maxrank = if maxrank == 0 { 25 } else { maxrank.min(25) };
        let mut candidates: Vec<_> = self
            .areas
            .locate_in_envelope_intersecting(&envelope(geometry))
            .filter(|e| e.index != i && self.countries[e.index] == self.countries[i])
            .filter(|e| self.ranks.values()[e.index].1 < maxrank)
            .filter(|e| {
                if self.input.features.rows()[e.index].point {
                    let area = e.envelope;
                    geo::Rect::new(
                        geo::Coord { x: area.lower()[0], y: area.lower()[1] },
                        geo::Coord { x: area.upper()[0], y: area.upper()[1] },
                    )
                    .intersects(geometry)
                } else {
                    self.prepared_areas
                        .get(&e.index)
                        .map(|a| a.intersects(geometry))
                        .unwrap_or_else(|| self.input.features.get(e.index).geometry.intersects(geometry))
                }
            })
            .map(|e| {
                let (search, rank) = self.ranks.values()[e.index];
                let guess = self.input.features.rows()[e.index].point;
                let weight: f64 = match search {
                    15 if rank == 16 => 0.2,
                    16 if rank == 16 => 0.25,
                    18 if rank == 16 => 0.5,
                    _ => 1.,
                };
                let distance = Euclidean.distance(geometry, &self.centers.values()[e.index]);
                let distance = if guess {
                    distance
                } else {
                    self.prepared_areas.get(&e.index).map(|a| a.distance(p)).unwrap_or(0.) + 1e-5 * distance
                };
                (rank, guess, distance * weight, e.index)
            })
            .collect();
        candidates.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.total_cmp(&b.2)).then(a.3.cmp(&b.3)));
        let mut chosen = BTreeMap::new();
        let mut boundary: Option<usize> = None;
        let mut node_area: Option<AABB<[f64; 2]>> = None;
        for (rank, guess, _, index) in candidates {
            if chosen.contains_key(&rank) {
                continue;
            }
            if let Some(b) = boundary {
                if !self
                    .prepared_areas
                    .get(&b)
                    .map(|a| a.contains(self.centers.values()[index]))
                    .unwrap_or_else(|| self.input.features.get(b).geometry.intersects(&self.centers.values()[index]))
                {
                    continue;
                }
            }
            if guess
                && node_area.is_some_and(|area| {
                    !area.contains_point(&[self.centers.values()[index].x(), self.centers.values()[index].y()])
                })
            {
                continue;
            }
            chosen.insert(rank, index);
            if guess {
                node_area = Some(fuzzy_area(self.centers.values()[index], self.ranks.values()[index].0));
            } else {
                node_area = None;
                boundary = Some(index);
            }
        }
        let mut a = Address::new();
        for (key, value) in self.policy.country_names(self.countries[i]) {
            if key == "name" || key == "name:en" {
                a.insert(key.replacen("name", "country", 1), value.to_string());
            }
        }
        for (rank, index) in chosen.into_iter().rev() {
            let item = &self.input.features.get(index);
            let key = part(rank);
            let linked = self.linked_place(index);
            let name = linked.as_ref().map(|f| f.name()).filter(|s| !s.is_empty()).unwrap_or(item.name());
            a.entry(key.into()).or_insert_with(|| name.into());
            // These are the localized context fields consumed by the search writer.
            // Place records retain their complete name and alias tags separately.
            for (tag, name) in item.tags.iter().filter(|(k, _)| matches!(k.as_str(), "name:de" | "name:en")) {
                let lang = tag.strip_prefix("name:").unwrap();
                a.entry(format!("{key}:{lang}")).or_insert_with(|| name.to_string());
            }
            if let Some(code) = self.area_postcodes.get(&index) {
                a.entry("postcode".into()).or_insert_with(|| code.clone());
            }
        }
        if infer_postcode && !a.contains_key("postcode") {
            let geometry = if self.ranks.values()[i].1 > 25 { &point } else { &f.geometry };
            if let Some(postcode) = self.postcodes.lookup(geometry, self.countries[i]) {
                a.insert("postcode".into(), postcode.into());
            }
        }
        a
    }

    pub fn address(&self, i: usize) -> (Address, &'a str) {
        let tags = &self.tags(i);
        let parent = if self.ranks.values()[i].0 <= 27 { None } else { self.parent(i, tags) };
        let country = self.countries[parent.unwrap_or(i)];
        let offset = self.road_contexts.values()[parent.unwrap_or(i)];
        let mut a = if offset == usize::MAX { self.context(i, true) } else { self.contexts.get(offset) };
        if let Some(parent) = parent {
            if (26..29).contains(&self.ranks.values()[parent].1) {
                a.insert("street".into(), self.input.features.get(parent).name().into());
            }
            self.overlay(&mut a, &self.input.features.get(parent).tags, self.countries[parent]);
        }
        self.overlay(&mut a, tags, self.countries[i]);
        if !a.contains_key("postcode") && self.ranks.values()[i].0 > 27 {
            if let Some(postcode) = self.postcodes.lookup(&self.centers.values()[i].into(), self.countries[i]) {
                a.insert("postcode".into(), postcode.into());
            }
        }
        if let Some(code) = a.get("postcode").and_then(|s| self.policy.postcode(s, self.countries[i])) {
            a.insert("postcode".into(), code);
        }
        if !tags.contains_key("addr:street") {
            if let Some(street) = tags.get("addr:block_number").or_else(|| tags.get("addr:place")) {
                a.insert("street".into(), street.to_string());
            }
        }
        (a, country)
    }

    fn overlay(&self, a: &mut Address, tags: &Tags, country: &str) {
        overlay(a, tags);
        if let Some(code) = self.policy.postcode(tags.get("addr:postcode").map(|s| s.as_str()).unwrap_or(""), country) {
            a.insert("postcode".into(), code);
        }
    }
}

fn overlay(a: &mut Address, tags: &Tags) {
    // Interpolation endpoint tags select a parent; only the way owns output tags.
    if tags.contains_key("_inherited") {
        return;
    }
    for (key, value) in tags.iter() {
        if let Some(key) = key.strip_prefix("addr:") {
            if key == "postcode" {
                continue;
            }
            let key = match key {
                "province" => "state",
                "suburb" => "district",
                "neighbourhood" => "locality",
                _ => key,
            };
            if !value.trim().is_empty() {
                a.insert(key.into(), value.trim().into());
            }
        }
    }
}

fn numbers<'a>(tags: &'a Tags, key: &str) -> Vec<&'a str> {
    static INVALID: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let invalid = INVALID.get_or_init(|| regex::Regex::new(r"(?:^|.*,)[^\d,]{3,}(?:,.*|$)").unwrap());
    tags.get(key)
        .filter(|s| !invalid.is_match(s))
        .map(|s| {
            s.split([';', ',']).map(str::trim).filter(|s| !s.is_empty() && s.encode_utf16().count() < 20).collect()
        })
        .unwrap_or_default()
}

pub fn house_numbers(tags: &Tags) -> Vec<&str> {
    let result = numbers(tags, "addr:housenumber");
    if result.is_empty() && tags.contains_key("addr:street") {
        numbers(tags, "addr:streetnumber")
    } else {
        result
    }
}

pub fn house_addresses(tags: &Tags) -> Vec<(&str, Option<&str>)> {
    let place = tags.get("addr:place").map(|s| s.as_str()).filter(|s| !s.trim().is_empty());
    let mut result: Vec<_> = if let Some(place) = place {
        numbers(tags, "addr:conscriptionnumber").into_iter().map(|n| (n, Some(place))).collect()
    } else {
        vec![]
    };
    if tags.contains_key("addr:street") {
        result.extend(house_numbers(tags).into_iter().map(|n| (n, None)));
    }
    if result.is_empty() {
        let street = tags.get("addr:block_number").map(|s| s.as_str()).filter(|s| !s.trim().is_empty()).or_else(|| {
            if tags.contains_key("addr:street") {
                None
            } else {
                place
            }
        });
        result.extend(numbers(tags, "addr:housenumber").into_iter().map(|n| (n, street)));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::super::features::Feature;
    use super::super::geometry::coordinates;
    use super::*;
    use osmpbfreader::{NodeId, WayId};

    fn feature(id: i64, g: Geometry, tags: &[(&str, &str)]) -> Feature {
        let mut tags: Tags = tags.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        if super::super::features::poi(&tags) {
            tags.insert("_poi".into(), "yes".into());
        }
        Feature {
            source: if matches!(g, Geometry::Point(_)) { OsmId::Node(NodeId(id)) } else { OsmId::Way(WayId(id)) },
            geometry: g,
            tags,
        }
    }

    fn input(features: Vec<Feature>) -> Input {
        Input { features: features.into(), ..Input::default() }
    }

    fn area() -> Geometry {
        geo::Rect::new(geo::Coord { x: 8., y: 48. }, geo::Coord { x: 8.01, y: 48.01 }).to_polygon().into()
    }

    #[test]
    fn roads_share_only_identical_address_contexts() {
        let road = |id, city| {
            feature(
                id,
                coordinates([[8., 48.], [8.01, 48.]]).into(),
                &[("highway", "residential"), ("name", "Main"), ("addr:city", city)],
            )
        };
        let input = input(vec![road(1, "West"), road(2, "West"), road(3, "East")]);
        let policy = super::super::policy::Policy::test_policy();
        let index = Index::new(&input, Codes::from_slice(&["de"; 3]), &policy);
        assert_eq!(index.stored_contexts, 2);
        assert_eq!(index.address(0).0, index.address(1).0);
        assert_eq!(index.address(1).0["city"], "West");
        assert_eq!(index.address(2).0["city"], "East");
    }

    #[test]
    fn inheritance_requires_a_house_address_and_an_eligible_poi() {
        let input = input(vec![
            feature(1, area(), &[("addr:country", "DE"), ("addr:postcode", "12345")]),
            feature(
                2,
                area(),
                &[("shop", "mall"), ("landuse", "retail"), ("addr:housenumber", "12"), ("addr:street", "Main")],
            ),
            feature(3, Point::new(8.005, 48.005).into(), &[("amenity", "bench")]),
            feature(4, Point::new(8.005, 48.005).into(), &[("highway", "crossing")]),
            feature(5, Point::new(8.005, 48.005).into(), &[("place", "city"), ("name", "City")]),
            feature(6, Point::new(8.005, 48.005).into(), &[("amenity", "cafe"), ("addr:housenumber", "14")]),
        ]);
        let policy = super::super::policy::Policy::test_policy();
        let countries = vec!["de"; input.features.len()];
        let index = Index::new(&input, Codes::from_slice(&countries), &policy);
        assert_eq!(house_numbers(&index.tags(2)), ["12"]);
        assert!(house_numbers(&index.tags(3)).is_empty());
        assert!(house_numbers(&index.tags(4)).is_empty());
        assert_eq!(house_numbers(&index.tags(5)), ["14"]);
    }

    #[test]
    fn street_references_cross_borders_and_invalid_postcodes_do_not_override_the_parent() {
        let input = input(vec![
            feature(
                1,
                coordinates([[8., 48.], [8.01, 48.]]).into(),
                &[("highway", "residential"), ("ref", "D 12"), ("addr:city", "Parent city"), ("addr:postcode", "1234")],
            ),
            feature(
                2,
                coordinates([[8., 48.001], [8.01, 48.001]]).into(),
                &[("highway", "residential"), ("name", "Nearby")],
            ),
            feature(
                3,
                Point::new(8.005, 48.0011).into(),
                &[("addr:housenumber", "1"), ("addr:street", "D12"), ("addr:postcode", "invalid")],
            ),
        ]);
        let policy = super::super::policy::Policy::test_policy();
        let index = Index::new(&input, Codes::from_slice(&["ch", "de", "de"]), &policy);
        let (address, country) = index.address(2);
        assert_eq!(country, "ch");
        assert_eq!(address["street"], "D12");
        assert_eq!(address["city"], "Parent city");
        assert_eq!(address["postcode"], "1234");
    }

    #[test]
    fn boundary_lines_and_nonintersecting_place_extents_do_not_assign_cities() {
        let input = input(vec![
            feature(
                1,
                coordinates([[8., 48.], [8.01, 48.]]).into(),
                &[("boundary", "administrative"), ("admin_level", "8"), ("name", "Border")],
            ),
            feature(2, Point::new(8., 48.).into(), &[("place", "city"), ("name", "City")]),
            feature(3, coordinates([[8., 48.], [8.01, 48.]]).into(), &[("highway", "residential"), ("name", "Main")]),
            feature(
                4,
                coordinates([[7., 47.], [7., 49.], [9., 49.]]).into(),
                &[("highway", "residential"), ("name", "Distant")],
            ),
        ]);
        let policy = super::super::policy::Policy::test_policy();
        let index = Index::new(&input, Codes::from_slice(&["de"; 4]), &policy);
        assert_eq!(index.address(2).0["city"], "City");
        assert!(!index.address(3).0.contains_key("city"));
    }

    #[test]
    fn japanese_blocks_use_place_context_and_explicit_streets_keep_their_names() {
        let input = input(vec![
            feature(1, area(), &[("place", "city"), ("name", "中央町"), ("addr:postcode", "123-4567")]),
            feature(
                2,
                coordinates([[8., 48.005], [8.01, 48.005]]).into(),
                &[("highway", "residential"), ("name", "Main"), ("addr:postcode", "987-6543")],
            ),
            feature(
                3,
                Point::new(8.005, 48.0051).into(),
                &[("addr:quarter", "中央町"), ("addr:block_number", "4"), ("addr:housenumber", "12")],
            ),
            feature(
                4,
                Point::new(8.005, 48.0051).into(),
                &[
                    ("addr:quarter", "中央町"),
                    ("addr:block_number", "4"),
                    ("addr:housenumber", "12"),
                    ("addr:street", "Main"),
                ],
            ),
        ]);
        let policy = super::super::policy::Policy::test_policy();
        let index = Index::new(&input, Codes::from_slice(&["jp"; 4]), &policy);
        let block = index.address(2).0;
        assert_eq!(block["street"], "4");
        assert_eq!(block["postcode"], "123-4567");
        let street = index.address(3).0;
        assert_eq!(street["street"], "Main");
        assert_eq!(street["postcode"], "987-6543");
    }

    #[test]
    fn a_nearer_street_with_a_different_voicing_mark_cannot_take_the_house() {
        let input = input(vec![
            feature(1, coordinates([[8., 48.], [8.01, 48.]]).into(), &[("highway", "residential"), ("name", "か")]),
            feature(
                2,
                coordinates([[8., 48.001], [8.01, 48.001]]).into(),
                &[("highway", "residential"), ("name", "が")],
            ),
            feature(3, Point::new(8.005, 48.).into(), &[("addr:street", "か\u{3099}"), ("addr:housenumber", "2")]),
        ]);
        let policy = super::super::policy::Policy::test_policy();
        let index = Index::new(&input, Codes::from_slice(&["jp"; 3]), &policy);
        assert_eq!(index.parent(2, &index.tags(2)), Some(1));
    }

    #[test]
    fn interpolation_uses_the_parent_street_name_after_matching_an_endpoint_alias() {
        let input = input(vec![
            feature(
                1,
                coordinates([[8., 48.], [8.01, 48.]]).into(),
                &[("highway", "residential"), ("name", "Current name"), ("alt_name", "Old name")],
            ),
            feature(
                2,
                coordinates([[8., 48.001], [8.01, 48.001]]).into(),
                &[
                    ("_interpolation_range", "2:8"),
                    ("_inherited", "yes"),
                    ("addr:street", "Old name"),
                    ("addr:housenumber", "2;4;6;8"),
                ],
            ),
        ]);
        let policy = super::super::policy::Policy::test_policy();
        let index = Index::new(&input, Codes::from_slice(&["de"; 2]), &policy);
        assert_eq!(index.address(1).0["street"], "Current name");
    }
    #[test]
    fn addresses_use_street_context_then_explicit_tags_and_building_inheritance() {
        let input = Input {
            features: vec![
                feature(1, Point::new(8., 48.).into(), &[("place", "city"), ("name", "City")]),
                feature(
                    2,
                    Geometry::LineString(coordinates([[8., 48.], [8.01, 48.]])),
                    &[("highway", "residential"), ("name", "Main")],
                ),
                feature(
                    3,
                    Geometry::Polygon(geo::Polygon::new(
                        coordinates([[8., 48.], [8.001, 48.], [8.001, 48.001], [8., 48.001], [8., 48.]]),
                        vec![],
                    )),
                    &[
                        ("building", "yes"),
                        ("addr:housenumber", "12;14"),
                        ("addr:street", "Main"),
                        ("addr:city", "Postal City"),
                        ("addr:postcode", "12345"),
                    ],
                ),
                feature(4, Point::new(8.0005, 48.0005).into(), &[("amenity", "cafe")]),
                feature(5, Point::new(8.0006, 48.0005).into(), &[("addr:housenumber", "16"), ("addr:place", "Farm")]),
                feature(
                    6,
                    Geometry::LineString(coordinates([[8.0002, 48.0002], [8.0008, 48.0008]])),
                    &[("amenity", "cafe")],
                ),
            ]
            .into(),
            associated: BTreeMap::new(),
            labels: BTreeMap::new(),
            ..Input::default()
        };
        let countries = vec!["de"; input.features.len()];
        let policy = super::super::policy::Policy::test_policy();
        let index = Index::new(&input, Codes::from_slice(&countries), &policy);
        assert_eq!(index.address(3).0.get("city").unwrap(), "Postal City");
        assert_eq!(house_numbers(&index.tags(3)), ["12", "14"]);
        assert_eq!(index.address(3).0.get("street").unwrap(), "Main");
        assert_eq!(index.address(4).0.get("street").unwrap(), "Farm");
        assert_eq!(house_numbers(&index.tags(4)), ["16"]);
        assert!(house_numbers(&index.tags(5)).is_empty());
    }
    #[test]
    fn associated_street_precedes_proximity_and_city_boundaries_precede_place_guesses() {
        let input = Input {
            features: vec![
                feature(1, Point::new(8., 48.).into(), &[("place", "city"), ("name", "Guessed")]),
                feature(
                    2,
                    Geometry::Polygon(geo::Polygon::new(
                        coordinates([[7.99, 47.99], [8.02, 47.99], [8.02, 48.02], [7.99, 48.02], [7.99, 47.99]]),
                        vec![],
                    )),
                    &[("boundary", "administrative"), ("admin_level", "8"), ("name", "Boundary")],
                ),
                feature(
                    3,
                    Geometry::LineString(coordinates([[8., 48.], [8.01, 48.]])),
                    &[("highway", "residential"), ("name", "Near")],
                ),
                feature(
                    4,
                    Geometry::LineString(coordinates([[8., 48.01], [8.01, 48.01]])),
                    &[("highway", "residential"), ("name", "Associated")],
                ),
                feature(5, Point::new(8.005, 48.0001).into(), &[("addr:housenumber", "1")]),
            ]
            .into(),
            associated: BTreeMap::from([(OsmId::Node(NodeId(5)), vec![OsmId::Way(WayId(4))])]),
            labels: BTreeMap::new(),
            ..Input::default()
        };
        let countries = vec!["de"; input.features.len()];
        let policy = super::super::policy::Policy::test_policy();
        let index = Index::new(&input, Codes::from_slice(&countries), &policy);
        let a = index.address(4).0;
        assert_eq!(a.get("street").unwrap(), "Associated");
        assert_eq!(a.get("city").unwrap(), "Boundary");
    }

    #[test]
    fn postcode_inference_stays_inside_country_and_coverage_and_normalizes_zip_extensions() {
        let input = Input {
            features: vec![
                feature(
                    1,
                    Point::new(-105., 40.).into(),
                    &[("addr:postcode", "80481-1234"), ("addr:housenumber", "1"), ("addr:place", "Farm")],
                ),
                feature(2, Point::new(-105.001, 40.001).into(), &[("addr:housenumber", "2"), ("addr:place", "Farm")]),
                feature(3, Point::new(-104., 40.).into(), &[("addr:housenumber", "3"), ("addr:place", "Farm")]),
                feature(4, Point::new(-105.001, 40.001).into(), &[("addr:housenumber", "4"), ("addr:place", "Farm")]),
            ]
            .into(),
            associated: BTreeMap::new(),
            labels: BTreeMap::new(),
            ..Input::default()
        };
        // One address gives its code a position: no other code has addresses near it.
        let countries = vec!["us", "us", "us", "de"];
        let policy = super::super::policy::Policy::test_policy();
        let index = Index::new(&input, Codes::from_slice(&countries), &policy);
        assert_eq!(index.address(0).0.get("postcode").unwrap(), "80481");
        assert_eq!(index.address(1).0.get("postcode").unwrap(), "80481");
        assert!(!index.address(2).0.contains_key("postcode"));
        assert!(!index.address(3).0.contains_key("postcode"));
    }

    #[test]
    fn postcode_inference_uses_the_regional_median_even_for_a_local_outlier() {
        let address =
            |id, x, code| feature(id, Point::new(x, 48.).into(), &[("addr:housenumber", "1"), ("addr:postcode", code)]);
        // The outlier is closer to the untagged house and has no competing code within 250 m.
        let input = input(vec![
            address(1, 8., "80001"),
            feature(2, Point::new(8.001, 48.).into(), &[("addr:housenumber", "2")]),
            address(3, 8.02, "80002"),
            address(4, 9., "80001"),
            address(5, 9.001, "80001"),
        ]);
        let policy = super::super::policy::Policy::test_policy();
        let index = Index::new(&input, Codes::from_slice(&["de"; 5]), &policy);
        assert_eq!(index.address(0).0["postcode"], "80001");
        assert_eq!(index.address(1).0["postcode"], "80002");
    }

    /// A mistagged address among the addresses of another code gives its code no position, and two
    /// addresses 70 km away do not move the position of theirs.
    #[test]
    fn a_postcode_position_ignores_mistagged_and_far_addresses() {
        let address = |id: i64, x: f64, code: Option<&'static str>| {
            let mut tags = vec![("addr:housenumber", "1"), ("addr:place", "Farm")];
            tags.extend(code.map(|code| ("addr:postcode", code)));
            feature(id, Point::new(x, 48.001).into(), &tags)
        };
        let mut features: Vec<_> = (0..20).map(|k| address(k, 8. + 0.0002 * k as f64, Some("80001"))).collect();
        features.extend([
            address(20, 8.002, Some("80002")),
            address(21, 9., Some("80001")),
            address(22, 9.001, Some("80001")),
        ]);
        features.push(address(23, 8.002, None));
        let input = input(features);
        let policy = super::super::policy::Policy::test_policy();
        let countries = vec!["de"; input.features.len()];
        let index = Index::new(&input, Codes::from_slice(&countries), &policy);
        assert_eq!(index.address(23).0.get("postcode").unwrap(), "80001");
    }
}
