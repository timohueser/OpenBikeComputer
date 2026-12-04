//! Radio permission and sensor discovery intent, independent of controller execution.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensorActivity {
    Park,
    Discover,
    Connect,
}

#[derive(Clone, Copy)]
pub struct RadioPolicy {
    enabled: bool,
    discovery: bool,
}

impl RadioPolicy {
    pub const fn new(enabled: bool) -> Self {
        Self { enabled, discovery: false }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn set_discovery(&mut self, requested: bool) {
        self.discovery = requested;
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Discovery repeats while requested. The rider's switch suspends that intent; closing the
    /// scan list removes it, including while the switch is off.
    pub fn sensor_activity(&self) -> SensorActivity {
        if !self.enabled {
            SensorActivity::Park
        } else if self.discovery {
            SensorActivity::Discover
        } else {
            SensorActivity::Connect
        }
    }
}
