//! The ladder over every count: the band 1–155, the counts on either side of it, and the largest.

use obc_dfu::{ladder, AttemptLines, BootState, Rung, ATTEMPT_LINES, LAST_PARK};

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

#[test]
fn idle_jumps_restores_at_five_and_parks() {
    for n in counts() {
        let (with, without) = match entry(n) {
            1..=4 => (Rung::Jump, Rung::Jump),
            5 => (Rung::Restore, Rung::Jump),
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
            4 => (Rung::Rollback, Rung::GiveUp),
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
                1 => Rung::Install,
                2..=5 => Rung::GiveUp,
                _ => PARK,
            };
            assert_eq!(rung(&armed(snapshot), 0, n, true), expected, "count {n}");
        }
    }
}

/// A touched slot is finished whatever the count below the band, and the band's last entry
/// rewinds its lines.
#[test]
fn a_touched_record_is_finished_until_the_band() {
    for set in 1..ATTEMPT_LINES {
        for (state, finish) in
            [(armed(true), Rung::Install), (armed(false), Rung::Install), (trial(true), Rung::Rollback)]
        {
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

#[test]
fn eight_set_lines_park_at_every_count() {
    for state in [armed(true), trial(true)] {
        for n in counts() {
            let expected = if entry(n) == LAST_PARK { Rung::Park { rewind: true } } else { PARK };
            assert_eq!(rung(&state, ATTEMPT_LINES, n, true), expected, "count {n}");
        }
    }
}

/// A jump needs a plausible vector table: without one the page's snapshot is flashed back, and
/// with no snapshot the bootloader parks.
#[test]
fn a_bad_vector_table_restores_or_parks() {
    for n in counts() {
        let band = entry(n) >= 6;
        let or_park = |r| if band { PARK } else { r };
        assert_eq!(rung(&idle(true), 0, n, false), or_park(Rung::Restore), "count {n}");
        assert_eq!(rung(&idle(false), 0, n, false), PARK, "count {n}");
        assert_eq!(rung(&trial(true), 0, n, false), or_park(Rung::Rollback), "count {n}");
        assert_eq!(rung(&trial(false), 0, n, false), PARK, "count {n}");
        let arm = if entry(n) == 1 { Rung::Install } else { PARK };
        assert_eq!(rung(&armed(true), 0, n, false), arm, "count {n}: an install replaces the image");
    }
}
