//! Radio permission and sensor discovery intent, independent of controller execution.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensorActivity {
    Park,
    Discover,
    Connect,
}

/// What the USB device stack reports about its host. VBUS alone is no event: a power bank or a
/// charger never configures the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsbEvent {
    /// The host set a configuration (`true`) or set configuration 0 (`false`).
    Configured(bool),
    /// The bus entered (`true`) or left (`false`) suspend. A resume returns to the configuration
    /// the host set before.
    Suspended(bool),
    /// A bus reset or the loss of VBUS: the host's configuration is gone.
    Detached,
}

#[derive(Clone, Copy)]
pub struct RadioPolicy {
    enabled: bool,
    usb_configured: bool,
    usb_suspended: bool,
    discovery: bool,
}

impl RadioPolicy {
    pub const fn new(enabled: bool) -> Self {
        Self { enabled, usb_configured: false, usb_suspended: false, discovery: false }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn on_usb(&mut self, event: UsbEvent) {
        match event {
            UsbEvent::Configured(configured) => self.usb_configured = configured,
            UsbEvent::Suspended(suspended) => self.usb_suspended = suspended,
            UsbEvent::Detached => {
                self.usb_configured = false;
                self.usb_suspended = false;
            }
        }
    }

    pub fn set_discovery(&mut self, requested: bool) {
        self.discovery = requested;
    }

    /// The radio parks while an awake host has configured the device. A suspended bus moves no
    /// data, so a sleeping computer is a charger and the radio runs.
    pub fn enabled(&self) -> bool {
        self.enabled && !(self.usb_configured && !self.usb_suspended)
    }

    /// Discovery repeats while requested. Permission withdrawal suspends that intent;
    /// closing the scan list removes it, including while the radio is inhibited.
    pub fn sensor_activity(&self) -> SensorActivity {
        if !self.enabled() {
            SensorActivity::Park
        } else if self.discovery {
            SensorActivity::Discover
        } else {
            SensorActivity::Connect
        }
    }
}
