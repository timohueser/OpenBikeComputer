//! Which chips on the shared sensor bus answer. A chip turns absent after [`FAIL_LIMIT`] failed
//! transfers in a row, or a failed probe; only a successful probe makes it present again, so a
//! chip that answers its address but fails its identity check cannot flap.

/// Failed transfers in a row before a present chip counts as absent.
pub const FAIL_LIMIT: u8 = 3;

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
}

impl Default for Health {
    fn default() -> Self {
        Self::new()
    }
}

impl Health {
    /// Every chip starts absent until its probe answers.
    pub const fn new() -> Self {
        Health { fails: [FAIL_LIMIT; 3] }
    }

    pub fn present(&self, chip: Chip) -> bool {
        self.fails[chip as usize] < FAIL_LIMIT
    }

    /// One transfer's outcome. It counts only while the chip is present.
    pub fn note(&mut self, chip: Chip, ok: bool) {
        let fails = &mut self.fails[chip as usize];
        if *fails < FAIL_LIMIT {
            *fails = if ok { 0 } else { *fails + 1 };
        }
    }

    /// A probe's verdict, which alone brings an absent chip back.
    pub fn probed(&mut self, chip: Chip, found: bool) {
        self.fails[chip as usize] = if found { 0 } else { FAIL_LIMIT };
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
        h.probed(Chip::Gps, true);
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

        h.probed(Chip::Altimeter, true);
        h.probed(Chip::Altimeter, false);
        assert!(!h.present(Chip::Altimeter), "a failed probe is absent at once");
    }
}
