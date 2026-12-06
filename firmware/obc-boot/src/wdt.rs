//! The watchdog runs on every boot (`obcu-update.md` §4.2). The bootloader starts WDT0 at entry, or
//! adopts it when a warm reset carried the app's dog over, and pets it through every wait except
//! the park.

use embassy_nrf::peripherals::WDT0;
use embassy_nrf::{wdt, Peri};

/// Starts WDT0 or adopts the live one. Both images adopt the live configuration, so they need not
/// agree on it; this one only starts a stopped dog. `None` only when a live dog has another
/// handle count: it cannot be fed, so it fires once and the next entry starts it clean.
pub fn start(wdt0: Peri<'static, WDT0>) -> Option<wdt::WatchdogHandle> {
    let live = wdt::Config::try_new(&wdt0);
    #[cfg(feature = "rtt")]
    defmt::info!("obc-boot: WDT {=str}", if live.is_some() { "adopted" } else { "started" });
    let config = live.unwrap_or_else(|| {
        let mut cfg = wdt::Config::default();
        cfg.timeout_ticks = obc_dfu::WDT_TIMEOUT_TICKS;
        cfg.action_during_sleep = wdt::SleepConfig::Run;
        cfg.action_during_debug_halt = wdt::HaltConfig::Pause;
        cfg
    });
    wdt::Watchdog::try_new::<_, 1>(wdt0, config).ok().map(|(_, [handle])| handle)
}
