//! The failed-boot word: its codec and the count the bootloader takes at entry.

use obc_dfu::count::{at_entry, before_jump, decode, encode, Report, WORD_LEN};
use obc_dfu::{crc32, Outcome, Rung, LAST_PARK};

const REPORTS: [Report; 3] = [Report::Plain, Report::Reverted, Report::RevertFailed];

#[test]
fn the_word_round_trips() {
    for n in [0, 1, 3, 4, 155, 156, u32::MAX] {
        for report in REPORTS {
            assert_eq!(decode(&encode(n, report)), Some((n, report)));
        }
    }
}

/// The report's bytes, and a value this build does not know: the count still counts, and the
/// report reads as nothing to say.
#[test]
fn the_report_is_bytes_8_to_12_and_an_unknown_one_is_plain() {
    assert_eq!(encode(4, Report::Reverted)[8..12], [1, 0, 0, 0]);
    assert_eq!(encode(5, Report::RevertFailed)[8..12], [2, 0, 0, 0]);
    for value in [3u32, 0xFF, u32::MAX] {
        let mut word = encode(3, Report::Plain);
        word[8..12].copy_from_slice(&value.to_le_bytes());
        let crc = crc32(&word[..12]);
        word[12..16].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(decode(&word), Some((3, Report::Plain)), "report {value}");
        assert_eq!(at_entry(&word, false), 4, "report {value}");
    }
}

#[test]
fn a_jump_reports_a_revert_and_a_revert_that_failed() {
    let may_jump = true;
    let (rollback, restore) = (Rung::Rollback { may_jump }, Rung::Restore { may_jump });
    let install = Rung::Install { may_jump };
    assert_eq!(before_jump(1, install, Outcome::Installed), (1, Report::Plain));
    assert_eq!(
        before_jump(3, install, Outcome::Installed),
        (1, Report::Plain),
        "a resumed install starts its trial at one"
    );
    assert_eq!(before_jump(2, install, Outcome::GaveUp), (2, Report::Plain));
    for rung in [rollback, restore] {
        assert_eq!(before_jump(5, rung, Outcome::Restored), (4, Report::Reverted));
        for outcome in [Outcome::Jump, Outcome::GaveUp] {
            assert_eq!(before_jump(5, rung, outcome), (5, Report::RevertFailed), "{rung:?} {outcome:?}");
        }
    }
    assert_eq!(before_jump(3, Rung::Jump, Outcome::Jump), (3, Report::Plain));
    assert_eq!(before_jump(4, Rung::GiveUp, Outcome::GaveUp), (4, Report::Plain));
}

/// Every stored count, and the values a bug could write: one more, up to the band's end.
#[test]
fn entry_adds_one_within_the_band_and_restarts_at_one() {
    for n in (0..=LAST_PARK + 2).chain([200, u32::MAX - 1, u32::MAX]) {
        let expected = if n < LAST_PARK { n + 1 } else { 1 };
        for report in REPORTS {
            assert_eq!(at_entry(&encode(n, report), false), expected, "stored {n}, {report:?}");
            assert_eq!(at_entry(&encode(n, report), true), 1, "stored {n}, {report:?}, power-on");
        }
    }
}

/// RAM after a power-on holds anything: any bit off its CRC frame reads as a first boot.
#[test]
fn a_failed_check_counts_one() {
    let word = encode(3, Report::Reverted);
    for byte in 0..WORD_LEN {
        for bit in 0..8 {
            let mut bad = word;
            bad[byte] ^= 1 << bit;
            assert_eq!(decode(&bad), None, "bit {bit} of byte {byte}");
            assert_eq!(at_entry(&bad, false), 1, "bit {bit} of byte {byte}");
        }
    }
    assert_eq!(at_entry(&[0; WORD_LEN], false), 1);
    assert_eq!(at_entry(&[0xFF; WORD_LEN], false), 1);
}
