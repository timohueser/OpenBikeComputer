//! The map reader over a hostile `.obcm`: the tables, then every query the renderer, the app and
//! the board make of a [`Reader`], driven the way they drive them. The nav graph is `map_nav`'s.

use heapless::Vec as Fixed;
use obc_formats::articles;
use obc_formats::io::{ByteSource, SliceSource, WindowSource};
use obc_formats::obcm::landmarks::{
    ContentRef, LandmarkRecord, CREDIT_FIELDS, MAX_ATTRIBUTION_BYTES, MAX_NAME_BYTES, MAX_PAGE_BYTES, MAX_TEXT_BYTES,
    PHOTO_MAX_COMPRESSED, PHOTO_PIXELS, RECORD_LEN, SECTION_HEADER_LEN, SECTION_VERSION,
};
use obc_formats::obcm::{
    subtype_of_kind, PoiMetadata, SourceId, HEADER_LANDMARK_OFFSET_OFF, HEADER_PEAK_OFFSET_OFF, POI_HOURS_BLOB_LEN,
    SETTLEMENT_CATEGORY_ID, SETTLEMENT_SUBTYPE_TOWN, SETTLEMENT_SUBTYPE_VILLAGE, SUMMIT_CATEGORY_ID, SUMMIT_SUBTYPE_ID,
};
use obc_map_scene::{cos_lat, ground_dist_m_cl, BBox};
use obc_reader::landmarks::{self, LandmarkDirectory, LandmarkHit, LandmarkQuery};
use obc_reader::photo::{PhotoDecoder, Progress};
use obc_reader::reader::places::{HoursFilter, PlaceCache, PlaceQuery, PlaceWindow, QueryProgress, PLACE_PAGE_SIZE};
use obc_reader::reader::MapPointQuery;
use obc_reader::{
    peaks, CorridorPoi, FeatureRef, MapCache, MapStyleSet, MapTables, PoiCategory, PoiCategorySet, Reader, RoutePath,
    MAX_FEAT_PTS, MAX_FEAT_RINGS,
};
use obcm_testkit::{
    align_up, append_dark_styles, build_file, build_poi_map_with_hours, build_priority_tree, pack_line, pack_line16,
    pack_poly, pack_poly_hole, scaled, seal, LodSpec, PoiSpec, Style, FILLER,
};

use crate::{Input, Source};

const FACTOR: u64 = 5;
/// The steering bytes between the fault position and the map file.
const STEER: usize = 54;
/// Steps of one resumable query: a frame's worth on the device.
const STEPS: usize = 128;
/// Chunks of one walk that are decoded.
const CHUNKS: usize = 8;
/// A photo needs about 220 steps: one for each 256 bytes read and each 4096 pixels written.
const PHOTO_STEPS: usize = 512;

pub fn run(data: &[u8]) {
    let mut input = Input(data);
    let fail_at = input.u16();
    let mut steer = Input(input.take(STEER));
    let source = Source::new(input.rest(), fail_at, FACTOR);
    let Ok(tables) = MapTables::parse(&source) else { return };
    let ask = Ask::read(&mut steer, &tables.bbox);
    let cache = MapCache::new_boxed();
    let place_cache = (ask.flags & PLACE_CACHE != 0).then(place_cache);
    let reader = Reader::new(&source, &tables, &cache);
    let reader = if ask.flags & DARK != 0 { reader.with_style_set(MapStyleSet::Dark) } else { reader };
    let reader = place_cache.as_ref().map_or(reader, |cache| reader.with_place_cache(cache));

    geometry(&reader, &ask);
    places(&reader, &ask);
    let summits = points(&reader, &ask);
    hours(&reader, ask.hours_ref, ask.local);
    landmark_content(&reader, &ask);
    peak_content(&reader, &ask, &summits);
}

const DARK: u8 = 1;
const PLACE_CACHE: u8 = 2;
const ALL_HOURS: u8 = 4;
const SETTLEMENTS: u8 = 8;
const WITHIN: u8 = 16;
const BACKWARDS: u8 = 32;
const SUMMITS: u8 = 64;
const RAW_POSITION: u8 = 128;

/// What the queries ask for, in the order the steering bytes give it.
struct Ask {
    flags: u8,
    at: (i32, i32),
    view: BBox,
    radius_m: u32,
    categories: PoiCategorySet,
    local: Option<(u8, u16)>,
    language: [u8; 2],
    mpp: f32,
    /// Styles with a bit of this mask are skipped undecoded.
    skip_styles: u8,
    chunk: u32,
    offset: usize,
    route: Path,
    from_m: u32,
    to_m: u32,
    half_width_m: u16,
    hours_ref: u16,
    index: u32,
    source: SourceId,
}

impl Ask {
    fn read(input: &mut Input<'_>, bbox: &BBox) -> Self {
        let flags = input.u8();
        let at = position(bbox, flags & RAW_POSITION != 0, input.i32(), input.i32());
        let half = i32::MAX >> (input.u8() % 32);
        let view = BBox {
            min_lon: at.0.saturating_sub(half),
            min_lat: at.1.saturating_sub(half),
            max_lon: at.0.saturating_add(half),
            max_lat: at.1.saturating_add(half),
        };
        let radius_m = u32::MAX >> (input.u8() % 32);
        let bits = input.u16();
        let categories = PoiCategory::ALL
            .into_iter()
            .enumerate()
            .filter(|(i, _)| bits >> i & 1 != 0)
            .fold(PoiCategorySet::EMPTY, |set, (_, category)| set.with(category));
        // The app's clock gives a weekday and a minute of the day, or nothing before it is set.
        let (weekday, minute) = (input.u8(), input.u16());
        let local = (weekday < 0x80).then_some((weekday % 7, minute % 1440));
        Ask {
            flags,
            at,
            view,
            radius_m,
            categories,
            local,
            language: [*b"en", *b"de", *b"fr", *b"es"][input.u8() as usize % 4],
            mpp: input.u16() as f32 / 16.0,
            skip_styles: input.u8(),
            chunk: input.u32(),
            offset: input.u16() as usize,
            route: Path::new(at, (input.u16() as i16, input.u16() as i16)),
            from_m: input.u32(),
            to_m: input.u32(),
            half_width_m: input.u16(),
            hours_ref: input.u16(),
            index: input.u32(),
            source: SourceId(input.u32() as u64 | (input.u32() as u64) << 32),
        }
    }
}

/// The latitudes a position is kept to. A camera next to a pole sees every longitude, and the
/// view arithmetic of the app overflows there whatever the map holds: not a finding about a file.
const MAX_LAT: i32 = 85_000_000;

/// A query position. The offsets place it inside the map's box, around the centre, so a query
/// usually meets data; `raw` takes the pair as it is, for a position outside the box. Either
/// way it is a place a rider can be: the device asks about a fix or its camera, never about more.
pub(crate) fn position(bbox: &BBox, raw: bool, lon: i32, lat: i32) -> (i32, i32) {
    let inside = |min: i32, max: i32, offset: i32| {
        let (min, max) = (min as i64, max as i64);
        ((min + max) / 2 + (max - min) * (offset as i16 as i64) / 0x1_0000) as i32
    };
    let (lon, lat) = if raw {
        (lon, lat)
    } else {
        (inside(bbox.min_lon, bbox.max_lon, lon), inside(bbox.min_lat, bbox.max_lat, lat))
    };
    (lon.clamp(-180_000_000, 180_000_000), lat.clamp(-MAX_LAT, MAX_LAT))
}

/// The steering bytes that make [`position`] give the first styled point of `map`, of its finest
/// level that has one, so a seed's view has something to draw; the centre for a map without
/// geometry.
pub(crate) fn position_of_data(map: &[u8]) -> [u8; 8] {
    let source = SliceSource(map);
    let tables = MapTables::parse(&source).expect("a seed map");
    let cache = MapCache::new_boxed();
    let reader = Reader::new(&source, &tables, &cache);
    let bbox = &tables.bbox;
    let mut points = Fixed::<_, MAX_FEAT_PTS>::new();
    let mut rings = Fixed::<_, MAX_FEAT_RINGS>::new();
    let mut found = None;
    for lod in (0..tables.lods().len()).rev() {
        let _ = reader.for_each_chunk(lod, bbox, |chunk, node| {
            let _ = reader.for_each_feature(lod, chunk, &node, &mut points, &mut rings, |feature| {
                let inside = |&(lon, lat): &(i32, i32)| {
                    (bbox.min_lon..=bbox.max_lon).contains(&lon) && (bbox.min_lat..=bbox.max_lat).contains(&lat)
                };
                if found.is_none() && reader.style(feature.style_id).is_some() {
                    found = feature.points().first().copied().filter(inside);
                }
            });
        });
    }
    let offset = |min: i32, max: i32, at: i32| {
        let (min, max, at) = (min as i64, max as i64, at as i64);
        ((at - (min + max) / 2) * 0x1_0000 / (max - min)) as i32
    };
    let (lon, lat) = found.map_or((0, 0), |(lon, lat)| {
        (offset(bbox.min_lon, bbox.max_lon, lon), offset(bbox.min_lat, bbox.max_lat, lat))
    });
    [lon.to_le_bytes(), lat.to_le_bytes()].concat().try_into().unwrap()
}

/// The place cache the board lends a reader while a search screen owns the arena.
pub(crate) fn place_cache() -> Box<PlaceCache> {
    let mut cache = Box::<PlaceCache>::new_uninit();
    // SAFETY: the box is aligned, writable and unshared, and `init_in_place` initializes all of it.
    unsafe {
        PlaceCache::init_in_place(cache.as_mut_ptr());
        cache.assume_init()
    }
}

/// A route for the corridor queries as `obc-route` hands one to the reader: valid positions, in
/// chunks that share their seam point, with the distance along the route at each chunk's start.
struct Path {
    chunks: [[(i32, i32); 3]; 2],
    /// One entry for each chunk, then the route's length.
    starts: [u32; 3],
}

impl Path {
    /// A straight line through `at`, `step` × 16 µdeg from point to point.
    fn new(at: (i32, i32), step: (i16, i16)) -> Self {
        let point = |i: i32| {
            let lon = at.0.saturating_add(i * step.0 as i32 * 16).clamp(-180_000_000, 180_000_000);
            let lat = at.1.saturating_add(i * step.1 as i32 * 16).clamp(-90_000_000, 90_000_000);
            (lon, lat)
        };
        let chunks = [[point(-2), point(-1), point(0)], [point(0), point(1), point(2)]];
        let mut starts = [0; 3];
        let mut along = 0.0;
        for (chunk, end) in chunks.iter().zip(&mut starts[1..]) {
            let scale = cos_lat(chunk[0].1);
            along += chunk.windows(2).map(|pair| ground_dist_m_cl(pair[0], pair[1], scale)).sum::<f32>();
            *end = along as u32;
        }
        Path { chunks, starts }
    }
}

impl RoutePath for Path {
    fn geometry_generation(&self) -> Option<u32> {
        Some(1)
    }

    fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    fn chunk_start_m(&self, k: usize) -> u32 {
        self.starts[k.min(self.chunks.len())]
    }

    fn chunk_bbox(&self, k: usize) -> BBox {
        let Some(points) = self.chunks.get(k) else {
            return BBox { min_lon: 0, min_lat: 0, max_lon: 0, max_lat: 0 };
        };
        let (lons, lats) = (points.map(|point| point.0), points.map(|point| point.1));
        BBox {
            min_lon: lons.into_iter().min().unwrap(),
            min_lat: lats.into_iter().min().unwrap(),
            max_lon: lons.into_iter().max().unwrap(),
            max_lat: lats.into_iter().max().unwrap(),
        }
    }

    fn visit_chunk_points(&self, k: usize, visit: &mut dyn FnMut(&[(i32, i32)])) {
        if let Some(points) = self.chunks.get(k) {
            visit(points);
        }
    }
}

/// What a decoded feature promises the renderer: rings that partition its points, inside its box.
fn check(feature: &FeatureRef<'_>) {
    let rings = feature.exterior().len() + feature.interiors().map(<[_]>::len).sum::<usize>();
    assert_eq!(rings, feature.points().len(), "the rings do not partition the points");
    let bbox = feature.bbox();
    let inside = |&(lon, lat): &(i32, i32)| {
        (bbox.min_lon..=bbox.max_lon).contains(&lon) && (bbox.min_lat..=bbox.max_lat).contains(&lat)
    };
    assert!(feature.points().iter().all(inside), "a point lies outside the feature's box");
}

/// The renderer's two passes: decode the chunks of the view, then decode single features again
/// by the offsets the first pass gave.
fn geometry(reader: &Reader<'_>, ask: &Ask) {
    let lod = reader.select_lod_for_mpp(ask.mpp);
    let mut points = Fixed::<_, MAX_FEAT_PTS>::new();
    let mut rings = Fixed::<_, MAX_FEAT_RINGS>::new();
    let mut chunks = 0;
    let _ = reader.for_each_chunk(lod, &ask.view, |chunk, node| {
        chunks += 1;
        if chunks > CHUNKS {
            return;
        }
        let mut offsets = Fixed::<_, 4>::new();
        let decode = |style| style & ask.skip_styles == 0;
        let _ = reader.for_each_feature_filtered(lod, chunk, &node, &mut points, &mut rings, decode, |feature| {
            check(&feature);
            let _ = offsets.push(feature.offset());
        });
        for offset in offsets {
            let _ = reader.decode_feature_at(lod, chunk, offset, &node, &mut points, &mut rings).map(|f| check(&f));
        }
    });
    // A chunk and an offset that no walk gave.
    let _ = reader.for_each_feature(lod, ask.chunk, &reader.bbox, &mut points, &mut rings, |f| check(&f));
    let _ =
        reader.decode_feature_at(lod, ask.chunk, ask.offset, &reader.bbox, &mut points, &mut rings).map(|f| check(&f));
}

/// The Find screen's nearby page and the Up-ahead corridor page, each with a second page behind
/// it, then the detail lookups of the rows.
fn places(reader: &Reader<'_>, ask: &Ask) {
    let route: &dyn RoutePath = &ask.route;
    let windows = [
        (PlaceWindow::Nearby { position: ask.at, radius_m: ask.radius_m }, None),
        (PlaceWindow::Corridor { from_m: ask.from_m, to_m: ask.to_m, half_width_m: ask.half_width_m }, Some(route)),
    ];
    for (window, route) in windows {
        let mut query = PlaceQuery::new(0, ask.categories, window, ask.local);
        if ask.flags & ALL_HOURS != 0 {
            query = query.with_hours_filter(HoursFilter::All);
        }
        if ask.flags & SETTLEMENTS != 0 {
            query = query.with_settlements(ask.half_width_m);
        }
        if ask.flags & WITHIN != 0 {
            query = query.within(ask.at, ask.radius_m);
        }
        let mut page = Fixed::<CorridorPoi, PLACE_PAGE_SIZE>::new();
        for _ in 0..2 {
            for _ in 0..STEPS {
                if query.step(reader, route, 0, &mut page) != QueryProgress::Pending {
                    break;
                }
            }
            let Some(key) = page.last().map(|hit| query.key(hit)) else { break };
            if ask.flags & BACKWARDS != 0 {
                query.previous_page(key);
            } else {
                query.next_page(key);
            }
        }
        let _ = reader.refresh_place_hours(&mut page, ask.local);
        for hit in &page {
            hours(reader, hit.poi.hours_ref, ask.local);
            let _ =
                reader.nearest_encounter(&ask.route, (hit.poi.lon, hit.poi.lat), ask.half_width_m, hit.dist_along_m);
        }
    }
}

/// The map's point overlays: icons, settlement names and the summits Peak View labels. Returns
/// the first summits, whose articles Peak View asks for.
fn points(reader: &Reader<'_>, ask: &Ask) -> Fixed<SourceId, 2> {
    let mut query = MapPointQuery::new(reader.generation(), ask.view, ask.categories, ask.flags & SUMMITS != 0);
    for _ in 0..STEPS {
        if !matches!(query.step(reader, |_| {}), Ok(false)) {
            break;
        }
    }
    let mut towns = Fixed::<_, 2>::new();
    let _ = reader.visit_settlements_in(&ask.view, |town| {
        let _ = towns.push((town.lon, town.lat));
    });
    for town in towns {
        let _ = reader.nearest_encounter(&ask.route, town, ask.half_width_m, ask.from_m);
    }
    let mut summits = Fixed::new();
    let _ = reader.visit_summits_within(ask.at, ask.radius_m, |summit| {
        let _ = summits.push(summit.source);
    });
    summits
}

/// A pooled schedule as the place detail screen reads it.
fn hours(reader: &Reader<'_>, hours_ref: u16, local: Option<(u8, u16)>) {
    let Ok(Some(schedule)) = reader.try_poi_hours(hours_ref) else { return };
    let _ = schedule.status(local);
    for weekday in 0..7 {
        let _ = (schedule.today_intervals(weekday), schedule.intervals_on_day(weekday));
        let _ = schedule.is_open(weekday, local.map_or(0, |(_, minute)| minute));
    }
}

/// The landmark list around a place, then the reading page of the first row and of the record
/// the input names.
fn landmark_content(reader: &Reader<'_>, ask: &Ask) {
    let Ok(Some(section)) = landmarks::map_section(reader.source()) else { return };
    let Ok(directory) = LandmarkDirectory::read(&section) else { return };
    let mut query = LandmarkQuery::new(directory, reader.generation(), ask.at, ask.radius_m, None);
    let mut hits = Fixed::<LandmarkHit, { landmarks::PAGE_SIZE }>::new();
    for _ in 0..STEPS {
        if query.step(&section, directory, reader.generation(), &mut hits) != landmarks::QueryProgress::Pending {
            break;
        }
    }
    for index in hits.first().map(|hit| hit.index).into_iter().chain([ask.index]) {
        let Ok(record) = directory.record(&section, index) else { continue };
        let _ = directory.name(&section, &record, &mut [0; MAX_NAME_BYTES as usize]);
        hours(reader, record.hours_ref, ask.local);
        if let Ok(variant) = directory.article(&section, &record, ask.language) {
            if let Ok(text) = directory.content(&section, variant.text, MAX_TEXT_BYTES) {
                pages(&text, variant.text_pages as u16);
            }
        }
        if let Ok(bundle) = directory.content(&section, record.articles, articles::MAX_BYTES) {
            article(&bundle, ask.language);
        }
        if let Ok(credit) = directory.content(&section, record.photo_attribution, MAX_ATTRIBUTION_BYTES) {
            pages(&credit, CREDIT_FIELDS);
        }
        if let Ok(pixels) = directory.content(&section, record.photo, PHOTO_MAX_COMPRESSED as u32) {
            photo(&pixels);
        }
    }
}

/// Peak View's article lookup and reading page, for an identity the section holds, the summits
/// the map gave and the identity the input names.
fn peak_content(reader: &Reader<'_>, ask: &Ask, summits: &[SourceId]) {
    let Ok(Some(section)) = peaks::map_section(reader.source()) else { return };
    let Ok(directory) = peaks::Directory::read(&section) else { return };
    let _ = directory.record(&section, ask.index);
    let held = directory.association(&section, ask.index % directory.associations.max(1)).map(|held| held.source);
    for &source in held.iter().chain(summits).chain([&ask.source]) {
        let _ = directory.find(&section, source);
        let Ok(Some(selection)) = reader.peak_article(source) else { continue };
        let _ = reader.with_peak_article(selection, |section, directory, record| {
            if let Ok(name) = directory.content(section, &record, 0, MAX_NAME_BYTES) {
                let mut bytes = [0; MAX_NAME_BYTES as usize];
                let _ = name.read_at(0, &mut bytes[..name.len() as usize]);
            }
            if let Ok(bundle) = directory.content(section, &record, 1, articles::MAX_BYTES) {
                article(&bundle, ask.language);
            }
            if let Ok(pixels) = directory.content(section, &record, 2, PHOTO_MAX_COMPRESSED as u32) {
                photo(&pixels);
            }
            if let Ok(credit) = directory.content(section, &record, 3, MAX_ATTRIBUTION_BYTES) {
                pages(&credit, CREDIT_FIELDS);
            }
            Ok(())
        });
    }
}

/// The reading screen's use of an article bundle: the variant of a language, its text pages and
/// its credit.
fn article(bundle: &dyn ByteSource, language: [u8; 2]) {
    let Ok(variant) = obc_reader::articles::select(bundle, language) else { return };
    let fields = [
        (variant.text, MAX_TEXT_BYTES, variant.text_pages as u16),
        (variant.attribution, MAX_ATTRIBUTION_BYTES, CREDIT_FIELDS),
    ];
    for (reference, limit, count) in fields {
        let Some(range) = reference.range(0, bundle.len() as u32, limit) else { continue };
        if let Some(fields) = WindowSource::new(bundle, range.start, range.end - range.start) {
            pages(&fields, count);
        }
    }
}

fn pages(source: &dyn ByteSource, count: u16) {
    for index in 0..count.min(4) {
        let _ = landmarks::page(source, count, index, &mut [0; MAX_PAGE_BYTES]);
    }
}

/// Inflates a photo as the photo screen does, and holds the decoder to what that screen relies
/// on: pixels in order, inside the picture, each an index into its 64-colour palette.
fn photo(source: &dyn ByteSource) {
    let mut decoder = Box::new(PhotoDecoder::new());
    let mut written = 0;
    for _ in 0..PHOTO_STEPS {
        let progress = decoder.step(source, |offset, pixels| {
            assert_eq!(offset, written, "the pixels are out of order");
            assert!(pixels.iter().all(|&pixel| pixel < 64), "a pixel is outside the palette");
            written += pixels.len();
            assert!(written <= PHOTO_PIXELS, "more pixels than the picture holds");
        });
        match progress {
            Ok(Progress::Pending) => {}
            Ok(Progress::Complete) => {
                assert_eq!(written, PHOTO_PIXELS, "a complete photo is short");
                return;
            }
            Err(_) => return,
        }
    }
}

/// The box of the built maps. Its centre lies on the route of `specs/vectors/route-plain.obcr`,
/// so a seed can draw that route over the map's places.
const BBOX: (i32, i32, i32, i32) = (6_834_000, 46_000_000, 8_834_000, 50_000_000);
const CENTRE: (i32, i32) = (7_834_000, 48_000_000);
const STYLES: &[Style] =
    &[(1, 0, 0xFFFF, 1, 1, false, None), (2, 1, 0x07E0, 3, 2, true, None), (3, 2, 0xF800, 2, 4, false, Some(0x0010))];

/// Lines and polygons with a coarse and a fine level and a dark style table of its own. A
/// feature's anchor counts from its leaf's corner, here the map's.
fn levels() -> Vec<u8> {
    let (x, y) = (CENTRE.0 - BBOX.0, CENTRE.1 - BBOX.1);
    let fine = [
        pack_poly(1, x, y, &[(120, 0), (0, 120), (-120, 0)]),
        pack_line(2, 100, 100, &[(100, 20), (100, -20)]),
        pack_line16(3, x - 2_000, y, &[(2_000, 400), (2_000, -400)]),
        pack_poly_hole(2, x + 300, y, &[(120, 0), (0, 120), (-120, 0)], &[(30, 30), (40, 0), (0, 40)]),
    ]
    .concat();
    let coarse = pack_line16(3, x - 20_000, y, &[(20_000, 4_000), (20_000, -4_000)]);
    let lod = |max_mpp, chunk| LodSpec { max_mpp, index: vec![0], chunks: vec![seal(chunk, 4096)], chunk_size: 4096 };
    let mut map = build_file(BBOX, STYLES, &[lod(f32::INFINITY, coarse), lod(8.0, fine)]);
    let dark: Vec<Style> =
        STYLES.iter().map(|&(id, z, color, w, p, dashed, c2)| (id, z, !color, w, p, dashed, c2)).collect();
    append_dark_styles(&mut map, &dark, 0x0FF0);
    map
}

/// A quadtree with branches: five leaves under two levels of nodes, each with its own chunk.
fn tree() -> Vec<u8> {
    let chunk = || pack_line(1, 10, 10, &[(60, 0), (0, 60)]);
    build_priority_tree((0, 0, 10_000, 10_000), STYLES, 64, [chunk(), chunk(), chunk(), chunk()], chunk())
}

/// Service places with pooled hours, a train station with an approach, settlements and summits.
fn pois() -> Vec<u8> {
    let (lon, lat) = CENTRE;
    let spec = |east: i32, north: i32, subtype, name: &str, payload| PoiSpec {
        lat: lat + north,
        lon: lon + east,
        subtype,
        name: name.into(),
        payload,
    };
    let blob = |flags: u8, open: u8, close: u8| {
        let mut blob = [0; POI_HOURS_BLOB_LEN];
        blob[0] = flags;
        for day in blob[1..].as_chunks_mut::<4>().0 {
            day[..2].copy_from_slice(&[open, close]);
        }
        blob
    };
    let station = include_bytes!("../../../specs/vectors/place-train-v15.bin");
    let station_at = |at: usize| i32::from_le_bytes(station[at..at + 4].try_into().unwrap());
    let mut map = build_poi_map_with_hours(
        BBOX,
        512,
        &[
            (PoiCategory::Water.id(), vec![spec(1_000, 300, 1, "Fountain", 0xFFFF), spec(-9_000, -400, 2, "", 0xFFFF)]),
            (
                PoiCategory::Accommodation.id(),
                vec![spec(4_000, -900, 22, "Hotel Krone", 0), spec(30_000, 9_000, 26, "Hut", 2)],
            ),
            (
                PoiCategory::Resupply.id(),
                (0..12).map(|i| spec(700 * i, 150 * i, 6, "Markt", (i % 3) as u16)).collect(),
            ),
            (
                PoiCategory::Train.id(),
                vec![PoiSpec {
                    lat: station_at(0),
                    lon: station_at(4),
                    subtype: subtype_of_kind("train_station"),
                    name: "Station".into(),
                    payload: 0xFFFF,
                }],
            ),
            (
                SUMMIT_CATEGORY_ID,
                vec![
                    spec(5_000, 8_000, SUMMIT_SUBTYPE_ID, "Belchen", 1_414),
                    spec(-40_000, 5_000, SUMMIT_SUBTYPE_ID, "Kandel", i16::MIN as u16),
                ],
            ),
            (
                SETTLEMENT_CATEGORY_ID,
                vec![
                    spec(2_000, 1_000, SETTLEMENT_SUBTYPE_TOWN, "Staufen", 80),
                    spec(-6_000, 6_000, SETTLEMENT_SUBTYPE_VILLAGE, "Grüßau", 0xFFFF),
                ],
            ),
        ],
        &[blob(0, 32, 72), blob(0, 88, 8), blob(2, 0, 96)],
    );
    // The vector is the whole record: it brings the approach the builder's records lack.
    let record = map.windows(7).position(|name| name == b"Station").expect("the station's record") - 10;
    map[record..record + station.len()].copy_from_slice(station);
    map
}

/// `map` with `section` behind it on a unit boundary, named by the header's offset and length
/// pair at `field`: how the landmark and the peak section are attached.
fn with_section(mut map: Vec<u8>, field: usize, section: &[u8]) -> Vec<u8> {
    let start = align_up(map.len());
    map.resize(start, FILLER);
    map.extend_from_slice(section);
    map.resize(align_up(map.len()), FILLER);
    let len = map.len() - start;
    map[field..field + 4].copy_from_slice(&scaled(start).to_le_bytes());
    map[field + 4..field + 8].copy_from_slice(&scaled(len).to_le_bytes());
    map
}

/// A landmark section of one record with everything a record can have: a name, hours, an
/// article in two languages, a photo and its credit.
fn landmark_section() -> Vec<u8> {
    let credit = ["en.wikipedia.org/?oldid=1", "Castle", "Wikipedia contributors", "CC BY-SA 4.0"];
    let bundle = obcm_testkit::articles::bundle(
        *b"de",
        &[(*b"de", &["Eine Burg.", "Zweite Seite."], &credit), (*b"en", &["A castle."], &credit)],
    );
    // The credit is the same field list as an article's: take the one the bundle already holds.
    let fields =
        articles::ArticleVariant::decode(bundle[4..24].try_into().unwrap()).expect("the first variant").attribution;
    let payload = SECTION_HEADER_LEN + RECORD_LEN;
    let mut section = vec![0; payload];
    let mut append = |bytes: &[u8]| {
        let reference = ContentRef { offset: section.len() as u32, len: bytes.len() as u32 };
        section.extend_from_slice(bytes);
        reference
    };
    let record = LandmarkRecord {
        qid: 7,
        lon: CENTRE.0,
        lat: CENTRE.1,
        category: 2,
        hours_ref: 0,
        osm: Some(PoiMetadata { source: SourceId::osm(1, 7), approach: None }),
        name: append(b"Castle"),
        articles: append(&bundle),
        photo: append(&photo_stream()),
        photo_attribution: append(&bundle[fields.offset as usize..][..fields.len as usize]),
    };
    section[SECTION_HEADER_LEN..payload].copy_from_slice(&record.encode());
    section[..4].copy_from_slice(&1u32.to_le_bytes());
    section[4..6].copy_from_slice(&(RECORD_LEN as u16).to_le_bytes());
    section[6..8].copy_from_slice(&SECTION_VERSION.to_le_bytes());
    section[8..12].copy_from_slice(&(payload as u32).to_le_bytes());
    let len = section.len() as u32;
    section[12..16].copy_from_slice(&len.to_le_bytes());
    section
}

/// A photo of one colour as the zlib stream of a 4 KiB window: a literal, then matches at
/// distance 1, in one block of the fixed Huffman code.
fn photo_stream() -> Vec<u8> {
    // The last block, fixed code. Bits fill a byte from its low end; a Huffman code goes in from
    // its high bit, extra bits from their low bit.
    let mut bits = vec![true, true, false];
    let code =
        |bits: &mut Vec<bool>, value: usize, len: usize| bits.extend((0..len).rev().map(|i| value >> i & 1 != 0));
    code(&mut bits, 0x30, 8); // the literal 0
    let mut left = PHOTO_PIXELS - 1;
    while left > 0 {
        let run = left.min(258);
        if run == 258 {
            code(&mut bits, 0xC5, 8);
        } else {
            // Lengths 227 to 257 share a code and tell themselves apart in five extra bits.
            assert!(run >= 227, "a tail the two length codes here cannot express");
            code(&mut bits, 0xC4, 8);
            bits.extend((0..5).map(|i| (run - 227) >> i & 1 != 0));
        }
        code(&mut bits, 0, 5); // distance 1
        left -= run;
    }
    code(&mut bits, 0, 7); // the end of the block
    let mut stream = vec![0x48, 0x0D];
    stream.extend(bits.chunks(8).map(|byte| byte.iter().rev().fold(0, |byte, &bit| byte << 1 | bit as u8)));
    // Adler-32 of `PHOTO_PIXELS` zero bytes.
    stream.extend(((PHOTO_PIXELS as u32 % 65521) << 16 | 1).to_be_bytes());
    stream
}

/// Small valid maps, one for each part of the format; the targets over a map share them.
pub(crate) fn maps() -> Vec<Vec<u8>> {
    let mut maps = vec![
        levels(),
        tree(),
        pois(),
        with_section(
            pois(),
            HEADER_LANDMARK_OFFSET_OFF,
            include_bytes!("../../../specs/vectors/landmark-section-v16.bin"),
        ),
        with_section(pois(), HEADER_LANDMARK_OFFSET_OFF, &landmark_section()),
        with_section(pois(), HEADER_PEAK_OFFSET_OFF, include_bytes!("../../../specs/vectors/peak-section-v17.bin")),
        obcm_testkit::terrain::map(0),
    ];
    let fixtures: [&[u8]; 7] = [
        include_bytes!("../../../builder/wasm/tests/fixture/cells/coarse/0301/0263.obcm"),
        include_bytes!("../../../builder/wasm/tests/fixture/cells/fine/1204/1052.obcm"),
        include_bytes!("../../../builder/wasm/tests/fixture/cells/fine/1204/1053.obcm"),
        include_bytes!("../../../builder/wasm/tests/fixture/cells/network/1204/1052.obcm"),
        include_bytes!("../../../builder/wasm/tests/fixture/cells/network/1204/1053.obcm"),
        include_bytes!("../../../builder/wasm/tests/fixture/expected/flat.obcm"),
        include_bytes!("../../../builder/wasm/tests/fixture/expected/map.obcm"),
    ];
    maps.extend(fixtures.map(<[u8]>::to_vec));
    maps
}

pub fn seeds() -> Vec<Vec<u8>> {
    // The fault position, then `Ask` field by field.
    let steering = |flags: u8| {
        let bytes = [
            &[0, 0, flags][..],                     // no fault
            &[0; 8],                                // the middle of the map
            &[0, 12],                               // an area over all of it, a radius of 1000 km
            &[0xFF, 0xFF, 2, 0x58, 0x02, 0],        // every category, Wednesday 10:00, English
            &[0; 9],                                // the finest level, no style skipped, chunk 0 at offset 0
            &[0xF4, 0x01, 0, 0],                    // a route east through the middle, 8000 µdeg a step
            &[0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF],  // over its whole length
            &[0x2C, 0x01, 0, 0, 0, 0, 0, 0],        // 300 m to each side, the first schedule and record
            &SourceId::osm(1, 101).0.to_le_bytes(), // the first identity of the peak vector
        ]
        .concat();
        assert_eq!(bytes.len(), 2 + STEER);
        bytes
    };
    let variants =
        [0, DARK | PLACE_CACHE | ALL_HOURS | SETTLEMENTS | SUMMITS, ALL_HOURS | WITHIN | BACKWARDS | SUMMITS];
    let maps = maps();
    variants.iter().flat_map(|&flags| maps.iter().map(move |map| [steering(flags), map.clone()].concat())).collect()
}
