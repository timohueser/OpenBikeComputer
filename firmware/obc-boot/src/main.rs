//! `obc-boot`, the 32 KB nRF54L bootloader.
//!
//! Deliberately a dumb driver. At entry it starts the watchdog and adds one to the failed-boot
//! word; the host-tested `obc-dfu` ladder then picks the rung from the BOOT_STATE page, the count
//! and the slot's vector table, and its engine runs it (verify, flash, readback). This crate acts
//! on the outcome: a jump, or the park. Every wait here ends: the card retries are counted, and
//! the park ends when the unfed watchdog resets. It must never be able to panic on any page
//! content; a fault or a panic resets.
//!
//! LED0 is the entire UI (blink codes, table in the README): the bootloader never draws. Past
//! the fast path it does keep the panel alive. The app pre-paints an "Installing update" frame
//! that the Memory-in-Pixel glass holds, and `com.rs` parks the scan pins and keeps the
//! anti-DC-bias COM wave alternating under it. There is no executor, no timers, and no FAT, only
//! the blocking embassy-nrf HAL plus one coprocessor this crate cannot avoid: the card exists
//! only behind the sEMMC soft peripheral, so on the rungs that read the card `semmc.rs` boots
//! the armer-staged image on the FLPR, then parks the hart and resets the pads before the jump.
//! The app still owns the display blob's whole lifecycle.

#![no_std]
#![no_main]

mod com;
mod install;
mod led;
mod semmc;
mod wdt;

use cortex_m_rt::entry;
#[cfg(feature = "rtt")]
use {defmt_rtt as _, panic_probe as _};

use embassy_nrf::gpio::{Level, Output, OutputDrive};
use embassy_nrf::rramc::Rramc;
use embassy_nrf::wdt::WatchdogHandle;
use led::Led;
use obc_dfu::engine::{self, Outcome, Slot};
use obc_dfu::{count, Rung, PAGE_LEN};

/// The engine's SD↔RRAM staging buffer: 8 whole SD blocks between card reads and line writes.
const INSTALL_BUF_LEN: usize = 4096;

/// The staging buffer's 32-bit-aligned home: the sEMMC firmware DMAs whole-block reads straight
/// into it, and a plain `[u8; N]` local has no alignment guarantee.
#[repr(C, align(4))]
struct AlignedBuf([u8; INSTALL_BUF_LEN]);

/// Initial retry backoff after an SD failure; doubles per attempt up to [`BACKOFF_MAX_MS`].
const BACKOFF_MIN_MS: u32 = 250;
const BACKOFF_MAX_MS: u32 = 8_000;

/// Card failures one entry retries before the card counts as lost (`engine::card_lost`). A round
/// is a failed bring-up or read, a triple blink and a backoff, so ten rounds are about a minute.
const CARD_ROUNDS: u32 = 10;

/// The secure RESET block's reason register. A power-on leaves it 0. Only the app clears it, so a
/// reset the bootloader causes still reads nonzero at the next entry.
const RESETREAS: *const u32 = 0x5010_E600 as *const u32;

/// The BOOT_STATE RRAM page, read in place. The address comes from the `__boot_state_base`
/// linker symbol, the same convention as the app's `__settings_base`: the magic address lives
/// only in the linker scripts. RRAM is memory-mapped for reads, so a shared borrow of the page
/// is sound, and each engine call decodes it before it writes the page.
fn boot_state_base() -> u32 {
    extern "C" {
        static __boot_state_base: u8;
    }
    core::ptr::addr_of!(__boot_state_base) as u32
}

fn boot_state_page() -> &'static [u8; PAGE_LEN] {
    unsafe { &*(boot_state_base() as *const [u8; PAGE_LEN]) }
}

/// Base of the app slot, which holds the app's vector table. It comes from the `__app_slot_base`
/// linker symbol, so the slot geometry never appears as a literal here. The slot's first two
/// words are the initial MSP and reset vector this bootloader jumps through. The slot ends at
/// [`semmc_stage_base`], so its length is `semmc_stage_base() - app_slot_base()`; the install
/// engine takes that size and owns the "padded image must fit" gate that keeps every flash clear
/// of the staged blob.
fn app_slot_base() -> u32 {
    extern "C" {
        static __app_slot_base: u8;
    }
    core::ptr::addr_of!(__app_slot_base) as u32
}

/// Base of the blob-stage carve, which is the app slot's end. `semmc.rs` reads the carve's
/// contents; this is only the slot bound.
fn semmc_stage_base() -> u32 {
    extern "C" {
        static __semmc_stage_base: u8;
    }
    core::ptr::addr_of!(__semmc_stage_base) as u32
}

#[entry]
fn main() -> ! {
    // HAL init: trims, debug unlock, glitch-detector off, default clocks (internal HF osc at
    // 64 MHz; the app raises itself to 128 MHz with its own config after the jump). With no
    // `gpiote` or `time-driver` feature compiled in, this enables no interrupt sources at all.
    // `FlprReset::Leave` keeps embassy off the FLPR, so the fast path never touches the
    // coprocessor. `semmc.rs` owns the whole lifecycle instead: it grants the SPU permission the
    // VPR00 secure alias needs, parks the hart, and resets the pads before the jump, so the app
    // re-takes the FLPR from scratch.
    let mut config = embassy_nrf::config::Config::default();
    config.flpr_reset = embassy_nrf::config::FlprReset::Leave;
    let p = embassy_nrf::init(config);

    let attempts = count_at_entry();

    // Everything with a Drop (the LED pin, the parked panel pins) lives inside `boot`, so the
    // drops restore the pins to their reset state before the jump.
    let (outcome, mut dog) = boot(p, attempts);
    match outcome {
        Outcome::Installed => write_count(count::AFTER_INSTALL),
        Outcome::Restored => write_count(count::AFTER_RESTORE),
        _ => {}
    }
    pet(&mut dog);
    jump_to_app()
}

/// The failed-boot word, rewritten with this entry's count.
fn count_at_entry() -> u32 {
    // SAFETY: the word is the first 16 bytes of SRAM, which neither image links.
    let word = unsafe { (obc_dfu::COUNT_WORD as *const [u8; count::WORD_LEN]).read_volatile() };
    // SAFETY: an always-readable register of the secure RESET block.
    let power_on = unsafe { RESETREAS.read_volatile() } == 0;
    let attempts = count::at_entry(&word, power_on);
    // The lab's short band: the park ends at the fifth entry of the band, not at the 150th.
    #[cfg(feature = "lab-short-band")]
    let attempts = if attempts >= 10 { obc_dfu::LAST_PARK } else { attempts };
    write_count(attempts);
    attempts
}

fn write_count(attempts: u32) {
    // SAFETY: as in `count_at_entry`.
    unsafe { (obc_dfu::COUNT_WORD as *mut [u8; count::WORD_LEN]).write_volatile(count::encode(attempts)) }
}

/// The slot's first eight bytes: the initial SP and the reset vector.
fn vector_table(slot: &Slot) -> [u8; 8] {
    // SAFETY: RRAM is memory-mapped for reads, and the slot is never empty.
    unsafe { (slot.base as *const [u8; 8]).read_volatile() }
}

/// Starts the watchdog, runs this entry's rung and returns the outcome to jump on. It returns only
/// when the slot holds a vector table to jump through; the park does not return.
fn boot(p: embassy_nrf::Peripherals, attempts: u32) -> (Outcome, Option<WatchdogHandle>) {
    let mut dog = wdt::start(p.WDT0);
    let dog = &mut dog;
    // One short blink: visible proof the bootloader ran, even with nothing else working. In the
    // park it is the blink every watchdog period.
    let mut led = Led::new(Output::new(p.P1_25, Level::High, OutputDrive::Standard));
    led.pulse_ms(100);

    let app_base = app_slot_base();
    let slot = Slot { base: app_base, len: semmc_stage_base() - app_base };
    let (_, _, rung) = engine::entry(boot_state_page(), attempts, &slot, vector_table(&slot));
    #[cfg(feature = "rtt")]
    defmt::info!("obc-boot: entry {=u32}", attempts);

    // Fast path: a jump the ladder took with a good vector table, with no FLPR, RRAMC or DWT.
    if rung == Rung::Jump {
        return (Outcome::Jump, dog.take());
    }

    // The DWT cycle counter paces the panel's COM wave, times every sEMMC wait, and feeds the rtt
    // throughput meter. No wait of the card transport needs it to run (see `semmc::Deadline`).
    if let Some(mut cp) = cortex_m::Peripherals::take() {
        cp.DCB.enable_trace();
        cp.DWT.enable_cycle_counter();
    }

    // Panel keep-alive for everything past the fast path (see `com.rs`): park the LS021's gate
    // and source lines driven-low so nothing floats into the glass while the app slot is
    // rewritten, and free-run the COM wave so the app's pre-painted frame survives the install
    // without a DC bias. The pins are copied from the app's bring-up. All of it drops back to
    // the reset state when `boot` returns, exactly like the LED pin.
    //
    // The two source lines B0/B1 are deliberately not parked: they live on P2.00/P2.04, which
    // are card pads (D3/D1) during the install. SD traffic wiggles them under the held frame,
    // which is harmless because with BCK parked low the panel never latches a source bit.
    let _panel_pins = [
        Output::new(p.P1_10, Level::Low, OutputDrive::Standard), // GSP
        Output::new(p.P1_11, Level::Low, OutputDrive::Standard), // GCK (P1.01 is NFC on the LM20-DK)
        Output::new(p.P1_12, Level::Low, OutputDrive::Standard), // GEN
        Output::new(p.P1_13, Level::Low, OutputDrive::Standard), // INTB
        Output::new(p.P1_14, Level::Low, OutputDrive::Standard), // BSP
        Output::new(p.P2_07, Level::Low, OutputDrive::Standard), // BCK
        Output::new(p.P2_06, Level::Low, OutputDrive::Standard), // R0
        Output::new(p.P2_08, Level::Low, OutputDrive::Standard), // R1
        Output::new(p.P2_09, Level::Low, OutputDrive::Standard), // G0
        Output::new(p.P2_10, Level::Low, OutputDrive::Standard), // G1
    ];
    // The COM electrodes are a 56–77 nF load, so these are high-drive, like the app's COM pins.
    let mut com = com::Com::start(
        Output::new(p.P1_22, Level::Low, OutputDrive::HighDrive), // VCOM
        Output::new(p.P1_23, Level::Low, OutputDrive::HighDrive), // VB
        Output::new(p.P1_24, Level::Low, OutputDrive::HighDrive), // VA
    );

    let mut rram = Rramc::new(p.RRAMC);
    let mut buf = AlignedBuf([0u8; INSTALL_BUF_LEN]);

    // The card exists only behind the armer-staged sEMMC blob, validated before the FLPR runs a
    // byte of it. An invalid blob is not a card wobble, so it skips the retries.
    let reads_card = matches!(rung, Rung::Install { .. } | Rung::Rollback { .. } | Rung::Restore { .. });
    let blob = if reads_card && !cfg!(feature = "lab-noblob") { semmc::staged_blob() } else { None };
    let mut card = blob.map(|(blob, geom)| semmc::BootSemmc::new(blob, geom));

    // Each round decides again from the page as it is now, so a retry after a slot write sees
    // the attempt line it set.
    let mut backoff = BACKOFF_MIN_MS;
    let mut rounds = 0;
    let outcome = loop {
        if reads_card && (card.is_none() || rounds == CARD_ROUNDS) {
            let mut io = install::BootIo::new(None, &mut rram, &mut led, dog, &mut com, boot_state_base());
            break engine::card_lost(boot_state_page(), attempts, &slot, &mut io);
        }
        pet(dog);
        let card_ready = card.as_mut().is_none_or(|card| !cfg!(feature = "lab-cardfail") && card.try_init());
        if card_ready {
            let mut io = install::BootIo::new(card.as_mut(), &mut rram, &mut led, dog, &mut com, boot_state_base());
            let outcome = engine::run(boot_state_page(), attempts, &slot, &mut io, &mut buf.0);
            if outcome != Outcome::SdError {
                break outcome;
            }
        }
        rounds += 1;
        pet(dog);
        #[cfg(feature = "rtt")]
        defmt::warn!("obc-boot: card unavailable — backing off for {=u32} ms", backoff);
        led.blink_code(3, &mut com);
        com.delay_ms(backoff);
        backoff = (backoff * 2).min(BACKOFF_MAX_MS);
    };
    // Hand the FLPR back before the jump: hart parked, card pads reset, so the app's own
    // bring-up starts from what reset would have given it.
    if let Some(card) = card.as_mut() {
        card.shutdown();
    }
    led.off();

    if outcome == Outcome::Park || !slot.boots(vector_table(&slot)) {
        #[cfg(feature = "rtt")]
        defmt::warn!("obc-boot: parked until the watchdog resets");
        com.stop();
        // No interrupt is enabled, so only the unfed watchdog ends this.
        loop {
            cortex_m::asm::wfi();
        }
    }
    if outcome == Outcome::GaveUp {
        led.blink_code(2, &mut com);
    }
    (outcome, dog.take())
}

fn pet(dog: &mut Option<WatchdogHandle>) {
    if let Some(dog) = dog.as_mut() {
        dog.pet();
    }
}

/// Hand the machine to the app at [`app_slot_base`] in a state as close to reset as possible,
/// because a non-bootloader build enters the app directly from reset and it must not notice the
/// difference. Two deviations are deliberate and harmless: VTOR points at the app's table instead
/// of 0, and the FPU is already enabled.
fn jump_to_app() -> ! {
    let app_base = app_slot_base();
    unsafe {
        // Quiesce the NVIC: disable and clear-pend every external interrupt line. Nothing here
        // arms one today, but this stays as the reset contract for whatever a future HAL init
        // does. PRIMASK is deliberately left CLEAR: it is clear at reset and the app's entry
        // does not re-enable interrupts, so masking here would hand the app a dead interrupt
        // system.
        let nvic = &*cortex_m::peripheral::NVIC::PTR;
        for i in 0..nvic.icer.len() {
            nvic.icer[i].write(0xFFFF_FFFF); // disable 32 lines
            nvic.icpr[i].write(0xFFFF_FFFF); // clear their pending bits
        }
        // Point VTOR at the app's vector table before the jump, so the app's handlers serve any
        // exception from its first instruction. `asm::bootload` does not write VTOR, so this
        // write is load-bearing. DSB and ISB order it against the NVIC writes above and the
        // jump below.
        (*cortex_m::peripheral::SCB::PTR).vtor.write(app_base);
        cortex_m::asm::dsb();
        cortex_m::asm::isb();
        // `asm::bootload` clears CONTROL.SPSEL (the main stack, as at reset), loads MSP from
        // *(app base), and branches to *(app base + 4) with the thumb bit set. It diverges.
        cortex_m::asm::bootload(app_base as *const u32)
    }
}

// Every fault and every panic resets, and the next entry counts it. The fault entry masks
// interrupts and loads MSP with the top of the stack before anything is pushed, so a fault on a
// broken stack cannot fault again and lock the core up.
core::arch::global_asm!(
    ".section .text.obc_fault_entry, \"ax\"",
    ".global HardFault",
    ".type HardFault, %function",
    ".thumb_func",
    "HardFault:",
    "cpsid i",
    "ldr r0, =_stack_start",
    "msr msp, r0",
    "b {reset}",
    ".global NonMaskableInt",
    ".thumb_set NonMaskableInt, HardFault",
    ".global DefaultHandler",
    ".thumb_set DefaultHandler, HardFault",
    reset = sym reset,
);

/// A soft reset with nRF54LM20A anomaly 63's workaround: constant-latency mode first, so no power
/// domain is between run and idle when the reset lands.
extern "C" fn reset() -> ! {
    cortex_m::interrupt::disable();
    embassy_nrf::pac::POWER_S.tasks_constlat().write_value(1);
    cortex_m::peripheral::SCB::sys_reset()
}

#[cfg(not(feature = "rtt"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    reset()
}
