//! The one time base of every wait here: SysTick, free-running on the 64 MHz core clock with no
//! interrupt.
//!
//! Not `asm::delay`: it assumes two cycles per loop pass, and code that runs from RRAM takes
//! about ten times its count. Not the DWT cycle counter: the architecture lets it stand still
//! while non-invasive debug is not authenticated, which a locked device need not grant. SysTick
//! has no debug dependency. Its counter is 24 bits wide, so it wraps every 262 ms.

use cortex_m::peripheral::SYST;

const TICKS_PER_US: u32 = 64;
const MASK: u32 = (1 << 24) - 1;
/// The fewest cycles a pass of a wait loop takes from RRAM: it reads the counter and branches.
const MIN_POLL_TICKS: u32 = 4;

/// Starts the counter from its full reload, clocked by the core.
pub fn start() {
    // SAFETY: SysTick belongs to this module; nothing else here touches it.
    unsafe {
        let syst = &*SYST::PTR;
        syst.rvr.write(MASK);
        syst.cvr.write(0);
        syst.csr.write(0b101); // ENABLE | CLKSOURCE = core, no TICKINT
    }
}

/// Returns SysTick to its reset state before the jump.
pub fn stop() {
    // SAFETY: as in `start`.
    unsafe {
        let syst = &*SYST::PTR;
        syst.csr.write(0);
        syst.rvr.write(0);
        syst.cvr.write(0);
    }
}

pub fn now() -> u32 {
    SYST::get_current()
}

/// Ticks from the reading `from` to the later reading `to`. Exact while less than one wrap
/// passed between them.
pub fn ticks(from: u32, to: u32) -> u32 {
    from.wrapping_sub(to) & MASK
}

/// Counts down a span on the time base. A wait ends later than asked, never sooner: by whole
/// wraps when two polls are more than one wrap apart. Each poll counts at least
/// [`MIN_POLL_TICKS`], so a wait also ends when the counter does not run.
pub struct Deadline {
    last: u32,
    left: u32,
}

impl Deadline {
    /// Spans saturate at 67 s.
    pub fn after_us(us: u32) -> Deadline {
        Deadline { last: now(), left: us.saturating_mul(TICKS_PER_US) }
    }

    pub fn after_ms(ms: u32) -> Deadline {
        Deadline::after_us(ms.saturating_mul(1_000))
    }

    pub fn expired(&mut self) -> bool {
        let now = now();
        let passed = ticks(self.last, now).max(MIN_POLL_TICKS);
        self.last = now;
        self.left = self.left.saturating_sub(passed);
        self.left == 0
    }
}

pub fn delay_ms(ms: u32) {
    let mut end = Deadline::after_ms(ms);
    while !end.expired() {}
}
