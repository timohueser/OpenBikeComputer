//! CRACEN's true random number generator, as the link layer's entropy source.
//!
//! The controller pulls randomness through a synchronous callback on the thread-mode executor, so a
//! fill that never ends stops the ride loop until the watchdog resets the device. embassy-nrf's
//! `Cracen` fill waits for FIFO data with no error path, and a failed health test stops the
//! generator: its state goes to ERROR and the FIFO never fills again. This fill writes the
//! configuration Nordic's driver writes on CRACEN Lite (the nRF54LM20), soft-resets and restarts
//! the generator after a failed test, and gives the whole fill a deadline.

use embassy_nrf::pac::cracencore::vals::State;
use embassy_nrf::{pac, peripherals, Peri};
use embassy_time::{Duration, Instant};

/// The repetition-count and adaptive-proportion cut-offs of Nordic's CRACEN Lite workaround
/// (`sx_trng_configure_cracen_lite_workaround`): the cut-offs for 1 bit of entropy per sample. The
/// registers reset to the cut-offs for 8 bits whenever CRACEN powers down, so every fill writes
/// them again after powering the generator up.
const REPEAT_THRESHOLD: u8 = 21;
const PROPORTION_CUTOFF: u16 = 311;

/// Nordic's `RNG_CLKDIV`; the reset value 0xFFF samples 17 times slower. Nordic's other writes
/// (initial wait 512, switch-off timer 0, FIFO threshold 3) equal the reset values, so before
/// enabling the generator the fill writes exactly what Nordic's driver writes. It does not load
/// Nordic's conditioning key.
const SAMPLING_PERIOD: u16 = 241;

/// 128-bit blocks per conditioning run, Nordic's `RNG_NB_128BIT_BLOCKS`. The field must not be 0.
const NB_128BIT_BLOCKS: u8 = 4;

/// The whole fill, restarts included. Chosen: on the DK a fill of up to 12 bytes, start-up test
/// included, took about 2 ms (measured on 954df3192 plus this divider, debug-uart), so even the
/// callback's largest request of 255 bytes stays far below a second. Past it the noise source
/// counts as dead, and a panic beats spinning until the watchdog.
const FILL_DEADLINE: Duration = Duration::from_secs(1);

pub struct Trng {
    _cracen: Peri<'static, peripherals::CRACEN>,
}

/// Write CONTROL whole. `write` starts from zero, so the block count is set on every write.
fn control(enable: bool, softrst: bool) {
    pac::CRACENCORE.rngcontrol().control().write(|w| {
        w.set_nb128bitblocks(NB_128BIT_BLOCKS);
        w.set_enable(enable);
        w.set_softrst(softrst);
    });
}

impl Trng {
    pub fn new(cracen: Peri<'static, peripherals::CRACEN>) -> Self {
        Self { _cracen: cracen }
    }

    fn fill(&mut self, dest: &mut [u8]) {
        let deadline = Instant::now() + FILL_DEADLINE;
        let rng = pac::CRACENCORE.rngcontrol();
        pac::CRACEN.enable().write(|w| w.set_rng(true));
        rng.repeatthreshold().write(|w| w.set_repeatthreshold(REPEAT_THRESHOLD));
        rng.proptestcutoff().write(|w| w.set_proptestcutoff(PROPORTION_CUTOFF));
        rng.samplingperiod().write(|w| w.set_samplingperiod(SAMPLING_PERIOD));
        control(true, false);
        for chunk in dest.chunks_mut(4) {
            let word = loop {
                if Instant::now() > deadline {
                    defmt::panic!("ble: TRNG gave no data within {=u64} ms", FILL_DEADLINE.as_millis());
                }
                let status = rng.status().read();
                if status.state() == State::Error {
                    // The soft reset also empties the FIFO, so no word from the failed window
                    // is handed out.
                    defmt::warn!("ble: TRNG health test failed (status 0x{=u32:08x}), restarting", status.0);
                    control(false, true);
                    control(true, false);
                } else if rng.fifolevel().read() > 0 {
                    break rng.fifo(0).read();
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
