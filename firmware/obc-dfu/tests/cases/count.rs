//! The failed-boot word: its codec and the count the bootloader takes at entry.

use obc_dfu::count::{at_entry, decode, encode, WORD_LEN};
use obc_dfu::LAST_PARK;

#[test]
fn the_word_round_trips() {
    for n in [0, 1, 3, 4, 155, 156, u32::MAX] {
        assert_eq!(decode(&encode(n)), Some(n));
    }
}

/// Every stored count, and the values a bug could write: one more, up to the band's end.
#[test]
fn entry_adds_one_within_the_band_and_restarts_at_one() {
    for n in (0..=LAST_PARK + 2).chain([200, u32::MAX - 1, u32::MAX]) {
        let expected = if n < LAST_PARK { n + 1 } else { 1 };
        assert_eq!(at_entry(&encode(n), false), expected, "stored {n}");
        assert_eq!(at_entry(&encode(n), true), 1, "stored {n}, power-on");
    }
}

/// RAM after a power-on holds anything: any bit off its CRC frame reads as a first boot.
#[test]
fn a_failed_check_counts_one() {
    let word = encode(3);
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
