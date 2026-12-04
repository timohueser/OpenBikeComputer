use obc_ble::radio_policy::{RadioPolicy, SensorActivity};

#[test]
fn closing_discovery_while_switched_off_does_not_queue_a_scan() {
    let mut policy = RadioPolicy::new(true);
    policy.set_discovery(true);
    assert_eq!(policy.sensor_activity(), SensorActivity::Discover);

    policy.set_enabled(false);
    assert_eq!(policy.sensor_activity(), SensorActivity::Park, "a live scan must stop");
    policy.set_discovery(true);
    assert_eq!(policy.sensor_activity(), SensorActivity::Park, "a repeated request cannot bypass the switch");
    policy.set_discovery(false);
    policy.set_enabled(true);
    assert_eq!(policy.sensor_activity(), SensorActivity::Connect, "closing the list releases the initiator");
}

#[test]
fn switching_on_resumes_a_requested_scan() {
    let mut policy = RadioPolicy::new(false);
    policy.set_discovery(true);
    assert_eq!(policy.sensor_activity(), SensorActivity::Park);
    policy.set_enabled(true);
    assert!(policy.enabled());
    assert_eq!(policy.sensor_activity(), SensorActivity::Discover);
}
