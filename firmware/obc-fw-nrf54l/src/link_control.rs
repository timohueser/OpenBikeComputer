//! Link-control state that does not live in the flat store: RRAM-backed settings, and the
//! bond and config hand-off.
//!
//! Route, trip, ride, transfer and catalog state live in [`crate::flat_store`]. This module holds
//! config and bond state, and the on-glass DFU request hand-off.

use core::sync::atomic::{AtomicBool, AtomicU16, Ordering};

use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use obc_app::settings::DeviceName;
use obc_app::Settings;
use obc_ports::SettingsStore;

use crate::SharedSettings;

/// Wakes the event-driven ride loop for the remaining BLE control-plane hand-offs. Catalog movement
/// has its own flat-store commit edge.
static CONTROL_WAKE: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// The ride loop's wake arm for a posted DFU request or clock update.
pub(crate) async fn wait_control_event() {
    CONTROL_WAKE.wait().await
}

use obc_link::flat::wire::PackageRef;

static INSTALL_REQUEST: Signal<CriticalSectionRawMutex, PackageRef> = Signal::new();

/// The busy detail that refuses every install request on a boot that never runs the ride loop, the
/// one taker of a request. `0` accepts.
static INSTALL_REFUSAL: AtomicU16 = AtomicU16::new(0);

/// Refuse every install request of this boot with `detail`. Raised before USB starts, so no request
/// is accepted that nothing would take.
pub(crate) fn refuse_installs(detail: u16) {
    INSTALL_REFUSAL.store(detail, Ordering::Relaxed);
}

pub(crate) fn request_install(package: PackageRef) -> Result<(), obc_link::flat::Refusal> {
    use obc_link::flat::{wire::detail, ErrorCode, Refusal};
    let refusal = INSTALL_REFUSAL.load(Ordering::Relaxed);
    if refusal != 0 {
        return Err(Refusal::new(ErrorCode::Busy, refusal));
    }
    if crate::dfu::unkept() {
        return Err(Refusal::new(ErrorCode::Busy, detail::busy::UNKEPT));
    }
    if crate::link::recording() || INSTALL_REQUEST.signaled() {
        return Err(Refusal::plain(ErrorCode::Busy));
    }
    INSTALL_REQUEST.signal(package);
    CONTROL_WAKE.signal(());
    Ok(())
}

pub(crate) fn open_install_request(
    app: &mut obc_app::App,
) -> Option<(obc_app::device_core::OperationToken<obc_app::device_core::DfuTag>, PackageRef)> {
    if !INSTALL_REQUEST.signaled() {
        return None;
    }
    let scan = app.open_remote_dfu_check()?;
    Some((scan, INSTALL_REQUEST.try_take()?))
}

// Settings are the one thing both thread-mode planes edit: the ride loop, through the on-device
// Settings screens, and the BLE Config write. The RRAM blob behind `SharedSettings.settings` is the
// single source of truth, and these two flags carry a change across the plane boundary so neither
// cache goes stale, and so the ride loop's change-detection save cannot clobber a BLE write.
//
// `Relaxed` is enough: both planes are cooperative futures on the one executor, and a settings
// change is idempotent, so the worst case is a flag observed one pass late.

/// Raised by a BLE Config write ([`LinkControl::apply_config`]); the ride loop drains it and
/// reloads the BLE-owned fields (units + name) into the live `App` settings before its next
/// change-detection save, so the phone's write reaches the UI same-session and is never clobbered.
static BLE_CONFIG_WRITTEN: AtomicBool = AtomicBool::new(false);

/// Raised by the RRAM store after a settings write; the BLE plane drains it
/// and refreshes the [`LinkControl`] config cache from RRAM before serving a Config read (or the
/// advertised name), so a read after an on-device units change is fresh without a reboot.
static DEVICE_SETTINGS_CHANGED: AtomicBool = AtomicBool::new(false);
static ADVERTISED_NAME_CHANGED: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// The ride loop's cue to reload BLE-written settings before its next save (see
/// [`BLE_CONFIG_WRITTEN`]). `true` at most once per BLE Config write; drains on read.
pub(crate) fn take_ble_config_written() -> bool {
    BLE_CONFIG_WRITTEN.swap(false, Ordering::Relaxed)
}

/// A successful settings write invalidates the config cache and a changed name wakes advertising.
pub(crate) fn mark_device_settings_changed(renamed: bool) {
    DEVICE_SETTINGS_CHANGED.store(true, Ordering::Relaxed);
    if renamed {
        ADVERTISED_NAME_CHANGED.signal(());
    }
}

/// A persisted rename restarts active advertising with the new name.
pub(crate) async fn wait_advertised_name_change() {
    ADVERTISED_NAME_CHANGED.wait().await;
}

// A `setClock` command must not touch `App` from the BLE plane. Like the other crossings, the
// validated `(utc_unix, offset_min)` is stashed here and the ride loop drains it into
// `App::stamp_clock_ble`, which sets and persists the offset and marks the clock trusted. A
// data-carrying `Signal` is level and last-write-wins, so a reconnect that re-sends before the loop
// drains supersedes the pending value, and the payload rides in the signal itself, so there is no
// torn read of two separate atomics.

/// A validated BLE `setClock`, posted by the command handler and drained once by the ride loop. It
/// coalesces: a second connect's clock supersedes an undrained one.
static BLE_CLOCK_SET: Signal<CriticalSectionRawMutex, (u32, i16)> = Signal::new();

/// Post a validated `setClock`. It wakes a parked ride loop through [`CONTROL_WAKE`], so the home
/// screen's clock jumps promptly.
pub(crate) fn post_ble_clock(utc: u32, offset_min: i16) {
    BLE_CLOCK_SET.signal((utc, offset_min));
    CONTROL_WAKE.signal(());
}

/// The ride loop's cue to stamp the wall clock from a BLE `setClock`, or `None` when none is pending
/// (drains on read).
pub(crate) fn take_ble_clock() -> Option<(u32, i16)> {
    BLE_CLOCK_SET.try_take()
}

pub struct LinkControl {
    /// The persisted settings, loaded once at boot: the config plane's read and modify cache. The
    /// RRAM store is not owned here — it lives in the shared [`SharedSettings`] both planes lock,
    /// which each method takes as a parameter. Keeping only this cache here lets the
    /// BLE planes hold it through a `RefCell`, never across an `await`, while the card is locked
    /// separately per call.
    settings: Settings,
}

impl LinkControl {
    /// The empty control-plane cache, with no settings read; [`hydrate`](Self::hydrate) fills it in
    /// place. A const initializer keeps the boot path allocation-free.
    pub const EMPTY: LinkControl = LinkControl { settings: Settings::DEFAULT };

    /// Mount-time fill of an [`EMPTY`](Self::EMPTY) store, in place: load settings only.
    pub fn hydrate(&mut self, shared: &mut SharedSettings) {
        self.settings = shared.settings.load().unwrap_or_default();
    }

    /// The current settings (the config read + the advertised-name source).
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Apply a validated Config write: persist the name and units through the RRAM store. The name
    /// is stored verbatim, and an empty name clears back to the factory name.
    ///
    /// The cache is updated from the fresh RRAM blob rather than from its two edited fields, because
    /// an on-device change may have landed since this cache was last synced. Then
    /// [`BLE_CONFIG_WRITTEN`] is raised, so the ride loop reloads the units and name into the live
    /// `App` copy before its next save and the phone's write cannot be clobbered.
    pub fn apply_config(&mut self, shared: &mut SharedSettings, name: &str, units: u8) {
        // Start from the current persisted truth so an on-device edit racing this write isn't dropped.
        // A blank store is a factory-fresh device, so a phone write cannot skip first-use setup.
        self.settings = shared.settings.load().unwrap_or(obc_app::Settings::FACTORY);
        self.settings.device_name = DeviceName::from_str_lossy(name);
        self.settings.units = if units == 1 { obc_app::Units::Imperial } else { obc_app::Units::Metric };

        // The BLE plane persists its owned fields directly, best-effort: the store logs a write
        // failure internally and the phone re-asserts config on reconnect, so there is no App-side
        // revision to retry here.
        let _ = shared.settings.save(&self.settings);
        BLE_CONFIG_WRITTEN.store(true, Ordering::Relaxed);
    }

    /// Refresh the config cache from RRAM if the ride loop flagged an on-device settings change:
    /// the device-to-phone half of coherence. The BLE plane calls it before it reads the config
    /// cache, so a read after an on-device change serves fresh values without a reboot. It is one
    /// relaxed load when nothing changed.
    pub fn refresh_settings_if_changed(&mut self, shared: &mut SharedSettings) {
        if DEVICE_SETTINGS_CHANGED.swap(false, Ordering::Relaxed) {
            self.settings = shared.settings.load().unwrap_or_default();
        }
    }

    // The single bonded peer lives in the same RRAM settings carve as the config. These delegate to
    // the RRAM store, so the BLE plane reaches the bond through its one `RefCell<LinkControl>`.

    /// The stored bond (LTK + peer identity/IRK), or `None` for open pairing.
    pub fn load_bond(&mut self, shared: &mut SharedSettings) -> Option<trouble_host::prelude::BondInformation> {
        shared.settings.load_bond()
    }

    /// Persist the single bond — a fresh pairing replaces it (single-peer policy).
    pub fn save_bond(&mut self, shared: &mut SharedSettings, bond: &trouble_host::prelude::BondInformation) {
        shared.settings.save_bond(bond);
    }

    /// Forget the stored bond, because the peer signalled it lost its keys, so the next contact
    /// re-pairs.
    pub fn clear_bond(&mut self, shared: &mut SharedSettings) -> Result<(), obc_app::ble::BondError> {
        shared.settings.clear_bond()
    }
}
