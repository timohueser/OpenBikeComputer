//! The small decoders, one selector byte each: the BLE descriptors and sensor profiles, the
//! settings blob and the arm marker in RRAM, and the GPS and sensor chips.

use obc_app::dfu::{decode_arm_marker, encode_arm_marker, ArmMarker, ARM_MARKER_LEN};
use obc_app::settings::{self, Settings};
use obc_ble::sensors::{
    classify_advertisement, parse_battery_level, parse_csc_measurement, parse_hr_measurement, parse_power_measurement,
    CrankCadence,
};
use obc_ble::{Config, SetClock};
use obc_sensors::{bmp581, icm20948, ubx};

use crate::Input;

pub fn run(data: &[u8]) {
    let mut input = Input(data);
    match input.u8() % 8 {
        0 => descriptors(input.rest()),
        1 => ble_sensors(&mut input),
        2 => settings_blob(input.rest(), None),
        3 => {
            let payload_len = input.u8() as usize;
            settings_blob(input.rest(), Some(payload_len));
        }
        4 => arm_marker(input.rest(), false),
        5 => arm_marker(input.rest(), true),
        6 => gps(&mut input),
        _ => chips(input.rest()),
    }
}

fn descriptors(bytes: &[u8]) {
    let _ = SetClock::decode(bytes);
    if let Some(config) = Config::decode(bytes) {
        let mut out = [0u8; 128];
        let n = config.encode(&mut out).expect("a decoded config fits the buffer it came from");
        assert_eq!(Config::decode(&out[..n]), Some(config));
    }
}

/// Each notification is a length byte and that many bytes, so one input carries a sequence and
/// the cadence state sees more than one crank reading, as it does behind a connected sensor.
fn ble_sensors(input: &mut Input<'_>) {
    let mut cadence = CrankCadence::new();
    while !input.0.is_empty() {
        let len = input.u8() as usize;
        let frame = input.take(len);
        let _ = classify_advertisement(frame);
        let _ = parse_hr_measurement(frame);
        let _ = parse_battery_level(frame);
        let power = parse_power_measurement(frame).and_then(|sample| sample.crank);
        let csc = parse_csc_measurement(frame).and_then(|sample| sample.crank);
        for crank in [power, csc].into_iter().flatten() {
            let _ = cadence.update(crank);
        }
    }
}

/// CRC-16/CCITT-FALSE, as `obc-app` frames the settings blob and the arm marker.
fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0xFFFFu16;
    for &byte in data {
        crc ^= (byte as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 { (crc << 1) ^ 0x1021 } else { crc << 1 };
        }
    }
    crc
}

/// `seal` is the payload length to stamp the CRC behind. Each stored version has its own length,
/// so the input names it; a wrong guess is one more blob that the CRC rejects.
fn settings_blob(bytes: &[u8], seal: Option<usize>) {
    let mut blob = bytes.to_vec();
    if let Some(payload_len) = seal {
        if payload_len + 2 <= blob.len() {
            let crc = crc16(&blob[..payload_len]);
            blob[payload_len..payload_len + 2].copy_from_slice(&crc.to_le_bytes());
        }
    }
    if let Some(decoded) = settings::decode(&blob) {
        // What the device saves must load as what it loaded, or the settings drift at each boot.
        assert_eq!(settings::decode(&settings::encode(&decoded)), Some(decoded));
    }
}

fn arm_marker(bytes: &[u8], sealed: bool) {
    let mut slot = bytes.to_vec();
    if sealed && slot.len() >= ARM_MARKER_LEN {
        let crc = crc16(&slot[..44]);
        slot[44..46].copy_from_slice(&crc.to_le_bytes());
    }
    if let Some(marker) = decode_arm_marker(&slot) {
        assert_eq!(decode_arm_marker(&encode_arm_marker(&marker)), Some(marker));
    }
}

/// The accumulator of `sensor_task` in the board crate.
const ACC_CAP: usize = 300;

/// The board's GPS loop: each read lands behind the bytes that are still waiting, the stream
/// parser takes what is complete, and a full buffer with no frame is noise. `sealed` wraps each
/// read in a UBX frame, so the bytes pass the checksum and reach the decoders behind it.
fn gps(input: &mut Input<'_>) {
    let sealed = input.u8() & 1 != 0;
    let mut acc = [0u8; ACC_CAP];
    let mut acc_len = 0usize;
    while !input.0.is_empty() {
        let (class, id) = (input.u8(), input.u8());
        let len = input.u8() as usize;
        let read = input.take(len);
        let mut framed = [0u8; 8 + 255];
        let read = if sealed {
            let n = ubx::frame(&mut framed, class, id, read).expect("the frame fits");
            &framed[..n]
        } else {
            read
        };
        let n = read.len().min(ACC_CAP - acc_len);
        acc[acc_len..acc_len + n].copy_from_slice(&read[..n]);
        acc_len += n;

        // `find_valset_ack` of the board crate, over the same bytes.
        let mut off = 0;
        while let ubx::Scan::Frame { frame, consumed } = ubx::scan_ubx(&acc[off..acc_len]) {
            let _ = ubx::ack_status(&frame, ubx::CLASS_CFG, ubx::ID_CFG_VALSET);
            off += consumed;
        }

        let result = ubx::parse_stream(&acc[..acc_len]);
        assert!(result.consumed <= acc_len, "the parser consumed more than it was given");
        if result.consumed > 0 {
            acc.copy_within(result.consumed..acc_len, 0);
            acc_len -= result.consumed;
        } else if acc_len == ACC_CAP {
            acc_len = 0;
        }
        assert!(acc_len < ACC_CAP, "the accumulator is full: the next read has no room and the loop is stuck");
        if let Some(pvt) = result.nav_pvt {
            let _ = pvt.utc_time();
            let _ = pvt.to_fix();
        }
    }
}

/// The register bursts of the barometer and the magnetometer.
fn chips(bytes: &[u8]) {
    if let [t0, t1, t2, p0, p1, p2, ..] = *bytes {
        let _ = bmp581::raw_to_c(bmp581::raw24_signed(t0, t1, t2));
        let _ = bmp581::pa_to_m(bmp581::raw_to_pa(bmp581::raw24_unsigned(p0, p1, p2)));
    }
    let _ = icm20948::overflowed(bytes);
    if let Some((x, y, z)) = icm20948::axes_ut(bytes) {
        assert!(x.is_finite() && y.is_finite() && z.is_finite());
    }
}

pub fn seeds() -> Vec<Vec<u8>> {
    let mut seeds = Vec::new();
    let mut with = |selector: &[u8], bytes: &[u8]| seeds.push([selector, bytes].concat());

    with(&[0], include_bytes!("../../../specs/vectors/command-set-clock.bin"));
    with(&[0], include_bytes!("../../../specs/vectors/config-v1.bin"));

    // A heart-rate frame with RR intervals, a power frame and a CSC frame with crank data, twice,
    // and an advertisement that names the heart-rate service.
    let hr = [0x10, 72, 0x00, 0x04];
    let power = [0x20, 0x00, 200, 0, 10, 0, 0x00, 0x10];
    let csc = [0x02, 11, 0, 0x00, 0x14];
    let advertisement = [0x02, 0x01, 0x06, 0x03, 0x03, 0x0D, 0x18, 0x04, 0x09, b'H', b'R', b'M'];
    let mut notifications = Vec::new();
    for frame in [&hr[..], &power, &csc, &power, &csc, &advertisement, &[87]] {
        notifications.push(frame.len() as u8);
        notifications.extend_from_slice(frame);
    }
    with(&[1], &notifications);

    let factory = settings::encode(&Settings::FACTORY);
    with(&[2], &factory);
    with(&[3, (settings::ENCODED_LEN - 2) as u8], &factory);

    let mut staged = heapless::String::new();
    staged.push_str("1.2.0+abc1234").expect("a short version");
    let marker = encode_arm_marker(&ArmMarker { generation: 7, staged });
    with(&[4], &marker);
    with(&[5], &marker);

    // One NAV-PVT with a 3D fix, then the acknowledgement of a CFG-VALSET, as sealed reads and as
    // the framed bytes themselves.
    let mut pvt = [0u8; 92];
    pvt[4..6].copy_from_slice(&2026u16.to_le_bytes());
    pvt[6..11].copy_from_slice(&[12, 3, 10, 30, 15]);
    pvt[11] = 0x07;
    pvt[20] = 3;
    pvt[21] = 0x01;
    pvt[24..28].copy_from_slice(&78_000_000i32.to_le_bytes());
    pvt[28..32].copy_from_slice(&480_000_000i32.to_le_bytes());
    pvt[60..64].copy_from_slice(&3_000i32.to_le_bytes());
    let ack = [ubx::CLASS_CFG, ubx::ID_CFG_VALSET];
    let mut sealed = vec![6, 1, ubx::CLASS_NAV, ubx::ID_NAV_PVT, pvt.len() as u8];
    sealed.extend_from_slice(&pvt);
    sealed.extend_from_slice(&[ubx::CLASS_ACK, ubx::ID_ACK_ACK, ack.len() as u8]);
    sealed.extend_from_slice(&ack);
    seeds.push(sealed);
    let mut framed = [0u8; 128];
    let n = ubx::frame(&mut framed, ubx::CLASS_NAV, ubx::ID_NAV_PVT, &pvt).expect("the frame fits");
    let mut raw = vec![6, 0];
    for read in framed[..n].chunks(40) {
        raw.extend_from_slice(&[0, 0, read.len() as u8]);
        raw.extend_from_slice(read);
    }
    seeds.push(raw);

    seeds.push(vec![7, 0x00, 0x00, 0x19, 0x00, 0x40, 0x62, 0x10, 0x00, 0x20, 0x00, 0x30, 0x00, 0x00, 0x00]);
    seeds
}
