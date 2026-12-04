//! The ride and trip objects on the card (`specs/route-package.md`), the fixed records behind the
//! proof rows of the Metadata object (`specs/ride-archive-metadata.md`), and the recovery of a
//! ride that a power cut interrupted.

use obc_app::recorder::continuation::{self, RIDE_RESUME_LEN};
use obc_app::recorder::writer::{Recovery, RideWriter, WriteBuffers};
use obc_app::{RideContinuation, NAV_PREVIEW_MAX};
use obc_formats::bike::BikeType;
use obc_formats::io::{ByteSink, ByteSource, Error};
use obc_formats::navigator::{JourneyPhase, NavigatorCheckpoint, PayloadFingerprint, CHECKPOINT_LEN};
use obc_formats::ride::{decode_footer, encode_footer, EffortLimits, Name};
use obc_formats::track::{decode_record, encode_record, RECORD_LEN};
use obc_formats::trip_progress::{self, RouteVersion, TripProgress, MAX_DAYS};
use obc_route::{
    encode_summary_footer, read_trip_day, ride_track_into, write_trip, Profile, RideInfo, RideStats, RideTrackFacts,
    TripDay, TripMeta, TripSummary,
};

use crate::{Input, Source};

/// Each reader takes its object once. Measured on the seeds: peak reads 3 %.
const FACTOR: u64 = 4;

const _: () = assert!(trip_progress::RECORD_LEN == RIDE_RESUME_LEN && CHECKPOINT_LEN == RIDE_RESUME_LEN);

pub fn run(data: &[u8]) {
    let mut input = Input(data);
    let fail_at = input.u16();
    match input.u8() % 4 {
        0 => ride(input.rest(), fail_at),
        1 => trip(&mut input, fail_at),
        2 => records(&mut input),
        _ => recovery(&mut input, fail_at),
    }
}

/// A finished ride as the Rides menu and the ride detail read it.
fn ride(file: &[u8], fail_at: u16) {
    let _ = RideInfo::read(&Source::new(file, fail_at, FACTOR));
    if let Some(Ok(footer)) = file.last_chunk().map(decode_footer) {
        assert_eq!(decode_footer(&encode_footer(&footer)), Ok(footer), "a footer that does not encode to itself");
    }
    let mut slot = Box::<Profile>::new_uninit();
    // SAFETY: the box is aligned, writable and exclusively owned.
    let mut profile = unsafe {
        Profile::init_in_place(slot.as_mut_ptr());
        slot.assume_init()
    };
    let mut facts = RideTrackFacts::EMPTY;
    let mut preview = heapless::Vec::<(i32, i32), NAV_PREVIEW_MAX>::new();
    let _ = ride_track_into(&Source::new(file, fail_at, FACTOR), &mut profile, &mut facts, &mut preview);
}

/// A trip as the catalog and the day join read it: the day is one of the trip's, or the input's
/// own value.
fn trip(input: &mut Input<'_>, fail_at: u16) {
    let day = input.u16();
    let raw = input.u8() & 1 != 0;
    let file = input.rest();
    let card = || Source::new(file, fail_at, FACTOR);
    let _ = TripSummary::read(&card());
    let _ = TripMeta::read(&card());
    let days = TripSummary::read(&Source::new(file, 0, FACTOR)).map_or(0, |trip| trip.day_count);
    let _ = read_trip_day(&card(), if raw { day } else { day % days.max(1) });
}

/// The 96-byte records from `at` on: a navigator checkpoint, a trip progress record or the resume
/// image of a ride checkpoint. A record that decodes must encode to itself.
fn records(input: &mut Input<'_>) {
    let at = input.u16() as usize;
    for record in input.rest().get(at..).unwrap_or_default().as_chunks::<RIDE_RESUME_LEN>().0 {
        if let Some(progress) = TripProgress::decode(record) {
            assert_eq!(TripProgress::decode(&progress.encode()), Some(progress));
        }
        if let Some(checkpoint) = NavigatorCheckpoint::decode(record) {
            assert_eq!(checkpoint.encode().and_then(|bytes| NavigatorCheckpoint::decode(&bytes)), Some(checkpoint));
        }
        if let Some((state, start)) = continuation::decode(record) {
            assert_eq!(continuation::decode(&continuation::encode(state, start)), Some((state, start)));
        }
    }
}

fn stats(distance_m: u32, now_ms: u32, clock_trusted: bool) -> RideStats {
    RideStats {
        distance_m,
        moving_time_s: now_ms / 1000,
        avg_speed_cms: 500,
        climb_m: 100,
        descent_m: 10,
        unix_at_anchor: 1_800_000_000,
        anchor_ms: now_ms,
        clock_trusted,
        avg_hr: None,
        max_hr: None,
        avg_cadence: None,
        avg_power: None,
        max_power: None,
        energy_kj: None,
        bike: BikeType::Road,
        limits: EffortLimits::default(),
        trip: None,
        trip_name: Name::EMPTY,
    }
}

/// A ride that a power cut interrupted, recovered as `flat_ride.rs` recovers it and then ridden
/// on to its finish. The resume image and the recorded bytes are the input's; so is the length
/// the store claims for them, when the first flag is set.
fn recovery(input: &mut Input<'_>, fail_at: u16) {
    let flags = input.u8();
    let claimed = u64::from(input.u32()) | u64::from(input.u32()) << 32;
    let payload_crc = input.u32();
    let checkpoint_sequence = u64::from(input.u32());
    let now_ms = input.u32();
    let mut resume = [0u8; RIDE_RESUME_LEN];
    let image = input.take(RIDE_RESUME_LEN);
    resume[..image.len()].copy_from_slice(image);
    let payload = input.rest();
    let payload_len = if flags & 1 != 0 { claimed } else { payload.len() as u64 };

    let card = Source::new(payload, fail_at, FACTOR);
    // `read_recovered` of the flat store serves as many bytes as the claimed length leaves. Past
    // the input they are zero here; the store has what its journal blocks hold.
    let read = |at: u64, buf: &mut [u8]| -> Result<usize, Error> {
        let want = (buf.len() as u64).min(payload_len.saturating_sub(at)) as usize;
        let held = (payload.len() as u64).saturating_sub(at).min(want as u64) as usize;
        if held != 0 {
            card.read_at(at, &mut buf[..held])?;
        }
        buf[held..want].fill(0);
        Ok(want)
    };
    let recovered = Recovery { payload_len, payload_crc, checkpoint_sequence, resume: &resume };
    let Ok(mut writer) = RideWriter::recover("Ride", recovered, read) else { return };
    let _ = (writer.recovery_damage(), writer.pending_write());
    let resumed = writer.recovered_continuation().unwrap_or_default();

    let stats = stats(resumed.ridden_m as u32, now_ms, flags & 2 != 0);
    let mut buffers = Box::new(WriteBuffers::ZERO);
    let mut point = decode_record(&[0; RECORD_LEN]);
    point.t_ms = now_ms.wrapping_add(1000);
    writer.attach(1, "Ride", now_ms);
    let _ = writer.append(&mut buffers, &[point], resumed);
    writer.checkpoint(&mut buffers, &stats, None);
    writer.acknowledge(&mut buffers);
    writer.finish(&mut buffers, &stats);
    // The journal write, the publication, and one more that finds nothing pending.
    for _ in 0..3 {
        let _ = writer.pending_write();
        writer.acknowledge(&mut buffers);
    }
}

struct Bytes(Vec<u8>);

impl ByteSink for Bytes {
    fn write(&mut self, bytes: &[u8]) -> Result<(), Error> {
        self.0.extend_from_slice(bytes);
        Ok(())
    }

    fn patch_at(&mut self, _: u32, _: &[u8]) -> Result<(), Error> {
        Err(Error::BadOffset)
    }
}

pub fn seeds() -> Vec<Vec<u8>> {
    let ride: &[u8] = include_bytes!("../../../specs/vectors/ride-v6.bin");
    let trip: &[u8] = include_bytes!("../../../specs/vectors/trip-v3.bin");
    let track: &[u8] = include_bytes!("../../../specs/vectors/track-log.obct");
    let rows: &[u8] = include_bytes!("../../../specs/vectors/ride-archive-metadata/two-rides.bin");

    // A ride of more samples than one read block and than the preview keeps.
    let mut long_ride = Vec::new();
    for i in 0..100 {
        let mut point = decode_record(&[0; RECORD_LEN]);
        (point.lon, point.lat, point.ele) = (8_290_000 + 300 * i, 46_650_000 + 200 * i, 1000 + i as i16);
        (point.t_ms, point.hr, point.power) = (1000 * i as u32, Some(120), Some(200));
        long_ride.extend_from_slice(&encode_record(&point));
    }
    long_ride.extend_from_slice(&encode_summary_footer("Grimsel", &stats(3000, 0, true), 100, Some(0)));
    // A trip of more days than the device keeps resident.
    let mut long_trip = Bytes(Vec::new());
    let days: Vec<TripDay> = (1..=40).map(TripDay::whole).collect();
    write_trip(7, "Alps", 20_000, &days, &mut long_trip).expect("a trip");

    let checkpoint = NavigatorCheckpoint {
        route: PayloadFingerprint { object: 2, revision: 1, length: 260, crc: 1 },
        original: None,
        progress_m: 500,
        occurrence: 0,
        lon: 7_820_000,
        lat: 48_000_000,
        phase: JourneyPhase::Following,
        unresolved_avoidance: false,
        selection: true,
        lower_m: 0,
        upper_m: 1000,
    };
    let progress = TripProgress {
        key: 7,
        day: 1,
        day_route: RouteVersion { id: 30, revision: 4 },
        metres: 20_000,
        last_finished: Some(0),
        dates: [0; MAX_DAYS],
    };
    let resume = continuation::encode(
        RideContinuation { ridden_m: 1200.0, moving_s: 300.0, energy_j: Some(9000), ..Default::default() },
        Some(1_800_000_000),
    );

    // The fault, the mode, the mode's own steering, then the file.
    let seed = |mode: u8, steering: &[u8], files: &[&[u8]]| [&[0, 0, mode][..], steering, &files.concat()].concat();
    let mut seeds = vec![
        seed(0, &[], &[ride]),
        seed(0, &[], &[&long_ride]),
        seed(1, &[1, 0, 0], &[trip]),
        seed(1, &[39, 0, 0], &[&long_trip.0]),
        seed(
            2,
            &(rows.len() as u16).to_le_bytes(),
            &[rows, &checkpoint.encode().expect("a valid checkpoint"), &progress.encode(), &resume],
        ),
    ];
    // The flags, the claimed length, the checksum, the checkpoint sequence and the clock, then the
    // resume image and the recorded bytes: an open ride, one with its footer written, a ride of
    // no bytes, and an open ride of which the store claims twice the bytes.
    let recovery = |flags: u8, claimed: u64, sequence: u32, resume: &[u8], payload: &[u8]| {
        let steering = [&[flags][..], &claimed.to_le_bytes(), &[0; 4], &sequence.to_le_bytes(), &[0; 4]].concat();
        seed(3, &steering, &[resume, payload])
    };
    seeds.push(recovery(2, 0, 1, &resume, track));
    seeds.push(recovery(0, 0, 1, &resume, ride));
    seeds.push(recovery(0, 0, 0, &[0; RIDE_RESUME_LEN], &[]));
    seeds.push(recovery(1, 200, 1, &resume, track));
    seeds
}
