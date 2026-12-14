//! The cycling-sensor GATT codecs, with the byte layouts spelled out by hand. Short and garbled
//! frames must give `None` and never panic.

use obc_ble::{
    classify_advertisement, parse_battery_level, parse_csc_measurement, parse_hr_measurement, parse_power_measurement,
    power_crank_feeds_cadence, AdvMatch, CrankCadence, CrankRevs, CscSample, HrSample, PowerSample, SensorActivity,
    SensorKind, UUID_BATTERY_LEVEL, UUID_BATTERY_SERVICE, UUID_CSC_MEASUREMENT, UUID_CSC_SERVICE,
    UUID_CYCLING_POWER_MEASUREMENT, UUID_CYCLING_POWER_SERVICE, UUID_HEART_RATE_SERVICE, UUID_HR_MEASUREMENT,
};

#[test]
fn the_switch_parks_sensors_and_the_scan_list_discovers() {
    use SensorActivity::*;
    for (enabled, discovery, activity) in
        [(false, false, Park), (false, true, Park), (true, true, Discover), (true, false, Connect)]
    {
        assert_eq!(SensorActivity::of(enabled, discovery), activity, "enabled {enabled}, discovery {discovery}");
    }
}

#[test]
fn uuid_constants() {
    assert_eq!(UUID_HEART_RATE_SERVICE, 0x180D);
    assert_eq!(UUID_CYCLING_POWER_SERVICE, 0x1818);
    assert_eq!(UUID_CSC_SERVICE, 0x1816);
    assert_eq!(UUID_BATTERY_SERVICE, 0x180F);
    assert_eq!(UUID_HR_MEASUREMENT, 0x2A37);
    assert_eq!(UUID_CYCLING_POWER_MEASUREMENT, 0x2A63);
    assert_eq!(UUID_CSC_MEASUREMENT, 0x2A5B);
    assert_eq!(UUID_BATTERY_LEVEL, 0x2A19);
}

/// Every strict prefix of a frame that ends with its last declared field is refused, and bytes
/// after that field change nothing.
fn assert_parses_exactly<T: PartialEq + core::fmt::Debug>(parse: fn(&[u8]) -> Option<T>, frame: &[u8], want: T) {
    for n in 0..frame.len() {
        assert_eq!(parse(&frame[..n]), None, "prefix {n} of {frame:02X?}");
    }
    assert_eq!(parse(frame).as_ref(), Some(&want), "{frame:02X?}");
    let mut longer = frame.to_vec();
    longer.extend_from_slice(&[0xA5; 3]);
    assert_eq!(parse(&longer), Some(want), "trailing bytes after {frame:02X?}");
}

#[test]
fn hr_frames_of_every_flag_byte() {
    for flags in 0..=u8::MAX {
        for bpm in [0u16, 72, 255, 320, u16::MAX] {
            let wide = flags & 1 != 0;
            let mut frame = vec![flags];
            if wide {
                frame.extend_from_slice(&bpm.to_le_bytes());
            } else {
                frame.push(bpm as u8);
            }
            let want = HrSample {
                bpm: if wide { bpm } else { bpm & 0xFF },
                contact: (flags & 0b100 != 0).then_some(flags & 0b010 != 0),
            };
            assert_parses_exactly(parse_hr_measurement, &frame, want);
        }
    }
}

#[test]
fn hr_rr_bearing_frame_from_garmin_capture() {
    // A real Garmin HRM frame: flags 0x16 = status, supported and RR present, 8-bit bpm 65, then
    // two u16 RR intervals this crate ignores.
    let frame = [0x16, 0x41, 0x24, 0x03, 0x18, 0x03];
    assert_eq!(parse_hr_measurement(&frame), Some(HrSample { bpm: 65, contact: Some(true) }));
}

#[test]
fn power_frames_of_every_flag_word() {
    let crank = CrankRevs { revs: 777, event_time_1024: 4096 };
    // The low byte holds every field this parser skips or reads; the high byte only flags fields
    // after the crank data.
    for flags in (0..=u8::MAX as u16).chain([0x0100, 0x8020, 0xFFFF]) {
        for watts in [-30i16, 0, 250, i16::MIN, i16::MAX] {
            let mut frame = flags.to_le_bytes().to_vec();
            frame.extend_from_slice(&watts.to_le_bytes());
            for (bit, len) in [(0, 1), (2, 2), (4, 6)] {
                if flags & (1 << bit) != 0 {
                    frame.extend(core::iter::repeat_n(0xEE, len));
                }
            }
            let has_crank = flags & (1 << 5) != 0;
            if has_crank {
                frame.extend_from_slice(&crank.revs.to_le_bytes());
                frame.extend_from_slice(&crank.event_time_1024.to_le_bytes());
            }
            assert_parses_exactly(
                parse_power_measurement,
                &frame,
                PowerSample { watts, crank: has_crank.then_some(crank) },
            );
        }
    }
}

#[test]
fn csc_frames_of_every_flag_byte() {
    let crank = CrankRevs { revs: 200, event_time_1024: 1500 };
    for flags in 0..=u8::MAX {
        let mut frame = vec![flags];
        if flags & 0b01 != 0 {
            frame.extend_from_slice(&65_536u32.to_le_bytes());
            frame.extend_from_slice(&800u16.to_le_bytes());
        }
        let has_crank = flags & 0b10 != 0;
        if has_crank {
            frame.extend_from_slice(&crank.revs.to_le_bytes());
            frame.extend_from_slice(&crank.event_time_1024.to_le_bytes());
        }
        assert_parses_exactly(parse_csc_measurement, &frame, CscSample { crank: has_crank.then_some(crank) });
    }
}

#[test]
fn battery_level() {
    assert_eq!(parse_battery_level(&[0]), Some(0));
    assert_eq!(parse_battery_level(&[78]), Some(78));
    assert_eq!(parse_battery_level(&[100]), Some(100));
    assert_eq!(parse_battery_level(&[250]), Some(100)); // out-of-range clamps to 100
    assert_eq!(parse_battery_level(&[42, 0, 0]), Some(42)); // trailing bytes ignored
    assert_eq!(parse_battery_level(&[]), None);
}

fn crank(revs: u16, t: u16) -> CrankRevs {
    CrankRevs { revs, event_time_1024: t }
}

#[test]
fn cadence_steady_90_rpm() {
    // 3 revs over 2048 ticks (2 s) = 90 rpm.
    let mut c = CrankCadence::new();
    assert_eq!(c.update(crank(0, 0)), None);
    assert_eq!(c.update(crank(3, 2048)), Some(90));
    assert_eq!(c.update(crank(6, 4096)), Some(90));
    assert_eq!(c.update(crank(9, 6144)), Some(90));
}

#[test]
fn cadence_survives_counter_rollover() {
    for (first, next) in [(crank(65_534, 0), crank(1, 2048)), (crank(0, 65_534), crank(3, 2046))] {
        let mut c = CrankCadence::new();
        assert_eq!(c.update(first), None);
        assert_eq!(c.update(next), Some(90), "{first:?} to {next:?}");
    }
}

#[test]
fn cadence_coasting_returns_zero() {
    // The sensor keeps notifying with unchanged revs and a frozen event time.
    let mut c = CrankCadence::new();
    assert_eq!(c.update(crank(50, 5000)), None);
    assert_eq!(c.update(crank(50, 5000)), Some(0));
    assert_eq!(c.update(crank(50, 5000)), Some(0));
    // Pedalling resumes and computes against the coasting baseline.
    assert_eq!(c.update(crank(53, 7048)), Some(90));
}

#[test]
fn cadence_duplicate_event_holds() {
    let mut c = CrankCadence::new();
    assert_eq!(c.update(crank(10, 1000)), None);
    assert_eq!(c.update(crank(13, 1000)), None); // Δt == 0 with Δrevs > 0: hold the baseline
                                                 // The next good frame computes against the held baseline, revs 10 at t 1000.
    assert_eq!(c.update(crank(13, 3048)), Some(90));
}

#[test]
fn cadence_clamps_to_255() {
    let mut c = CrankCadence::new();
    assert_eq!(c.update(crank(0, 0)), None);
    // 100 revs over 1024 ticks (1 s) = 6000 rpm, clamped to 255.
    assert_eq!(c.update(crank(100, 1024)), Some(255));
}

/// Build one AD structure `[len][type][payload…]`.
fn ad(ty: u8, payload: &[u8]) -> Vec<u8> {
    let mut v = vec![(payload.len() + 1) as u8, ty];
    v.extend_from_slice(payload);
    v
}

#[test]
fn kind_uuid_mapping() {
    assert_eq!(SensorKind::HeartRate.service_uuid(), UUID_HEART_RATE_SERVICE);
    assert_eq!(SensorKind::HeartRate.measurement_uuid(), UUID_HR_MEASUREMENT);
    assert_eq!(SensorKind::Power.service_uuid(), UUID_CYCLING_POWER_SERVICE);
    assert_eq!(SensorKind::Power.measurement_uuid(), UUID_CYCLING_POWER_MEASUREMENT);
    assert_eq!(SensorKind::Cadence.service_uuid(), UUID_CSC_SERVICE);
    assert_eq!(SensorKind::Cadence.measurement_uuid(), UUID_CSC_MEASUREMENT);
}

#[test]
fn classify_hr_strap_with_complete_name() {
    // Flags (0x01), complete 16-bit UUID list with HR (0x03), complete local name (0x09).
    let mut adv = ad(0x01, &[0x06]);
    adv.extend(ad(0x03, &0x180Du16.to_le_bytes()));
    adv.extend(ad(0x09, b"Polar H10"));
    assert_eq!(classify_advertisement(&adv), Some(AdvMatch { kind: SensorKind::HeartRate, name: Some("Polar H10") }));
}

#[test]
fn classify_prefers_hr_over_power_over_cadence() {
    let mut all = Vec::new();
    all.extend(ad(0x03, &0x1816u16.to_le_bytes())); // CSC first on the wire
    all.extend(ad(0x03, &0x1818u16.to_le_bytes())); // then power
    all.extend(ad(0x03, &0x180Du16.to_le_bytes())); // then HR
    assert_eq!(classify_advertisement(&all).unwrap().kind, SensorKind::HeartRate);

    // A power meter that also exposes CSC crank data is Power, not Cadence.
    let mut pm = Vec::new();
    pm.extend(ad(0x02, &0x1816u16.to_le_bytes()));
    pm.extend(ad(0x02, &0x1818u16.to_le_bytes()));
    assert_eq!(classify_advertisement(&pm).unwrap().kind, SensorKind::Power);

    // A pure CSC sensor is Cadence.
    let csc = ad(0x03, &0x1816u16.to_le_bytes());
    assert_eq!(classify_advertisement(&csc).unwrap().kind, SensorKind::Cadence);
}

#[test]
fn classify_uuid_list_with_multiple_entries() {
    // One 0x03 structure carrying two UUIDs: an unrelated one then power.
    let mut payload = Vec::new();
    payload.extend_from_slice(&0x180Fu16.to_le_bytes()); // battery service (ignored)
    payload.extend_from_slice(&0x1818u16.to_le_bytes()); // power
    let adv = ad(0x03, &payload);
    assert_eq!(classify_advertisement(&adv).unwrap().kind, SensorKind::Power);
}

#[test]
fn classify_prefers_complete_name_over_shortened() {
    // The shortened name comes first; the complete one wins whatever the order.
    let mut adv = ad(0x08, b"Wahoo");
    adv.extend(ad(0x03, &0x1818u16.to_le_bytes()));
    adv.extend(ad(0x09, b"Wahoo KICKR"));
    assert_eq!(classify_advertisement(&adv).unwrap().name, Some("Wahoo KICKR"));

    // Only a shortened name: it is used.
    let mut short = ad(0x03, &0x180Du16.to_le_bytes());
    short.extend(ad(0x08, b"HRM"));
    assert_eq!(classify_advertisement(&short).unwrap().name, Some("HRM"));
}

#[test]
fn classify_no_sensor_service_is_none() {
    // Flags, a name, and only the battery service: not a sensor to pair with.
    let mut adv = ad(0x01, &[0x06]);
    adv.extend(ad(0x03, &0x180Fu16.to_le_bytes()));
    adv.extend(ad(0x09, b"Some Phone"));
    assert_eq!(classify_advertisement(&adv), None);
    assert_eq!(classify_advertisement(&[]), None);
    assert_eq!(classify_advertisement(&[0x00]), None);
}

#[test]
fn classify_tolerates_truncation() {
    // A structure that claims more bytes than remain ends the walk, but the HR service seen before
    // the runt is still reported.
    let mut adv = ad(0x03, &0x180Du16.to_le_bytes());
    adv.push(0x05); // len=5 but no bytes follow
    adv.push(0x09);
    let m = classify_advertisement(&adv).unwrap();
    assert_eq!(m.kind, SensorKind::HeartRate);

    // An invalid-UTF8 name gives a match with no name, not an error.
    let mut bad = ad(0x03, &0x180Du16.to_le_bytes());
    bad.extend(ad(0x09, &[0xFF, 0xFE, 0x80]));
    assert_eq!(classify_advertisement(&bad), Some(AdvMatch { kind: SensorKind::HeartRate, name: None }));
}

#[test]
fn classify_advertisement_uses_only_complete_fields() {
    let mut adv = ad(0x01, &[0x06]);
    adv.extend(ad(0x03, &0x180Du16.to_le_bytes()));
    let hr_end = adv.len();
    adv.extend(ad(0x02, &0x1818u16.to_le_bytes()));
    adv.extend(ad(0x09, b"Sensor XYZ"));
    for n in 0..=adv.len() {
        let expected = (n >= hr_end)
            .then_some(AdvMatch { kind: SensorKind::HeartRate, name: (n == adv.len()).then_some("Sensor XYZ") });
        assert_eq!(classify_advertisement(&adv[..n]), expected, "prefix len {n}");
    }
}

#[test]
fn cadence_arbitration_dedicated_wins() {
    // A saved dedicated cadence sensor takes the quantity.
    assert!(!power_crank_feeds_cadence(true));
    // With none saved, the power meter's crank data fills it.
    assert!(power_crank_feeds_cadence(false));
}
