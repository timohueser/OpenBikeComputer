//! The ladder (`obcu-update.md` §4): what the bootloader does on an entry, from the boot-state
//! page, its attempt lines, the failed-boot count and whether the slot's vector table looks
//! bootable; and the app's side of it, safe mode.

use crate::state::{AttemptLines, BootState, LastOutcome, OutcomeKind, StagedRef};

/// The count at which an unconfirmed trial rolls back.
const ROLLBACK_AT: u32 = 4;
/// The count at which an `Idle` page restores its `previous` snapshot.
const RESTORE_AT: u32 = 5;
/// The first count of the park band.
const PARK_FROM: u32 = 6;
/// The last count of the park band; the entry after it counts 1.
pub const LAST_PARK: u32 = 155;

/// What an entry does. In a flashing rung, `may_jump` is decided at entry: true only for an
/// untouched record with a good vector table. A failure may end in a jump only while it is true
/// and no attempt line has been set since ([`may_fall_back`]); a failure after a line write
/// always parks.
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

/// Why the app opens safe mode instead of its normal start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafeCause {
    /// Three boots failed within ten minutes of a start.
    Crashed,
    /// The bootloader just rolled an update back or restored the older firmware.
    Reverted,
    /// The rider held Back as the app started.
    BackHeld,
}

/// Whether the app opens safe mode, from the count at entry, the page, and Back held at start.
/// A count of 4 after a rollback or a restore is that rollback's own (`count::AFTER_RESTORE`).
pub fn safe_mode(state: &BootState, attempts: u32, back_held: bool) -> Option<SafeCause> {
    if attempts < ROLLBACK_AT {
        return back_held.then_some(SafeCause::BackHeld);
    }
    let rolled_back =
        matches!(state, BootState::Idle { last_outcome: Some(LastOutcome { kind: OutcomeKind::RolledBack, .. }), .. });
    Some(if rolled_back && attempts == crate::count::AFTER_RESTORE { SafeCause::Reverted } else { SafeCause::Crashed })
}

/// The older image safe mode offers as Previous, and the count Previous writes so the next entry
/// flashes it back: a restore from `Idle`, a rollback from `Trial`.
pub fn previous(state: &BootState) -> Option<(u32, &StagedRef)> {
    match state {
        BootState::Idle { previous: Some(older), .. } => Some((RESTORE_AT - 1, older)),
        BootState::Trial { rollback: Some(older), .. } => Some((ROLLBACK_AT - 1, older)),
        _ => None,
    }
}

/// Whether a failure of `rung` may still end in a jump (after the give-up rule, or with the page
/// unchanged for a restore) rather than a park. `lines` are the record's attempt lines now, not
/// at entry: once a line is set the slot may be half written, whatever `may_jump` said.
pub fn may_fall_back(rung: Rung, lines: AttemptLines) -> bool {
    let may_jump = match rung {
        Rung::Install { may_jump } | Rung::Rollback { may_jump } | Rung::Restore { may_jump } => may_jump,
        Rung::Jump | Rung::GiveUp => true,
        Rung::Park { .. } => false,
    };
    may_jump && !lines.touched()
}
