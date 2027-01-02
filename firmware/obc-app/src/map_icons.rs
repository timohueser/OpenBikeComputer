//! Bounded map marks. Storage is read only when a padded viewport or selection changes.
use embedded_graphics::prelude::Point;
use heapless::Vec;
use obc_formats::obcm::poi_category_of;
use obc_map_scene::BBox;
use obc_reader::{
    landmarks::{map_section, LandmarkDirectory, LandmarkQuery, QueryProgress},
    reader::MapPointQuery,
    PoiCategory, PoiCategorySet, Reader,
};
use obc_render::{rect, Surface, Viewport};

use crate::screen::map::placement::PointPlacement;
use crate::Settings;

const CAPACITY: usize = 64;
pub(crate) const DRAW_LIMIT: usize = 24;
const GLYPH_SCALE: i32 = 2;
/// Half the square every mark owns in placement.
const HALO_RADIUS: i32 = 14;
// The shipped map schema adds non-index contours at LOD 10 (10 metres per pixel).
const FULL_CONTOURS_MAX_MPP: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Landmark,
    Place(PoiCategory),
}

/// The counters that [`Kind::slot`] indexes: the landmarks, then the category ids.
const KIND_SLOTS: usize = 17;

impl Kind {
    fn slot(self) -> usize {
        match self {
            Self::Landmark => 0,
            Self::Place(category) => category.id() as usize,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Mark {
    id: u64,
    position: (i32, i32),
    elevation: i16,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Selection {
    landmarks: bool,
    categories: PoiCategorySet,
}
impl Selection {
    fn includes(self, kind: Kind) -> bool {
        match kind {
            Kind::Landmark => self.landmarks,
            Kind::Place(category) => self.categories.contains(category),
        }
    }
    fn for_view(settings: &Settings, mpp: f32) -> Self {
        let mut categories = PoiCategorySet::EMPTY;
        if settings.map_pois && mpp <= 10.0 {
            categories = settings.map_categories();
        }
        if settings.map_peaks && settings.map_contours && mpp <= FULL_CONTOURS_MAX_MPP {
            categories = categories.with(PoiCategory::Peak);
        }
        Self { landmarks: settings.map_landmarks && mpp <= 20.0, categories }
    }
}

struct LandmarkLoad {
    directory: LandmarkDirectory,
    query: LandmarkQuery,
    hits: Vec<obc_reader::landmarks::LandmarkHit, 8>,
}

pub(crate) struct MapIcons {
    marks: Vec<Mark, CAPACITY>,
    coverage: Option<BBox>,
    visible: Option<BBox>,
    selection: Option<Selection>,
    generation: u32,
    query: Option<MapPointQuery>,
    landmarks: Option<LandmarkLoad>,
    next_at: Option<u32>,
    retries: u8,
}
impl MapIcons {
    pub const fn new() -> Self {
        Self {
            marks: Vec::new(),
            coverage: None,
            visible: None,
            selection: None,
            generation: 0,
            query: None,
            landmarks: None,
            next_at: None,
            retries: 0,
        }
    }
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    /// Whether a query is open. [`prepare`](Self::prepare) steps an open query on every call, so a
    /// host can run it to its end inside one pass.
    pub fn loading(&self) -> bool {
        self.query.is_some() || self.landmarks.is_some()
    }

    pub fn wake_in(&self, now: u32) -> Option<u32> {
        self.next_at.map(|due| if now.wrapping_sub(due) < 0x8000_0000 { 0 } else { due.wrapping_sub(now) })
    }

    pub fn prepare(&mut self, reader: Option<&Reader>, vp: &Viewport, settings: &Settings, now: u32) {
        let Some(reader) = reader else {
            *self = Self::new();
            return;
        };
        let selection = Selection::for_view(settings, vp.meters_per_pixel());
        let visible = vp.visible_bbox();
        let pending = self.query.is_some() || self.landmarks.is_some();
        let fresh = self.generation != reader.generation()
            || self.selection != Some(selection)
            || (!pending && self.needs_refill(visible))
            || !self.coverage.is_some_and(|cover| {
                cover.contains(&visible) && cover.max_lon - cover.min_lon <= 4 * (visible.max_lon - visible.min_lon)
            });
        if fresh {
            self.retries = 0;
        }
        let retry = !pending && self.wake_in(now) == Some(0);
        if fresh || retry {
            if self.generation != reader.generation() {
                self.marks.clear();
            }
            self.generation = reader.generation();
            self.selection = Some(selection);
            self.visible = Some(visible);
            let dx = (visible.max_lon - visible.min_lon) / 2;
            let dy = (visible.max_lat - visible.min_lat) / 2;
            let bounds = BBox {
                min_lon: visible.min_lon.saturating_sub(dx),
                max_lon: visible.max_lon.saturating_add(dx),
                min_lat: visible.min_lat.saturating_sub(dy),
                max_lat: visible.max_lat.saturating_add(dy),
            };
            // Reproject valid cached marks while the bounded query fills the new view.
            self.marks.retain(|mark| selection.includes(mark.kind) && in_bounds(bounds, mark.position));
            self.coverage = Some(bounds);
            self.query = Some(MapPointQuery::new(self.generation, bounds, selection.categories));
            self.landmarks = None;
            if selection.landmarks {
                match self.start_landmarks(reader, bounds) {
                    Ok(load) => self.landmarks = load,
                    Err(_) => {
                        self.failed(now);
                        return;
                    }
                }
            }
        } else if !pending && self.wake_in(now) != Some(0) {
            return;
        }
        if self.advance(reader).is_err() {
            self.failed(now);
            return;
        }
        self.next_at = (self.query.is_some() || self.landmarks.is_some() || self.needs_refill(visible))
            .then_some(now.wrapping_add(1));
    }

    fn needs_refill(&self, visible: BBox) -> bool {
        if self.visible == Some(visible) {
            return false;
        }
        if !self.marks.iter().any(|mark| in_bounds(visible, mark.position)) {
            return true;
        }
        // A full cache may have dropped points inside its padding. Revisit it after
        // a quarter-view shift, but let each bounded query finish before starting another.
        self.marks.is_full()
            && self.visible.is_some_and(|old| {
                let dx = (i64::from(visible.min_lon) - i64::from(old.min_lon))
                    .abs()
                    .max((i64::from(visible.max_lon) - i64::from(old.max_lon)).abs());
                let dy = (i64::from(visible.min_lat) - i64::from(old.min_lat))
                    .abs()
                    .max((i64::from(visible.max_lat) - i64::from(old.max_lat)).abs());
                dx > (i64::from(old.max_lon) - i64::from(old.min_lon)) / 4
                    || dy > (i64::from(old.max_lat) - i64::from(old.min_lat)) / 4
            })
    }

    fn failed(&mut self, now: u32) {
        self.query = None;
        self.landmarks = None;
        // Two delayed retries recover transient reads; a persistent failure does not spin.
        self.next_at = (self.retries < 2).then_some(now.wrapping_add(1000));
        self.retries = self.retries.saturating_add(1);
    }

    fn start_landmarks(&self, reader: &Reader, bounds: BBox) -> Result<Option<LandmarkLoad>, obc_reader::Error> {
        let Some(source) = map_section(reader.source())? else {
            return Ok(None);
        };
        let directory = LandmarkDirectory::read(&source)?;
        let center = (bounds.min_lon / 2 + bounds.max_lon / 2, bounds.min_lat / 2 + bounds.max_lat / 2);
        let radius =
            obc_map_scene::ground_dist_m_cl(center, (bounds.max_lon, bounds.max_lat), obc_map_scene::cos_lat(center.1))
                as u32
                + 1;
        Ok(Some(LandmarkLoad {
            directory,
            query: LandmarkQuery::new(directory, self.generation, center, radius, None),
            hits: Vec::new(),
        }))
    }

    fn advance(&mut self, reader: &Reader) -> Result<(), obc_reader::Error> {
        if let Some(mut query) = self.query.take() {
            let mut done = false;
            for _ in 0..8 {
                done = query.step(reader, |point| {
                    let Some(category) = poi_category_of(point.subtype) else { return };
                    self.retain(Mark {
                        id: point.source.0,
                        position: point.position,
                        elevation: point.elevation_m.unwrap_or(i16::MIN),
                        kind: Kind::Place(category),
                    });
                })?;
                if done {
                    break;
                }
            }
            if !done {
                self.query = Some(query);
            }
        }
        if let Some(mut load) = self.landmarks.take() {
            let source = map_section(reader.source())?.ok_or(obc_reader::Error::BadOffset)?;
            let mut done = false;
            for _ in 0..8 {
                match load.query.step(&source, load.directory, self.generation, &mut load.hits) {
                    QueryProgress::Pending => {}
                    QueryProgress::Ready { .. } => {
                        done = true;
                        break;
                    }
                    QueryProgress::Failed(error) => return Err(error),
                    QueryProgress::Cancelled => return Err(obc_reader::Error::BadOffset),
                }
            }
            // Each step produces at most one hit. Consume this batch so the shared cache,
            // rather than a separate landmark page limit, chooses what stays visible.
            for hit in &load.hits {
                let record = load.directory.record(&source, hit.index)?;
                self.retain(Mark {
                    id: record.osm.map_or(record.qid, |osm| osm.source.0),
                    position: hit.position,
                    elevation: 0,
                    kind: Kind::Landmark,
                });
            }
            load.hits.clear();
            if !done {
                self.landmarks = Some(load);
            }
        }
        Ok(())
    }

    fn retention_rank(&self, mark: Mark) -> (bool, u64, i32, u64) {
        let bounds = self.visible.unwrap_or(BBox { min_lon: 0, max_lon: 0, min_lat: 0, max_lat: 0 });
        let center = (bounds.min_lon / 2 + bounds.max_lon / 2, bounds.min_lat / 2 + bounds.max_lat / 2);
        let dx = i64::from(mark.position.0) - i64::from(center.0);
        let dy = i64::from(mark.position.1) - i64::from(center.1);
        (!in_bounds(bounds, mark.position), (dx * dx + dy * dy) as u64, -i32::from(mark.elevation), mark.id)
    }

    fn retain(&mut self, mark: Mark) {
        if self
            .marks
            .iter()
            .any(|old| (mark.id != 0 && old.id == mark.id) || (old.kind == mark.kind && old.position == mark.position))
        {
            return;
        }
        if !self.marks.is_full() {
            let _ = self.marks.push(mark);
            return;
        }
        let mut counts = [0u8; KIND_SLOTS];
        for old in &self.marks {
            counts[old.kind.slot()] += 1;
        }
        let largest = *counts.iter().max().unwrap();
        let own_count = counts[mark.kind.slot()];
        let worst = self
            .marks
            .iter()
            .enumerate()
            .filter(
                |(_, old)| {
                    if own_count < largest {
                        counts[old.kind.slot()] == largest
                    } else {
                        old.kind == mark.kind
                    }
                },
            )
            .max_by_key(|(_, old)| self.retention_rank(**old))
            .map(|(i, _)| i);
        if let Some(i) = worst {
            if own_count < largest || self.retention_rank(mark) < self.retention_rank(self.marks[i]) {
                self.marks[i] = mark;
            }
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, vp: &Viewport, place: &mut PointPlacement) {
        for (point, kind) in self.placements(vp, place) {
            draw_glyph(cv, point, kind);
        }
    }

    /// The marks this frame draws, nearest first inside each fairness round. A mark offers the
    /// square its glyph owns to `place`, so the chrome, the rider, the waypoints and the other
    /// marks are one occupancy test. Icons go in before the settlement names, which is the whole
    /// priority rule between the two overlays.
    fn placements(&self, vp: &Viewport, place: &mut PointPlacement) -> Vec<(Point, Kind), DRAW_LIMIT> {
        let mpp = vp.meters_per_pixel();
        let limit = if mpp > 20.0 {
            8
        } else if mpp > 5.0 {
            16
        } else {
            DRAW_LIMIT
        };
        // Clear space between two glyphs. Wider at a coarse scale, where each mark stands for far
        // more ground than the glyph covers.
        let margin = if mpp > 20.0 { 12 } else { 2 };
        // Sort only small indices, leaving the persistent geographic cache untouched.
        let mut order: Vec<u8, CAPACITY> = (0..self.marks.len() as u8).collect();
        let key = |i: u8| {
            let mark = self.marks[i as usize];
            let (x, y) = vp.to_screen(mark.position.0, mark.position.1);
            let dx = i64::from(x) - vp.w as i64 / 2;
            let dy = i64::from(y) - vp.h as i64 / 2;
            (dx * dx + dy * dy, mark.id, mark.kind.slot(), mark.position)
        };
        crate::sort::sort_unstable_dyn(&mut order, &|a, b| key(*a).cmp(&key(*b)));
        let mut placed = Vec::<(Point, Kind), DRAW_LIMIT>::new();
        let mut counts = [0u8; KIND_SLOTS];
        let mut rejected = 0u64;
        for round in 0..limit as u8 {
            let before = placed.len();
            for &i in &order {
                if placed.len() == limit {
                    return placed;
                }
                let mark = self.marks[i as usize];
                if rejected & (1u64 << i) != 0 || counts[mark.kind.slot()] != round {
                    continue;
                }
                rejected |= 1u64 << i;
                let (x, y) = vp.to_screen(mark.position.0, mark.position.1);
                let r = HALO_RADIUS;
                // A glyph draws whole or not at all: a clipped one reads as a different symbol.
                if x - r < 0 || x + r >= vp.w as i32 || y - r < 0 || y + r >= vp.h as i32 {
                    continue;
                }
                // The mark owns the whole square from `-r` to `+r`, both ends.
                if !place.try_place(rect(x - r, y - r, 2 * r + 1, 2 * r + 1), margin) {
                    continue;
                }
                let _ = placed.push((Point::new(x, y), mark.kind));
                counts[mark.kind.slot()] += 1;
            }
            if placed.len() == before {
                break;
            }
        }
        placed
    }
}

fn in_bounds(b: BBox, p: (i32, i32)) -> bool {
    p.0 >= b.min_lon && p.0 <= b.max_lon && p.1 >= b.min_lat && p.1 <= b.max_lat
}

// Scale the compact bitmaps to legible device pixels without a larger asset or cache.
fn draw_glyph(cv: &mut impl Surface, p: Point, kind: Kind) {
    let rows: [u16; 11] = match kind {
        Kind::Place(PoiCategory::Peak) => {
            cv.triangle(p + Point::new(0, -6), p + Point::new(-10, 4), p + Point::new(10, 4), 0xffff);
            cv.triangle(p + Point::new(0, -4), p + Point::new(-7, 3), p + Point::new(7, 3), 0x0000);
            return;
        }
        Kind::Landmark => [
            0,
            0b00000100000,
            0b00011111000,
            0b01111111110,
            0b11111111111,
            0,
            0b01001001010,
            0b01001001010,
            0b01001001010,
            0b11111111111,
            0,
        ],
        Kind::Place(PoiCategory::Water) => [
            0b00000100000,
            0b00001110000,
            0b00001110000,
            0b00011111000,
            0b00111111100,
            0b01111111110,
            0b01101111110,
            0b01111111110,
            0b00111111100,
            0b00011111000,
            0,
        ],
        Kind::Place(PoiCategory::Campsite) => [
            0,
            0b00000100000,
            0b00001110000,
            0b00011111000,
            0b00111011100,
            0b00111011100,
            0b01110001110,
            0b11110001111,
            0b11100000111,
            0b11111111111,
            0,
        ],
        Kind::Place(PoiCategory::Accommodation) => [
            0,
            0,
            0b10000000000,
            0b10110000000,
            0b10110000000,
            0b11111111110,
            0b11111111111,
            0b10000000001,
            0b10000000001,
            0,
            0,
        ],
        Kind::Place(PoiCategory::Resupply) => [
            0b00011111000,
            0b00100000100,
            0b00100000100,
            0b11111111111,
            0b01000000010,
            0b01010101010,
            0b00101010100,
            0b00100000100,
            0b00011111000,
            0,
            0,
        ],
        Kind::Place(PoiCategory::Pharmacy) => [
            0,
            0b00011100000,
            0b00011100000,
            0b00011100000,
            0b11111111100,
            0b11111111100,
            0b11111111100,
            0b00011100000,
            0b00011100000,
            0b00011100000,
            0,
        ],
        Kind::Place(PoiCategory::BikeShop) => [
            0,
            0b00110001100,
            0b00010010000,
            0b00010110000,
            0b01111111110,
            0b10011100101,
            0b10101010101,
            0b10001010001,
            0b01110001110,
            0,
            0,
        ],
        Kind::Place(PoiCategory::Train) => [
            0b00111111100,
            0b01000000010,
            0b01011111010,
            0b01011111010,
            0b01000000010,
            0b01010001010,
            0b01111111110,
            0b00100000100,
            0b01000000010,
            0b01111111110,
            0,
        ],
        Kind::Place(PoiCategory::Food) => [
            0b10010010000,
            0b10010010110,
            0b10010010110,
            0b11110010110,
            0b00100010110,
            0b00100010010,
            0b00100000010,
            0b00100000010,
            0b00100000010,
            0,
            0,
        ],
        Kind::Place(PoiCategory::CableCar) => [
            0b11100000000,
            0b00011111000,
            0b00000100111,
            0b00000100000,
            0b01111111110,
            0b01000100010,
            0b01000100010,
            0b01111111110,
            0b01111111110,
            0b01111111110,
            0,
        ],
        Kind::Place(PoiCategory::Pass) => [
            0,
            0b00100000100,
            0b00100000100,
            0b01110001110,
            0b01110001110,
            0b01111011110,
            0b11111111111,
            0b11111111111,
            0b11111111111,
            0,
            0,
        ],
        Kind::Place(PoiCategory::Shelter) => [
            0,
            0b00000100000,
            0b00011111000,
            0b01111111110,
            0b11111111111,
            0b00100000100,
            0b00100000100,
            0b00100000100,
            0b00100000100,
            0b00100000100,
            0,
        ],
        Kind::Place(PoiCategory::Toilets) => [
            0b01100100110,
            0b01100100110,
            0b00000100000,
            0b11110100110,
            0b11110101111,
            0b11110101111,
            0b01100101111,
            0b01100100110,
            0b01100100110,
            0b01100100110,
            0,
        ],
        Kind::Place(PoiCategory::Rest) => [
            0,
            0,
            0b00111111100,
            0b00010001000,
            0b11111111111,
            0b00100000100,
            0b01100000110,
            0b01000000010,
            0b11000000011,
            0,
            0,
        ],
        Kind::Place(PoiCategory::Viewpoint) => [
            0,
            0,
            0b00011111000,
            0b01110001110,
            0b11001110011,
            0b10011111001,
            0b11001110011,
            0b01110001110,
            0b00011111000,
            0,
            0,
        ],
    };
    let ink = if kind == Kind::Place(PoiCategory::Water) { 0x0015 } else { 0x2104 };
    let (left, top) = (p.x - 11, p.y - 11);
    // A one-pixel white outline follows the glyph, drawn whole before the ink. Band `k` is the two
    // device rows either side of glyph row `k`'s top edge: the cells of rows `k - 1` and `k` both
    // reach into it, and each run of them grows by a pixel to either side.
    for k in 0..=rows.len() {
        let touched = rows.get(k).copied().unwrap_or(0) | k.checked_sub(1).map_or(0, |above| rows[above]);
        for (x, n) in runs(touched) {
            let band =
                rect(left + x * GLYPH_SCALE - 1, top + k as i32 * GLYPH_SCALE - 1, n * GLYPH_SCALE + 2, GLYPH_SCALE);
            cv.fill(band, 0xffff);
        }
    }
    for (y, bits) in rows.into_iter().enumerate() {
        for (x, n) in runs(bits) {
            cv.fill(rect(left + x * GLYPH_SCALE, top + y as i32 * GLYPH_SCALE, n * GLYPH_SCALE, GLYPH_SCALE), ink);
        }
    }
}

/// The runs of set cells in an 11-cell glyph row, as (first cell, length). Cell 0 is bit 10.
fn runs(bits: u16) -> impl Iterator<Item = (i32, i32)> {
    let on = move |x: i32| (0..11).contains(&x) && bits & (1 << (10 - x)) != 0;
    (0..11).filter(move |&x| on(x) && !on(x - 1)).map(move |x| (x, (x..).take_while(|&e| on(e)).count() as i32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::cell::Cell;
    use embedded_graphics::primitives::Rectangle;
    use obc_formats::io::{ByteSource, Error, SliceSource};
    use obc_reader::{MapCache, MapTables};
    use obcm_testkit::{build_poi_map, PoiSpec};

    /// The kinds of a crowded view.
    const KINDS: [Kind; 9] = [
        Kind::Landmark,
        Kind::Place(PoiCategory::Peak),
        Kind::Place(PoiCategory::Water),
        Kind::Place(PoiCategory::Campsite),
        Kind::Place(PoiCategory::Accommodation),
        Kind::Place(PoiCategory::Resupply),
        Kind::Place(PoiCategory::Pharmacy),
        Kind::Place(PoiCategory::BikeShop),
        Kind::Place(PoiCategory::Train),
    ];

    struct CountSource<'a> {
        bytes: &'a [u8],
        reads: Cell<usize>,
        fail: Cell<bool>,
    }
    impl ByteSource for CountSource<'_> {
        fn len(&self) -> u64 {
            self.bytes.len() as u64
        }
        fn read_at(&self, off: u64, dst: &mut [u8]) -> Result<(), Error> {
            self.reads.set(self.reads.get() + 1);
            if self.fail.get() {
                return Err(Error::Io);
            }
            SliceSource(self.bytes).read_at(off, dst)
        }
    }
    /// One place of every category, on one line; the summit is 3000 m high.
    fn map() -> std::vec::Vec<u8> {
        let mut cats = std::vec::Vec::new();
        for (i, cat) in PoiCategory::ALL.into_iter().enumerate() {
            let subtype = (1..).find(|&s| poi_category_of(s) == Some(cat)).unwrap();
            cats.push((
                cat.id(),
                std::vec![PoiSpec {
                    lat: 46_000_000,
                    lon: 8_000_000 + 100 * i as i32,
                    subtype,
                    name: "".into(),
                    payload: if cat == PoiCategory::Peak { 3000 } else { 0xffff },
                }],
            ));
        }
        build_poi_map((7_900_000, 45_900_000, 8_100_000, 46_100_000), 512, &cats)
    }
    fn settle(icons: &mut MapIcons, reader: Option<&Reader>, vp: &Viewport, settings: &Settings) {
        let mut now = 0;
        for _ in 0..2000 {
            icons.prepare(reader, vp, settings, now);
            let Some(delay) = icons.wake_in(now) else {
                return;
            };
            now += delay.max(1);
        }
        panic!("query did not settle");
    }
    fn view() -> Viewport {
        Viewport::new(240.0, 320.0, 8_000_000, 46_000_000, obc_render::zoom_for_mpp(3.0))
    }

    /// The square a mark centred at `p` owns, as `placements` offers it.
    fn glyph_box(p: Point) -> Rectangle {
        rect(p.x - HALO_RADIUS, p.y - HALO_RADIUS, 2 * HALO_RADIUS + 1, 2 * HALO_RADIUS + 1)
    }

    /// `a`, grown by `margin` on each side, shares a pixel with `b`.
    fn touches(a: Rectangle, margin: i32, b: Rectangle) -> bool {
        let edges = |r: Rectangle, m: i32| {
            let (l, t) = (r.top_left.x - m, r.top_left.y - m);
            (l, t, l + r.size.width as i32 + 2 * m, t + r.size.height as i32 + 2 * m)
        };
        let (al, at, ar, ab) = edges(a, margin);
        let (bl, bt, br, bb) = edges(b, 0);
        al < br && bl < ar && at < bb && bt < ab
    }

    #[test]
    fn selected_categories_unnamed_peaks_cache_rotation_replacement_and_read_failure() {
        let bytes = map();
        let source = CountSource { bytes: &bytes, reads: Cell::new(0), fail: Cell::new(false) };
        let tables = MapTables::parse(&source).unwrap();
        let cache = MapCache::new();
        let reader = Reader::new(&source, &tables, &cache);
        let mut icons = MapIcons::new();
        let mut settings = Settings { map_landmarks: false, ..Settings::default() };
        let shown = settings.map_categories().len() + 1;
        let vp = view();
        settle(&mut icons, Some(&reader), &vp, &settings);
        assert_eq!(icons.marks.len(), shown, "the default categories and the unnamed summit");
        assert!(icons.marks.iter().any(|m| m.kind == Kind::Place(PoiCategory::Peak) && m.elevation == 3000));
        let reads = source.reads.get();
        settle(&mut icons, Some(&reader), &vp, &settings);
        let rotated = Viewport::new_rotated(240.0, 320.0, vp.cam_lon + 50, vp.cam_lat, vp.zoom, 0.3);
        settle(&mut icons, Some(&reader), &rotated, &settings);
        assert_eq!(reads, source.reads.get(), "pan and rotation inside cover do not read storage");
        let zoomed = Viewport::new(240.0, 320.0, vp.cam_lon, vp.cam_lat, obc_render::zoom_for_mpp(9.0));
        icons.prepare(Some(&reader), &zoomed, &settings, 1000);
        assert_eq!(icons.marks.len(), shown, "zoom retains existing marks before refill finishes");
        assert!(icons.query.is_some(), "transition is exercised during a partial query");
        assert_eq!(icons.wake_in(1000), Some(1), "refill resumes on the next available frame");
        (settings.map_poi_categories, settings.map_poi_categories_more) = (3, 0);
        icons.prepare(Some(&reader), &vp, &settings, 1001);
        assert_eq!(icons.marks.len(), 3, "disabled categories disappear without blanking enabled marks");
        settle(&mut icons, Some(&reader), &vp, &settings);
        assert_eq!(icons.marks.len(), 3);
        settings.map_pois = false;
        settings.map_peaks = false;
        let reads = source.reads.get();
        settle(&mut icons, Some(&reader), &vp, &settings);
        assert!(icons.marks.is_empty());
        assert_eq!(reads, source.reads.get(), "hidden categories cause no storage queries");
        settings.map_pois = true;
        settle(&mut icons, Some(&reader), &vp, &settings);
        assert_eq!(icons.marks.len(), 2, "master switch preserves water/campsite selection");
        source.fail.set(true);
        let replacement = MapTables::parse(&SliceSource(&bytes)).unwrap();
        let reader = Reader::new(&source, &replacement, &cache);
        settle(&mut icons, Some(&reader), &vp, &settings);
        assert!(icons.marks.is_empty(), "replacement never retains stale marks after failed reads");
        settle(&mut icons, None, &vp, &settings);
        assert!(icons.coverage.is_none());
    }

    #[test]
    fn a_parked_map_steps_icons_in_the_pass_and_repaints_once() {
        use crate::screen::{MapScreen, Screen, Transition};
        let bytes = map();
        let source = SliceSource(&bytes);
        let tables = MapTables::parse(&source).unwrap();
        let cache = MapCache::new();
        let reader = Reader::new(&source, &tables, &cache);
        let vp = view();
        let mut app = crate::App::new(crate::AppState::new(vp.cam_lon, vp.cam_lat, vp.zoom));
        app.set_settings(Settings { map_landmarks: false, ..Settings::default() });
        crate::screen::apply(&mut app.ui.stack, Transition::Push(Screen::Map(MapScreen::new())));
        app.advance_animations(obc_ports::InputClock(1_000));
        let mut scratch = std::boxed::Box::new(obc_render::RenderScratch::new());
        let mut panel = crate::harness::support::Buf::new(240, 320);
        app.render_frame(Some(&mut scratch), &mut panel, &reader, None, 240.0, 320.0, |_| {
            embedded_graphics::pixelcolor::Rgb888::new(0, 0, 0)
        });
        let _ = app.take_dirty();
        assert!(app.ui.map_icons.loading(), "one render's bounded steps leave the query open");

        app.advance_animations(obc_ports::InputClock(1_001));
        assert!(!app.take_dirty().map, "a due icon step does not redraw the map");
        let mut steps = 0;
        let mut repaints = 0;
        while app.map_icons_pending() {
            steps += 1;
            repaints += usize::from(app.prepare_map_icons(Some(&reader)));
        }
        assert!(steps > 1, "the host runs several steps within one pass");
        assert_eq!(repaints, 1, "the query asks for one repaint, when it closes");
        assert_eq!(
            app.ui.map_icons.marks.len(),
            app.settings().map_categories().len() + 1,
            "the default categories and the summit"
        );
        assert_eq!(app.ui.map_icons.wake_in(1_001), None, "a closed query arms no wake");
    }

    #[test]
    fn crowding_priorities_protect_rider_and_chrome_with_bounded_stable_output() {
        let vp = view();
        let mut icons = MapIcons::new();
        for i in 0..100 {
            let position = vp.to_map(20.0 + (i % 10) as f32 * 21.0, 45.0 + (i / 10) as f32 * 22.0);
            for kind in KINDS {
                icons.retain(Mark { id: i + 1 + (kind.slot() as u64) * 100, position, elevation: 1000, kind });
            }
        }
        assert_eq!(icons.marks.len(), CAPACITY);
        // The frame's reserved chrome: a rider at the panel centre, a header and a bottom panel.
        let rider = rect(108, 148, 24, 24);
        let (header, panel) = (rect(0, 0, 240, 31), rect(0, 269, 240, 51));
        let frame = [rider, header, panel];
        let placed = icons.placements(&vp, &mut PointPlacement::new(&frame));
        assert!(!placed.is_empty() && placed.len() <= DRAW_LIMIT);
        assert_eq!(placed, icons.placements(&vp, &mut PointPlacement::new(&frame)));
        for (i, (p, _)) in placed.iter().enumerate() {
            let b = glyph_box(*p);
            assert!(b.top_left.x >= 0 && b.top_left.y >= 0, "the glyph draws whole");
            assert!(
                b.top_left.x + b.size.width as i32 <= 240 && b.top_left.y + b.size.height as i32 <= 320,
                "the glyph draws whole"
            );
            for r in frame {
                assert!(!touches(b, 0, r), "the glyph clears the reserved chrome");
            }
            assert!(placed[..i].iter().all(|(q, _)| !touches(b, 2, glyph_box(*q))), "the glyphs hold the margin apart");
        }
        let mut settings = Settings::default();
        assert!(Selection::for_view(&settings, 10.01).categories.is_empty());
        assert!(Selection::for_view(&settings, 10.0).categories.contains(PoiCategory::Peak));
        assert!(
            !Selection::for_view(&settings, 10.01).categories.contains(PoiCategory::Peak),
            "index-only contours do not show peaks"
        );
        settings.map_contours = false;
        assert!(
            !Selection::for_view(&settings, 1.0).categories.contains(PoiCategory::Peak),
            "the contour switch also hides peaks"
        );
        settings.map_contours = true;
        settings.map_peaks = false;
        assert!(!Selection::for_view(&settings, 1.0).categories.contains(PoiCategory::Peak));
    }
    #[test]
    fn crowded_views_offer_nearest_from_each_category_before_seconds() {
        let vp = view();
        let kinds = KINDS;
        let mut icons = MapIcons::new();
        for i in 0..27 {
            icons.retain(Mark {
                id: i as u64 + 1,
                position: vp.to_map(20.0 + (i % 5) as f32 * 45.0, 47.0 + (i / 5) as f32 * 40.0),
                elevation: 1000,
                kind: kinds[i % kinds.len()],
            });
        }
        let placed = icons.placements(&vp, &mut PointPlacement::new(&[]));
        assert_eq!(placed.len(), DRAW_LIMIT);
        for round in placed[..18].as_chunks::<9>().0 {
            for kind in kinds {
                assert_eq!(round.iter().filter(|(_, k)| *k == kind).count(), 1);
            }
        }
        for kind in kinds {
            let nearest = icons
                .marks
                .iter()
                .filter(|mark| mark.kind == kind)
                .map(|mark| {
                    let (x, y) = vp.to_screen(mark.position.0, mark.position.1);
                    ((x - 120).pow(2) + (y - 160).pow(2), Point::new(x, y))
                })
                .min_by_key(|(distance, _)| *distance)
                .unwrap()
                .1;
            assert_eq!(placed.iter().find(|(_, k)| *k == kind).unwrap().0, nearest);
        }
        icons.marks.reverse();
        assert_eq!(
            placed,
            icons.placements(&vp, &mut PointPlacement::new(&[])),
            "source order does not change selection"
        );
        for mark in &mut icons.marks {
            mark.kind = Kind::Place(PoiCategory::Water);
        }
        assert_eq!(
            icons.placements(&vp, &mut PointPlacement::new(&[])).len(),
            DRAW_LIMIT,
            "one category may fill all free slots"
        );
    }

    /// A bitmap glyph is its ink inside exactly one pixel of white outline, all around, and touches
    /// nothing further out, so the ground beside it stays visible.
    #[test]
    fn a_bitmap_glyph_is_ink_inside_a_one_pixel_white_outline() {
        use embedded_graphics::pixelcolor::Rgb888;
        let ground = Rgb888::new(1, 2, 3);
        let colour = |c: u16| Rgb888::new((c >> 8) as u8, c as u8, 7);
        let white = colour(0xffff);
        let places = PoiCategory::ALL.into_iter().filter(|&c| c != PoiCategory::Peak).map(Kind::Place);
        for kind in places.chain([Kind::Landmark]) {
            let mut buf = crate::harness::support::Buf::new(40, 40);
            buf.px.fill(ground);
            draw_glyph(&mut obc_render::Canvas::new(&mut buf, &colour), Point::new(20, 20), kind);
            let inked = |x: i32, y: i32| {
                (0..40).contains(&x) && (0..40).contains(&y) && ![white, ground].contains(&buf.get(x, y))
            };
            assert!(buf.px.iter().any(|&c| ![white, ground].contains(&c)), "{kind:?} inks");
            for y in 0..40 {
                for x in 0..40 {
                    let near = (-1..=1).any(|dy| (-1..=1).any(|dx| inked(x + dx, y + dy)));
                    if !inked(x, y) {
                        assert_eq!(buf.get(x, y), if near { white } else { ground }, "{kind:?} at ({x}, {y})");
                    }
                }
            }
        }
    }

    /// A waypoint diamond comes in as reserved chrome, because it inks over the glyphs. The mark it
    /// covers is dropped, not moved, and the marks beside it are untouched.
    #[test]
    fn a_reserved_waypoint_diamond_drops_the_glyph_over_it() {
        let vp = view();
        let mut icons = MapIcons::new();
        for i in 0..6 {
            icons.retain(Mark {
                id: i as u64 + 1,
                position: vp.to_map(40.0 + i as f32 * 32.0, 160.0),
                elevation: 1000,
                kind: Kind::Place(PoiCategory::Water),
            });
        }
        let free = icons.placements(&vp, &mut PointPlacement::new(&[]));
        assert!(free.len() > 1, "the marks are placed with nothing reserved");
        let covered = free[0].0;
        // The box `label_reserved` gives a diamond, centred on the mark it covers.
        let r = 4;
        let diamond = rect(covered.x - r, covered.y - r, 2 * r + 1, 2 * r + 1);
        let held = icons.placements(&vp, &mut PointPlacement::new(&[diamond]));
        assert!(!held.iter().any(|(p, _)| *p == covered), "the glyph over the diamond is dropped");
        assert_eq!(held.len(), free.len() - 1, "and only that one");
    }

    #[test]
    fn full_cache_reserves_space_for_sparse_categories() {
        let mut icons = MapIcons::new();
        for i in 0..CAPACITY {
            icons.retain(Mark {
                id: i as u64 + 1,
                position: (i as i32, 0),
                elevation: 0,
                kind: Kind::Place(PoiCategory::Water),
            });
        }
        icons.retain(Mark { id: 100, position: (1000, 0), elevation: 0, kind: Kind::Place(PoiCategory::Campsite) });
        assert_eq!(icons.marks.len(), CAPACITY);
        assert!(icons.marks.iter().any(|m| m.kind == Kind::Place(PoiCategory::Campsite)));
        assert!(!icons.marks.iter().any(|m| m.id == 64), "farthest item from the crowded category yields its slot");
    }

    #[test]
    fn visible_candidates_beat_padding_and_dense_pans_refill_with_bounded_reads() {
        let vp = view();
        let mut pois = std::vec::Vec::new();
        for i in 0..68 {
            let position = vp.to_map(if i < 64 { 60.0 + i as f32 } else { 300.0 + (i - 64) as f32 }, 160.0);
            pois.push(PoiSpec { lon: position.0, lat: position.1, subtype: 1, name: "".into(), payload: 0xffff });
        }
        let bytes = build_poi_map((7_900_000, 45_900_000, 8_100_000, 46_100_000), 512, &[(1, pois)]);
        let source = CountSource { bytes: &bytes, reads: Cell::new(0), fail: Cell::new(false) };
        let tables = MapTables::parse(&source).unwrap();
        let cache = MapCache::new();
        let reader = Reader::new(&source, &tables, &cache);
        let settings = Settings {
            map_peaks: false,
            map_landmarks: false,
            map_poi_categories: 1,
            map_poi_categories_more: 0,
            ..Settings::default()
        };
        let mut icons = MapIcons::new();
        settle(&mut icons, Some(&reader), &vp, &settings);
        assert_eq!(icons.marks.len(), CAPACITY);
        assert!(icons.marks.iter().all(|m| in_bounds(vp.visible_bbox(), m.position)));
        let reads = source.reads.get();
        let (lon, lat) = vp.to_map(125.0, 160.0);
        let jittered = Viewport::new(240.0, 320.0, lon, lat, vp.zoom);
        icons.prepare(Some(&reader), &jittered, &settings, 1000);
        assert_eq!(source.reads.get(), reads, "small camera changes reuse even a full cache");
        let (lon, lat) = vp.to_map(239.0, 160.0);
        let panned = Viewport::new(240.0, 320.0, lon, lat, vp.zoom);
        assert!(icons.coverage.unwrap().contains(&panned.visible_bbox()));
        assert!(icons.marks.iter().any(|m| in_bounds(panned.visible_bbox(), m.position)));
        assert!(
            icons.placements(&panned, &mut PointPlacement::new(&[])).is_empty(),
            "remaining cached points are clipped at the edge"
        );
        icons.prepare(Some(&reader), &panned, &settings, 1001);
        assert_eq!(icons.marks.len(), CAPACITY, "refill does not blank the existing icons");
        assert!(icons.query.is_some());
        let (lon, lat) = vp.to_map(309.0, 160.0);
        let moving = Viewport::new(240.0, 320.0, lon, lat, vp.zoom);
        assert!(icons.coverage.unwrap().contains(&moving.visible_bbox()));
        icons.prepare(Some(&reader), &moving, &settings, 1002);
        assert_eq!(icons.visible, Some(panned.visible_bbox()), "an in-coverage pan does not restart a pending query");
        let mut now = 1002;
        for _ in 0..2000 {
            if icons.visible == Some(moving.visible_bbox()) && icons.wake_in(now).is_none() {
                break;
            }
            let delay = icons.wake_in(now).expect("a completed old-view query must wake to refill the latest view");
            now += delay.max(1);
            icons.prepare(Some(&reader), &moving, &settings, now);
        }
        assert_eq!(icons.visible, Some(moving.visible_bbox()));
        assert!(icons.wake_in(now).is_none());
        assert!(
            !icons.placements(&moving, &mut PointPlacement::new(&[])).is_empty(),
            "newly visible padded points are discovered"
        );
        let reads = source.reads.get();
        icons.prepare(Some(&reader), &moving, &settings, 10000);
        assert_eq!(source.reads.get(), reads, "a settled dense view does not keep reading");
        let mut query = MapPointQuery::new(reader.generation(), vp.visible_bbox(), PoiCategorySet::ALL);
        for _ in 0..1000 {
            let before = source.reads.get();
            let done = query.step(&reader, |_| {}).unwrap();
            assert!(source.reads.get() - before <= 1, "one query step performs at most one source read");
            if done {
                return;
            }
        }
        panic!("bounded walk did not finish");
    }

    #[test]
    fn transient_reads_retry_and_completed_or_persistent_failure_stops_waking() {
        let bytes = map();
        let source = CountSource { bytes: &bytes, reads: Cell::new(0), fail: Cell::new(false) };
        let tables = MapTables::parse(&source).unwrap();
        let cache = MapCache::new();
        let reader = Reader::new(&source, &tables, &cache);
        let settings = Settings { map_landmarks: false, ..Settings::default() };
        let mut icons = MapIcons::new();
        source.fail.set(true);
        icons.prepare(Some(&reader), &view(), &settings, 0);
        assert_eq!(icons.wake_in(0), Some(1000));
        let reads = source.reads.get();
        icons.prepare(Some(&reader), &view(), &settings, 999);
        assert_eq!(source.reads.get(), reads);
        source.fail.set(false);
        let mut now = 1000;
        for _ in 0..100 {
            icons.prepare(Some(&reader), &view(), &settings, now);
            if icons.wake_in(now).is_none() {
                break;
            }
            now += 50;
        }
        assert_eq!(icons.marks.len(), settings.map_categories().len() + 1);
        assert!(icons.wake_in(now).is_none());
        let reads = source.reads.get();
        icons.prepare(Some(&reader), &view(), &settings, now + 5000);
        assert_eq!(source.reads.get(), reads);
        source.fail.set(true);
        icons = MapIcons::new();
        settle(&mut icons, Some(&reader), &view(), &settings);
        assert!(icons.marks.is_empty() && icons.wake_in(5000).is_none());
    }

    #[test]
    fn installed_landmarks_load_in_bounded_steps_and_visibility_is_independent() {
        use obc_formats::obcm::{self, landmarks::*};
        let mut bytes = map();
        let count = 100;
        let payload = SECTION_HEADER_LEN + count * RECORD_LEN;
        let mut section = std::vec![0;payload];
        section[..4].copy_from_slice(&(count as u32).to_le_bytes());
        section[4..6].copy_from_slice(&(RECORD_LEN as u16).to_le_bytes());
        section[6..8].copy_from_slice(&SECTION_VERSION.to_le_bytes());
        section[8..12].copy_from_slice(&(payload as u32).to_le_bytes());
        section[12..16].copy_from_slice(&((payload + 4) as u32).to_le_bytes());
        for i in 0..count {
            let record = LandmarkRecord {
                qid: 1000 + i as u64,
                lon: 8_000_000 + i as i32 * 10,
                lat: 46_000_100,
                category: 2,
                hours_ref: 0xffff,
                osm: None,
                name: ContentRef { offset: payload as u32, len: 4 },
                articles: ContentRef::default(),
                photo: ContentRef::default(),
                photo_attribution: ContentRef::default(),
            };
            let start = SECTION_HEADER_LEN + i * RECORD_LEN;
            section[start..start + RECORD_LEN].copy_from_slice(&record.encode());
        }
        section.extend_from_slice(b"Site");
        let start = obcm_testkit::align_up(bytes.len());
        bytes.resize(start, 0);
        bytes.extend(section);
        bytes.resize(obcm_testkit::align_up(bytes.len()), 0);
        let len = bytes.len() - start;
        bytes[obcm::HEADER_LANDMARK_OFFSET_OFF..obcm::HEADER_LANDMARK_OFFSET_OFF + 4]
            .copy_from_slice(&obcm_testkit::scaled(start).to_le_bytes());
        bytes[obcm::HEADER_LANDMARK_LENGTH_OFF..obcm::HEADER_LANDMARK_LENGTH_OFF + 4]
            .copy_from_slice(&obcm_testkit::scaled(len).to_le_bytes());
        let source = CountSource { bytes: &bytes, reads: Cell::new(0), fail: Cell::new(false) };
        let tables = MapTables::parse(&source).unwrap();
        let cache = MapCache::new();
        let reader = Reader::new(&source, &tables, &cache);
        let mut icons = MapIcons::new();
        let settings = Settings { map_pois: false, map_peaks: false, ..Settings::default() };
        let mut frames = 0;
        for now in (0..5000).step_by(50) {
            let before = source.reads.get();
            icons.prepare(Some(&reader), &view(), &settings, now);
            assert!(source.reads.get() - before <= 20, "landmark scan never drains a latitude band in one frame");
            frames += 1;
            if icons.wake_in(now).is_none() {
                break;
            }
        }
        assert!(frames > 1);
        assert_eq!(icons.marks.len(), CAPACITY, "landmarks use the shared budget, not an eight-item page limit");
        assert!(icons.marks.iter().all(|mark| mark.kind == Kind::Landmark));
        let off = Settings { map_landmarks: false, ..settings };
        icons.prepare(Some(&reader), &view(), &off, 6000);
        assert!(icons.marks.is_empty(), "hidden marks disappear before refill completes");
    }
}
