use super::spatial::Spatial;
use super::{
    features::Input,
    geometry::{center, envelope, Entry},
};
use geo::{CoordsIter, Distance, Euclidean, Geometry, Intersects, Point};
use obc_bake_work::{sort, Column};
use obc_formats::geo::M_PER_DEG;
use osmpbfreader::OsmId;
use rstar::{Envelope, RTree, AABB};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// A sparse code gets a position only if no other code has more addresses within `NEAR_M`.
/// An isolated outlier can still win locally. Compute medians over the whole region before
/// cutting offline cells, even when the lookup itself only needs nearby candidates.
const MIN_ADDRESSES: usize = 5;
const NEAR_M: f64 = 250.;

struct Postcode {
    country: String,
    code: String,
    geometry: Option<super::areas::Area>,
    center: Point,
    envelope: AABB<[f64; 2]>,
}

pub struct Postcodes {
    entries: Vec<Postcode>,
    tree: RTree<Entry>,
}

fn median(points: &mut [Entry], axis: usize) -> f64 {
    let coordinate = |e: &Entry| e.envelope.lower()[axis];
    let n = points.len();
    let (left, mid, _) = points.select_nth_unstable_by(n / 2, |a, b| coordinate(a).total_cmp(&coordinate(b)));
    if n % 2 == 1 {
        coordinate(mid)
    } else {
        (left.iter().map(coordinate).max_by(f64::total_cmp).unwrap() + coordinate(mid)) / 2.
    }
}

impl Postcodes {
    pub fn new(input: &Input, countries: &super::countries::Codes<'_>, policy: &super::policy::Policy) -> Self {
        let mut entries = Vec::new();
        let mut covered = BTreeSet::new();
        for (i, row) in input.features.rows().iter().enumerate() {
            if !matches!(row.source, OsmId::Relation(_)) || !row.polygon {
                continue;
            }
            let f = input.features.get(i);
            let country = countries[i];
            if f.tag("boundary") != "postal_code" {
                continue;
            }
            let code = if f.tag("postal_code").is_empty() { f.tag("addr:postcode") } else { f.tag("postal_code") };
            if let Some(code) = policy.postcode(code, country) {
                covered.insert((country, code.clone()));
                entries.push(Postcode {
                    country: country.to_string(),
                    code,
                    center: center(&f.geometry),
                    envelope: envelope(&f.geometry),
                    geometry: Some(super::areas::Area::new(&f.geometry)),
                });
            }
        }
        let mut groups = BTreeMap::new();
        let mut points = Column::default();
        let areas = RTree::bulk_load(
            entries.iter().enumerate().map(|(index, pc)| Entry { index, envelope: pc.envelope }).collect(),
        );
        for (i, f) in input.features.iter().enumerate() {
            let country = countries[i];
            let code = f.tag("addr:postcode");
            if code.contains([',', ';']) || f.tags.contains_key("_interpolation_range") {
                continue;
            }
            let Some(code) = policy.postcode(code, country) else {
                continue;
            };
            let key = (country, code);
            if covered.contains(&key) {
                continue;
            }
            let p = center(&f.geometry);
            if areas
                .locate_in_envelope_intersecting(&super::geometry::expanded(p, 0.))
                .any(|e| entries[e.index].geometry.as_ref().is_some_and(|g| g.contains(p)))
            {
                continue;
            }
            let point = ((p.x() * 1e7).round() as i64, (p.y() * 1e7).round() as i64);
            let next = groups.len();
            let id = *groups.entry(key).or_insert(next);
            // Equal rounded points keep the first exact coordinate in feature order.
            points.push((id, point, i, p.x().to_bits(), p.y().to_bits()));
        }
        drop(covered);
        drop(areas);
        let mut previous = None;
        let mut addresses = Column::default();
        for (index, point, _, x, y) in sort::sorted(points) {
            if previous.replace((index, point)) != Some((index, point)) {
                addresses.push(Entry { index, envelope: AABB::from_point([f64::from_bits(x), f64::from_bits(y)]) });
            }
        }
        // Select both medians in the same mapped slice before packing the spatial tree.
        let mut centers = Vec::with_capacity(groups.len());
        for group in addresses.values_mut().chunk_by_mut(|a, b| a.index == b.index) {
            centers.push((group.len(), Point::new(median(group, 0), median(group, 1))));
        }
        let around = |p: Point, metres: f64| {
            let dy = metres / M_PER_DEG;
            let dx = dy / p.y().to_radians().cos().abs().max(0.01);
            AABB::from_corners([p.x() - dx, p.y() - dy], [p.x() + dx, p.y() + dy])
        };
        let near = Spatial::new(addresses);
        for ((country, code), i) in groups {
            let (count, p) = centers[i];
            if count < MIN_ADDRESSES {
                let mut counts = HashMap::<usize, usize>::new();
                for point in near.locate_in_envelope_intersecting(&around(p, NEAR_M)) {
                    *counts.entry(point.index).or_default() += 1;
                }
                let own = counts.get(&i).copied().unwrap_or(0);
                if counts.values().any(|&n| n > own) {
                    continue;
                }
            }
            entries.push(Postcode {
                country: country.to_string(),
                code,
                geometry: None,
                center: p,
                envelope: around(p, policy.postcode_extent(country)),
            });
        }
        let tree = RTree::bulk_load(
            entries.iter().enumerate().map(|(index, p)| Entry { index, envelope: p.envelope }).collect(),
        );
        Self { entries, tree }
    }

    pub fn lookup(&self, geometry: &Geometry, country: &str) -> Option<&str> {
        let bbox = envelope(geometry);
        if matches!(geometry, Geometry::Polygon(_) | Geometry::MultiPolygon(_)) {
            let entries: Vec<_> = self
                .tree
                .locate_in_envelope_intersecting(&bbox)
                .map(|e| &self.entries[e.index])
                .filter(|pc| pc.country == country && geometry.intersects(&pc.center))
                .collect();
            return if entries.len() == 1 { Some(entries[0].code.as_str()) } else { None };
        }
        self.tree
            .locate_in_envelope_intersecting(&bbox)
            .map(|e| &self.entries[e.index])
            .filter(|pc| pc.country == country)
            .filter(|pc| {
                pc.envelope.contains_envelope(&bbox)
                    && pc.geometry.as_ref().is_none_or(|g| geometry.coords_iter().all(|c| g.contains(Point(c))))
            })
            .min_by(|a, b| {
                a.geometry
                    .is_none()
                    .cmp(&b.geometry.is_none())
                    .then(Euclidean.distance(&a.center, geometry).total_cmp(&Euclidean.distance(&b.center, geometry)))
                    .then(a.code.cmp(&b.code))
            })
            .map(|pc| pc.code.as_str())
    }
}
