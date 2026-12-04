//! Raw-block SD access for the install engine: the sEMMC soft peripheral, bootloader shape.
//!
//! The nRF54L has no SD host controller. Nordic ships one as a position-independent RISC-V image
//! that the FLPR executes. The app carries that image in its flash; this crate cannot, because
//! the 14.4 KB blob would take half of the 32 KB budget, and it must not read the blob out of the
//! app slot it is about to rewrite. The armer instead stages the image into the `SEMMC_STAGE`
//! RRAM carve before it writes `Armed`, and [`staged_blob`] validates it through the host-tested
//! `obc_dfu::blobstage` before a single FLPR register is touched: the CRC frame, that the bytes
//! are the one image this driver speaks (firmware v1.0.0), and the image's own metadata header.
//! The VRI base comes from that validated metadata, never from a hard-coded offset.
//!
//! This is a port, not a copy, of the app's driver (`../obc-fw-nrf54l/src/semmc.rs`; read its
//! module doc first, because the three laws, the barrier and the start that the firmware can
//! lose are inherited verbatim and are not repeated here). So are its three checks, none of which
//! depends on timing: a start the firmware did not take is issued again after a re-boot, a
//! status answer the firmware flags is asked again, and a data phase the firmware flags as
//! failed is an error and the read runs again. Three checks go further than the app's, because
//! a wrong block here is a wrong firmware image: any flag on a status answer counts, not only
//! the CRC flag; the answer to the stop command is read as the card's verdict on a multi-block
//! read; and after a read a flagged status answer is not asked again, the whole read runs
//! again, because the card gives a verdict once. Every other difference is a subtraction:
//!
//! - No `embassy_time`. Deadlines and waits are DWT `CYCCNT` arithmetic at the 64 MHz boot
//!   clock, and each also ends on a count of polls, so no wait needs the counter to run (see
//!   [`Deadline`]).
//! - No interrupts at all. The bounded poll in `wait_completion` is the whole story.
//! - No mode scheduler. The display blob never runs while this crate owns the machine, so the
//!   FLPR is taken once per boot and handed back, parked with the pads reset, before the jump.
//!   The card-pad configuration is otherwise the app's: `CTRLSEL = VPR`, E-drive, pulls on D3/D1
//!   only, `HSBIAS = 2`.
//! - Reads only, Default Speed only: no write path and no CMD6 High-Speed switch. The install
//!   is RRAM-write-bound anyway.
//! - No CMD9 and no capacity check. The armer resolved the extents on this card. A read past
//!   the end gets no data from the card, so it fails like any other read without data.
//!
//! One addition: [`BootSemmc::read_blocks`] accepts unaligned output slices by bouncing through
//! an aligned block, because the engine's `ExtentStream` hands out mid-buffer slices that the
//! firmware's 32-bit-aligned DMA cannot take. The aligned fast path is the common case.
//!
//! Clock note: the boot core runs at the reset 64 MHz, not the app's 128 MHz. If the firmware
//! derives its bus dividers from an assumed 128 MHz core clock, every rate below lands at half
//! the requested value (400 kHz identification becomes 200 kHz, 21.3 MHz data becomes
//! 10.7 MHz), which is still legal; if it reads its real clock they land exactly.

use embassy_nrf::pac;
use embassy_nrf::pac::gpio::vals::{Ctrlsel, Dir, Drive, Input, Pull};
use embassy_nrf::pac::spu::vals::Dmasec;
use obc_dfu::blobstage::{sp_geometry, validate_stage, SpImageGeometry};

/// The RAM execution carve, mirroring the app's `build.rs` contract. The stage carve in flash is
/// sized to match, pinned by `obc_dfu::STAGE_LEN`.
const SEMMC_RAM_CARVE: usize = 20_480;

/// Base of the flash stage carve (`__semmc_stage_base`, `memory.x`), the armer's handoff.
fn stage_base() -> usize {
    extern "C" {
        static __semmc_stage_base: u8;
    }
    core::ptr::addr_of!(__semmc_stage_base) as usize
}

/// Base of the RAM execution carve (`__semmc_ram_base`, `memory.x`), one past this crate's RAM.
fn ram_base() -> usize {
    extern "C" {
        static __semmc_ram_base: u8;
    }
    core::ptr::addr_of!(__semmc_ram_base) as usize
}

// VRI register offsets (nrfxlib `sEMMC/include/nrf_sp_emmc.h`), the app driver's constants.
const VRI_EV_XFERCOMPLETE: usize = 0x10;
const VRI_EV_ABORTED: usize = 0x14;
const VRI_EV_READYTOTRANSFER: usize = 0x18;
const VRI_ENABLE: usize = 0x2C;
const VRI_CFG_READYTOTRANSFER: usize = 0x30;
const VRI_CFG_CLKFREQHZ: usize = 0x34;
const VRI_CFG_BUSWIDTH: usize = 0x38;
const VRI_CFG_READDELAY: usize = 0x3C;
const VRI_CMD_CMD: usize = 0x48;
const VRI_CMD_ARG: usize = 0x4C;
const VRI_CMD_RESPONSEADDR: usize = 0x50;
const VRI_CMD_RESPONSE0: usize = 0x54; // [4] processed response words, LSW first (law 3)
const VRI_DATA_BUFFERADDR: usize = 0x64;
const VRI_DATA_BLOCKSIZE: usize = 0x68;
const VRI_DATA_BLOCKNUM: usize = 0x6C;
const VRI_DATA_BLOCKSDONE: usize = 0x70;
const VRI_DATA_DIRECTION: usize = 0x74;
const VRI_STATUS: usize = 0x7C;
const VRI_SPSYNC_AUX: usize = 0x80; // [6]; barrier: host counter in [0], firmware echo in [1]

/// `STATUS` bits that mean a data phase did not deliver its blocks intact: `CMDTIMEOUT`,
/// `DATACRCERROR` and `PROTOCOLERR`. The firmware can end such a transfer with
/// `EVENTS_XFERCOMPLETE`.
const STATUS_DATA_FAILED: u32 = (1 << 0) | (1 << 2) | (1 << 3);
/// `STATUS` bits after which the response words are not the card's answer: the three above and
/// `CMDCRCERROR`.
const STATUS_ANSWER_BAD: u32 = STATUS_DATA_FAILED | (1 << 1);

// Response types / processing (`SP_EMMC_COMMAND_CMD_*`).
const RESP_NONE: u32 = 0;
const RESP_R1: u32 = 1;
const RESP_R1B: u32 = 2;
const RESP_R2: u32 = 3;
const RESP_R3: u32 = 4;
const RESP_R6: u32 = 7;
const RESP_R7: u32 = 8;
const PROC_PROCESS: u32 = 0;
const PROC_IGNORE: u32 = 1;
/// `SP_EMMC_DATA_DIRECTION_*`: the card sends.
const DIR_READ: u32 = 1;

// Soft-peripheral VPR task indices (`softperipheral_regif.h`, the nRF54L row): the image's
// default role map, which keeps both barriers off the tasks that have a DPPI path.
const T_START: usize = 16;
const T_STOP: usize = 18; // __SSB
const T_CONFIG: usize = 20; // __CSB
const T_ACTION: usize = 21; // __ASB

// VPR00 (secure alias), raw MMIO, the same addresses as the app driver.
const VPR00_TASKS_TRIGGER: *mut u32 = 0x5004_C000 as *mut u32;
const VPR00_CPURUN: *mut u32 = 0x5004_C800 as *mut u32;
const VPR00_INITPC: *mut u32 = 0x5004_C808 as *mut u32;
const VPR00_DMCONTROL: *mut u32 = 0x5004_C440 as *mut u32;
const DM_DMACTIVE: u32 = 1 << 0;
const DM_NDMRESET: u32 = 1 << 1;
/// The FLPR's slot in the SPU's peripheral-permission table.
const FLPR_SPU_INDEX: usize = 12;

/// The six card pads on P2, in order: D3, CLK, D0, D2, D1, CMD.
const SD_PADS: [usize; 6] = [0, 1, 2, 3, 4, 5];
/// The two pads time-shared with the display's B0/B1; they get internal pull-ups in storage mode.
const SHARED_PADS: [usize; 2] = [0, 4];

// Clocks. See the module doc's 64 MHz note: every value is legal at half rate too.
const CLK_INIT_HZ: u32 = 400_000;
/// Default Speed, the only data clock here.
const CLK_DS_HZ: u32 = 21_333_333;

/// Additional whole-read attempts after a read that ends as [`SemmcError::Aborted`]. Replaying a
/// read has no side effect once the failed transfer has been stopped.
const READ_ABORT_RETRIES: usize = 2;
/// Attempts at one command while the firmware does not take its start.
const START_ATTEMPTS: usize = 3;
/// Attempts at one status command (CMD13) during bring-up while the firmware flags the answer.
const STATUS_ATTEMPTS: usize = 3;

// Deadlines, on the 64 MHz DWT clock. They are generous on purpose: their job is to turn a wedge
// into a reported error, and none is ever hit in normal operation.
const CYC_PER_US: u32 = 64;
const BARRIER_MS: u32 = 50;
const BOOT_MS: u32 = 500;
const CMD_MS: u32 = 500;
const STATUS_MS: u32 = 250;
const READ_MS: u32 = 2_000;
const POWERUP_MS: u32 = 1_500;
/// Card power-up settle before the first CMD0.
const CARD_SETTLE_MS: u32 = 10;
const POWERUP_POLL_MS: u32 = 10;
/// How long the firmware may take to raise `EVENTS_READYTOTRANSFER` after a start trigger. The
/// event follows an accepted start within a few microseconds.
const START_ACCEPT_US: u32 = 200;
/// Completion-poll re-check slice, a count for `asm::delay`, which lasts at least that many
/// cycles. It keeps the M33 off the SRAM bus that the FLPR is DMA-ing across.
const WAIT_SLICE_CYCLES: u32 = 320;
/// The fewest cycles one pass of a wait loop can take: it reads the cycle counter and branches.
const MIN_POLL_CYCLES: u32 = 4;

pub const BLOCK_BYTES: usize = 512;
/// `CURRENT_STATE` in an R1: the transfer state.
const CARD_STATE_TRAN: u8 = 4;
/// R1 error bits. The app driver's copy of this mask carries the derivation; read it first.
const R1_ERROR_MASK: u32 = (1 << 31)
    | (1 << 30)
    | (1 << 29)
    | (1 << 28)
    | (1 << 27)
    | (1 << 26)
    | (1 << 24)
    | (1 << 23)
    | (1 << 22)
    | (1 << 21)
    | (1 << 20)
    | (1 << 19)
    | (1 << 16)
    | (1 << 15);
/// `OUT_OF_RANGE`. A card may set it in the answer to the stop command after a multi-block read
/// that ended on its last block.
const R1_OUT_OF_RANGE: u32 = 1 << 31;

/// Why a storage operation failed. Always returned, never panicked or hung on.
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "rtt", derive(defmt::Format))]
pub enum SemmcError {
    /// The firmware never echoed a barrier counter — wedged (or never booted).
    Barrier,
    /// The image never stamped ready after a boot.
    NoBoot,
    /// No completion within the deadline; the firmware is warm-rebooted before this returns.
    Timeout,
    /// `EVENTS_ABORTED`, a failed data phase on a completed transfer, a status answer the
    /// firmware flagged, or a stop the card did not answer cleanly; payload = the firmware's
    /// `STATUS` word after the last command.
    Aborted(u32),
    /// The card's R1 carries error bits.
    CardStatus(u32),
    /// The card did not reach `tran` when it had to.
    CardBusy,
    /// Card identification did not complete — no card, or a broken bus.
    NoCard,
    /// CCS = 0: a byte-addressed SDSC card.
    UnsupportedCard,
}

#[inline(always)]
fn now() -> u32 {
    cortex_m::peripheral::DWT::cycle_count()
}

/// A deadline with two bounds. The first is a wrap-safe end mark on the cycle counter; all
/// deadlines here are at most 2 s (128 M cycles), far inside the i32 half-range the comparison
/// needs. The second is a budget of polls that needs no clock. A pass of a wait loop takes at
/// least [`MIN_POLL_CYCLES`], so the budget cannot run out before the end mark while the counter
/// runs. The architecture lets the counter stand still when debug is not authenticated; then
/// the budget ends the wait, later than asked and never sooner.
struct Deadline {
    end: u32,
    polls: u32,
}

impl Deadline {
    fn after_us(us: u32) -> Deadline {
        let cycles = us.saturating_mul(CYC_PER_US);
        Deadline { end: now().wrapping_add(cycles), polls: cycles / MIN_POLL_CYCLES }
    }
    fn after_ms(ms: u32) -> Deadline {
        Deadline::after_us(ms.saturating_mul(1_000))
    }
    /// One pass of a wait loop.
    fn expired(&mut self) -> bool {
        self.spend(MIN_POLL_CYCLES)
    }
    /// One pass of a wait loop that took at least `cycles`.
    fn spend(&mut self, cycles: u32) -> bool {
        self.polls = self.polls.saturating_sub(cycles / MIN_POLL_CYCLES);
        self.polls == 0 || (now().wrapping_sub(self.end) as i32) >= 0
    }
}

/// Wait on the same clock as the deadlines. `asm::delay` would last several times its count
/// here: it assumes two cycles per loop pass, and code that runs from RRAM takes more.
fn delay_ms(ms: u32) {
    let mut end = Deadline::after_ms(ms);
    while !end.expired() {}
}

/// Validate the armer-staged blob: the CRC frame and that it holds the one image this driver
/// speaks, then the image's own metadata (magic, header version, REGIF, not self-boot, the sEMMC
/// id, and that it fits the execution carve). `None` means the carve holds no image this
/// bootloader may run; the caller owns what that means for its decision (abandon an untouched
/// `Armed`, park a `Rollback`).
pub fn staged_blob() -> Option<(&'static [u8], SpImageGeometry)> {
    // SAFETY: the linker reserves the SEMMC_STAGE region; RRAM is memory-mapped, always readable,
    // and nothing writes it while the bootloader runs.
    let carve = unsafe { core::slice::from_raw_parts(stage_base() as *const u8, obc_dfu::STAGE_LEN) };
    let blob = validate_stage(carve)?;
    let geom = sp_geometry(blob, SEMMC_RAM_CARVE)?;
    Some((blob, geom))
}

/// The sEMMC host, bootloader shape: one instance owns the FLPR from construction to
/// [`shutdown`](Self::shutdown). Init + absolute block reads, nothing else.
pub struct BootSemmc {
    /// The validated staged image in flash, which is `recover`'s re-copy source.
    blob: &'static [u8],
    /// VRI base = carve base + the staged metadata's VRI offset, never a pinned constant.
    vri_base: usize,
    /// Bytes to reserve and zero at a cold boot: code, exec/data, and VRI, from the metadata.
    image_bytes: usize,
    clk_hz: u32,
    bus_width: u32,
    /// The firmware's `STATUS` register as the last completed transfer left it.
    completion_status: u32,
    /// Barrier handshake counter; only equality with the firmware's echo matters.
    counter: u32,
    rca: u32,
    ready: bool,
}

impl BootSemmc {
    /// Build the handle from a [`staged_blob`] result. It touches nothing yet: call
    /// [`try_init`](Self::try_init) until it succeeds. The caller owns the retry and backoff
    /// policy.
    pub fn new(blob: &'static [u8], geom: SpImageGeometry) -> BootSemmc {
        BootSemmc {
            blob,
            vri_base: ram_base() + geom.vri_offset,
            image_bytes: geom.image_bytes,
            clk_hz: CLK_INIT_HZ,
            bus_width: 1,
            completion_status: 0,
            counter: 0,
            rca: 0,
            ready: false,
        }
    }

    /// One full bring-up attempt: park the hart, switch the pads to storage, cold-boot the
    /// staged image, power it on, settle, run card identification to 4-bit Default Speed, and
    /// probe-read block 0 so the whole data path is proven before the engine trusts it. `false`
    /// means retry later; every failure path has already parked or recovered the FLPR.
    pub fn try_init(&mut self) -> bool {
        self.ready = false;
        park_hart();
        configure_storage_pads();
        let ok = self.bring_up().is_ok();
        if !ok {
            // Leave the hart parked rather than half-running a peripheral we won't talk to.
            park_hart();
        }
        self.ready = ok;
        ok
    }

    fn bring_up(&mut self) -> Result<(), SemmcError> {
        self.boot_firmware(true)?;
        self.enable()?;
        delay_ms(CARD_SETTLE_MS);
        self.init_card()?;
        // The probe: one real block through the real path.
        let mut probe = AlignedBlock([0; BLOCK_BYTES]);
        self.read_aligned(0, &mut probe.0)
    }

    /// Read `out.len() / 512` whole blocks starting at absolute block `start`; `out` is always a
    /// non-zero multiple of 512. The read goes straight into the caller's buffer when it is
    /// 32-bit aligned, which the firmware's DMA requires. Unaligned slices bounce per block
    /// through an aligned scratch.
    pub fn read_blocks(&mut self, start: u32, out: &mut [u8]) -> Result<(), SemmcError> {
        if !self.ready {
            return Err(SemmcError::NoCard);
        }
        if (out.as_ptr() as usize).is_multiple_of(4) {
            return self.read_aligned(start, out);
        }
        let mut scratch = AlignedBlock([0; BLOCK_BYTES]);
        for (i, chunk) in out.chunks_mut(BLOCK_BYTES).enumerate() {
            self.read_aligned(start + i as u32, &mut scratch.0)?;
            chunk.copy_from_slice(&scratch.0);
        }
        Ok(())
    }

    /// Hand the FLPR back before the jump: quiesce the VRI, park the hart, reset the card pads to
    /// their power-on shape. The app's own bring-up re-takes the coprocessor from scratch.
    pub fn shutdown(&mut self) {
        self.ready = false;
        vri_write(self.vri_base, VRI_CFG_READYTOTRANSFER, 0);
        vri_write(self.vri_base, VRI_EV_XFERCOMPLETE, 0);
        vri_write(self.vri_base, VRI_EV_ABORTED, 0);
        vri_write(self.vri_base, VRI_EV_READYTOTRANSFER, 0);
        park_hart();
        reset_pads();
    }

    /// Boot or re-boot the firmware: park, optionally re-copy the staged image into the carve,
    /// zero the VRI, `ENABLE`, `INITPC`, run, then wait for the ready stamp, which the firmware
    /// makes by clearing `ENABLE`.
    fn boot_firmware(&mut self, copy_image: bool) -> Result<(), SemmcError> {
        park_hart();
        let base = ram_base();
        if copy_image {
            // SAFETY: the carve is RAM above this crate's linked `RAM` region (memory.x ends it
            // at `__semmc_ram_base`), nothing aliases it, and the hart is parked.
            unsafe {
                core::ptr::write_bytes(base as *mut u8, 0, self.image_bytes);
                core::ptr::copy_nonoverlapping(self.blob.as_ptr(), base as *mut u8, self.blob.len());
            }
        }
        let vri_bytes = self.image_bytes - (self.vri_base - base);
        // SAFETY: the VRI page is inside the carve, hart parked.
        unsafe { core::ptr::write_bytes(self.vri_base as *mut u8, 0, vri_bytes) };
        vri_write(self.vri_base, VRI_ENABLE, 1);
        // SAFETY: fixed VPR00 MMIO; the `dsb` publishes image + VRI before the core is released.
        unsafe {
            cortex_m::asm::dsb();
            VPR00_INITPC.write_volatile(base as u32);
            VPR00_CPURUN.write_volatile(1);
        }
        let mut deadline = Deadline::after_ms(BOOT_MS);
        while vri_read(self.vri_base, VRI_ENABLE) != 0 {
            if deadline.expired() {
                #[cfg(feature = "rtt")]
                defmt::warn!("obc-boot: sEMMC firmware never stamped ready");
                return Err(SemmcError::NoBoot);
            }
        }
        Ok(())
    }

    /// Law 1: after a boot the firmware is initialised, not powered on: `ENABLE = 1` plus `__ASB`.
    fn enable(&mut self) -> Result<(), SemmcError> {
        vri_write(self.vri_base, VRI_ENABLE, 1);
        let r = self.barrier(T_ACTION);
        vri_write(self.vri_base, VRI_EV_XFERCOMPLETE, 0);
        vri_write(self.vri_base, VRI_EV_ABORTED, 0);
        vri_write(self.vri_base, VRI_EV_READYTOTRANSFER, 0);
        r
    }

    /// Wedge recovery: stop barrier, then [`reboot`](Self::reboot).
    fn recover(&mut self) {
        let _ = self.barrier(T_STOP);
        self.reboot();
    }

    /// Warm re-boot with the image resident and power on. If that fails, re-copy the image from
    /// the stage carve, which is always present. The card is untouched and keeps its RCA and bus
    /// state, so the caller simply retries.
    fn reboot(&mut self) {
        if self.boot_firmware(false).is_err() && self.boot_firmware(true).is_err() {
            #[cfg(feature = "rtt")]
            defmt::warn!("obc-boot: sEMMC firmware will not boot at all");
            return;
        }
        let _ = self.enable();
    }

    /// One `__XSBx` barrier: counter into `SPSYNC.AUX[0]`, trigger, spin for the echo.
    fn barrier(&mut self, task: usize) -> Result<(), SemmcError> {
        self.counter = self.counter.wrapping_add(1);
        vri_write(self.vri_base, VRI_SPSYNC_AUX, self.counter);
        // SAFETY: fixed VPR00 MMIO; the task index is one of the soft-peripheral constants.
        unsafe { VPR00_TASKS_TRIGGER.add(task).write_volatile(1) };
        let mut deadline = Deadline::after_ms(BARRIER_MS);
        while vri_read(self.vri_base, VRI_SPSYNC_AUX) != vri_read(self.vri_base, VRI_SPSYNC_AUX + 4) {
            if deadline.expired() {
                return Err(SemmcError::Barrier);
            }
        }
        Ok(())
    }

    /// A barrier on the command path, with the recovery a failed one has earned: a failed
    /// barrier means a wedged firmware, and a warm reboot is short against the 50 ms timeout.
    /// `recover` uses the raw [`barrier`](Self::barrier), so this cannot recurse.
    fn barrier_or_recover(&mut self, task: usize) -> Result<(), SemmcError> {
        match self.barrier(task) {
            Ok(()) => Ok(()),
            Err(e) => {
                self.recover();
                Err(e)
            }
        }
    }

    /// Law 2: close the transaction with `CONFIG.READYTOTRANSFER = 0` plus the `__ASB` ack.
    fn close_transaction(&mut self) -> Result<(), SemmcError> {
        vri_write(self.vri_base, VRI_CFG_READYTOTRANSFER, 0);
        self.barrier_or_recover(T_ACTION)
    }

    /// Front half of a command: CONFIG + COMMAND + DATA, `__CSB`, arm `READYTOTRANSFER`, `__ASB`,
    /// trigger the start task, and make sure the firmware took it. `data` is the buffer address
    /// and the block count of a read.
    ///
    /// A start that the firmware does not take has not reached the card, and no register tells
    /// beforehand that it will not be taken. A warm re-boot is the only thing that gets the
    /// firmware out of that state; then the command goes out again. The accept event is the only
    /// evidence that a start was lost. Had it only been late, the card would hold the command
    /// twice and refuse the second, and it says so in its next answer, which the read path checks.
    fn cmd_start(
        &mut self,
        idx: u32,
        arg: u32,
        resp: u32,
        proc: u32,
        data: Option<(u32, u32)>,
    ) -> Result<(), SemmcError> {
        let vri = self.vri_base;
        let (buf, blocks) = data.unwrap_or((0, 0));
        for _ in 0..START_ATTEMPTS {
            vri_write(vri, VRI_CFG_CLKFREQHZ, self.clk_hz);
            vri_write(vri, VRI_CFG_BUSWIDTH, self.bus_width);
            vri_write(vri, VRI_CFG_READDELAY, 0);
            vri_write(vri, VRI_CMD_CMD, (idx & 0xFFFF) | (resp << 16) | (proc << 24));
            vri_write(vri, VRI_CMD_ARG, arg);
            vri_write(vri, VRI_CMD_RESPONSEADDR, &raw const RESP_RAW as u32);
            vri_write(vri, VRI_DATA_BUFFERADDR, buf);
            vri_write(vri, VRI_DATA_BLOCKSIZE, if blocks == 0 { 0 } else { BLOCK_BYTES as u32 });
            vri_write(vri, VRI_DATA_BLOCKNUM, blocks);
            vri_write(vri, VRI_DATA_BLOCKSDONE, 0);
            vri_write(vri, VRI_DATA_DIRECTION, if blocks == 0 { 0 } else { DIR_READ });
            self.barrier_or_recover(T_CONFIG)?;
            vri_write(vri, VRI_CFG_READYTOTRANSFER, 1);
            self.barrier_or_recover(T_ACTION)?;
            // SAFETY: fixed VPR00 MMIO.
            unsafe { VPR00_TASKS_TRIGGER.add(T_START).write_volatile(1) };
            if self.start_taken() {
                return Ok(());
            }
            vri_write(vri, VRI_CFG_READYTOTRANSFER, 0);
            self.reboot();
        }
        Err(SemmcError::Timeout)
    }

    /// Whether the firmware accepted the start just triggered, within [`START_ACCEPT_US`].
    fn start_taken(&self) -> bool {
        let mut deadline = Deadline::after_us(START_ACCEPT_US);
        loop {
            // The clock is read before the events, so an event that rose at the deadline counts.
            let expired = deadline.expired();
            if vri_read(self.vri_base, VRI_EV_READYTOTRANSFER) != 0
                || vri_read(self.vri_base, VRI_EV_XFERCOMPLETE) != 0
                || vri_read(self.vri_base, VRI_EV_ABORTED) != 0
            {
                return true;
            }
            if expired {
                return false;
            }
        }
    }

    /// Wait for the transfer to end and close the transaction (law 2) either way. It is a pure
    /// bounded poll; the interrupt fast path of the app's version does not exist here.
    fn wait_completion(&mut self, ms: u32) -> Result<(), SemmcError> {
        let mut deadline = Deadline::after_ms(ms);
        loop {
            let complete = vri_read(self.vri_base, VRI_EV_XFERCOMPLETE) != 0;
            let aborted = vri_read(self.vri_base, VRI_EV_ABORTED) != 0;
            if complete || aborted {
                let status = vri_read(self.vri_base, VRI_STATUS);
                self.completion_status = status;
                vri_write(self.vri_base, VRI_EV_XFERCOMPLETE, 0);
                vri_write(self.vri_base, VRI_EV_ABORTED, 0);
                vri_write(self.vri_base, VRI_EV_READYTOTRANSFER, 0);
                // Order this core's later buffer reads behind the event reads (no D-cache here).
                cortex_m::asm::dsb();
                core::sync::atomic::compiler_fence(core::sync::atomic::Ordering::Acquire);
                let closed = self.close_transaction();
                if aborted {
                    // An abort wins over a completion — the transfer did not deliver.
                    return Err(SemmcError::Aborted(status));
                }
                return closed;
            }
            if deadline.spend(WAIT_SLICE_CYCLES) {
                vri_write(self.vri_base, VRI_CFG_READYTOTRANSFER, 0);
                self.recover();
                return Err(SemmcError::Timeout);
            }
            cortex_m::asm::delay(WAIT_SLICE_CYCLES);
        }
    }

    /// Run one command to completion within `ms` of its accepted start; returns the four
    /// response words, LSW first (law 3).
    fn cmd(
        &mut self,
        idx: u32,
        arg: u32,
        resp: u32,
        proc: u32,
        data: Option<(u32, u32)>,
        ms: u32,
    ) -> Result<[u32; 4], SemmcError> {
        self.cmd_start(idx, arg, resp, proc, data)?;
        self.wait_completion(ms)?;
        Ok([
            vri_read(self.vri_base, VRI_CMD_RESPONSE0),
            vri_read(self.vri_base, VRI_CMD_RESPONSE0 + 4),
            vri_read(self.vri_base, VRI_CMD_RESPONSE0 + 8),
            vri_read(self.vri_base, VRI_CMD_RESPONSE0 + 12),
        ])
    }

    /// A command without a data phase, under the common command deadline.
    fn plain(&mut self, idx: u32, arg: u32, resp: u32) -> Result<[u32; 4], SemmcError> {
        self.cmd(idx, arg, resp, PROC_PROCESS, None, CMD_MS)
    }

    /// CMD55 + the ACMD.
    fn acmd(&mut self, idx: u32, arg: u32, resp: u32) -> Result<[u32; 4], SemmcError> {
        self.plain(55, self.rca << 16, RESP_R1)?;
        self.plain(idx, arg, resp)
    }

    /// CMD13 to `(raw R1, CURRENT_STATE)`. The read path fetches its response here too, because
    /// reads run `PROC_IGNORE`.
    ///
    /// An answer that the firmware flags (see [`STATUS_ANSWER_BAD`]) is not the card's status,
    /// so the command is asked again, `attempts` times in all. The card clears its error bits
    /// when it sends them, so a repeat cannot show a bit that went out with a flagged answer. A
    /// flagged answer that shows an error bit therefore ends the command as aborted: the bit may
    /// be true, and nothing can read it again. A flagged answer can also hide such a bit, so only
    /// bring-up asks again. A read asks once and runs again as a whole.
    fn card_status(&mut self, attempts: usize) -> Result<(u32, u8), SemmcError> {
        for _ in 0..attempts {
            let r = self.cmd(13, self.rca << 16, RESP_R1, PROC_PROCESS, None, STATUS_MS)?;
            if self.completion_status & STATUS_ANSWER_BAD == 0 {
                return Ok((r[0], ((r[0] >> 9) & 0xF) as u8));
            }
            if r[0] & R1_ERROR_MASK != 0 {
                break;
            }
        }
        Err(SemmcError::Aborted(self.completion_status))
    }

    /// Power-on to ready: CMD0 twice, CMD8, ACMD41(HCS), CMD2, CMD3, CMD7, ACMD6 4-bit, Default
    /// Speed. No CMD9 and no CMD6; see the module doc.
    fn init_card(&mut self) -> Result<(), SemmcError> {
        self.rca = 0;
        self.bus_width = 1;
        self.clk_hz = CLK_INIT_HZ;

        // CMD0 twice: the card may miss the first while its supply settles, with no response to say so.
        let mut idle = false;
        for _ in 0..2 {
            idle |= self.plain(0, 0, RESP_NONE).is_ok();
        }
        if !idle {
            return Err(SemmcError::NoCard);
        }

        // CMD8 SEND_IF_COND: what makes the card honour HCS in ACMD41. The answer is not checked;
        // a card that gives none ends bring-up here.
        self.plain(8, 0x1AA, RESP_R7)?;

        // ACMD41 until powered up; HCS for block addressing, 0xFF8000 is the full voltage window.
        let mut deadline = Deadline::after_ms(POWERUP_MS);
        let ocr = loop {
            match self.acmd(41, 0x4030_0000 | 0x00FF_8000, RESP_R3) {
                Ok(r) if r[0] & 0x8000_0000 != 0 => break r[0],
                Ok(_) => {}
                Err(e) => return Err(e),
            }
            // One pass takes at least the poll wait below.
            if deadline.spend(POWERUP_POLL_MS * 1_000 * CYC_PER_US) {
                return Err(SemmcError::NoCard);
            }
            delay_ms(POWERUP_POLL_MS);
        };
        if ocr & 0x4000_0000 == 0 {
            return Err(SemmcError::UnsupportedCard);
        }

        self.plain(2, 0, RESP_R2)?; // CID
        let r = self.plain(3, 0, RESP_R6)?; // RCA
        self.rca = (r[0] >> 16) & 0xFFFF;
        self.plain(7, self.rca << 16, RESP_R1B)?; // select
        if self.card_status(STATUS_ATTEMPTS)?.1 != CARD_STATE_TRAN {
            return Err(SemmcError::CardBusy);
        }

        // 4-bit: the card first (ACMD6 arg 2), then the host, in that order.
        self.acmd(6, 0b10, RESP_R1)?;
        self.bus_width = 4;
        self.clk_hz = CLK_DS_HZ;
        Ok(())
    }

    /// STOP_TRANSMISSION. The host recovery path cannot repair a card left streaming in `data`.
    ///
    /// `Ok(true)` when the answer is the card's and shows no error. The answer is the card's
    /// verdict on the multi-block read it ends: the card reports an error of that read, or a read
    /// command it refused, in its next answer, and clears the bit when it has sent it. The status
    /// command afterwards cannot see it.
    fn stop_transmission(&mut self) -> Result<bool, SemmcError> {
        let r = self.plain(12, 0, RESP_R1B)?;
        Ok(self.completion_status & STATUS_ANSWER_BAD == 0 && r[0] & R1_ERROR_MASK & !R1_OUT_OF_RANGE == 0)
    }

    /// The read path, the app driver's: CMD17 for one block, CMD18 plus CMD12 for more, then
    /// CMD13 for the card's verdict. `out` is 32-bit aligned.
    ///
    /// A read that ends as [`SemmcError::Aborted`] runs again, [`READ_ABORT_RETRIES`] more times,
    /// and only after the card was stopped. A read that completes with a failed data phase, or
    /// whose stop the card did not answer cleanly, counts as aborted, so wrong bytes never leave
    /// this function as a good read.
    fn read_aligned(&mut self, lba: u32, out: &mut [u8]) -> Result<(), SemmcError> {
        let n = (out.len() / BLOCK_BYTES) as u32;
        let data = Some((out.as_mut_ptr() as u32, n));
        let mut retries_remaining = READ_ABORT_RETRIES;
        loop {
            let command = if n == 1 { 17 } else { 18 };
            let transfer = self.cmd(command, lba, RESP_R1, PROC_IGNORE, data, READ_MS).map(|_| ());
            let intact = self.data_intact();
            let mut stop_clean = true;
            if n != 1 || transfer.is_err() {
                // The card can still be streaming after a failed read. An aborted stop is tried
                // again before another read; resetting the host does not stop the card. The card
                // gives its verdict once, so the answer to a second stop is not a clean one.
                for attempt in 0..=READ_ABORT_RETRIES {
                    match self.stop_transmission() {
                        Err(SemmcError::Aborted(_)) if attempt < READ_ABORT_RETRIES => {}
                        result => {
                            stop_clean = result? && attempt == 0;
                            break;
                        }
                    }
                }
            } else if intact.is_err() {
                // The card may be in the middle of the block or done with it, and a card that is
                // done may not answer a stop.
                let _ = self.stop_transmission();
            }
            let verdict = match transfer.and(intact).and_then(|()| self.check_after_transfer()) {
                Ok(()) if !stop_clean => Err(SemmcError::Aborted(self.completion_status)),
                verdict => verdict,
            };
            match verdict {
                Err(SemmcError::Aborted(_)) if retries_remaining != 0 => retries_remaining -= 1,
                result => return result,
            }
        }
    }

    /// Whether the data phase that just completed delivered its blocks; see
    /// [`STATUS_DATA_FAILED`].
    fn data_intact(&self) -> Result<(), SemmcError> {
        if self.completion_status & STATUS_DATA_FAILED != 0 {
            return Err(SemmcError::Aborted(self.completion_status));
        }
        Ok(())
    }

    /// The card's own verdict on the transfer that just ran (reads ignore the in-band response).
    /// It is asked once: a flagged answer fails the read, see [`Self::card_status`].
    fn check_after_transfer(&mut self) -> Result<(), SemmcError> {
        let (r1, _) = self.card_status(1)?;
        if r1 & R1_ERROR_MASK != 0 {
            return Err(SemmcError::CardStatus(r1));
        }
        Ok(())
    }
}

#[inline(always)]
fn vri_read(base: usize, off: usize) -> u32 {
    // SAFETY: the VRI page is inside the carve — RAM the linker does not hand to the M33, no Rust
    // object aliases it, and the firmware mutates it concurrently (hence volatile).
    unsafe { ((base + off) as *const u32).read_volatile() }
}

#[inline(always)]
fn vri_write(base: usize, off: usize, v: u32) {
    // SAFETY: as above.
    unsafe { ((base + off) as *mut u32).write_volatile(v) }
}

/// Grant the M33 secure access to the FLPR. The VPR resets non-secure, so a write to a VPR00
/// secure-alias register without this is a precise BusFault. The bootloader keeps embassy off the
/// FLPR, so nothing else in this image grants it.
fn grant_secure_access() {
    pac::SPU00.periph(FLPR_SPU_INDEX).perm().write(|w| {
        w.set_secattr(true);
        w.set_dmasec(Dmasec::Secure);
    });
}

/// Stop the FLPR hart whatever it is doing. `CPURUN = 0` alone does NOT stop a running VPR core;
/// the pulsed `ndmreset` through the Debug Module is the guarantee.
///
/// This is the FLPR lifecycle's one entry: every path that reaches a VPR00 register — bring-up,
/// a retry, the hand-back — parks first, so the secure grant belongs here and nowhere else.
fn park_hart() {
    grant_secure_access();
    // SAFETY: fixed VPR00 MMIO; parking the coprocessor cannot corrupt M33 state.
    unsafe {
        VPR00_CPURUN.write_volatile(0);
        VPR00_DMCONTROL.write_volatile(DM_NDMRESET | DM_DMACTIVE);
        VPR00_DMCONTROL.write_volatile(DM_DMACTIVE);
        VPR00_DMCONTROL.write_volatile(0);
    }
}

fn cfg_pad(pin: usize, dir: Dir, input: Input, pull: Pull, drive: Drive, ctrl: Ctrlsel) {
    pac::P2_S.pin_cnf(pin).modify(|w| {
        w.set_dir(dir);
        w.set_input(input);
        w.set_pull(pull);
        w.set_drive0(drive);
        w.set_drive1(drive);
        w.set_ctrlsel(ctrl);
    });
}

/// Storage-mode pads: all six card pads VPR-controlled, input disconnected, E-drive; internal
/// pull-ups on D3/D1 only, because the other four carry external resistors; plus the high-speed
/// pad bias the app also sets.
fn configure_storage_pads() {
    for pin in SD_PADS {
        let pull = if SHARED_PADS.contains(&pin) { Pull::Pullup } else { Pull::Disabled };
        cfg_pad(pin, Dir::Output, Input::Disconnect, pull, Drive::E, Ctrlsel::Vpr);
    }
    pac::GPIOHSPADCTRL_S.bias().modify(|w| w.set_hsbias(2));
}

/// Reset the six card pads to their power-on shape (input, disconnected, GPIO, standard drive),
/// so the app's bring-up starts from what reset would have given it.
fn reset_pads() {
    for pin in SD_PADS {
        cfg_pad(pin, Dir::Input, Input::Disconnect, Pull::Disabled, Drive::S, Ctrlsel::Gpio);
    }
}

/// Response landing zone: four documented words, doubled as insurance (the app's shape).
#[repr(C, align(4))]
struct RespRaw([u32; 8]);
static mut RESP_RAW: RespRaw = RespRaw([0; 8]);

/// A 32-bit-aligned block — the shape every buffer handed to the firmware must have.
#[repr(C, align(4))]
struct AlignedBlock([u8; BLOCK_BYTES]);
