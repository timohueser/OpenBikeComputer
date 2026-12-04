//! The failed-boot word (`obcu-update.md` §4): 16 bytes of no-init RAM that count the boots since
//! the firmware last proved itself. The bootloader adds one at every entry.
//!
//! ```text
//!   0  magic     "OBCC"
//!   4  attempts  u32
//!   8  reserved  0
//!  12  CRC-32 over bytes 0..12
//! ```

use crate::crc32::crc32;
use crate::ladder::LAST_PARK;

pub const WORD_LEN: usize = 16;

/// The count after the bootloader installs an image: the trial's first boot.
pub const AFTER_INSTALL: u32 = 1;
/// The count after a rollback or a restore, so the older firmware opens in safe mode.
pub const AFTER_RESTORE: u32 = 4;
/// The count the app writes when the firmware proved itself, on a requested restart and at
/// power-off.
pub const CLEAR: u32 = 0;

const MAGIC: [u8; 4] = *b"OBCC";

pub fn encode(attempts: u32) -> [u8; WORD_LEN] {
    let mut w = [0u8; WORD_LEN];
    w[0..4].copy_from_slice(&MAGIC);
    w[4..8].copy_from_slice(&attempts.to_le_bytes());
    let crc = crc32(&w[..12]);
    w[12..16].copy_from_slice(&crc.to_le_bytes());
    w
}

/// The stored count, or `None` when the word fails its magic or CRC.
pub fn decode(word: &[u8; WORD_LEN]) -> Option<u32> {
    let crc = u32::from_le_bytes([word[12], word[13], word[14], word[15]]);
    if word[0..4] != MAGIC || crc != crc32(&word[..12]) {
        return None;
    }
    Some(u32::from_le_bytes([word[4], word[5], word[6], word[7]]))
}

/// The bootloader's count for this entry: the stored count plus one. A failed check, a power-on,
/// or a result outside `1..=LAST_PARK` gives 1.
pub fn at_entry(word: &[u8; WORD_LEN], power_on: bool) -> u32 {
    match decode(word) {
        Some(n) if !power_on && n < LAST_PARK => n + 1,
        _ => 1,
    }
}
