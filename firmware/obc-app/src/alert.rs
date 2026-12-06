//! Device failures. Producers raise them into one [`Alerts`] set per pass; the warning card and the
//! cues read that set.

/// A device failure the rider must know about. The device stays usable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alert {
    /// The GPS module is not answering on the sensor bus.
    NoGps,
    /// The barometric altimeter is not answering on the sensor bus.
    NoAltimeter,
    /// The compass / IMU is not answering on the sensor bus.
    NoCompass,
    /// A ride-log write did not happen while a ride records, so this ride's log is incomplete.
    RecordingFailed,
    /// The boot recovery found an incomplete ride log. Nothing records now.
    RideRecoveredIncomplete,
    /// A settings write did not reach the persistent store. The value stays live in RAM and the
    /// app retries, so only durability is at risk.
    SettingsNotSaved,
    /// The card transport latched off: enough operations failed in a row that the device stopped
    /// attempting the card. It probes the card again on a cool-down.
    StorageLost,
    /// A fault or a watchdog reset cut a recording ride, and the ride continued by itself.
    Restarted,
    /// The route the ride followed before the restart could not be selected again.
    RouteNotRestored,
}

// `RouteNotRestored` is the last variant, so this holds every alert inside `Alerts`.
const _: () = assert!((Alert::RouteNotRestored as u32) < u16::BITS, "every alert is one bit of `Alerts`");

/// A set of alerts. A raise never displaces what is already raised.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Alerts(u16);

impl Alerts {
    pub const NONE: Alerts = Alerts(0);

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, alert: Alert) -> bool {
        self.0 & 1 << alert as u8 != 0
    }

    /// The alerts here that are not in `seen`.
    pub const fn without(self, seen: Alerts) -> Alerts {
        Alerts(self.0 & !seen.0)
    }

    pub fn raise(&mut self, alerts: impl Into<Alerts>) {
        self.0 |= alerts.into().0;
    }

    pub fn take(&mut self) -> Alerts {
        core::mem::replace(self, Alerts::NONE)
    }
}

impl From<Alert> for Alerts {
    fn from(alert: Alert) -> Alerts {
        Alerts(1 << alert as u8)
    }
}
