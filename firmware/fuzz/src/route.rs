//! An OBCR route object (`specs/obcr-route.md`), from the card or from the phone, read the way the
//! firmware reads it: the index and the chunk walks, the readers that take the object without an
//! index, the review of a published candidate, and the splice and the visit that compose a new
//! route from stored ones.

use obc_app::device_core::{fill_day_profile, DayProfileKey, RestStretch, Revision, StoreIdentity};
use obc_app::navigator::{ReviewContext, ReviewPurpose, ReviewedRoute, REVIEW_FACTS_POLICY};
use obc_app::NAV_PREVIEW_MAX;
use obc_formats::bike::BikeType;
use obc_formats::io::{put_i16, put_i32, put_u16, put_u32, ByteSink, Error};
use obc_formats::navigator::PayloadFingerprint;
use obc_formats::obcm::{PoiApproach, PoiMetadata, SourceId};
use obc_formats::obcr::{
    RouteSourceKey, CHUNK_META_LEN, FLAG_HAS_ELEVATION, HEADER_FULL_LEN, POINT_RECORD_LEN, VERSION,
    VISIT_DESCRIPTOR_LEN, WAYPOINT_LEN,
};
use obc_route::easier::Costs;
use obc_route::nav::Objective;
use obc_route::visit::{visit_anchor, VisitBuilder, VisitCosts, VisitTarget};
use obc_route::window::{AheadRange, RouteWindow};
use obc_route::{
    for_each_waypoint, nearest_along, route_end, splice_detour, ClimbProfile, ElevationSource, Leg, Profile,
    RouteCache, RouteIndex, RouteMatch, RouteObjectInfo, RouteReader, RouteSummary, SpliceStep, Splicer, TrimStep,
    Trimmer, WaypointCursor, MAX_POINTS_PER_CHUNK, MAX_ROUTE_CHUNKS, MAX_WAYPOINTS,
};

use crate::{Input, Source};

/// A route may store all its chunks in the same bytes, so one walk can read 256 full chunks from
/// a file of 13 KB: the last seed. Measured on the seeds: peak reads 1165 %.
const FACTOR: u64 = 96;

/// `RESERVE` of `obc-fw-nrf54l/src/visit.rs`: the allocation a composed route is written to.
const RESERVE: usize = HEADER_FULL_LEN
    + MAX_ROUTE_CHUNKS * ((MAX_POINTS_PER_CHUNK - 1) * POINT_RECORD_LEN + CHUNK_META_LEN)
    + MAX_WAYPOINTS * WAYPOINT_LEN
    + VISIT_DESCRIPTOR_LEN;

/// More steps than a composition can take: four passes over the chunks, and one step for each
/// waypoint the header can count.
const STEPS: usize = 4 * (MAX_ROUTE_CHUNKS + 1) + u16::MAX as usize + 64;

const MAP: RouteSourceKey = RouteSourceKey { store: [0x42; 16], object: 1, revision: 1 };
const ORIGINAL: RouteSourceKey = RouteSourceKey { store: [0x42; 16], object: 2, revision: 1 };

pub fn run(data: &[u8]) {
    let mut input = Input(data);
    let fail_at = input.u16();
    let mode = input.u8();
    // Bit `i` hands parameter `i` of the mode to the code as the input has it, in range or not.
    let raw = input.u8();
    match mode % 9 {
        0 => chunks(&mut input, fail_at, raw),
        1 => spans(&mut input, fail_at, raw),
        2 => profiles(&mut input, fail_at),
        3 => object(&mut input, fail_at, raw),
        4 => candidate(&mut input, fail_at, raw),
        5 => day(&mut input, fail_at, raw),
        6 => splice(&mut input, fail_at, raw),
        8 => follow(&mut input, fail_at, raw),
        _ => {
            visit(&mut input, fail_at, raw);
        }
    }
}

/// A stored route: its bytes and the index the device holds for it. The index is parsed from a
/// card that does not fail, so the fault lands in the operation under test.
struct Stored<'a> {
    file: &'a [u8],
    idx: Box<RouteIndex>,
    fail_at: u16,
}

impl<'a> Stored<'a> {
    fn open(file: &'a [u8], fail_at: u16) -> Option<Self> {
        let mut idx = Box::new(RouteIndex::empty());
        idx.read_into(&steady(file)).ok()?;
        Some(Stored { file, idx, fail_at })
    }

    fn card(&self) -> Source<'a> {
        Source::new(self.file, self.fail_at, FACTOR)
    }

    /// Runs `op` on a reader over its own card, so each operation meets the fault and has its own
    /// read budget.
    fn on<T>(&self, op: impl FnOnce(&RouteReader<'_>) -> T) {
        let card = self.card();
        let _ = op(&RouteReader::new(&self.idx, &card));
    }
}

/// A card that does not fail, for what the harness itself reads.
fn steady(file: &[u8]) -> Source<'_> {
    Source::new(file, 0, FACTOR)
}

/// A distance on a route of `total` metres, or the input's own value.
fn metres(value: u32, total: u32, raw: bool) -> u32 {
    if raw {
        value
    } else {
        value % total.saturating_add(1)
    }
}

/// Two distances on a route of `total` metres, in order, or the input's own values.
fn span(values: [u32; 2], total: u32, raw: bool) -> [u32; 2] {
    let [a, b] = values.map(|value| metres(value, total, raw));
    if raw {
        [a, b]
    } else {
        [a.min(b), a.max(b)]
    }
}

/// A position within some 200 m of `at`, or the input's own value.
fn near(value: (i32, i32), at: (i32, i32), raw: bool) -> (i32, i32) {
    if raw {
        value
    } else {
        (at.0.wrapping_add(value.0 % 2048), at.1.wrapping_add(value.1 % 2048))
    }
}

/// The two routes of one input: the first `at` bytes, and the rest.
fn cut(file: &[u8], at: u16) -> (&[u8], &[u8]) {
    file.split_at((at as usize).min(file.len()))
}

fn profile() -> Box<Profile> {
    let mut slot = Box::<Profile>::new_uninit();
    // SAFETY: the box is aligned, writable and exclusively owned.
    unsafe {
        Profile::init_in_place(slot.as_mut_ptr());
        slot.assume_init()
    }
}

/// Terrain with gaps, so a measurement meets known and unknown heights.
struct Terrain;

impl ElevationSource for Terrain {
    fn sample(&mut self, lat: i32, lon: i32) -> Option<i16> {
        (lon & 0x300 != 0).then_some((lat >> 10) as i16)
    }
}

/// The allocation behind the firmware's staged sink: it holds `RESERVE` bytes, and only its
/// header is patched.
#[derive(Default)]
struct Output(Vec<u8>);

impl ByteSink for Output {
    fn write(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if self.0.len() + bytes.len() > RESERVE {
            return Err(Error::TooLarge);
        }
        self.0.extend_from_slice(bytes);
        Ok(())
    }

    fn patch_at(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Error> {
        if offset != 0 || bytes.len() > HEADER_FULL_LEN {
            return Err(Error::BadOffset);
        }
        self.0.get_mut(..bytes.len()).ok_or(Error::BadOffset)?.copy_from_slice(bytes);
        Ok(())
    }
}

/// Repeats `step` until it is done or fails. A composition that outlives `STEPS` steps is a hang.
fn drive<T>(mut step: impl FnMut() -> Result<Option<T>, Error>) -> Option<T> {
    for _ in 0..STEPS {
        if let Some(done) = step().ok()? {
            return Some(done);
        }
    }
    panic!("still running after {STEPS} steps");
}

/// The index, the chunk walks of the map view and the waypoint table. A cache must serve the
/// points the card holds.
fn chunks(input: &mut Input<'_>, fail_at: u16, raw: u8) {
    let picks = input.take(8);
    let corners = [input.i32(), input.i32(), input.i32(), input.i32()];
    let from = input.u32();
    let file = input.rest();
    let _ = RouteIndex::read(&Source::new(file, fail_at, FACTOR));
    let Some(mut route) = Stored::open(file, fail_at) else { return };
    let count = route.idx.chunks().len();
    route.on(|reader| {
        for k in 0..=count {
            let _ = reader.with_chunk(k, |points| points.count());
        }
    });

    let (card, whole) = (route.card(), steady(file));
    let cache = Box::new(RouteCache::new());
    let cached = RouteReader::new_cached(&route.idx, &card, &cache);
    let direct = RouteReader::new(&route.idx, &whole);
    for &pick in picks {
        let k = pick as usize % (count + 1);
        let points = |reader: &RouteReader<'_>| reader.with_chunk(k, |points| points.collect::<Vec<_>>());
        if let (Ok(cached), Ok(direct)) = (points(&cached), points(&direct)) {
            assert_eq!(cached, direct, "the cache serves other points than the card holds for chunk {k}");
        }
    }
    let mut view = route.idx.bbox;
    if raw & 1 != 0 {
        [view.min_lon, view.min_lat, view.max_lon, view.max_lat] = corners;
    }
    route.idx.for_each_visible_chunk(&view, |k, _| {
        let _ = cached.with_chunk(k, |points| points.count());
    });

    let from_m = metres(from, route.idx.total_distance_m, raw & 2 != 0);
    route.on(|reader| {
        let _ = (reader.attribution_map(), reader.visit_descriptor());
        if let Ok(mut cursor) = reader.waypoint_cursor() {
            while let Ok(Some(_)) = reader.next_waypoint(&mut cursor) {}
        }
        let _ = reader.load_waypoints(from_m);
    });

    if route.idx.read_into(&route.card()).is_err() {
        assert!(route.idx.chunks().is_empty() && route.idx.name().is_empty(), "a failed read left an index behind");
    }
}

/// What the ride screens ask of a route by distance.
fn spans(input: &mut Input<'_>, fail_at: u16, raw: u8) {
    let values = [input.u32(), input.u32(), input.u32(), input.u32()];
    let file = input.rest();
    let Some(route) = Stored::open(file, fail_at) else { return };
    let total = route.idx.total_distance_m;
    let [a, b] = span([values[0], values[1]], total, raw & 1 != 0);
    let [c, d] = span([values[2], values[3]], total, raw & 2 != 0);
    route.on(|reader| reader.elevation_at(a));
    route.on(|reader| {
        if let Some(position) = reader.position_at(a) {
            assert_eq!(position.progress_m, a.min(total));
        }
    });
    route.on(|reader| reader.visit_points_between(a, b, |_| {}));
    route.on(|reader| reader.interval_facts(a, b));
    route.on(|reader| reader.interval_facts_with_grades(c, d, |_| {}));
    route.on(|reader| reader.interval_facts_to::<3>(a, &[b, c, d]));
    route.on(|reader| Costs::remaining(reader, a, MAP, &mut Terrain));
}

/// A ride along the route as the navigator follows it: the matcher on a position beside the
/// route, the window ahead, each climb's profile, and the line the map screen previews.
fn follow(input: &mut Input<'_>, fail_at: u16, raw: u8) {
    let values = [input.u32(), input.u32(), input.u32()];
    let offset = (input.i32(), input.i32());
    let Some(route) = Stored::open(input.rest(), fail_at) else { return };
    let total = route.idx.total_distance_m;
    let [a, b] = span([values[0], values[1]], total, raw & 1 != 0);
    let ceiling_m = metres(values[2], total, raw & 2 != 0);
    let on_route = RouteReader::new(&route.idx, &steady(route.file)).position_at(a);
    let (lon, lat) = near(offset, on_route.map_or((0, 0), |at| (at.lon, at.lat)), raw & 4 != 0);

    route.on(|reader| RouteMatch::nearest(lon, lat, reader, 8.0));
    route.on(|reader| {
        let mut matcher = RouteMatch::new();
        let _ = matcher.set_progress_floor(reader, a);
        let _ = matcher.update(lon, lat, reader);
        let _ = matcher.update_to(lon, lat, reader, ceiling_m);
        matcher.relock_wide();
        let _ = matcher.recover(lon, lat, reader, a, b);
        let _ = matcher.occurrence_at(reader, b);
    });
    route.on(|reader| {
        let window = RouteWindow::new(reader, a, AheadRange::FiveKm);
        (window.matches(reader), window.facts(reader), window.next_waypoint(reader))
    });
    route.on(|reader| {
        let climbs = reader.elevation_profile_and_climbs_into(&mut profile());
        let mut climb = ClimbProfile::new();
        for seg in climbs.as_slice() {
            climb.fill(reader, seg);
            let _ = (climb.at(0.5), climb.grade_at(0.5), climb.cursor_frac(a));
        }
    });
    route.on(|reader| reader.preview_polyline::<{ NAV_PREVIEW_MAX }>());
    route.on(|reader| reader.assistant_preview_polyline::<{ NAV_PREVIEW_MAX }>());
}

fn profiles(input: &mut Input<'_>, fail_at: u16) {
    let Some(route) = Stored::open(input.rest(), fail_at) else { return };
    let mut out = profile();
    route.on(|reader| reader.elevation_profile());
    route.on(|reader| reader.elevation_profile_into(&mut out));
    route.on(|reader| reader.elevation_profile_and_climbs_into(&mut out));
}

/// The readers that take the object without an index, as the catalogs and the trip do.
fn object(input: &mut Input<'_>, fail_at: u16, raw: u8) {
    let place = (input.i32(), input.i32());
    let file = input.rest();
    let card = || Source::new(file, fail_at, FACTOR);
    let _ = RouteSummary::read(&card());
    let _ = RouteObjectInfo::read(&card());
    let _ = route_end(&card());
    let end = route_end(&steady(file)).unwrap_or_default();
    let _ = nearest_along(&card(), near(place, end, raw & 1 != 0));
    let _ = for_each_waypoint(&card(), |_| {});
    let card = card();
    if let Ok(mut cursor) = WaypointCursor::new(&card) {
        while let Ok(Some(_)) = cursor.next(&card) {}
    }
}

fn purpose(kind: u8) -> ReviewPurpose {
    match kind % 4 {
        0 => ReviewPurpose::Visit,
        1 => ReviewPurpose::ReturnToRoute,
        2 => ReviewPurpose::Easier(Objective::Profile),
        _ => ReviewPurpose::Destination,
    }
}

fn target(display: (i32, i32), explicit: bool) -> VisitTarget {
    let approach = PoiApproach { source: SourceId::osm(2, 9), lat: display.1, lon: display.0, profile_mask: 0xFF };
    let metadata = PoiMetadata { source: SourceId::osm(1, 7), approach: explicit.then_some(approach) };
    VisitTarget { map: MAP, metadata, display }
}

/// What `ride.rs` and `visit.rs` do with a candidate they published: validate the stop, then
/// measure the bytes for the review card. The context is the one the candidate names, so the
/// review gets as far as the measuring.
fn review(file: &[u8], fail_at: u16, purpose: ReviewPurpose, stop: Option<VisitTarget>) {
    let Ok(info) = RouteObjectInfo::read(&steady(file)) else { return };
    let original = info.visit.map_or(ORIGINAL, |visit| visit.original);
    let context = ReviewContext {
        purpose,
        map: info.attribution_map.unwrap_or(MAP),
        store: StoreIdentity::from_bytes(original.store),
        original: Some(PayloadFingerprint { object: original.object, revision: original.revision, length: 1, crc: 0 }),
        origin: (0, 0),
        progress_m: 0,
        occurrence: 0,
        required_anchors_m: info.visit.map_or([0; 3], |visit| visit.original_anchors_m),
        profile: BikeType::Road,
        facts_policy: REVIEW_FACTS_POLICY,
        unresolved_avoidance: info.unresolved_avoidance,
    };
    let source = PayloadFingerprint { object: 3, revision: 1, length: file.len() as u64, crc: 0 };
    if let Some(stop) = stop {
        let _ = stop.validate_destination(&Source::new(file, fail_at, FACTOR), BikeType::Road);
    }
    let _ = ReviewedRoute::read(source, &Source::new(file, fail_at, FACTOR), context, &mut Terrain);
}

/// A candidate route as the device reviews it, and its measuring with spans of the input.
fn candidate(input: &mut Input<'_>, fail_at: u16, raw: u8) {
    let kind = input.u8();
    let values = [input.u32(), input.u32(), input.u32(), input.u32()];
    let place = (input.i32(), input.i32());
    let file = input.rest();
    let card = || Source::new(file, fail_at, FACTOR);
    let total = RouteObjectInfo::read(&steady(file)).map_or(0, |info| info.distance_m);
    let stop = target(near(place, route_end(&steady(file)).unwrap_or_default(), raw & 4 != 0), kind & 0x20 != 0);
    review(file, fail_at, purpose(kind), (kind & 0x40 != 0).then_some(stop));
    let arrival = span([values[0], values[1]], total, raw & 1 != 0);
    let legs = (kind & 0x10 != 0).then(|| span([values[2], values[3]], total, raw & 2 != 0));
    let _ = VisitCosts::read(&card(), arrival, legs);
    let _ = Costs::candidate(&card(), arrival, &mut Terrain);
    let _ = stop.destination(&card(), BikeType::Road);
}

/// The profile of a trip day after the rest of the day before, as `fill_day_profile` reads it.
fn day(input: &mut Input<'_>, fail_at: u16, raw: u8) {
    let kind = input.u8();
    let join = input.u32();
    let values = [input.u32(), input.u32()];
    let at = input.u16();
    let (day, rest) = cut(input.rest(), at);
    let total = |file: &[u8]| RouteObjectInfo::read(&steady(file)).map_or(0, |info| info.distance_m);
    let [from_m, to_m] = span(values, total(rest), raw & 2 != 0);
    let key = DayProfileKey {
        day: 1,
        join_m: metres(join, total(day), raw & 1 != 0),
        rest: (kind & 1 != 0).then_some(RestStretch { route: 2, from_m, to_m }),
        source: Revision::ZERO,
        view: Revision::ZERO,
    };
    let mut out = profile();
    let _ = fill_day_profile(key, &mut out, |id, read| {
        read(&Source::new(if id == 1 { day } else { rest }, fail_at, FACTOR))
    });
}

/// A detour, an approach or the rest of a trip day, trimmed and spliced as
/// `obc-fw-nrf54l/src/detour.rs` does it. The original and the leg are the two routes of the input.
fn splice(input: &mut Input<'_>, fail_at: u16, raw: u8) {
    let kind = input.u8();
    let values = [input.u32(), input.u32(), input.u32(), input.u32()];
    let at = input.u16();
    let (original, leg) = cut(input.rest(), at);
    let (Some(original), Some(leg)) = (Stored::open(original, fail_at), Stored::open(leg, fail_at)) else { return };
    let [split_m, rejoin_m] = span([values[0], values[1]], original.idx.total_distance_m, raw & 1 != 0);
    let [from_m, to_m] = span([values[2], values[3]], leg.idx.total_distance_m, raw & 2 != 0);
    let kind_of_leg = match kind % 3 {
        0 => Leg::Detour,
        1 => Leg::Approach,
        _ => Leg::Rest { from_m, to_m },
    };
    let (card, leg_card) = (original.card(), leg.card());
    let (route, detour) = (RouteReader::new(&original.idx, &card), RouteReader::new(&leg.idx, &leg_card));
    let mut out = Output::default();
    if kind & 0x80 != 0 {
        let _ = splice_detour(kind_of_leg, &route, &detour, split_m, rejoin_m, &mut out);
        return;
    }
    if kind & 0x40 != 0 {
        let mut trimmer = Box::new(Trimmer::new(kind_of_leg, rejoin_m, kind & 0x20 != 0));
        let _ = drive(|| match trimmer.step(&route, &detour, &mut out) {
            TrimStep::Running => Ok(None),
            TrimStep::Done(outcome) => Ok(Some(outcome)),
            TrimStep::Failed(error) => Err(error),
        });
        return;
    }
    let mut slot = Box::<Splicer>::new_uninit();
    // SAFETY: the box is aligned, writable and exclusively owned.
    let mut splicer = unsafe {
        Splicer::init_in_place(slot.as_mut_ptr(), kind_of_leg, split_m, rejoin_m, route.name());
        slot.assume_init()
    };
    let _ = drive(|| match splicer.step(&route, &detour, &mut out) {
        SpliceStep::Running => Ok(None),
        SpliceStep::Done(stats) => Ok(Some(stats)),
        SpliceStep::Failed(error) => Err(error),
    });
}

/// One composition step, held to the bound the firmware sizes its staged flushes by.
fn step<T>(
    builder: &mut VisitBuilder,
    out: &mut Output,
    work: impl FnOnce(&mut VisitBuilder, &mut Output) -> Result<T, Error>,
) -> Result<T, Error> {
    let (before, bound) = (out.0.len(), builder.step_bound());
    let result = work(builder, out);
    let appended = out.0.len() - before;
    assert!(appended <= bound, "a step appended {appended} bytes, and its bound is {bound}");
    result
}

/// A visit, a return to the route or an easier route, composed and then reviewed as
/// `obc-fw-nrf54l/src/visit.rs` does it. Every leg is the second route of the input, where the
/// device has the legs its planner wrote. Returns the composed route.
fn visit(input: &mut Input<'_>, fail_at: u16, raw: u8) -> Option<Vec<u8>> {
    let kind = input.u8();
    let progress = input.u32();
    let place = (input.i32(), input.i32());
    let at = input.u16();
    let (original, leg) = cut(input.rest(), at);
    let (original, leg) = (Stored::open(original, fail_at)?, Stored::open(leg, fail_at)?);
    let card = original.card();
    let route = RouteReader::new(&original.idx, &card);
    let progress_m = metres(progress, route.total_distance_m, raw & 1 != 0);
    let place = near(place, route_end(&steady(leg.file)).unwrap_or_default(), raw & 2 != 0);
    let stop = target(place, false);
    let purpose = purpose(kind % 3);

    let mut slot = Box::<VisitBuilder>::new_uninit();
    // SAFETY: the box is aligned, writable and exclusively owned, and it is read only when the
    // initializer succeeded.
    let mut builder = unsafe {
        match purpose {
            ReviewPurpose::Easier(_) => {
                VisitBuilder::init_easier_in_place(slot.as_mut_ptr(), ORIGINAL, MAP, progress_m)
            }
            ReviewPurpose::ReturnToRoute => {
                VisitBuilder::init_return_in_place(slot.as_mut_ptr(), ORIGINAL, MAP, progress_m)
            }
            _ => {
                let source = stop.metadata.source;
                VisitBuilder::init_in_place(slot.as_mut_ptr(), ORIGINAL, MAP, progress_m, progress_m, source, place)
            }
        }
        .ok()?;
        slot.assume_init()
    };
    let mut out = Output::default();
    // Each leg is a new object on the card.
    let append_leg = |builder: &mut VisitBuilder, out: &mut Output| {
        let card = leg.card();
        let reader = RouteReader::new(&leg.idx, &card);
        drive(|| step(builder, out, |b, out| b.append_leg_step(&reader, out)).map(|done| done.then_some(())))
    };
    match purpose {
        ReviewPurpose::Easier(_) => {
            builder.prepare_easier(&route).ok()?;
            step(&mut builder, &mut out, |b, out| b.begin(out)).ok()?;
            let mut legs = 0;
            while builder.easier_leg(&route, place).ok()?.is_some() {
                legs += 1;
                assert!(legs <= MAX_WAYPOINTS + 1, "an easier route of more legs than anchors");
                append_leg(&mut builder, &mut out)?;
                builder.finish_easier_leg(&route).ok()?;
            }
        }
        ReviewPurpose::ReturnToRoute => {
            route.position_at(progress_m)?;
            step(&mut builder, &mut out, |b, out| b.begin(out)).ok()?;
            append_leg(&mut builder, &mut out)?;
        }
        _ => {
            let rejoin_m = visit_anchor(&route, progress_m, place).ok()?;
            builder.keep_prefix(rejoin_m).ok()?;
            route.position_at(rejoin_m)?;
            step(&mut builder, &mut out, |b, out| b.begin(out)).ok()?;
            drive(|| {
                step(&mut builder, &mut out, |b, out| b.append_prefix_step(&route, out)).map(|done| done.then_some(()))
            })?;
            builder.resolve_destination(stop, &leg.card(), BikeType::Road).ok()?;
            append_leg(&mut builder, &mut out)?;
            append_leg(&mut builder, &mut out)?;
        }
    }
    drive(|| step(&mut builder, &mut out, |b, out| b.finish_step(&route, out)))?;
    review(&out.0, fail_at, purpose, (purpose == ReviewPurpose::Visit).then_some(stop));
    Some(out.0)
}

/// A valid route that stands still at `at`: `chunks` chunks of `points` points, all stored in the
/// same bytes. One point is a leg that joins a route at `at`. The largest counts are the most
/// reads a route can ask for, which the read budget must allow.
fn still(at: (i32, i32, i16), chunks: usize, points: usize) -> Vec<u8> {
    let body_len = (points - 1) * POINT_RECORD_LEN;
    let mut file = vec![0u8; HEADER_FULL_LEN];
    file[..4].copy_from_slice(b"OBCR");
    file[4] = VERSION;
    file[5] = FLAG_HAS_ELEVATION;
    for offset in [8, 16, 24] {
        put_i32(&mut file, offset, at.0);
        put_i32(&mut file, offset + 4, at.1);
    }
    put_u32(&mut file, 32, (chunks * (points - 1) + 1) as u32);
    put_i16(&mut file, 48, at.2);
    put_i16(&mut file, 50, at.2);
    put_u32(&mut file, 52, chunks as u32);
    put_u32(&mut file, 56, (HEADER_FULL_LEN + body_len) as u32);
    put_u32(&mut file, 60, HEADER_FULL_LEN as u32);
    for _ in 1..points {
        file.extend_from_slice(&[0; 4]);
        file.extend_from_slice(&at.2.to_le_bytes());
        file.push(0);
    }
    let mut meta = [0u8; CHUNK_META_LEN];
    for offset in [0, 8, 16] {
        put_i32(&mut meta, offset, at.0);
        put_i32(&mut meta, offset + 4, at.1);
    }
    put_i16(&mut meta, 24, at.2);
    put_u16(&mut meta, 26, points as u16);
    put_u32(&mut meta, 36, HEADER_FULL_LEN as u32);
    put_u32(&mut meta, 40, body_len as u32);
    for _ in 0..chunks {
        file.extend_from_slice(&meta);
    }
    file
}

pub fn seeds() -> Vec<Vec<u8>> {
    let plain: &[u8] = include_bytes!("../../../specs/vectors/route-plain.obcr");
    let waypoints: &[u8] = include_bytes!("../../../specs/vectors/route-waypoints.obcr");
    let visited: &[u8] = include_bytes!("../../../specs/vectors/route-visit.obcr");
    let grimsel: &[u8] = include_bytes!("../../../fixtures/sources/sim-grimsel/routes/grimsel-climb.obcr");
    let vectors = [
        plain,
        waypoints,
        visited,
        include_bytes!("../../../specs/vectors/route-visit-index-overlap.obcr"),
        include_bytes!("../../../specs/vectors/route-visit-waypoint-overlap.obcr"),
        grimsel,
    ];
    let largest = still((8_290_977, 46_653_917, 1063), MAX_ROUTE_CHUNKS, MAX_POINTS_PER_CHUNK);
    // The fault, the mode, the raw bits, the mode's own steering, then the files.
    let seed = |mode: u8, raw: u8, steering: &[&[u8]], files: &[&[u8]]| {
        [&[0, 0, mode, raw][..], &steering.concat(), &files.concat()].concat()
    };
    let m = |metres: u32| metres.to_le_bytes();
    let cut = |file: &[u8]| (file.len() as u16).to_le_bytes();
    // The point `metres` along a route.
    let point = |file: &[u8], metres: u32| {
        let route = Stored::open(file, 0).expect("a valid route");
        let position = RouteReader::new(&route.idx, &steady(file)).position_at(metres).expect("a point");
        (position.lon, position.lat, 0)
    };

    let mut seeds = Vec::new();
    for file in vectors.into_iter().chain([&largest[..]]) {
        seeds.push(seed(0, 0, &[&[0, 1, 2, 3, 4, 5, 1, 0], &[0; 16], &m(1000)], &[file]));
        seeds.push(seed(3, 0, &[&[0; 8]], &[file]));
    }
    for file in [waypoints, grimsel, &largest] {
        seeds.push(seed(1, 0, &[&m(300), &m(1900), &m(1200), &m(18_000)], &[file]));
        seeds.push(seed(2, 0, &[], &[file]));
        seeds.push(seed(4, 0, &[&[0x13], &m(0), &m(900), &m(300), &m(1500), &[0; 8]], &[file]));
    }
    for file in [waypoints, grimsel, &largest] {
        seeds.push(seed(8, 0, &[&m(300), &m(1900), &m(18_000), &[0; 8]], &[file]));
    }
    seeds.push(seed(5, 0, &[&[1], &m(2000), &m(500), &m(2000), &cut(grimsel)], &[grimsel, plain]));
    seeds.push(seed(5, 0, &[&[0], &m(0), &m(0), &m(0), &cut(&largest)], &[&largest]));
    for kind in [0u8, 1, 2, 0x80, 0x40, 0x60] {
        let spans = [m(4000), m(9000), m(200), m(2000)].concat();
        seeds.push(seed(6, 0, &[&[kind], &spans, &cut(grimsel)], &[grimsel, plain]));
    }
    // A detour that runs along the tail of its original, so the trimmer finds contact and writes.
    for kind in [0x40u8, 0x60] {
        let spans = [m(4000), m(9000), m(0), m(0)].concat();
        seeds.push(seed(6, 0, &[&[kind], &spans, &cut(grimsel)], &[grimsel, grimsel]));
    }
    seeds.push(seed(6, 0, &[&[0], &[0; 16], &cut(&largest)], &[&largest, &largest]));

    // A leg of one point joins a route where it stands, so each composition completes, and what
    // it writes is a candidate to review. A visit leaves at the end of the route and a return
    // joins 2 m along it, where the stored visit ends.
    for (kind, raw, original) in [(0u8, 0u8, waypoints), (0, 0, grimsel), (1, 0, visited), (2, 2, plain)] {
        let join_m = if kind == 1 { 2 } else { u32::MAX };
        let leg = still(point(original, join_m), 1, 1);
        let steering = [&[kind][..], &m(if kind == 1 { 2 } else { 0 }), &[0; 8], &cut(original)].concat();
        let composed = seed(7, raw, &[&steering], &[original, &leg]);
        let route = visit(&mut Input(&composed[4..]), 0, raw).expect("the composition completes");
        seeds.push(composed);
        for purpose in [kind, 0x10 | kind, 0x40 | kind] {
            seeds.push(seed(4, 0, &[&[purpose], &m(0), &m(900), &m(300), &m(1500), &[0; 8]], &[&route]));
        }
    }
    seeds.push(seed(7, 0, &[&[0], &[0; 12], &cut(&largest)], &[&largest, &largest]));
    seeds
}
