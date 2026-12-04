//! Format-contract tests for the OBCR reader.
//!
//! Each test builds a synthetic `.obcr` byte buffer with the shared handwritten builder, which
//! mirrors `obcr-route.md`, then asserts the reader parses it back. Hand-emitting the bytes instead
//! of going through the converter pins the reader to the spec independently.

use core::cell::Cell;

use obc_formats::io::{ByteSource, Error, SliceSource};
use obc_formats::obcr::{HEADER_FULL_LEN, VERSION};
use obc_route::{
    RouteCache, RouteIndex, RoutePoint, RouteReader, RouteSummary, MAX_POINTS_PER_CHUNK, MAX_ROUTE_CHUNKS,
};

use crate::common::{build_obcr, decode, ChunkIn, IndexPlacement, RouteSpec};

/// A [`ByteSource`] that counts `read_at` calls, so a test can prove a cache hit skips the source.
struct CountingSource<'a> {
    inner: SliceSource<'a>,
    reads: Cell<u32>,
}

impl ByteSource for CountingSource<'_> {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), Error> {
        self.reads.set(self.reads.get() + 1);
        self.inner.read_at(offset, buf)
    }
    fn len(&self) -> u64 {
        self.inner.len()
    }
}

/// A source that runs one callback from inside its first geometry read. It models a reentrant
/// source that drives another reader sharing the same cache.
struct ReentrantSource<'a> {
    inner: SliceSource<'a>,
    reads: Cell<u32>,
    triggered: Cell<bool>,
    on_first_read: &'a dyn Fn(),
}

impl ByteSource for ReentrantSource<'_> {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), Error> {
        self.reads.set(self.reads.get() + 1);
        let result = self.inner.read_at(offset, buf);
        if !self.triggered.replace(true) {
            (self.on_first_read)();
        }
        result
    }
    fn len(&self) -> u64 {
        self.inner.len()
    }
}

/// Build a `.obcr` from seam-sharing chunks with the index right after the header: the layout the
/// corruption tests below poke meta fields into at known absolute offsets. `totals` is
/// `(distance_m, ascent_m, descent_m)`.
fn build_route(
    name: &str,
    start: (i32, i32),
    totals: (u32, u32, u32),
    ele_range: (i16, i16),
    chunks: &[ChunkIn],
) -> Vec<u8> {
    build_obcr(&RouteSpec {
        name,
        chunks,
        totals,
        index: IndexPlacement::BeforeData,
        start: Some(start),
        ele_range: Some(ele_range),
        seam_shared: true,
        ..Default::default()
    })
    .0
}

/// Two seam-sharing chunks: chunk 0 ends at (40,40,210), chunk 1 begins there.
fn two_chunk_route() -> Vec<u8> {
    build_route(
        "Black Forest",
        (10, 10),
        (12_340, 678, 540),
        (200, 240),
        &[
            ChunkIn { points: vec![(10, 10, 200), (20, 25, 205), (40, 40, 210)], cum_distance_m: 0, cum_ascent_m: 0 },
            ChunkIn {
                points: vec![(40, 40, 210), (60, 30, 230), (90, 70, 225)],
                cum_distance_m: 6000,
                cum_ascent_m: 300,
            },
        ],
    )
}

fn one_chunk_route(name: &str, end: (i32, i32, i16)) -> Vec<u8> {
    build_route(
        name,
        (10, 10),
        (1000, 20, 10),
        (100, end.2),
        &[ChunkIn { points: vec![(10, 10, 100), end], cum_distance_m: 0, cum_ascent_m: 0 }],
    )
}

#[test]
fn header_and_summary() {
    let bytes = two_chunk_route();
    let src = SliceSource(&bytes);
    let ridx = RouteIndex::read(&src).unwrap();
    let r = RouteReader::new(&ridx, &src);

    assert_eq!(r.name(), "Black Forest");
    assert_eq!(r.bbox.min_lon, 10);
    assert_eq!(r.bbox.max_lon, 90);
    assert_eq!(r.bbox.max_lat, 70);
    assert_eq!(r.start_lon, 10);
    assert_eq!(r.start_lat, 10);
    assert_eq!(r.total_distance_m, 12_340);
    assert_eq!(r.total_ascent_m, 678);
    assert_eq!(r.total_descent_m, 540);
    assert_eq!(r.min_ele_m, 200);
    assert_eq!(r.max_ele_m, 240);
    assert_eq!(r.point_count, 5); // 6 points, one shared seam

    let s = r.summary();
    assert_eq!(s.name, "Black Forest");
    assert_eq!(s.distance_km, 12); // 12_340 m rounds to 12 km
    assert_eq!(s.climb_m, 678);
    assert_eq!(s.start_lon, 10);

    // RouteSummary::read parses the same fields from the header alone.
    let s2 = RouteSummary::read(&src).unwrap();
    assert_eq!(s2.name, "Black Forest");
    assert_eq!(s2.distance_km, 12);
    assert_eq!(s2.bbox.max_lon, 90);
}

/// The header states the distance, and nothing bounds it.
#[test]
fn a_summary_rounds_the_largest_stated_distance() {
    let mut bytes = two_chunk_route();
    bytes[36..40].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(RouteSummary::read(&SliceSource(&bytes)).unwrap().distance_km, 4_294_967);
    assert_eq!(RouteIndex::read(&SliceSource(&bytes)).unwrap().summary().distance_km, 4_294_967);
    for (metres, km) in [(499, 0), (500, 1), (12_340, 12), (12_500, 13)] {
        bytes[36..40].copy_from_slice(&u32::to_le_bytes(metres));
        assert_eq!(RouteSummary::read(&SliceSource(&bytes)).unwrap().distance_km, km);
    }
}

/// `read_into` fills the caller's resident slot in place. The by-value `read` transits ~6.7 KB of
/// stack, too much for the board. This pins the slot's lifecycle: a reused slot is fully replaced
/// by the new route, and a failed read leaves it cleared, never half-filled or stale.
#[test]
fn read_into_reuses_and_clears_the_resident_slot() {
    let first = two_chunk_route();
    let mut idx = RouteIndex::empty();
    idx.read_into(&SliceSource(&first)).unwrap();
    assert_eq!(idx.name(), "Black Forest");
    assert_eq!(idx.chunks().len(), 2);

    // Reuse the same slot for a different route: every field must be the new route's.
    let second = build_route(
        "Vosges",
        (5, 6),
        (2_000, 100, 80),
        (300, 340),
        &[ChunkIn { points: vec![(5, 6, 300), (7, 9, 340)], cum_distance_m: 0, cum_ascent_m: 0 }],
    );
    idx.read_into(&SliceSource(&second)).unwrap();
    assert_eq!(idx.name(), "Vosges");
    assert_eq!(idx.chunks().len(), 1);
    assert_eq!(idx.point_count, 2);
    assert_eq!(idx.total_distance_m, 2_000);

    assert!(idx.read_into(&SliceSource(&first[..10])).is_err());
    assert_eq!(idx.chunks().len(), 0, "a failed read must not leave a half-filled index");
    assert_eq!(idx.name(), "");
    assert_eq!(idx.point_count, 0);
}

#[test]
fn route_cache_serves_repeats_without_re_reading() {
    let bytes = two_chunk_route();
    // The index is parsed from its own source so its header/meta reads don't skew the geometry
    // read count we're asserting on.
    let idx_src = SliceSource(&bytes);
    let ridx = RouteIndex::read(&idx_src).unwrap();

    let src = CountingSource { inner: SliceSource(&bytes), reads: Cell::new(0) };
    let cache = RouteCache::new();
    let r = RouteReader::new_cached(&ridx, &src, &cache);

    // First decode of each chunk is a miss → exactly one geometry read each.
    let a0 = decode(&r, 0);
    let a1 = decode(&r, 1);
    assert_eq!(src.reads.get(), 2);
    assert_eq!(cache.stats(), (0, 2));

    // Moving the parsed index preserves its session identity, so a fresh reader over the same
    // parse keeps its hits. This is the host by-value path and the board's per-frame lifecycle.
    let moved_ridx = ridx;
    let repeated = RouteReader::new_cached(&moved_ridx, &src, &cache);
    let b0 = decode(&repeated, 0);
    let b1 = decode(&repeated, 1);
    assert_eq!(src.reads.get(), 2, "a cache hit must not touch the source");
    assert_eq!(cache.stats(), (2, 2));
    assert_eq!(a0, b0);
    assert_eq!(a1, b1);

    // The cached bytes are exactly what the uncached decoder produces.
    let plain = RouteReader::new(&moved_ridx, &idx_src);
    assert_eq!(decode(&plain, 0), a0);
    assert_eq!(decode(&plain, 1), a1);

    cache.clear();
    assert_eq!(cache.stats(), (0, 0));
    let cold = RouteReader::new_cached(&moved_ridx, &src, &cache);
    let _ = decode(&cold, 0);
    assert_eq!(src.reads.get(), 3, "after clear the chunk is re-read");
    assert_eq!(cache.stats(), (0, 1));
}

/// Two routes can use identical chunk indices and byte offsets while holding different points.
/// Building a cached reader for the second parsed index must invalidate the first route's slot
/// without a caller-ordered `clear()`, then keep hits for repeated readers over that session.
#[test]
fn route_switch_without_clear_cannot_cross_serve() {
    let a = one_chunk_route("A", (20, 20, 110));
    let b = one_chunk_route("B", (30, 40, 120));
    let src_a = CountingSource { inner: SliceSource(&a), reads: Cell::new(0) };
    let src_b = CountingSource { inner: SliceSource(&b), reads: Cell::new(0) };
    let cache = RouteCache::new();
    let mut resident_idx = RouteIndex::empty();
    resident_idx.read_into(&SliceSource(&a)).unwrap();

    let reader_a = RouteReader::new_cached(&resident_idx, &src_a, &cache);
    assert_eq!(
        decode(&reader_a, 0).last(),
        Some(&RoutePoint { lon: 20, lat: 20, ele: 110, surface: 0, elevation_incomplete: false })
    );
    assert_eq!(src_a.reads.get(), 1);
    assert_eq!(cache.stats(), (0, 1));

    // Refill the same resident slot, as board reconciliation does. The chunk key is unchanged and
    // there is no explicit clear, so only the new parse identity can force the miss.
    resident_idx.read_into(&SliceSource(&b)).unwrap();
    let reader_b = RouteReader::new_cached(&resident_idx, &src_b, &cache);
    let points_b = decode(&reader_b, 0);
    assert_eq!(
        points_b.last(),
        Some(&RoutePoint { lon: 30, lat: 40, ele: 120, surface: 0, elevation_incomplete: false })
    );
    assert_eq!(src_b.reads.get(), 1, "a route switch must read B rather than hit A's slot");
    assert_eq!(cache.stats(), (0, 1), "adoption resets diagnostics and starts B cold");

    let reader_b_again = RouteReader::new_cached(&resident_idx, &src_b, &cache);
    assert_eq!(decode(&reader_b_again, 0), points_b);
    assert_eq!(src_b.reads.get(), 1, "the same resident index must retain cache hits");
    assert_eq!(cache.stats(), (1, 1));
}

/// Long-lived readers interleaved against one cache: every A/B ownership transition must miss and
/// return that reader's own geometry, while a same-route repeat still hits without I/O.
#[test]
fn interleaved_readers_revalidate_identity_on_every_hit_lookup() {
    let a = one_chunk_route("A", (20, 20, 110));
    let b = one_chunk_route("B", (30, 40, 120));
    let idx_a = RouteIndex::read(&SliceSource(&a)).unwrap();
    let idx_b = RouteIndex::read(&SliceSource(&b)).unwrap();
    let src_a = CountingSource { inner: SliceSource(&a), reads: Cell::new(0) };
    let src_b = CountingSource { inner: SliceSource(&b), reads: Cell::new(0) };
    let cache = RouteCache::new();

    let reader_a = RouteReader::new_cached(&idx_a, &src_a, &cache);
    let points_a = decode(&reader_a, 0);
    let reader_b = RouteReader::new_cached(&idx_b, &src_b, &cache);
    let points_b = decode(&reader_b, 0);
    assert_ne!(points_a, points_b);

    assert_eq!(decode(&reader_a, 0), points_a, "A must not hit B's same-tag slot");
    assert_eq!(src_a.reads.get(), 2, "returning to A must start cold");
    assert_eq!(decode(&reader_b, 0), points_b, "B must not hit A's same-tag slot");
    assert_eq!(src_b.reads.get(), 2, "returning to B must start cold");

    assert_eq!(decode(&reader_b, 0), points_b);
    assert_eq!(src_b.reads.get(), 2, "a same-route repeat must remain a warm hit");
    assert_eq!(cache.stats(), (1, 1));
}

/// A miss releases the cache borrow before source I/O. If that source reentrantly fills the cache
/// for B, A's eventual put must re-adopt A, or B's next lookup cross-serves A's same-tag points.
#[test]
fn reentrant_read_revalidates_identity_before_miss_put() {
    let a = one_chunk_route("A", (20, 20, 110));
    let b = one_chunk_route("B", (30, 40, 120));
    let idx_a = RouteIndex::read(&SliceSource(&a)).unwrap();
    let idx_b = RouteIndex::read(&SliceSource(&b)).unwrap();
    let src_b = CountingSource { inner: SliceSource(&b), reads: Cell::new(0) };
    let cache = RouteCache::new();
    let reader_b = RouteReader::new_cached(&idx_b, &src_b, &cache);
    let reentrant_b_last = Cell::new(None);
    let decode_b = || reentrant_b_last.set(decode(&reader_b, 0).last().copied());
    let src_a = ReentrantSource {
        inner: SliceSource(&a),
        reads: Cell::new(0),
        triggered: Cell::new(false),
        on_first_read: &decode_b,
    };
    let reader_a = RouteReader::new_cached(&idx_a, &src_a, &cache);

    let points_a = decode(&reader_a, 0);
    assert_eq!(
        points_a.last(),
        Some(&RoutePoint { lon: 20, lat: 20, ele: 110, surface: 0, elevation_incomplete: false })
    );
    assert_eq!(
        reentrant_b_last.get(),
        Some(RoutePoint { lon: 30, lat: 40, ele: 120, surface: 0, elevation_incomplete: false })
    );
    assert_eq!(src_a.reads.get(), 1);
    assert_eq!(src_b.reads.get(), 1);

    let points_b = decode(&reader_b, 0);
    assert_eq!(
        points_b.last(),
        Some(&RoutePoint { lon: 30, lat: 40, ele: 120, surface: 0, elevation_incomplete: false })
    );
    assert_eq!(src_b.reads.get(), 2, "B must miss rather than consume A's in-flight fill");
    assert_eq!(decode(&reader_b, 0), points_b);
    assert_eq!(src_b.reads.get(), 2, "B's refill must be warm on the same identity");
    assert_eq!(cache.stats(), (1, 1));
}

#[test]
fn chunk_index_and_decode() {
    let bytes = two_chunk_route();
    let src = SliceSource(&bytes);
    let ridx = RouteIndex::read(&src).unwrap();
    let r = RouteReader::new(&ridx, &src);

    assert_eq!(r.chunks().len(), 2);
    assert_eq!(r.chunks()[1].cum_distance_m, 6000);
    assert_eq!(r.chunks()[1].cum_ascent_m, 300);

    let c0 = decode(&r, 0);
    assert_eq!(
        c0,
        vec![
            RoutePoint { lon: 10, lat: 10, ele: 200, surface: 0, elevation_incomplete: false },
            RoutePoint { lon: 20, lat: 25, ele: 205, surface: 0, elevation_incomplete: false },
            RoutePoint { lon: 40, lat: 40, ele: 210, surface: 0, elevation_incomplete: false },
        ]
    );

    let c1 = decode(&r, 1);
    // Seam: chunk 1's first point == chunk 0's last point.
    assert_eq!(c1[0], *c0.last().unwrap());
    assert_eq!(c1.last().unwrap(), &RoutePoint { lon: 90, lat: 70, ele: 225, surface: 0, elevation_incomplete: false });
}

#[test]
fn route_end_is_the_last_decoded_point() {
    let bytes = two_chunk_route();
    assert_eq!(obc_route::route_end(&SliceSource(&bytes)).unwrap(), (90, 70));
    // A last chunk longer than one read block.
    let points: Vec<_> = (0..40).map(|i| (10 + i * 3, 10 - i * 2, 100)).collect();
    let chunks = [ChunkIn { points, cum_distance_m: 0, cum_ascent_m: 0 }];
    let bytes = build_route("Long", (10, 10), (1000, 0, 0), (100, 100), &chunks);
    assert_eq!(obc_route::route_end(&SliceSource(&bytes)).unwrap(), (127, -68));
}

#[test]
fn visible_chunk_query() {
    let bytes = two_chunk_route();
    let src = SliceSource(&bytes);
    let ridx = RouteIndex::read(&src).unwrap();
    let r = RouteReader::new(&ridx, &src);

    // A view around (10,10) overlaps only chunk 0 (bbox 10..40).
    let view = obc_map_scene::BBox { min_lon: 0, min_lat: 0, max_lon: 30, max_lat: 30 };
    let mut hit = Vec::new();
    r.for_each_visible_chunk(&view, |k, _| hit.push(k));
    assert_eq!(hit, vec![0]);

    // A view around (80,60) overlaps only chunk 1 (bbox 40..90).
    let view = obc_map_scene::BBox { min_lon: 70, min_lat: 50, max_lon: 100, max_lat: 80 };
    let mut hit = Vec::new();
    r.for_each_visible_chunk(&view, |k, _| hit.push(k));
    assert_eq!(hit, vec![1]);
}

#[test]
fn rejects_bad_input() {
    let err = |b: &[u8]| {
        let src = SliceSource(b);
        match RouteIndex::read(&src) {
            Ok(_) => panic!("expected Err"),
            Err(e) => e,
        }
    };

    assert_eq!(err(&[0u8; 8]), Error::BadOffset); // shorter than the header

    let mut bytes = two_chunk_route();
    bytes[0] = b'X';
    assert_eq!(err(&bytes), Error::BadMagic);

    // v3 is the only accepted version: both the retired ones and a future one are rejected.
    for version in [0u8, 1, 2, VERSION + 1] {
        let mut bytes = two_chunk_route();
        bytes[4] = version;
        assert_eq!(err(&bytes), Error::BadVersion, "v{version} must not load");
    }
}

/// A medium that fails every read.
struct DeadMedium(u64);

impl ByteSource for DeadMedium {
    fn read_at(&self, _offset: u64, _buf: &mut [u8]) -> Result<(), Error> {
        Err(Error::Io)
    }
    fn len(&self) -> u64 {
        self.0
    }
}

/// A failed header read is the medium's fault, not the object's: the catalog scan aborts on `Io`
/// but leaves out an object that does not decode, so the two must stay apart.
#[test]
fn a_failed_header_read_is_io_not_a_bad_object() {
    let src = DeadMedium(two_chunk_route().len() as u64);
    assert_eq!(RouteIndex::read(&src).err(), Some(Error::Io));
    assert_eq!(RouteSummary::read(&src).err(), Some(Error::Io));
    assert_eq!(obc_route::TripMeta::read(&DeadMedium(obc_route::trip_object_len(1))).err(), Some(Error::Io));
}

/// `chunk_count > MAX_ROUTE_CHUNKS` is rejected before any chunk is read: a corrupt header must
/// fail with `TooLarge`, not overrun the fixed-capacity index buffer.
#[test]
fn rejects_chunk_count_over_cap() {
    let mut bytes = two_chunk_route();
    // Header byte 52 is the u32 chunk_count. Claim one past the cap.
    let bad = (MAX_ROUTE_CHUNKS as u32 + 1).to_le_bytes();
    bytes[52..56].copy_from_slice(&bad);
    let src = SliceSource(&bytes);
    assert_eq!(RouteIndex::read(&src).err(), Some(Error::TooLarge));
}

/// A chunk with `point_count > MAX_POINTS_PER_CHUNK` is rejected up front with `TooLarge` rather
/// than overflowing the fixed-capacity decode buffer during decode.
#[test]
fn rejects_point_count_over_cap() {
    let mut bytes = two_chunk_route();
    // index_offset = HEADER_FULL_LEN (chunk metas follow the header); point_count is at meta byte 26.
    let pc_off = HEADER_FULL_LEN + 26;
    let bad = (MAX_POINTS_PER_CHUNK as u16 + 1).to_le_bytes();
    bytes[pc_off..pc_off + 2].copy_from_slice(&bad);
    let src = SliceSource(&bytes);
    assert_eq!(RouteIndex::read(&src).err(), Some(Error::TooLarge));
}

/// A chunk whose `byte_offset + byte_len` runs past the source is rejected with `BadOffset` at
/// parse time (so the hot decode path needs no per-read check), never reading out of bounds.
#[test]
fn rejects_chunk_data_region_past_end() {
    let mut bytes = two_chunk_route();
    // Inflate chunk 0's byte_len (meta byte 40) so byte_offset + byte_len exceeds the file.
    let len_off = HEADER_FULL_LEN + 40;
    let bad = (bytes.len() as u32 + 1).to_le_bytes();
    bytes[len_off..len_off + 4].copy_from_slice(&bad);
    let src = SliceSource(&bytes);
    assert_eq!(RouteIndex::read(&src).err(), Some(Error::BadOffset));
}

/// A chunk whose `byte_len` disagrees with its `point_count` is rejected: the data region is
/// exactly `point_count - 1` six-byte records, and the decode path sizes its read from the count
/// alone, so a shrunken `byte_len` still inside the file would let chunk 0 decode chunk 1's bytes.
#[test]
fn rejects_chunk_byte_len_disagreeing_with_point_count() {
    let len_off = HEADER_FULL_LEN + 40;
    // Chunk 0 has 3 points ⇒ a truthful byte_len of 12; every other in-file value is a forgery.
    for forged in [0u32, 6, 18] {
        let mut bytes = two_chunk_route();
        bytes[len_off..len_off + 4].copy_from_slice(&forged.to_le_bytes());
        let src = SliceSource(&bytes);
        assert_eq!(RouteIndex::read(&src).err(), Some(Error::BadOffset), "byte_len {forged}");
    }
}

#[test]
fn preview_polyline_decimates_uniformly_with_exact_endpoints() {
    let bytes = two_chunk_route();
    let src = SliceSource(&bytes);
    let ridx = RouteIndex::read(&src).unwrap();
    let r = RouteReader::new(&ridx, &src);

    // The full distinct polyline, seam deduped.
    let all: Vec<(i32, i32)> = vec![(10, 10), (20, 25), (40, 40), (60, 30), (90, 70)];

    let keep_all = r.preview_polyline::<8>();
    assert_eq!(keep_all.as_slice(), all.as_slice(), "N ≥ total keeps every distinct point once");

    let three = r.preview_polyline::<3>();
    assert_eq!(
        three.as_slice(),
        &[(10, 10), (40, 40), (90, 70)],
        "N = 3 keeps first / middle / last (indices 0, 2, 4)"
    );

    let two = r.preview_polyline::<2>();
    assert_eq!(two.as_slice(), &[(10, 10), (90, 70)], "N = 2 keeps exactly the endpoints");
}

#[test]
fn borrowed_chunk_survives_reentrant_reads_and_identity_changes() {
    let a = one_chunk_route("A", (20, 20, 110));
    let b = one_chunk_route("B", (30, 40, 120));
    let idx_a = RouteIndex::read(&SliceSource(&a)).unwrap();
    let idx_b = RouteIndex::read(&SliceSource(&b)).unwrap();
    let src_a = CountingSource { inner: SliceSource(&a), reads: Cell::new(0) };
    let src_b = CountingSource { inner: SliceSource(&b), reads: Cell::new(0) };
    let cache = RouteCache::new();
    let reader = RouteReader::new_cached(&idx_a, &src_a, &cache);
    let expected = decode(&reader, 0);
    reader
        .with_chunk(0, |mut points| {
            let first = points.next();
            let other = RouteReader::new_cached(&idx_b, &src_b, &cache);
            other.with_chunk(0, |nested| assert_eq!(nested.last().unwrap().lon, 30)).unwrap();
            let points: Vec<_> = first.into_iter().chain(points).collect();
            assert_eq!(points, expected, "a nested read must not overwrite the borrowed slot");
        })
        .unwrap();
    reader.with_chunk(0, |points| assert_eq!(points.collect::<Vec<_>>(), expected)).unwrap();
    assert_eq!(src_a.reads.get(), 1, "both borrows use the resident points");
    assert_eq!(src_b.reads.get(), 1);
    assert!(reader.with_chunk(usize::MAX, |_| ()).is_err());
}
