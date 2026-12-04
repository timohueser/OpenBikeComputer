//! CRACEN's true random number generator, as the link layer's entropy source.
//!
//! The controller pulls randomness through a synchronous callback on the thread-mode executor, so a
//! fill that never ends stops the ride loop until the watchdog resets the device. embassy-nrf's
//! `Cracen` fill waits for FIFO data with no error path, and a failed health test stops the
//! generator: its state goes to ERROR and the FIFO never fills again. This fill sets the health-test
//! thresholds Nordic's driver writes on CRACEN Lite (the nRF54LM20 resets them to values that fail
//! the test), and it soft-resets and restarts the generator after a failed test, as Nordic's own
//! driver does.

use embassy_nrf::pac::cracencore::vals::State;
use embassy_nrf::{pac, peripherals, Peri};

/// The repetition-count and adaptive-proportion cut-offs of Nordic's CRACEN Lite workaround
/// (`sx_trng_configure_cracen_lite_workaround`). The registers reset whenever CRACEN powers down, so
/// every fill writes them again after powering the generator up.
const REPEAT_THRESHOLD: u8 = 21;
const PROPORTION_CUTOFF: u16 = 311;

/// Restarts within one fill before the generator counts as broken. Chosen: one restart clears a
/// failed test, so eight in a row means a dead noise source, and a panic records that and resets
/// at once instead of spinning until the watchdog.
const MAX_RESTARTS: u32 = 8;

pub struct Trng {
    _cracen: Peri<'static, peripherals::CRACEN>,
}

impl Trng {
    pub fn new(cracen: Peri<'static, peripherals::CRACEN>) -> Self {
        Self { _cracen: cracen }
    }

    fn fill(&mut self, dest: &mut [u8]) {
        let rng = pac::CRACENCORE.rngcontrol();
        pac::CRACEN.enable().write(|w| w.set_rng(true));
        rng.repeatthreshold().write(|w| w.set_repeatthreshold(REPEAT_THRESHOLD));
        rng.proptestcutoff().write(|w| w.set_proptestcutoff(PROPORTION_CUTOFF));
        rng.cooldownperiod().write(|w| w.set_cooldownperiod(0));
        rng.control().write(|w| w.set_enable(true));
        let mut restarts = 0;
        for chunk in dest.chunks_mut(4) {
            let word = loop {
                if rng.fifolevel().read() > 0 {
                    break rng.fifo(0).read();
                }
                let status = rng.status().read();
                if status.state() == State::Error {
                    restarts += 1;
                    defmt::warn!(
                        "ble: TRNG health test failed (status 0x{=u32:08x}), restart {=u32}",
                        status.0,
                        restarts
                    );
                    if restarts > MAX_RESTARTS {
                        defmt::panic!("ble: TRNG fails its health test on every restart");
                    }
                    rng.control().write(|w| w.set_softrst(true));
                    rng.control().write(|w| w.set_enable(true));
                }
            };
            chunk.copy_from_slice(&word.to_ne_bytes()[..chunk.len()]);
        }
        pac::CRACEN.enable().write(|_| {});
    }
}

impl rand_core::RngCore for Trng {
    fn next_u32(&mut self) -> u32 {
        let mut b = [0; 4];
        self.fill(&mut b);
        u32::from_ne_bytes(b)
    }

    fn next_u64(&mut self) -> u64 {
        let mut b = [0; 8];
        self.fill(&mut b);
        u64::from_ne_bytes(b)
    }

    fn fill_bytes(&mut self, dest: &mut [u8]) {
        self.fill(dest);
    }
}

impl rand_core::CryptoRng for Trng {}
