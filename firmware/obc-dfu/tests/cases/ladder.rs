//! The ladder over every count: the band 1–155, the counts on either side of it, and the largest.

use obc_dfu::{
    ladder, may_fall_back, previous, safe_mode, AttemptLines, BootState, LastOutcome, OutcomeKind, Rung, SafeCause,
    ATTEMPT_LINES, LAST_PARK,
};

use crate::boot_state::{header, page_with_lines, staged};

const PARK: Rung = Rung::Park { rewind: false };

fn counts() -> impl Iterator<Item = u32> {
    (0..=LAST_PARK + 1).chain([u32::MAX])
}

/// The entry a count stands for: outside the band, the first.
fn entry(n: u32) -> u32 {
    if (1..=LAST_PARK).contains(&n) {
        n
    } else {
        1
    }
}

fn rung(state: &BootState, set: usize, n: u32, vectors_ok: bool) -> Rung {
    ladder(state, n, AttemptLines::read(state, &page_with_lines(state, set)), vectors_ok)
}

fn idle(previous: bool) -> BootState {
    BootState::Idle {
        installed: Some(header("v2", 10)),
        previous: previous.then(|| staged("v1", 2)),
        last_outcome: None,
    }
}

fn trial(snapshot: bool) -> BootState {
    BootState::Trial { generation: 3, installed: header("v2", 10), rollback: snapshot.then(|| staged("v1", 2)) }
}

fn armed(snapshot: bool) -> BootState {
    BootState::Armed { generation: 3, update: staged("v2", 1), rollback: snapshot.then(|| staged("v1", 2)) }
}

const RESTORE: Rung = Rung::Restore { may_jump: true };
const ROLLBACK: Rung = Rung::Rollback { may_jump: true };
const INSTALL: Rung = Rung::Install { may_jump: true };

#[test]
fn idle_jumps_restores_at_five_and_parks() {
    for n in counts() {
        let (with, without) = match entry(n) {
            1..=4 => (Rung::Jump, Rung::Jump),
            5 => (RESTORE, Rung::Jump),
            _ => (PARK, PARK),
        };
        assert_eq!(rung(&idle(true), 0, n, true), with, "count {n}, a snapshot");
        assert_eq!(rung(&idle(false), 0, n, true), without, "count {n}, no snapshot");
    }
}

/// Three failed boots roll a trial back; one without a snapshot is accepted at four. An entry
/// after the rung means the rollback died, so the trial is given up.
#[test]
fn an_untouched_trial_boots_three_times_then_rolls_back() {
    for n in counts() {
        let (with, without) = match entry(n) {
            1..=3 => (Rung::Jump, Rung::Jump),
            4 => (ROLLBACK, Rung::GiveUp),
            5 => (Rung::GiveUp, Rung::GiveUp),
            _ => (PARK, PARK),
        };
        assert_eq!(rung(&trial(true), 0, n, true), with, "count {n}, a snapshot");
        assert_eq!(rung(&trial(false), 0, n, true), without, "count {n}, no snapshot");
    }
}

/// An arm is installed at the first entry only: a later one means the install died before it
/// wrote the slot.
#[test]
fn an_untouched_arm_installs_at_one_and_gives_up_after() {
    for snapshot in [true, false] {
        for n in counts() {
            let expected = match entry(n) {
                1 => INSTALL,
                2..=5 => Rung::GiveUp,
                _ => PARK,
            };
            assert_eq!(rung(&armed(snapshot), 0, n, true), expected, "count {n}");
        }
    }
}

/// A touched slot is finished whatever the count below the band and never ends in a jump, and
/// the band's last entry rewinds its lines.
#[test]
fn a_touched_record_is_finished_until_the_band() {
    let install = Rung::Install { may_jump: false };
    let rollback = Rung::Rollback { may_jump: false };
    for set in 1..ATTEMPT_LINES {
        for (state, finish) in [(armed(true), install), (armed(false), install), (trial(true), rollback)] {
            for n in counts() {
                let expected = match entry(n) {
                    1..=5 => finish,
                    LAST_PARK => Rung::Park { rewind: true },
                    _ => PARK,
                };
                assert_eq!(rung(&state, set, n, true), expected, "count {n}, {set} lines, {state:?}");
                assert_eq!(rung(&state, set, n, false), expected, "a slot being written has no vector table to judge");
            }
        }
    }
}

/// Only a corrupt page holds a touched `Trial` without a snapshot. With nothing to flash back it
/// follows the untouched rows, but a failed flash can still not jump.
#[test]
fn a_touched_trial_without_a_snapshot_follows_the_count() {
    for set in 1..ATTEMPT_LINES {
        for n in counts() {
            let expected = match entry(n) {
                1..=3 => Rung::Jump,
                4 | 5 => Rung::GiveUp,
                LAST_PARK => Rung::Park { rewind: true },
                _ => PARK,
            };
            assert_eq!(rung(&trial(false), set, n, true), expected, "count {n}, {set} lines");
            let bad = if entry(n) == LAST_PARK { expected } else { PARK };
            assert_eq!(rung(&trial(false), set, n, false), bad, "count {n}, {set} lines, a bad vector table");
        }
    }
}

#[test]
fn eight_set_lines_park_at_every_count() {
    for state in [armed(true), trial(true), trial(false)] {
        for n in counts() {
            let expected = if entry(n) == LAST_PARK { Rung::Park { rewind: true } } else { PARK };
            assert_eq!(rung(&state, ATTEMPT_LINES, n, true), expected, "count {n}");
        }
    }
}

/// A jump needs a plausible vector table: without one the page's snapshot is flashed back, and
/// with no snapshot the bootloader parks. A flash chosen with a bad vector table never ends in a
/// jump.
#[test]
fn a_bad_vector_table_restores_or_parks() {
    for n in counts() {
        let band = entry(n) >= 6;
        let or_park = |r| if band { PARK } else { r };
        assert_eq!(rung(&idle(true), 0, n, false), or_park(Rung::Restore { may_jump: false }), "count {n}");
        assert_eq!(rung(&idle(false), 0, n, false), PARK, "count {n}");
        assert_eq!(rung(&trial(true), 0, n, false), or_park(Rung::Rollback { may_jump: false }), "count {n}");
        assert_eq!(rung(&trial(false), 0, n, false), PARK, "count {n}");
        let arm = if entry(n) == 1 { Rung::Install { may_jump: false } } else { PARK };
        assert_eq!(rung(&armed(true), 0, n, false), arm, "count {n}: an install replaces the image");
    }
}

/// A failed flash may jump only when the entry allowed it and no attempt line has been set since:
/// a failure after a line write parks, whatever `may_jump` said at entry.
#[test]
fn a_failure_falls_back_only_before_any_line_write() {
    let state = armed(true);
    let lines = |set| AttemptLines::read(&state, &page_with_lines(&state, set));
    for rung in [INSTALL, ROLLBACK, RESTORE, Rung::GiveUp] {
        assert!(may_fall_back(rung, lines(0)), "{rung:?}, untouched");
        assert!(!may_fall_back(rung, lines(1)), "{rung:?}, a line set");
    }
    for rung in
        [Rung::Install { may_jump: false }, Rung::Rollback { may_jump: false }, Rung::Restore { may_jump: false }, PARK]
    {
        assert!(!may_fall_back(rung, lines(0)), "{rung:?}");
    }
}

/// Safe mode opens from 4 on, or below it when Back was held. A 4 right after a rollback is the
/// rollback's own count; any later count is a crash loop.
#[test]
fn safe_mode_opens_at_four_or_by_back() {
    let reverted = BootState::Idle {
        installed: Some(header("v1", 2)),
        previous: None,
        last_outcome: Some(LastOutcome { kind: OutcomeKind::RolledBack, generation: 0 }),
    };
    for state in [idle(true), trial(true), reverted.clone()] {
        for n in 0..=LAST_PARK {
            let crash = match n {
                0..=3 => None,
                4 if state == reverted => Some(SafeCause::Reverted),
                _ => Some(SafeCause::Crashed),
            };
            assert_eq!(safe_mode(&state, n, false), crash, "count {n}, {state:?}");
            assert_eq!(safe_mode(&state, n, true), crash.or(Some(SafeCause::BackHeld)), "count {n}, Back held");
        }
    }
}

/// Previous writes the count after which the next entry flashes the older image back.
#[test]
fn previous_leads_the_next_entry_to_the_older_image() {
    for (state, flash) in [(idle(true), RESTORE), (trial(true), ROLLBACK)] {
        let (count, older) = previous(&state).expect("the page names an older image");
        assert_eq!(older, &staged("v1", 2));
        assert_eq!(rung(&state, 0, count + 1, true), flash, "{state:?}");
    }
    for state in [idle(false), trial(false), armed(true)] {
        assert_eq!(previous(&state), None, "{state:?}");
    }
}
