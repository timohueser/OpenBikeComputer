//! LED0 blink codes, the bootloader's only UI. The README holds the LED table; keep the two in
//! sync. All delays are busy-waits at the 64 MHz boot clock, because the bootloader has no
//! timers. Past the fast path they run through [`Com::delay_ms`], which keeps the panel COM wave
//! alternating.

use cortex_m::asm;
use embassy_nrf::gpio::Output;

use crate::com::Com;

/// Cycles per millisecond at the 64 MHz boot clock.
const CYCLES_PER_MS: u32 = 64_000;

/// Busy-wait without the COM wave. Only for the proof-of-life pulse at entry.
pub fn delay_ms(ms: u32) {
    // Max backoff is 8000 ms → 512 M cycles, comfortably inside u32.
    asm::delay(ms * CYCLES_PER_MS);
}

/// LED0 (P2_09, active-HIGH).
pub struct Led {
    pin: Output<'static>,
}

impl Led {
    pub fn new(pin: Output<'static>) -> Led {
        Led { pin }
    }

    pub fn off(&mut self) {
        self.pin.set_low();
    }

    pub fn toggle(&mut self) {
        self.pin.toggle();
    }

    pub fn pulse_ms(&mut self, ms: u32) {
        self.pin.set_high();
        delay_ms(ms);
        self.pin.set_low();
    }

    /// `n` short blinks: 2 = an update or a rollback given up, 3 = the card is not answering.
    pub fn blink_code(&mut self, n: u32, com: &mut Com) {
        for _ in 0..n {
            self.pin.set_high();
            com.delay_ms(120);
            self.pin.set_low();
            com.delay_ms(180);
        }
    }
}
