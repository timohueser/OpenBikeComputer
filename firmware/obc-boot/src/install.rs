//! [`obc_dfu::engine::InstallIo`] wired to real sEMMC block reads and RRAMC line writes.
//! Ordering, retries, and failure policy all live in `obc-dfu`; this file is one-line adapters
//! plus the LED heartbeat, the `rtt` throughput meter and the `lab-*` fault hooks, which no
//! default build compiles.

use embassy_nrf::rramc::{Rramc, Unbuffered};
use embassy_nrf::wdt::WatchdogHandle;
use embedded_storage::nor_flash::{NorFlash, ReadNorFlash};
use obc_dfu::engine::{InstallIo, IoError, Phase};
use obc_dfu::BootState;

use crate::com::Com;
use crate::led::Led;
use crate::semmc::BootSemmc;

/// Toggle the LED every this many progress chunks (~4 KB each) while verifying.
const VERIFY_TOGGLE_CHUNKS: u32 = 64;
const FLASH_TOGGLE_CHUNKS: u32 = 8;

/// The real IO the install engine drives.
pub struct BootIo<'a> {
    /// The raw-block card. `None` when the rung reads no card or the card is lost; the engine
    /// then never reads.
    sd: Option<&'a mut BootSemmc>,
    rram: &'a mut Rramc<'static, Unbuffered>,
    led: &'a mut Led,
    dog: &'a mut Option<WatchdogHandle>,
    /// The panel's COM wave. Chunks land every few ms, well inside the ~8.3 ms half period.
    com: &'a mut Com,
    /// Address of the BOOT_STATE page, from the linker symbol.
    state_addr: u32,
    chunks: u32,
    #[cfg(feature = "lab-udf-flash")]
    first_flash: bool,
    #[cfg(feature = "rtt")]
    meter: Meter,
}

impl<'a> BootIo<'a> {
    pub fn new(
        sd: Option<&'a mut BootSemmc>,
        rram: &'a mut Rramc<'static, Unbuffered>,
        led: &'a mut Led,
        dog: &'a mut Option<WatchdogHandle>,
        com: &'a mut Com,
        state_addr: u32,
    ) -> BootIo<'a> {
        BootIo {
            sd,
            rram,
            led,
            dog,
            com,
            state_addr,
            chunks: 0,
            #[cfg(feature = "lab-udf-flash")]
            first_flash: false,
            #[cfg(feature = "rtt")]
            meter: Meter::new(),
        }
    }

    /// Writes whole lines at `offset` in the boot-state page and reads them back: a line that did
    /// not take is a failed write.
    fn write_page(&mut self, offset: u32, data: &[u8]) -> Result<(), IoError> {
        let addr = self.state_addr + offset;
        self.rram.write(addr, data).map_err(|_| IoError)?;
        let mut line = [0; 16];
        for (at, want) in data.chunks(16).enumerate() {
            self.rram.read(addr + 16 * at as u32, &mut line[..want.len()]).map_err(|_| IoError)?;
            if line[..want.len()] != *want {
                return Err(IoError);
            }
        }
        Ok(())
    }
}

impl InstallIo for BootIo<'_> {
    fn read_blocks(&mut self, start_block: u32, buf: &mut [u8]) -> Result<(), IoError> {
        self.sd.as_mut().ok_or(IoError)?.read_blocks(start_block, buf).map_err(|_| IoError)
    }

    /// Blocking RRAMC line writes to the app slot. The engine only hands us 16-byte-aligned
    /// spans, which match `Rramc::write`'s `WRITE_SIZE`.
    fn write_lines(&mut self, addr: u32, data: &[u8]) -> Result<(), IoError> {
        if cfg!(feature = "lab-flashfail") {
            return Err(IoError);
        }
        self.rram.write(addr, data).map_err(|_| IoError)?;
        // The attempt line before the first chunk is the bank's first: the record's first flash.
        #[cfg(feature = "lab-udf-flash")]
        if self.first_flash && addr == crate::app_slot_base() {
            cortex_m::asm::udf();
        }
        Ok(())
    }

    /// Readback straight off the memory map; RRAM is XIP-readable.
    fn read_flash(&mut self, addr: u32, buf: &mut [u8]) -> Result<(), IoError> {
        self.rram.read(addr, buf).map_err(|_| IoError)
    }

    fn write_page_lines(&mut self, offset: u32, data: &[u8]) -> Result<(), IoError> {
        #[cfg(feature = "lab-udf-flash")]
        {
            self.first_flash = offset.is_multiple_of(128) && data.len() == 16;
        }
        self.write_page(offset, data)
    }

    fn write_state(&mut self, state: &BootState) -> Result<(), IoError> {
        state.write_to(|offset, data| self.write_page(offset, data))
    }

    fn progress(&mut self, phase: Phase, done: u32, total: u32) {
        // Pet the watchdog every chunk (one register write per ≤4 KB), so an install stretched
        // past 24 s by a slow card, flash retries, or a near-max image is never dog-reset.
        if let Some(dog) = self.dog.as_mut() {
            dog.pet();
        }
        #[cfg(feature = "lab-udf-install")]
        if phase == Phase::Verify {
            cortex_m::asm::udf();
        }
        // Keep the panel's COM wave alternating at the same cadence.
        self.com.poll();
        self.chunks += 1;
        let period = match phase {
            Phase::Verify => VERIFY_TOGGLE_CHUNKS,
            Phase::Flash | Phase::Readback => FLASH_TOGGLE_CHUNKS,
        };
        if self.chunks.is_multiple_of(period) {
            self.led.toggle();
        }
        #[cfg(feature = "rtt")]
        self.meter.tick(phase, done, total);
        #[cfg(not(feature = "rtt"))]
        let _ = (done, total);
    }
}

/// Per-phase wall time and throughput over the DWT cycle counter (`rtt` builds only). Chunks are
/// ≤4 KB, far inside the 32-bit counter's ~67 s wrap at 64 MHz, so accumulating per-tick
/// `wrapping_sub` deltas into a u64 is exact.
#[cfg(feature = "rtt")]
struct Meter {
    phase: Option<Phase>,
    last: u32,
    accum: u64,
    bytes: u32,
}

#[cfg(feature = "rtt")]
impl Meter {
    fn new() -> Meter {
        Meter { phase: None, last: 0, accum: 0, bytes: 0 }
    }

    fn tick(&mut self, phase: Phase, done: u32, total: u32) {
        let now = cortex_m::peripheral::DWT::cycle_count();
        if self.phase != Some(phase) {
            self.report();
            self.phase = Some(phase);
            self.accum = 0;
        } else {
            self.accum += u64::from(now.wrapping_sub(self.last));
        }
        self.last = now;
        self.bytes = total;
        if done == total && total > 0 {
            self.report();
            self.phase = None;
        }
    }

    fn report(&mut self) {
        let Some(phase) = self.phase else { return };
        let ms = self.accum / 64_000; // 64 MHz boot clock
        let kib = self.bytes / 1024;
        let kib_s = (u64::from(self.bytes) * 1000 / 1024).checked_div(ms).unwrap_or(0);
        let name = match phase {
            Phase::Verify => "verify",
            Phase::Flash => "flash",
            Phase::Readback => "readback",
        };
        defmt::info!("obc-boot: {=str} {=u32} KiB in {=u64} ms ({=u64} KiB/s)", name, kib, ms, kib_s);
    }
}
