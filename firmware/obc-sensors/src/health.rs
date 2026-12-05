//! Which chips on the shared sensor bus answer. A chip turns absent after [`FAIL_LIMIT`] failed
//! transfers in a row, or a failed probe; only a successful probe makes it present again, so a
//! chip that answers its address but fails its identity check cannot flap.
//!
//! The task uses a chip's readings as soon as it is present. The presence report, which raises and
//! clears the rider's warning, calls a chip that was lost and came back answering only once it has
//! stayed present for [`SETTLE_MS`], or while the device is parked (see [`Health::settle`]).

/// Failed transfers in a row before a present chip counts as absent.
pub const FAIL_LIMIT: u8 = 3;

/// How long a chip that came back must stay present before its warning clears. Chosen long enough
/// that a connector flapping every few seconds shows one warning card, not a stream of them, and
/// short enough that a rider who reseats a plug sees the warning clear.
pub const SETTLE_MS: u64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chip {
    Gps,
    Altimeter,
    Compass,
}

impl Chip {
    pub const ALL: [Chip; 3] = [Chip::Gps, Chip::Altimeter, Chip::Compass];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Health {
    fails: [u8; 3],
    /// When a chip that had been present before answered its probe again.
    back_at_ms: [Option<u64>; 3],
    seen: [bool; 3],
}

impl Default for Health {
    fn default() -> Self {
        Self::new()
    }
}

impl Health {
    /// Every chip starts absent until its probe answers.
    pub const fn new() -> Self {
        Health { fails: [FAIL_LIMIT; 3], back_at_ms: [None; 3], seen: [false; 3] }
    }

    pub fn present(&self, chip: Chip) -> bool {
        self.fails[chip as usize] < FAIL_LIMIT
    }

    /// Whether the presence report calls the chip answering at `now_ms`: present, and settled if
    /// it came back after a loss. A chip's first presence counts at once.
    pub fn reported(&self, chip: Chip, now_ms: u64) -> bool {
        let settled = self.back_at_ms[chip as usize].is_none_or(|at| now_ms.saturating_sub(at) >= SETTLE_MS);
        self.present(chip) && settled
    }

    /// One transfer's outcome. It counts only while the chip is present.
    pub fn note(&mut self, chip: Chip, ok: bool) {
        let fails = &mut self.fails[chip as usize];
        if *fails < FAIL_LIMIT {
            *fails = if ok { 0 } else { *fails + 1 };
        }
    }

    /// A probe's verdict, which alone brings an absent chip back. A chip that answers the probe
    /// but could not be configured or started is not found.
    pub fn probed(&mut self, chip: Chip, found: bool, now_ms: u64) {
        let c = chip as usize;
        if found && !self.present(chip) && self.seen[c] {
            self.back_at_ms[c] = Some(now_ms);
        }
        self.seen[c] |= found;
        self.fails[c] = if found { 0 } else { FAIL_LIMIT };
    }

    /// For a parked device, where no fix cycle runs: a chip that is present counts as settled at
    /// once, and an absent one counts at once when it next answers, so the next ride starts clean.
    pub fn settle(&mut self) {
        self.back_at_ms = [None; 3];
        for chip in Chip::ALL {
            self.seen[chip as usize] &= self.present(chip);
        }
    }

    /// A bus that cannot be freed is a failed transfer for every chip on it.
    pub fn bus_fault(&mut self) {
        for chip in Chip::ALL {
            self.note(chip, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chip_is_absent_until_probed_and_after_a_failure_streak() {
        let mut h = Health::new();
        assert!(!h.present(Chip::Gps), "absent before its probe");
        h.note(Chip::Gps, true);
        assert!(!h.present(Chip::Gps), "a transfer alone does not bring a chip back");
        h.probed(Chip::Gps, true, 0);
        assert!(h.present(Chip::Gps));

        for _ in 0..FAIL_LIMIT - 1 {
            h.note(Chip::Gps, false);
        }
        h.note(Chip::Gps, true);
        assert!(h.present(Chip::Gps), "a success ends the streak");

        for _ in 0..FAIL_LIMIT {
            h.bus_fault();
        }
        assert!(!h.present(Chip::Gps), "a streak of bus faults takes the chip away");

        h.probed(Chip::Altimeter, true, 0);
        h.probed(Chip::Altimeter, false, 0);
        assert!(!h.present(Chip::Altimeter), "a failed probe is absent at once");
    }

    /// A flapping chip is used whenever it answers, but the report calls it answering only after
    /// it has stayed for a settle time, so its warning stays up instead of reopening.
    #[test]
    fn a_chip_that_came_back_is_reported_only_once_it_settled() {
        let mut h = Health::new();
        h.probed(Chip::Compass, true, 0);
        assert!(h.reported(Chip::Compass, 0), "the first presence counts at once");

        h.probed(Chip::Compass, false, 1_000);
        assert!(!h.reported(Chip::Compass, 1_000));
        h.probed(Chip::Compass, true, 4_000);
        assert!(h.present(Chip::Compass), "its readings are used at once");
        assert!(!h.reported(Chip::Compass, 4_000), "its warning stays");

        h.probed(Chip::Compass, false, 8_000);
        h.probed(Chip::Compass, true, 12_000);
        assert!(!h.reported(Chip::Compass, 12_000 + SETTLE_MS - 1), "a new drop restarts the wait");
        assert!(h.reported(Chip::Compass, 12_000 + SETTLE_MS), "a settled chip clears its warning");

        h.probed(Chip::Gps, false, 0);
        h.probed(Chip::Gps, true, 5_000);
        assert!(h.reported(Chip::Gps, 5_000), "a chip absent from boot counts when it first answers");

        h.probed(Chip::Compass, false, 20_000);
        h.probed(Chip::Compass, true, 21_000);
        h.probed(Chip::Altimeter, true, 0);
        h.probed(Chip::Altimeter, false, 21_000);
        h.settle();
        assert!(h.reported(Chip::Compass, 21_000), "parking settles a chip that answers");
        assert!(!h.reported(Chip::Altimeter, 21_000), "and leaves an absent one absent");
        h.probed(Chip::Altimeter, true, 30_000);
        assert!(h.reported(Chip::Altimeter, 30_000), "which counts at once when it answers on the next ride");
        h.probed(Chip::Altimeter, false, 31_000);
        h.probed(Chip::Altimeter, true, 32_000);
        assert!(!h.reported(Chip::Altimeter, 32_000), "its next loss during a ride settles as before");
        assert!(h.reported(Chip::Altimeter, 32_000 + SETTLE_MS));
    }
}
