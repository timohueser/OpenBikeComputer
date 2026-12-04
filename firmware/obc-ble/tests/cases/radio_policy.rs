use obc_ble::radio_policy::{RadioPolicy, SensorActivity, UsbEvent};

#[test]
fn only_an_awake_configured_host_parks_the_radio() {
    let mut policy = RadioPolicy::new(true);
    assert!(policy.enabled(), "power alone sends no event");

    policy.on_usb(UsbEvent::Configured(true));
    assert!(!policy.enabled());
    policy.on_usb(UsbEvent::Suspended(true));
    assert!(policy.enabled(), "a sleeping computer is a charger");
    policy.on_usb(UsbEvent::Suspended(false));
    assert!(!policy.enabled(), "a resume returns to the configured state");

    policy.on_usb(UsbEvent::Configured(false));
    assert!(policy.enabled());

    for detach_while_suspended in [false, true] {
        policy.on_usb(UsbEvent::Configured(true));
        policy.on_usb(UsbEvent::Suspended(detach_while_suspended));
        policy.on_usb(UsbEvent::Detached);
        assert!(policy.enabled());
        policy.on_usb(UsbEvent::Suspended(false));
        assert!(policy.enabled(), "a reset or an unplug ends the configuration");
    }
}

#[test]
fn discovery_waits_for_permission_and_resumes_after_usb() {
    let mut policy = RadioPolicy::new(true);
    policy.set_discovery(true);
    assert_eq!(policy.sensor_activity(), SensorActivity::Discover);

    policy.on_usb(UsbEvent::Configured(true));
    assert_eq!(policy.sensor_activity(), SensorActivity::Park, "a live scan must stop");
    policy.set_discovery(true);
    assert_eq!(policy.sensor_activity(), SensorActivity::Park, "a repeated request cannot bypass USB");

    policy.on_usb(UsbEvent::Detached);
    assert_eq!(policy.sensor_activity(), SensorActivity::Discover);
    policy.set_discovery(false);
    assert_eq!(policy.sensor_activity(), SensorActivity::Connect, "closing the list releases the initiator");
}

#[test]
fn closing_discovery_while_inhibited_does_not_queue_a_scan() {
    let mut policy = RadioPolicy::new(true);
    policy.set_discovery(true);
    policy.on_usb(UsbEvent::Configured(true));
    policy.set_discovery(false);
    policy.on_usb(UsbEvent::Detached);
    assert_eq!(policy.sensor_activity(), SensorActivity::Connect);

    policy.set_enabled(false);
    policy.set_discovery(true);
    assert_eq!(policy.sensor_activity(), SensorActivity::Park);
    policy.set_discovery(false);
    policy.set_enabled(true);
    assert_eq!(policy.sensor_activity(), SensorActivity::Connect);
}

#[test]
fn rider_switch_and_usb_each_veto_discovery_and_connections() {
    let mut policy = RadioPolicy::new(false);
    for discovery in [false, true] {
        policy.set_discovery(discovery);
        assert_eq!(policy.sensor_activity(), SensorActivity::Park);
        policy.on_usb(UsbEvent::Configured(true));
        policy.set_enabled(true);
        assert_eq!(policy.sensor_activity(), SensorActivity::Park, "enabling Bluetooth cannot override USB");
        policy.set_enabled(false);
        policy.on_usb(UsbEvent::Detached);
        assert_eq!(policy.sensor_activity(), SensorActivity::Park, "unplugging cannot override the rider");
    }
    policy.set_enabled(true);
    assert!(policy.enabled());
    assert_eq!(policy.sensor_activity(), SensorActivity::Discover);
}
