//! The failed-boot word (`obcu-update.md` §4): 16 bytes of no-init RAM that count the boots since
//! the firmware last proved itself. The bootloader adds one at every entry.
//!
//! ```text
//!   0  magic     "OBCC"
//!   4  attempts  u32
//!   8  report    u32, what the entry that wrote the word did (`Report`)
//!  12  CRC-32 over bytes 0..12
//! ```

use crate::crc32::crc32;
use crate::engine::Outcome;
use crate::ladder::{Rung, LAST_PARK};

pub const WORD_LEN: usize = 16;

/// The count after the bootloader installs an image: the trial's first boot.
pub const AFTER_INSTALL: u32 = 1;
/// The count after a rollback or a restore, so the older firmware opens in safe mode.
pub const AFTER_RESTORE: u32 = 4;
/// The count the app writes when the firmware proved itself, on a requested restart and at
/// power-off.
pub const CLEAR: u32 = 0;

const MAGIC: [u8; 4] = *b"OBCC";

/// What the bootloader's entry did, for the app to say. Every write but the bootloader's last one
/// before a jump is [`Report::Plain`], so a report lives for one boot. A value this build does not
/// know reads as `Plain`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Report {
    Plain = 0,
    /// A rollback or a restore put the older firmware back in the slot.
    Reverted = 1,
    /// The entry wanted the older firmware back and boots the slot as it is: the card failed, the
    /// older image failed its check, or the give-up rule took over.
    RevertFailed = 2,
}

pub fn encode(attempts: u32, report: Report) -> [u8; WORD_LEN] {
    let mut w = [0u8; WORD_LEN];
    w[0..4].copy_from_slice(&MAGIC);
    w[4..8].copy_from_slice(&attempts.to_le_bytes());
    w[8..12].copy_from_slice(&(report as u32).to_le_bytes());
    let crc = crc32(&w[..12]);
    w[12..16].copy_from_slice(&crc.to_le_bytes());
    w
}

/// The stored count and report, or `None` when the word fails its magic or CRC.
pub fn decode(word: &[u8; WORD_LEN]) -> Option<(u32, Report)> {
    let field = |at: usize| u32::from_le_bytes([word[at], word[at + 1], word[at + 2], word[at + 3]]);
    if word[0..4] != MAGIC || field(12) != crc32(&word[..12]) {
        return None;
    }
    let report = match field(8) {
        1 => Report::Reverted,
        2 => Report::RevertFailed,
        _ => Report::Plain,
    };
    Some((field(4), report))
}

/// The bootloader's count for this entry: the stored count plus one. A failed check, a power-on,
/// or a result outside `1..=LAST_PARK` gives 1.
pub fn at_entry(word: &[u8; WORD_LEN], power_on: bool) -> u32 {
    match decode(word) {
        Some((n, _)) if !power_on && n < LAST_PARK => n + 1,
        _ => 1,
    }
}

/// The count and report the bootloader leaves for the app when `rung` ended in `outcome` and the
/// entry jumps.
pub fn before_jump(attempts: u32, rung: Rung, outcome: Outcome) -> (u32, Report) {
    match outcome {
        Outcome::Installed => (AFTER_INSTALL, Report::Plain),
        Outcome::Restored => (AFTER_RESTORE, Report::Reverted),
        _ if matches!(rung, Rung::Rollback { .. } | Rung::Restore { .. }) => (attempts, Report::RevertFailed),
        _ => (attempts, Report::Plain),
    }
}
