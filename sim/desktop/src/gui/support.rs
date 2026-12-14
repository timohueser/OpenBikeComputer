use obc_app::device_core::PlatformSupport;

/// What the desktop simulator implements: it bonds like the device, so the pairing screens match.
pub(crate) const SIM_SUPPORT: PlatformSupport = PlatformSupport { bonding: true };
