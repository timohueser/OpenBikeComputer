//! The ladder (`obcu-update.md` §4): what the bootloader does on an entry, from the boot-state
//! page, its attempt lines, the failed-boot count and whether the slot's vector table looks
//! bootable.

use crate::state::{AttemptLines, BootState};

/// The count at which an unconfirmed trial rolls back.
const ROLLBACK_AT: u32 = 4;
/// The count at which an `Idle` page restores its `previous` snapshot.
const RESTORE_AT: u32 = 5;
/// The first count of the park band.
const PARK_FROM: u32 = 6;
/// The last count of the park band; the entry after it counts 1.
pub const LAST_PARK: u32 = 155;

/// What an entry does. In a flashing rung, `may_jump` says how a failure before the flash ends:
/// with a jump (after the give-up rule for an untouched record, or with the page unchanged for a
/// restore) when true; with a park when the slot is touched or its vector table is bad.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rung {
    /// Jump into the image in the slot.
    Jump,
    /// Flash the `Armed` record's update, or finish flashing it.
    Install { may_jump: bool },
    /// Flash the `Trial` record's snapshot back, or finish flashing it.
    Rollback { may_jump: bool },
    /// Flash the `Idle` record's `previous` back.
    Restore { may_jump: bool },
    /// Write [`BootState::give_up`] and jump.
    GiveUp,
    /// Wait for the watchdog without feeding it. With `rewind`, first rewind the attempt lines
    /// ([`AttemptLines::rewind`]).
    Park { rewind: bool },
}

/// The rung for this entry. A count outside `1..=LAST_PARK` is 1.
pub fn ladder(state: &BootState, attempts: u32, lines: AttemptLines, vectors_ok: bool) -> Rung {
    let attempts = if (1..=LAST_PARK).contains(&attempts) { attempts } else { 1 };
    if attempts >= PARK_FROM {
        return Rung::Park { rewind: attempts == LAST_PARK && lines.touched() };
    }
    if lines.exhausted() {
        return Rung::Park { rewind: false };
    }
    let may_jump = vectors_ok && !lines.touched();
    // An entry past a record's rung means an earlier entry died in it; a touched slot is finished.
    let rung = match state {
        BootState::Armed { .. } if attempts == 1 || lines.touched() => Rung::Install { may_jump },
        BootState::Armed { .. } => Rung::GiveUp,
        BootState::Trial { rollback: Some(_), .. } if lines.touched() => Rung::Rollback { may_jump },
        BootState::Trial { .. } if attempts < ROLLBACK_AT => Rung::Jump,
        BootState::Trial { rollback: Some(_), .. } if attempts == ROLLBACK_AT => Rung::Rollback { may_jump },
        BootState::Trial { .. } => Rung::GiveUp,
        BootState::Idle { previous: Some(_), .. } if attempts == RESTORE_AT => Rung::Restore { may_jump },
        BootState::Idle { .. } => Rung::Jump,
    };
    match rung {
        Rung::Jump | Rung::GiveUp if !vectors_ok => match state {
            BootState::Idle { previous: Some(_), .. } => Rung::Restore { may_jump },
            BootState::Trial { rollback: Some(_), .. } => Rung::Rollback { may_jump },
            _ => Rung::Park { rewind: false },
        },
        rung => rung,
    }
}
