//! The simulator's [`LocationSource`]: a manually-set fix the control panel edits, mirroring the
//! device's GPS driver through the same trait and the same `Fix`.

use obc_ports::{Fix, LocationSource};

/// A location source backed by a single overridable fix, written via the setters.
pub struct SimLocationSource {
    fix: Option<Fix>,
}

impl SimLocationSource {
    pub fn new(fix: Option<Fix>) -> Self {
        SimLocationSource { fix }
    }

    /// The current fix, which the control panel displays and seeds its widgets from.
    pub fn current(&self) -> Option<Fix> {
        self.fix
    }

    /// Move the simulated user to `(lat, lon)` microdegrees, keeping course and speed, or starting
    /// a stationary fix when there was none.
    pub fn set_position(&mut self, lat: i32, lon: i32) {
        match &mut self.fix {
            Some(f) => {
                f.lat = lat;
                f.lon = lon;
            }
            None => self.fix = Some(Fix::at(lat, lon)),
        }
    }

    /// Set or clear the simulated course over ground in degrees clockwise from north. A stationary
    /// manual fix clears it so the compass, rather than a stale GPS course, owns heading.
    pub fn set_course(&mut self, deg: Option<f32>) {
        if let Some(f) = &mut self.fix {
            f.course = deg;
        }
    }
}

impl LocationSource for SimLocationSource {
    // Returns the same fix on every poll, and not the fresh-fix cadence a real sensor follows.
    // The manual panel is a position override for free-roaming, not a ride-recording source: a
    // stationary user books no distance and a drag reads as a dropped teleport. Ride recording
    // exercises the fresh-fix path through the GPX player.
    fn poll(&mut self) -> Option<Fix> {
        self.fix
    }
}
