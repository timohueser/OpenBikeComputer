//! Recorded-track format: the fixed-record ride log and its GPX export.
//!
//! While riding, the device appends one `obc_ports::TrackPoint` per accepted GPS
//! fix as a fixed 20-byte record. Finalize appends the ride footer and does not rewrite the
//! samples. [`track_to_gpx`] accepts only a finished ride object and excludes the footer from its
//! point walk.
//!
//! This is not the route format. A route is decimated for compact drawing, but a recorded track
//! keeps every accepted point verbatim. Only the on-screen breadcrumb is decimated.

use core::fmt::Write;

use heapless::String;
use obc_formats::io::{ByteSink, ByteSource, Error};
use obc_formats::track::{decode_record, RECORD_LEN as TRACK_RECORD_LEN};

/// Records read per [`ByteSource`] call, to amortize storage reads during a GPX export.
const BLOCK_RECORDS: usize = 64;

/// Convert a finished ride object into GPX 1.1 in one streaming pass.
///
/// A fresh `<trkseg>` opens on each `segment_start` and
/// on the first point, so a pause becomes an honest segment break. `<time>` is omitted until the
/// device has a real clock.
pub fn track_to_gpx(src: &dyn ByteSource, name: &str, sink: &mut dyn ByteSink) -> Result<(), Error> {
    // The widest point line, with negative coordinates and the full sensor extensions block, is
    // about 224 chars. The margin here keeps a clipped line, which is silent corruption, out of
    // reach.
    let mut line: String<320> = String::new();

    sink.write(b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n")?;
    sink.write(
        b"<gpx version=\"1.1\" creator=\"OpenBikeComputer\" xmlns=\"http://www.topografix.com/GPX/1/1\" xmlns:gpxtpx=\"http://www.garmin.com/xmlschemas/TrackPointExtension/v1\">\n",
    )?;
    sink.write(b"<trk><name>")?;
    write_escaped(sink, name)?;
    sink.write(b"</name>\n")?;

    let total = usize::try_from(crate::RideInfo::read(src)?.point_count).map_err(|_| Error::TooLarge)?;
    let mut buf = [0u8; BLOCK_RECORDS * TRACK_RECORD_LEN];
    let mut seg_open = false;
    let mut done = 0usize;

    while done < total {
        let n = (total - done).min(BLOCK_RECORDS);
        let bytes = &mut buf[..n * TRACK_RECORD_LEN];
        src.read_at((done * TRACK_RECORD_LEN) as u64, bytes)?;
        for (i, rec) in bytes.as_chunks::<TRACK_RECORD_LEN>().0.iter().enumerate() {
            let p = decode_record(rec);

            if p.segment_start || (done == 0 && i == 0) {
                if seg_open {
                    sink.write(b"</trkseg>\n")?;
                }
                sink.write(b"<trkseg>\n")?;
                seg_open = true;
            }

            line.clear();
            let _ = line.push_str("<trkpt lat=\"");
            write_deg(&mut line, p.lat);
            let _ = line.push_str("\" lon=\"");
            write_deg(&mut line, p.lon);
            let _ = write!(line, "\"><ele>{}</ele>", p.ele);
            // `gpxtpx:hr` and `gpxtpx:cad` go inside a TrackPointExtension wrapper, and power in
            // a bare `<power>`, which is the de-facto Strava form.
            if p.hr.is_some() || p.cadence.is_some() || p.power.is_some() {
                let _ = line.push_str("<extensions>");
                if p.hr.is_some() || p.cadence.is_some() {
                    let _ = line.push_str("<gpxtpx:TrackPointExtension>");
                    if let Some(hr) = p.hr {
                        let _ = write!(line, "<gpxtpx:hr>{hr}</gpxtpx:hr>");
                    }
                    if let Some(cad) = p.cadence {
                        let _ = write!(line, "<gpxtpx:cad>{cad}</gpxtpx:cad>");
                    }
                    let _ = line.push_str("</gpxtpx:TrackPointExtension>");
                }
                if let Some(power) = p.power {
                    let _ = write!(line, "<power>{power}</power>");
                }
                let _ = line.push_str("</extensions>");
            }
            let _ = line.push_str("</trkpt>\n");
            sink.write(line.as_bytes())?;
        }
        done += n;
    }

    if seg_open {
        sink.write(b"</trkseg>\n")?;
    }
    sink.write(b"</trk>\n</gpx>\n")?;
    Ok(())
}

/// Write a microdegree coordinate as a fixed 6-decimal degree string, for example `-7654321` as
/// `-7.654321`. The integer math avoids float rounding drift.
fn write_deg<const N: usize>(s: &mut String<N>, ud: i32) {
    if ud < 0 {
        let _ = s.push('-');
    }
    let a = ud.unsigned_abs();
    let _ = write!(s, "{}.{:06}", a / 1_000_000, a % 1_000_000);
}

/// Append `text` to the sink with the minimal XML escaping a track name may need.
fn write_escaped(sink: &mut dyn ByteSink, text: &str) -> Result<(), Error> {
    for ch in text.chars() {
        let esc: &[u8] = match ch {
            '&' => b"&amp;",
            '<' => b"&lt;",
            '>' => b"&gt;",
            _ => {
                let mut tmp = [0u8; 4];
                sink.write(ch.encode_utf8(&mut tmp).as_bytes())?;
                continue;
            }
        };
        sink.write(esc)?;
    }
    Ok(())
}
