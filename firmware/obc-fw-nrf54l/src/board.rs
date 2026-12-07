//! nRF54LM20-DK pin, electrical, peripheral, and interrupt contract.
//!
//! Pin names use embassy-nRF's `P{port}_{pin}` form. P2 is the fast MCU domain used by the FLPR;
//! P1 is the PERI domain; P0 is the low-power domain. Drivers own service/task composition; this module owns hardware policy.
//!
//! ## User input and diagnostics
//!
//! | Role | Peripheral / pin | Electrical intent |
//! | --- | --- | --- |
//! | heartbeat LED1 | P1_25 | active high, standard drive |
//! | up / BTN0 | P1_26 | active low, internal pull-up |
//! | down / BTN1 | P1_09 | active low, internal pull-up |
//! | select / BTN3 | P0_05 | active low, internal pull-up |
//! | back / BTN2 | P1_08 | active low, internal pull-up |
//! | debug VCOM TX | SERIAL20 / P1_16 | UARTE20, 8N1 at 115200, no flow control |
//! | debug VCOM RX | SERIAL20 / P1_17 | UARTE20, 8N1 at 115200, no flow control |
//! | sensor SDA | SERIAL22 / P1_04 | TWIM22, 400 kHz, pull-up enabled |
//! | sensor SCL | SERIAL22 / P1_03 | TWIM22, 400 kHz, pull-up enabled |
//! | sensor TX-ready | P1_05 | active high, internal pull-down |
//! | panel backlight | PWM20 ch0 / P1_27 | provisional — 1 kHz push-pull, idles low once armed |
//! | piezo | PWM21 ch0 / P3_00, ch1 / P3_01 | provisional — the note's frequency, both pins low when silent |
//! | PWM parking | P1_06, P1_07 | held low; Embassy's PWM setup cannot configure P3 directly |
//!
//! The DK's VCOM hardware flow control must remain disabled. RTT carries defmt independently.
//!
//! The backlight pad is high-impedance until `PanelBacklight::new` runs — that is the reset state,
//! and nothing in `obc-boot` drives it, so a DFU install spends its whole window there. System OFF
//! leaves it wherever the waveform stopped. The shipping board's MOSFET gate therefore needs an
//! external pull-down.
//!
//! ## Display and native-SD sharing
//!
//! The LS021 panel runs at 3.3 V VDDM and is scanned by the FLPR. The native four-bit sEMMC image
//! fixes the card pads, so the display shares only D3/D1 and never claims the four card-only pads.
//!
//! ```text
//! sEMMC:   P2_00 D3   P2_01 CLK  P2_02 D0  P2_03 D2  P2_04 D1  P2_05 CMD
//! display: P2_06 R0   P2_08 R1   P2_09 G0  P2_10 G1  P2_00 B0* P2_04 B1*
//!          P2_07 BCK  P1_14 BSP   (* CTRLSEL switches between GPIO and VPR ownership)
//! gate:    P1_10 GSP  P1_11 GCK  P1_12 GEN P1_13 INTB
//! COM:     P1_22 VCOM P1_23 VB   P1_24 VA
//! ```
//!
//! The Board Configurator disconnects the on-DK QSPI device from P2_00..P2_05. Card-only pads are
//! configured by `semmc`; claiming them as embassy GPIO would create two owners. COM is M33-driven
//! on P1_22..P1_24.
//!
//! ## Interrupt ladder
//!
//! - P0: GRTC time driver and MPSL's timing-critical radio lane.
//! - P1: embassy peripheral default, including VCOM, USBHS/VREGUSB and VPR00;
//!   MPSL SWI00/CLOCK_POWER with BLE.
//! - P3: SWI01 input/overlay and buzzer executor, and the SERIAL22 sensor bus.
//! - thread mode: ride loop, BLE task, and sensor task.
//!
//! SWI01 is deliberately stable across builds because SWI00 belongs to MPSL. VPR00 is the sEMMC
//! completion vector and is re-armed during every soft-peripheral boot.

#[cfg(feature = "debug-uart")]
use embassy_nrf::buffered_uarte;
#[cfg(not(feature = "debug-uart"))]
use embassy_nrf::twim;
use embassy_nrf::{bind_interrupts, interrupt};

/// sEMMC completion event: VEVIF event 20 is routed to `VPR00_IRQn` by the FLPR firmware.
#[interrupt]
unsafe fn VPR00() {
    crate::semmc::on_vpr00_irq();
}

// USBHS plus VBUS-edge detection. The USB service supplies its edge-only wake handler; the board
// owns which vectors it shares with embassy's driver handlers.
bind_interrupts!(pub(crate) struct UsbIrqs {
    USBHS => embassy_nrf::usb::InterruptHandler<embassy_nrf::peripherals::USBHS>;
    VREGUSB => crate::usb::VbusEdge, embassy_nrf::usb::vbus_detect::InterruptHandler;
});

// VCOM UARTE20 RX/TX interrupt binding.
#[cfg(feature = "debug-uart")]
bind_interrupts!(pub(crate) struct UartIrqs {
    SERIAL20 => buffered_uarte::InterruptHandler<embassy_nrf::peripherals::SERIAL20>;
});

// TWIM22 sensor-bus interrupt binding.
#[cfg(not(feature = "debug-uart"))]
bind_interrupts!(pub(crate) struct SensorIrqs {
    SERIAL22 => twim::InterruptHandler<embassy_nrf::peripherals::SERIAL22>;
});

bind_interrupts!(pub(crate) struct BleIrqs {
    SWI00 => nrf_sdc::mpsl::LowPrioInterruptHandler;
    CLOCK_POWER => nrf_sdc::mpsl::ClockInterruptHandler;
    RADIO_0 => nrf_sdc::mpsl::HighPrioInterruptHandler;
    TIMER10 => nrf_sdc::mpsl::HighPrioInterruptHandler;
    GRTC_3 => nrf_sdc::mpsl::HighPrioInterruptHandler;
});

/// Reset the device. Every soft reset of this firmware goes through here. The bootloader counts
/// it as a failed boot; a restart the rider or the host asked for goes through [`restart`].
///
/// A soft reset that falls on the instant a power domain goes from run to idle can leave part of
/// the device not reset (nRF54LM20A anomaly 63), and the bootloader that runs next cannot be
/// updated to cope. Nordic's workaround is to take constant-latency mode before the reset request.
/// Interrupts are masked first, so the radio cannot hand the mode back in between.
pub(crate) fn reset() -> ! {
    cortex_m::interrupt::disable();
    embassy_nrf::pac::POWER_S.tasks_constlat().write_value(1);
    cortex_m::peripheral::SCB::sys_reset()
}

/// A restart the rider or the host asked for: the failed-boot count goes to 0 first, so the
/// bootloader does not count it (`obcu-update.md` §4.1).
pub(crate) fn restart() -> ! {
    write_count(obc_dfu::count::CLEAR);
    reset()
}

/// A restart the firmware asks for itself, to clear a fault only a reset of the SoC can: at most one
/// in a row. It runs only when no failed boot came before this one (a count of 1 at power-on, 0
/// after the keep), and it leaves the count at 1, so the next boot reads 2 and carries on with the
/// fault instead. Its fault record makes the next boot continue a recovered ride by itself. Returns
/// when it may not restart.
pub(crate) fn restart_once(why: &str) {
    if read_count().0 <= 1 {
        defmt::warn!("restart: {=str} — the one automatic restart", why);
        write_count(1);
        crate::fault::record_restart();
        reset()
    }
}

/// The failed-boot count and report the bootloader left for this boot; 0 and nothing to report
/// when the word fails its check, as after a probe flash without the bootloader.
pub(crate) fn read_count() -> (u32, obc_dfu::count::Report) {
    let word = obc_dfu::COUNT_WORD as *const [u8; obc_dfu::count::WORD_LEN];
    // SAFETY: as in `write_count`.
    obc_dfu::count::decode(&unsafe { word.read_volatile() }).unwrap_or((0, obc_dfu::count::Report::Plain))
}

/// Writes the failed-boot word, which the bootloader reads at its next entry.
pub(crate) fn write_count(attempts: u32) {
    let word = obc_dfu::COUNT_WORD as *mut [u8; obc_dfu::count::WORD_LEN];
    // SAFETY: the word is the first bytes of SRAM, which neither image links (`build.rs`).
    unsafe { word.write_volatile(obc_dfu::count::encode(attempts, obc_dfu::count::Report::Plain)) }
}

/// Turn on the M33's instruction cache in front of RRAM. Nothing else does: it resets to off, and
/// `obc-boot` runs without it. Without it every instruction fetch waits for RRAM.
///
/// The invalidate comes first because the bootloader may have rewritten the app slot since the
/// cache last held lines. `cortex_m::asm::delay` returns sooner with the cache on, but it still
/// lasts at least the cycles it is given.
pub(crate) fn enable_icache() {
    let icache = embassy_nrf::pac::ICACHE_S;
    icache.tasks_invalidatecache().write_value(1);
    // STATUS reads 1 while the invalidate runs (CACHE_STATUS_READY_Busy).
    while icache.status().read().ready() {}
    icache.enable().write(|w| w.set_enable(true));
}

/// Run the M33 at 128 MHz: embassy's CK64 default materially regresses the CPU-bound map render.
/// MPSL radio timing requires the external HF crystal. LFCLK deliberately remains on the calibrated
/// internal RC because the unprogrammed LFXO load caps put its crystal off-frequency and cause HCI
/// 0x3E connection failures; see `ble/mod.rs`.
macro_rules! init {
    () => {{
        let mut config = embassy_nrf::config::Config::default();
        config.clock_speed = embassy_nrf::config::ClockSpeed::CK128;
        config.hfclk_source = embassy_nrf::config::HfclkSource::ExternalXtal;
        config.lfclk_source = embassy_nrf::config::LfclkSource::InternalRC;
        embassy_nrf::init(config)
    }};
}
pub(crate) use init;

/// Read and clear the secure RESET block's write-one-to-clear reason register.
macro_rules! take_reset_reason {
    () => {{
        let reason = embassy_nrf::pac::RESET_S.resetreas();
        let v = reason.read();
        reason.write_value(v);
        v.0
    }};
}
pub(crate) use take_reset_reason;

/// Adopt WDT0 with its live configuration: the bootloader started it on this boot
/// (`obcu-update.md` §4.2), so neither image must agree with the other on its settings. A stopped
/// dog, which only a debugger leaves, gets the bootloader's settings. An `Err` is a dog with another
/// handle count: it cannot be fed and fires once.
macro_rules! watchdog {
    ($peripheral:expr) => {{
        let wdt0 = $peripheral;
        let live = embassy_nrf::wdt::Config::try_new(&wdt0);
        defmt::info!("WDT: {=str}", if live.is_some() { "adopted the running dog" } else { "started" });
        let cfg = live.unwrap_or_else(|| {
            let mut cfg = embassy_nrf::wdt::Config::default();
            cfg.timeout_ticks = obc_dfu::WDT_TIMEOUT_TICKS;
            cfg.action_during_sleep = embassy_nrf::wdt::SleepConfig::Run;
            cfg.action_during_debug_halt = embassy_nrf::wdt::HaltConfig::Pause;
            cfg
        });
        embassy_nrf::wdt::Watchdog::try_new::<_, 1>(wdt0, cfg)
    }};
}
pub(crate) use watchdog;

// The move-only HAL values stay constructed at their original call sites: this macro is only the
// board-owned input assignment and electrical policy, with no call frame or reordered init.
macro_rules! input_hardware {
    // The buttons, and whether Back is held now. The pull-up settles within microseconds.
    (buttons $p:ident) => {{
        use embassy_nrf::interrupt::InterruptExt as _;
        let back = embassy_nrf::gpio::Input::new($p.P1_08, embassy_nrf::gpio::Pull::Up);
        embassy_time::block_for(embassy_time::Duration::from_micros(100));
        let back_held = back.is_low();
        let buttons = obc_platform::ButtonInput::new(
            embassy_nrf::gpio::Input::new($p.P1_26, embassy_nrf::gpio::Pull::Up),
            embassy_nrf::gpio::Input::new($p.P1_09, embassy_nrf::gpio::Pull::Up),
            embassy_nrf::gpio::Input::new($p.P0_05, embassy_nrf::gpio::Pull::Up),
            back,
        );
        embassy_nrf::interrupt::SWI01.set_priority(embassy_nrf::interrupt::Priority::P3);
        (buttons, back_held)
    }};
    (uart $p:ident, $rx_buf:expr, $tx_buf:expr) => {
        embassy_nrf::buffered_uarte::BufferedUarte::new(
            $p.SERIAL20,
            $p.P1_17,
            $p.P1_16,
            $crate::board::UartIrqs,
            embassy_nrf::uarte::Config::default(),
            $rx_buf,
            $tx_buf,
        )
    };
    (sensors $p:ident, $tx_buf:expr) => {{
        use embassy_nrf::interrupt::InterruptExt as _;
        let mut config = embassy_nrf::twim::Config::default();
        config.frequency = embassy_nrf::twim::Frequency::K400;
        config.sda_pullup = true;
        config.scl_pullup = true;
        let twim =
            embassy_nrf::twim::Twim::new($p.SERIAL22, $crate::board::SensorIrqs, $p.P1_04, $p.P1_03, config, $tx_buf);
        embassy_nrf::interrupt::SERIAL22.set_priority(embassy_nrf::interrupt::Priority::P3);
        let txready = embassy_nrf::gpio::Input::new($p.P1_05, embassy_nrf::gpio::Pull::Down);
        (twim, txready)
    }};
}
pub(crate) use input_hardware;

// Move-only radio values expand at their original point, with no call frame or reordered init.
macro_rules! radio_hardware {
    ($p:ident) => {
        (
            nrf_sdc::mpsl::Peripherals::new(
                $p.GRTC_CH7,
                $p.GRTC_CH8,
                $p.GRTC_CH9,
                $p.GRTC_CH10,
                $p.GRTC_CH11,
                $p.TIMER10,
                $p.TIMER20,
                $p.TEMP,
                $p.PPI10_CH0,
                $p.PPI20_CH1,
                $p.PPIB11_CH0,
                $p.PPIB21_CH0,
            ),
            nrf_sdc::Peripherals::new(
                $p.PPI00_CH1,
                $p.PPI00_CH3,
                $p.PPI10_CH1,
                $p.PPI10_CH2,
                $p.PPI10_CH3,
                $p.PPI10_CH4,
                $p.PPI10_CH5,
                $p.PPI10_CH6,
                $p.PPI10_CH7,
                $p.PPI10_CH8,
                $p.PPI10_CH9,
                $p.PPI10_CH10,
                $p.PPI10_CH11,
                $p.PPIB00_CH1,
                $p.PPIB00_CH2,
                $p.PPIB00_CH3,
                $p.PPIB10_CH1,
                $p.PPIB10_CH2,
                $p.PPIB10_CH3,
            ),
        )
    };
}
pub(crate) use radio_hardware;
