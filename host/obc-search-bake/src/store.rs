//! Features retain their PBF ordinal through filtering and source ordering. The directory
//! and overflow payloads live in the step's work folder.

use super::features::Feature;
use geo::{CoordsIter, Geometry, Polygon};
use obc_bake_work::{sort, Column};
use osmpbfreader::OsmId;
use rayon::prelude::*;
use std::borrow::Cow;

#[derive(Default)]
pub struct Blobs(Column<u8>);

impl Blobs {
    pub fn push(&mut self, value: &impl serde::Serialize) -> usize {
        let start = self.0.len();
        self.0.extend(&postcard::to_allocvec(value).expect("serializable work record"));
        start
    }

    pub fn get<T: serde::de::DeserializeOwned>(&self, start: usize) -> T {
        postcard::take_from_bytes(&self.0.values()[start..]).expect("record written by this step").0
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Slot {
    Hot(usize),
    Cold(usize),
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Row {
    pub source: OsmId,
    ordinal: usize,
    slot: Slot,
    pub road: bool,
    pub named: bool,
    pub point: bool,
    pub polygon: bool,
    pub place: bool,
    pub boundary: bool,
    pub aerialway: bool,
    pub poi: bool,
    pub address: bool,
    pub numbered: bool,
    pub keep: bool,
    pub vertices: usize,
    lift: bool,
}

/// Last qualifying feature per source, including multiple records for one OSM object.
pub struct Sources(Column<(OsmId, usize)>);

impl Sources {
    pub fn new(features: &Features, include: impl Fn(&Row) -> bool) -> Self {
        let mut rows: Column<_> = features
            .rows()
            .iter()
            .enumerate()
            .filter(|(_, row)| include(row))
            .map(|(i, row)| (row.source, i))
            .collect();
        if !rows.values().is_sorted() {
            rows.values_mut().sort_unstable();
        }
        Self(rows)
    }

    pub fn get(&self, id: &OsmId) -> Option<&usize> {
        let rows = self.0.values();
        let end = rows.partition_point(|(source, _)| source <= id);
        rows[..end].last().filter(|(source, _)| source == id).map(|(_, i)| i)
    }
}

#[derive(Default)]
pub struct Features {
    rows: Column<Row>,
    hot: Vec<Feature>,
    cold: Blobs,
    budget: usize,
    charged: usize,
    ordinary: usize,
}

fn ring_bytes(p: &Polygon) -> usize {
    let line = |l: &geo::LineString| l.0.capacity() * size_of::<geo::Coord>();
    line(p.exterior()) + size_of_val(p.interiors()) + p.interiors().iter().map(line).sum::<usize>()
}

fn charge(f: &Feature) -> usize {
    let geometry = match &f.geometry {
        Geometry::Point(_) => 0,
        Geometry::LineString(l) => l.0.capacity() * size_of::<geo::Coord>(),
        Geometry::Polygon(p) => ring_bytes(p),
        Geometry::MultiPolygon(m) => m.0.capacity() * size_of::<Polygon>() + m.0.iter().map(ring_bytes).sum::<usize>(),
        _ => unreachable!("OSM point, line or polygon"),
    };
    let strings =
        f.tags.iter().flat_map(|(k, v)| [k, v]).filter(|s| !s.is_inline()).map(|s| s.capacity()).sum::<usize>();
    // Include growth space for the hot vector. Each tag holds two SmartStrings.
    2 * size_of::<Feature>() + geometry + strings + f.tags.capacity() * 2 * size_of::<String>()
}

impl Features {
    pub fn new(budget: usize) -> Self {
        Self { budget, ..Default::default() }
    }

    pub fn push(&mut self, f: Feature) {
        let mut row = Row {
            source: f.source,
            ordinal: self.len(),
            slot: Slot::Hot(self.hot.len()),
            road: f.road(),
            named: !f.name().is_empty(),
            place: !f.tag("place").is_empty(),
            point: matches!(f.geometry, Geometry::Point(_)),
            polygon: matches!(f.geometry, Geometry::Polygon(_) | Geometry::MultiPolygon(_)),
            boundary: f.tag("boundary") == "administrative",
            aerialway: !f.tag("aerialway").is_empty(),
            poi: f.tags.contains_key("_poi"),
            address: f.address_tags(),
            numbered: !f.tag("addr:housenumber").is_empty(),
            keep: !f.tag("boundary").is_empty() || (!f.tag("landuse").is_empty() && !f.name().is_empty()),
            vertices: f.geometry.coords_count(),
            lift: false,
        };
        // Reserve half the cache for parents visited repeatedly by nearby addresses.
        let ordinary = !(row.road || row.place || row.boundary);
        let bytes = charge(&f);
        if bytes <= self.budget - self.charged && (!ordinary || bytes <= self.budget / 2 - self.ordinary) {
            self.charged += bytes;
            if ordinary {
                self.ordinary += bytes;
            }
            self.hot.push(f);
        } else {
            row.slot = Slot::Cold(self.cold.push(&f));
        }
        self.rows.push(row);
    }

    pub fn rows(&self) -> &[Row] {
        self.rows.values()
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn get(&self, i: usize) -> Cow<'_, Feature> {
        let row = &self.rows()[i];
        let mut f = match row.slot {
            Slot::Hot(j) => Cow::Borrowed(&self.hot[j]),
            Slot::Cold(offset) => Cow::Owned(self.cold.get(offset)),
        };
        if row.lift {
            f.to_mut().tags.insert("_lift".into(), "yes".into());
        }
        f
    }

    pub fn iter(&self) -> impl Iterator<Item = Cow<'_, Feature>> {
        (0..self.len()).map(|i| self.get(i))
    }

    pub fn par_iter(&self) -> impl IndexedParallelIterator<Item = Cow<'_, Feature>> {
        (0..self.len()).into_par_iter().map(|i| self.get(i))
    }

    pub fn mark_lift(&mut self, i: usize) {
        self.rows.values_mut()[i].lift = true;
    }

    pub fn sort(&mut self) {
        if !self.rows().is_sorted() {
            self.rows = sort::sorted(std::mem::take(&mut self.rows)).collect();
        }
    }

    pub fn retain(&mut self, keep: impl Fn(&Self, usize) -> bool) {
        let mut rows = Column::default();
        for (i, row) in self.rows().iter().enumerate() {
            if keep(self, i) {
                rows.push(*row);
            }
        }
        self.rows = rows;
    }

    pub fn metrics(&self) -> serde_json::Value {
        serde_json::json!({"budget_bytes":self.budget, "charged_bytes":self.charged,
            "resident":self.hot.len(), "spill_bytes": self.cold.0.len()})
    }
}

#[cfg(test)]
impl From<Vec<Feature>> for Features {
    fn from(features: Vec<Feature>) -> Self {
        let mut result = Self::default();
        for feature in features {
            result.push(feature);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osmpbfreader::{NodeId, Tags};

    #[test]
    fn spill_preserves_precision_and_order_across_a_split_source() {
        let point = geo::Point::new(-8.123456789012345, 46.00000000000001);
        let source = OsmId::Node(NodeId(2));
        let f = Feature { source, geometry: point.into(), tags: Tags::new() };
        let mut features = Features::new(2 * charge(&f));
        features.push(f.clone());
        let name = "Zürich".repeat(8192);
        let mut large = f.clone();
        large.tags.insert("name".into(), name.as_str().into());
        features.push(large);
        features.push(Feature { source: OsmId::Node(NodeId(1)), ..f });
        features.sort();
        assert_eq!(features.rows()[0].source, OsmId::Node(NodeId(1)));
        assert!(matches!(features.get(1), Cow::Borrowed(_)));
        assert!(matches!(features.get(2), Cow::Owned(_)));
        assert_eq!(features.get(2).name(), name);
        assert_eq!(features.get(2).geometry, Geometry::Point(point));
        features.mark_lift(1);
        features.mark_lift(2);
        features.retain(|_, i| i > 0);
        assert_eq!(features.get(0).name(), "");
        assert_eq!(features.get(1).name(), name);
        assert!(features.iter().all(|f| f.source == source && f.tag("_lift") == "yes"));
    }
}
