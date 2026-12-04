//! The layout that keeps [`Settings`] in the device's reserved settings area, so that a reset at any
//! point of a save leaves the previous settings, and saves spread their wear over the area.
//!
//! The area holds [`RECORDS`] records of [`RECORD_LEN`] bytes. A record is the codec blob,
//! zero-padded, then one commit line: a magic, a sequence number, four zero bytes, and last a CRC-32
//! over the sequence and the padded blob. A save writes the next record of the ring, line by line in
//! address order, so its commit line lands last; until it does, the record fails its check and the
//! newest record is still the previous save. A record of zeros is not valid. The record length leaves the codec room to grow, so an update that appends a
//! setting finds the records where it left them. Sequence numbers compare with wrap-around.

use crate::settings::{self, Settings, ENCODED_LEN};

/// Bytes of the settings area: the low half of the board's settings page.
pub const AREA_LEN: usize = 2048;
/// Bytes of one record: the padded blob, then the commit line.
pub const RECORD_LEN: usize = 256;
const RECORDS: usize = AREA_LEN / RECORD_LEN;
/// The device RRAM's write line: the commit line is one, so it is written whole and last.
const LINE: usize = 16;
const BLOB_LEN: usize = RECORD_LEN - LINE;
const MAGIC: [u8; 4] = *b"OBCS";

const _: () = assert!(ENCODED_LEN <= BLOB_LEN, "the settings blob outgrew its record");
const _: () = assert!(AREA_LEN.is_multiple_of(RECORD_LEN) && RECORD_LEN.is_multiple_of(LINE));

/// The newest valid record: its index and sequence number, or `None` when no record is valid.
pub fn newest(area: &[u8; AREA_LEN]) -> Option<(usize, u32)> {
    let mut best: Option<(usize, u32)> = None;
    for index in 0..RECORDS {
        let Some(seq) = sequence(record(area, index)) else { continue };
        // Valid records span a few sequence numbers, so the signed distance orders them across a wrap.
        if best.is_none_or(|(_, newest)| seq.wrapping_sub(newest) as i32 > 0) {
            best = Some((index, seq));
        }
    }
    best
}

/// The settings of the newest valid record, or `None` when there is none or its blob does not decode.
pub fn load(area: &[u8; AREA_LEN]) -> Option<Settings> {
    newest(area).and_then(|(index, _)| record_settings(area, index))
}

/// The byte offsets of every record but the newest: a factory reset zeros them after its save,
/// so a cut at any point still loads the factory record.
pub fn stale_records(area: &[u8; AREA_LEN]) -> impl Iterator<Item = usize> {
    let newest = newest(area).map(|(index, _)| index);
    (0..RECORDS).filter(move |&index| Some(index) != newest).map(|index| index * RECORD_LEN)
}

/// The settings record `index` holds, or `None` when its blob does not decode.
pub fn record_settings(area: &[u8; AREA_LEN], index: usize) -> Option<Settings> {
    settings::decode(&record(area, index)[..BLOB_LEN])
}

/// The record that saves `s` and its byte offset in the area, or `None` when the newest record
/// already holds `s`. The caller writes the record in address order.
pub fn save(area: &[u8; AREA_LEN], s: &Settings) -> Option<(usize, [u8; RECORD_LEN])> {
    let mut out = [0u8; RECORD_LEN];
    out[..ENCODED_LEN].copy_from_slice(&settings::encode(s));
    let (index, seq) = match newest(area) {
        Some((index, _)) if record(area, index)[..BLOB_LEN] == out[..BLOB_LEN] => return None,
        Some((index, seq)) => ((index + 1) % RECORDS, seq.wrapping_add(1)),
        None => (0, 0),
    };
    let (blob, commit) = out.split_at_mut(BLOB_LEN);
    commit[..4].copy_from_slice(&MAGIC);
    commit[4..8].copy_from_slice(&seq.to_le_bytes());
    commit[12..].copy_from_slice(&check(seq, blob).to_le_bytes());
    Some((index * RECORD_LEN, out))
}

fn record(area: &[u8; AREA_LEN], index: usize) -> &[u8] {
    &area[index * RECORD_LEN..][..RECORD_LEN]
}

/// A record's sequence number, or `None` unless its commit line checks out.
fn sequence(record: &[u8]) -> Option<u32> {
    let (blob, commit) = record.split_at(BLOB_LEN);
    let word = |at: usize| u32::from_le_bytes([commit[at], commit[at + 1], commit[at + 2], commit[at + 3]]);
    let seq = word(4);
    (commit[..4] == MAGIC && word(12) == check(seq, blob)).then_some(seq)
}

fn check(seq: u32, blob: &[u8]) -> u32 {
    let mut crc = obc_crc::Crc32::new();
    crc.update(&seq.to_le_bytes());
    crc.update(blob);
    crc.finalize()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Erased RRAM.
    const BLANK: [u8; AREA_LEN] = [0xff; AREA_LEN];

    /// Distinct settings for each `n` below 30, all inside the codec's ranges.
    fn saved(n: u8) -> Settings {
        Settings { max_hr: 150 + n, ..Settings::DEFAULT }
    }

    /// Save `s` in full, as a completed write leaves the area.
    fn commit(area: &mut [u8; AREA_LEN], s: &Settings) {
        let (at, record) = save(area, s).expect("the settings differ from the newest record");
        area[at..at + RECORD_LEN].copy_from_slice(&record);
    }

    #[test]
    fn a_save_round_trips_and_an_unchanged_save_writes_nothing() {
        let mut area = BLANK;
        assert_eq!(load(&area), None);
        commit(&mut area, &saved(1));
        assert_eq!(load(&area), Some(saved(1)));
        assert_eq!(save(&area, &saved(1)), None);
    }

    /// A reset leaves some prefix of the record written, and the line it stopped in may hold old,
    /// new or other bytes. Every such state over every slot of a full lap loads the previous save.
    #[test]
    fn a_torn_save_at_any_point_leaves_the_previous_settings() {
        let mut area = BLANK;
        for n in 0..(2 * RECORDS as u8) {
            let (at, record) = save(&area, &saved(n + 1)).expect("each save changes a setting");
            for cut in 0..RECORD_LEN {
                for torn in [None, Some(0x00), Some(0x5a)] {
                    let mut tear = area;
                    tear[at..at + cut].copy_from_slice(&record[..cut]);
                    if let Some(byte) = torn {
                        let line = at + cut / LINE * LINE;
                        tear[at + cut..line + LINE].fill(byte);
                    }
                    let previous = (n > 0).then(|| saved(n));
                    assert_eq!(load(&tear), previous, "save {n} torn at byte {cut} ({torn:?})");
                }
            }
            area[at..at + RECORD_LEN].copy_from_slice(&record);
            assert_eq!(load(&area), Some(saved(n + 1)));
        }
    }

    /// A factory reset saves, then zeros every stale record: a cut after any of them loads the
    /// factory record, and at the end no earlier record stays readable.
    #[test]
    fn a_factory_reset_leaves_only_its_record() {
        let mut area = BLANK;
        for n in 0..RECORDS as u8 {
            commit(&mut area, &saved(n));
        }
        commit(&mut area, &Settings::FACTORY);
        assert_eq!(load(&area), Some(Settings::FACTORY));
        for at in stale_records(&area.clone()) {
            area[at..at + RECORD_LEN].fill(0);
            assert_eq!(load(&area), Some(Settings::FACTORY), "cut after zeroing @ {at}");
        }
        let valid = (0..RECORDS).filter(|&index| sequence(record(&area, index)).is_some()).count();
        assert_eq!(valid, 1);
    }

    #[test]
    fn the_newest_record_wins_across_the_sequence_wrap() {
        let mut area = BLANK;
        commit(&mut area, &saved(1));
        // Re-number the one record just below the wrap, as a device near the end of the counter.
        let seq = u32::MAX - 2;
        area[BLOB_LEN + 4..BLOB_LEN + 8].copy_from_slice(&seq.to_le_bytes());
        let crc = check(seq, &area[..BLOB_LEN]);
        area[BLOB_LEN + 12..RECORD_LEN].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(newest(&area), Some((0, seq)));
        for n in 2..(2 * RECORDS as u8) {
            commit(&mut area, &saved(n));
            assert_eq!(load(&area), Some(saved(n)), "save {n}");
        }
        assert_eq!(newest(&area).map(|(_, seq)| seq), Some(2 * RECORDS as u32 - 5));
    }
}
