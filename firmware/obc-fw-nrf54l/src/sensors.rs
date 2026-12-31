//! GPS (u-blox SAM-M10Q), barometric altimeter (Bosch BMP581) and compass (the AK09916
//! magnetometer inside a TDK ICM-20948) on one shared I²C bus: the board transport and the
//! event-driven sensor task.
//!
//! All three chips sit on TWIM22 on P1 (SDA P1.04 / SCL P1.03, the clock-capable pin with SDA
//! adjacent); the GPS TX-Ready line is the single interrupt (P1.05). The decode is host-tested in
//! [`obc_sensors`], and [`crate::sensor_bus`] bounds and recovers each transfer; this module owns
//! the chips' transactions and the [`sensor_task`]. Each fix cycle reads the altimeter, checks the
//! compass and drains the GPS, and publishes through its [`SensorTaskLink`].
//!
//! Only the ICM-20948's three magnetometer axes are used; the accel and gyro stay asleep. The
//! AK09916 is reached by putting the ICM in I²C bypass, so it answers directly at `0x0C` as if it
//! were a standalone 3-axis compass.
//!
//! The task waits on the TX-Ready edge and does no bus work between fixes, but the wait also has a
//! timeout at about the fix interval: if no edge arrives, the task polls the DDC anyway, so the GPS
//! still works at the fix rate with TX-Ready dead. A NAV-PVT with no fix publishes nothing, so
//! `LocationSource::poll` returns `None` and the camera never teleports.
//!
//! After boot acquisition the task follows the app's [`SensorDemand`]. With no recording or
//! position request it sends a `CFG-RST` controlled GNSS stop and parks without DDC polling; it
//! only resends a failed stop and probes absent chips every [`PARKED_PROBE_MS`], and an open Peak
//! View keeps the compass sampling. A controlled GNSS start retains receiver configuration and
//! navigation data. This is not backup sleep, and idle current is not measured.

use defmt::{debug, error, info, warn};
use embassy_futures::select::{select, select3, select4, Either, Either3, Either4};
use embassy_nrf::gpio::Input;
use embassy_nrf::twim::Twim;
use embassy_time::{Duration, Instant, Timer};
use obc_platform::sensor_hub::{GpsPower, SensorDemand, SensorPresence, SensorTaskLink};
use obc_sensors::health::Chip;
use obc_sensors::{bmp581, compass, icm20948, ubx};

use crate::sensor_bus::Bus;

/// SAM-M10Q I²C (DDC) slave address.
pub(crate) const M10_ADDR: u8 = 0x42;
/// DDC registers: `0xFD/0xFE` is a 16-bit big-endian count of the bytes pending in the message
/// buffer; `0xFF` is the data stream, and a read of it does not auto-increment, so a burst drains
/// the buffer.
const DDC_COUNT_REG: u8 = 0xFD;
const DDC_DATA_REG: u8 = 0xFF;

/// Default GPS fix interval at boot (seconds). The ride loop pushes the persisted setting through
/// the sensor hub's rate latch as soon as it loads settings, so this governs only the first second.
const DEFAULT_INTERVAL_S: u16 = 1;

/// TX-Ready config: the module PIO wired to P1.05, active-high, asserting when about one NAV-PVT
/// is pending (`THRESHOLD × 8`). Verify the PIO number against the SAM-M10Q datasheet on a new
/// board; the DDC-poll timeout below keeps fixes flowing if TX-Ready never fires.
const TXREADY_PIO: u8 = 6;
const TXREADY_THRESHOLD: u16 = 12;

/// Extra slop over the fix interval for the DDC-poll timeout, so a full NAV-PVT has finished
/// streaming before a fallback poll reads it.
const DEADLINE_MARGIN_MS: u64 = 300;

/// Persistent UBX byte accumulator: the DDC may hand back a NAV-PVT split across reads, so
/// unparsed tail bytes carry to the next read. 300 B holds about three NAV-PVTs plus slack.
pub(crate) const ACC_CAP: usize = 300;

/// Bound on the boot-fix acquisition. The first fix sets the clock and warms the ephemeris, but a
/// boot under cover must still drop into the power-managed steady state.
const BOOT_ACQUIRE_TIMEOUT_S: u64 = 150;

/// Per-board hard-iron offset (µT) subtracted from each magnetometer axis before the heading.
/// Nearby steel or magnets shift the field by a fixed vector and skew the heading. Zero until a
/// calibration routine fills it. TODO: rotate-the-device calibration.
const HARD_IRON_UT: (f32, f32, f32) = (0.0, 0.0, 0.0);

/// Magnetic declination (degrees east), which turns the magnetic heading into the true-north
/// heading the GPS course and the map use. `0.0` is the raw magnetic heading. TODO: derive the
/// local value from the GPS position.
const DECLINATION_DEG: f32 = 0.0;

/// Conversion budget for one AK09916 single measurement: poll DRDY this many times at
/// [`MAG_POLL_MS`] before reading the sample anyway, because the data registers hold the last
/// conversion whatever the bit says.
const MAG_POLL_TRIES: u8 = 10;
const MAG_POLL_MS: u64 = 3;

/// Compass update period (ms) while stationary or in Peak View. The heading is never logged, so it
/// is decoupled from the GPS fix rate, which is tuned for power and logging. Otherwise the compass
/// is read once per fix cycle, which keeps its presence known; while moving the GPS course is the
/// heading.
const COMPASS_INTERVAL_MS: u64 = 200;

/// While parked no fix cycle runs, so a failed STOP is resent and absent chips are probed on this
/// period instead, longer than the bus hold-off after a fault. A receiver that answers gets its
/// STOP, so a parked receiver does not keep tracking at full power.
const PARKED_PROBE_MS: u64 = 2_000;

/// Heading dead-band (degrees): publish a new heading only once it has moved at least this much.
/// Without it a noisy magnetometer would dispatch about five headings a second while the device is
/// held still, and each one repaints the heading-up map.
const HEADING_DEADBAND_DEG: f32 = 2.0;

#[derive(Default)]
struct FixState {
    had_fix: bool,
    txready_seen: bool,
    /// So the poll-fallback notice logs once, not every cycle.
    noted_poll_fallback: bool,
    /// De-dup a re-read of the same epoch (a fallback poll can re-read it).
    last_itow: Option<u32>,
    /// Whether the latest valid fix was stationary (no GPS course). The app uses the magnetometer
    /// heading only when stopped, so only then does the compass tick on its own faster cadence.
    stationary: bool,
    /// Last published heading (degrees), for the [`HEADING_DEADBAND_DEG`] dead-band.
    last_heading: Option<f32>,
}

/// The sensor task. Probes and configures the three chips (the M10 with NAV-PVT on I²C at the fix
/// rate, NMEA off, TX-Ready on), then runs two phases. Boot acquisition holds awake until the first
/// valid fix or [`BOOT_ACQUIRE_TIMEOUT_S`], ignoring the app's power request. The steady state
/// honours the app's [`SensorDemand`], and while riding and stationary it also ticks the compass on
/// its own cadence. The fix poll uses an absolute deadline, so those compass ticks cannot keep
/// resetting it and starve a TX-Ready-less receiver. Each fix cycle first probes again any chip
/// that stopped answering.
#[embassy_executor::task]
pub async fn sensor_task(twim: Twim<'static>, mut txready: Input<'static>, link: SensorTaskLink<'static>) {
    info!("sensors: TWIM22 up (SDA P1.04 / SCL P1.03); probing the I²C bus…");
    let mut bus = Bus::new(twim);
    let mut baro_addr = None;
    let mut interval_s = DEFAULT_INTERVAL_S;
    let mut power = SensorDemand { gps: GpsPower::Active, compass: false };
    revive(&mut bus, &mut baro_addr, interval_s, Some(power.gps)).await;
    if !bus.health.present(Chip::Gps) {
        warn!("sensors: GPS not answering — retrying during boot acquisition");
    }

    // Presence is first reported at once when the GPS answers, otherwise after the bounded startup
    // window, so a receiver still starting leaves no stale missing-GPS warning. Every later change
    // is reported too.
    let mut reported = None;

    let mut acc = [0u8; ACC_CAP];
    let mut acc_len = 0usize;
    let mut st = FixState::default();

    // Phase 1: hold awake until the first valid fix or a bounded timeout, ignoring the app's power
    // request, so the clock is set and the ephemeris warms even on an idle boot.
    info!("sensors: boot acquisition — holding awake for the first fix (≤ {=u64}s)", BOOT_ACQUIRE_TIMEOUT_S);
    let boot_deadline = Instant::now() + Duration::from_secs(BOOT_ACQUIRE_TIMEOUT_S);
    loop {
        if reported.is_some() || bus.health.present(Chip::Gps) {
            report_presence(&bus, link, &mut reported);
        }
        if bus.health.present(Chip::Gps) {
            wait_data_event(&mut txready, interval_s, &mut st).await;
        } else {
            // An absent receiver cannot supply a TX-Ready edge, so keep its probes at the normal
            // poll cadence.
            Timer::at((Instant::now() + poll_deadline(interval_s)).min(boot_deadline)).await;
        }
        revive(&mut bus, &mut baro_addr, interval_s, Some(power.gps)).await;
        read_altitude_and_heading(&mut bus, baro_addr, true, &mut st, link).await;
        if bus.health.present(Chip::Gps) && drain_and_publish(&mut bus, &mut acc, &mut acc_len, &mut st, link).await {
            break; // got the boot fix
        }
        if Instant::now() >= boot_deadline {
            warn!(
                "sensors: no boot fix within {=u64}s — proceeding; the clock stays unset until a fix",
                BOOT_ACQUIRE_TIMEOUT_S
            );
            break;
        }
    }
    if !bus.health.present(Chip::Gps) {
        error!("sensors: GPS did not answer during boot acquisition — check wiring / power");
    }

    // Power-managed steady state: receiver demand and compass demand are independent.
    let mut parked = false;
    // A STOP to a present receiver failed; the parked probe sends it again.
    let mut stop_owed = false;
    // Absolute deadline: compass ticks must not restart it and starve DDC fallback polling.
    let mut next_poll = Instant::now() + poll_deadline(interval_s);
    loop {
        report_presence(&bus, link, &mut reported);
        let compass_ok = bus.health.present(Chip::Compass);
        if !power.gnss_running() {
            if !parked {
                parked = true;
                // Parking runs no fix cycles, so a chip that answers now would otherwise keep its
                // warning until the next ride.
                bus.health.settle();
                // An absent receiver gets its STOP from the parked probe once it answers.
                stop_owed = bus.health.present(Chip::Gps) && !set_gnss_running(&mut bus, false).await;
                report_presence(&bus, link, &mut reported);
            }
            // Park GNSS polling while retaining heading updates for an open Peak View.
            let compass_tick = async {
                if power.compass && compass_ok {
                    Timer::after(Duration::from_millis(COMPASS_INTERVAL_MS)).await;
                } else {
                    core::future::pending::<()>().await;
                }
            };
            let probe = stop_owed || Chip::ALL.into_iter().any(|c| !bus.health.present(c));
            let parked_probe = async {
                if probe {
                    Timer::after(Duration::from_millis(PARKED_PROBE_MS)).await;
                } else {
                    core::future::pending::<()>().await;
                }
            };
            match select3(select(link.wait_power(), link.wait_rate()), compass_tick, parked_probe).await {
                Either3::First(Either::First(p)) => power = p,
                Either3::First(Either::Second(s)) => {
                    interval_s = s.max(1);
                    continue;
                }
                Either3::Second(()) => {
                    read_and_publish_heading(&mut bus, &mut st, link).await;
                    continue;
                }
                Either3::Third(()) => {
                    // A failed STOP is one ordinary failure; three in a row make the receiver
                    // absent, and the probe below then sends the STOP once it answers.
                    if stop_owed {
                        stop_owed = !set_gnss_running(&mut bus, false).await && bus.health.present(Chip::Gps);
                    }
                    revive(&mut bus, &mut baro_addr, interval_s, None).await;
                    bus.health.settle(); // while parked, a chip that answers clears its warning at once
                    continue;
                }
            }
            if !power.gnss_running() {
                continue; // GNSS remains parked
            }
            parked = false;
            stop_owed = false;
            // Configuration reads use a separate buffer; discard any partial pre-stop frame.
            acc_len = 0;
            if !start_gnss(&mut bus, interval_s, power.gps).await {
                // The next fix cycle probes and starts the receiver again.
                bus.health.probed(Chip::Gps, false, now_ms());
            }
            st.had_fix = false; // acquiring again after GNSS start
            st.stationary = false; // motion state unknown until the first new fix → compass off
            next_poll = Instant::now() + poll_deadline(interval_s);
            continue;
        }

        // The compass timer must not restart the absolute GPS poll deadline.
        let tick_compass = compass_ok && (st.stationary || power.compass);
        let compass_tick = async {
            if tick_compass {
                Timer::after(Duration::from_millis(COMPASS_INTERVAL_MS)).await;
            } else {
                core::future::pending::<()>().await;
            }
        };
        match select(
            select4(txready.wait_for_rising_edge(), Timer::at(next_poll), link.wait_rate(), link.wait_power()),
            compass_tick,
        )
        .await
        {
            Either::First(Either4::First(())) => note_wait_edge(&mut st, true),
            Either::First(Either4::Second(())) => note_wait_edge(&mut st, false),
            Either::First(Either4::Third(new_s)) => {
                interval_s = new_s.max(1);
                info!("sensors: fix interval → {=u16}s; reconfiguring M10", interval_s);
                if !configure_m10(&mut bus, interval_s, power.gps).await {
                    bus.health.probed(Chip::Gps, false, now_ms()); // the next fix cycle starts it again
                }
                next_poll = Instant::now() + poll_deadline(interval_s);
                continue;
            }
            Either::First(Either4::Fourth(p)) => {
                if p != power {
                    power = p;
                    if !power.gnss_running() {
                        info!("sensors: position demand ended → requesting GNSS stop");
                    } else {
                        info!("sensors: GPS power → {=str}", power_name(power.gps));
                        if !configure_m10(&mut bus, interval_s, power.gps).await {
                            bus.health.probed(Chip::Gps, false, now_ms()); // the next fix cycle starts it again
                        }
                    }
                }
                continue; // Sleep is entered at the top of the loop
            }
            Either::Second(()) => {
                // A compass tick involves no fix, and `next_poll` keeps counting down.
                read_and_publish_heading(&mut bus, &mut st, link).await;
                continue;
            }
        }
        revive(&mut bus, &mut baro_addr, interval_s, Some(power.gps)).await;
        read_altitude_and_heading(&mut bus, baro_addr, !tick_compass, &mut st, link).await;
        if bus.health.present(Chip::Gps) {
            drain_and_publish(&mut bus, &mut acc, &mut acc_len, &mut st, link).await;
        }
        next_poll = Instant::now() + poll_deadline(interval_s);
    }
}

/// Probe and configure every absent chip: at boot, on each fix cycle, and on the parked probe. A
/// chip that answers again is configured from scratch, because a brown-out drops its
/// configuration. The receiver starts in the power mode `gps` asks for, or with `None` (parked)
/// gets the STOP, because a receiver that powers up tracks at full power. A chip counts as present
/// only when every configuration write went out (for the receiver also its start or STOP), so a
/// half-working chip cannot flap and a receiver left in the wrong state is tried again. A missing
/// VALSET acknowledgement is not a failure.
async fn revive(bus: &mut Bus, baro_addr: &mut Option<u8>, interval_s: u16, gps: Option<GpsPower>) {
    if !bus.health.present(Chip::Altimeter) {
        *baro_addr = probe_bmp581(bus).await;
        let ok = match *baro_addr {
            Some(addr) => configure_bmp581(bus, addr).await,
            None => false,
        };
        bus.health.probed(Chip::Altimeter, ok, now_ms());
    }
    if !bus.health.present(Chip::Compass) {
        let ok = match probe_icm20948(bus).await {
            Some(addr) => configure_icm20948(bus, addr).await,
            None => false,
        };
        bus.health.probed(Chip::Compass, ok, now_ms());
    }
    if !bus.health.present(Chip::Gps) {
        let ok = probe_m10(bus).await
            && match gps {
                Some(gps) => start_gnss(bus, interval_s, gps).await,
                None => set_gnss_running(bus, false).await,
            };
        bus.health.probed(Chip::Gps, ok, now_ms());
    }
}

/// One fix cycle's altimeter reading and, when the compass is not already ticking, one heading,
/// whether or not the GPS answers. Each chip is then judged by its own transfers, its absence
/// shows within a few cycles, and a ride without GPS keeps altitude and heading. Altitude comes
/// before the fix drain, so a point logged with the fix carries it.
async fn read_altitude_and_heading(
    bus: &mut Bus,
    baro_addr: Option<u8>,
    heading: bool,
    st: &mut FixState,
    link: SensorTaskLink<'static>,
) {
    if let Some(addr) = baro_addr.filter(|_| bus.health.present(Chip::Altimeter)) {
        if let Some((pa, c)) = read_bmp581_forced(bus, addr).await {
            let m = bmp581::pa_to_m(pa);
            debug!("BMP581 forced: {=f32} Pa  {=f32} °C  → {=f32} m", pa, c, m);
            link.dispatch_alt(m);
            link.dispatch_temp(c);
        }
    }
    if heading && bus.health.present(Chip::Compass) {
        read_and_publish_heading(bus, st, link).await;
    }
}

fn now_ms() -> u64 {
    Instant::now().as_millis()
}

/// Report which chips answer, when that changed since the last report. A chip that came back
/// after a loss is reported only once it settled (see [`obc_sensors::health::SETTLE_MS`]).
fn report_presence(bus: &Bus, link: SensorTaskLink<'static>, reported: &mut Option<SensorPresence>) {
    let (h, t) = (&bus.health, now_ms());
    let now = SensorPresence {
        gps: h.reported(Chip::Gps, t),
        altimeter: h.reported(Chip::Altimeter, t),
        compass: h.reported(Chip::Compass, t),
    };
    if *reported != Some(now) {
        info!("sensors: present: GPS {=bool}, altimeter {=bool}, compass {=bool}", now.gps, now.altimeter, now.compass);
        link.dispatch_presence(now);
        *reported = Some(now);
    }
}

fn poll_deadline(interval_s: u16) -> Duration {
    Duration::from_millis(interval_s as u64 * 1000 + DEADLINE_MARGIN_MS)
}

/// Wait for one DDC data event: a TX-Ready rising edge, or the poll-timeout fallback that makes
/// TX-Ready optional. The steady loop inlines `select4` instead, to also catch rate and power
/// changes.
async fn wait_data_event(txready: &mut Input<'static>, interval_s: u16, st: &mut FixState) {
    let deadline = Duration::from_millis(interval_s as u64 * 1000 + DEADLINE_MARGIN_MS);
    let edge = matches!(select(txready.wait_for_rising_edge(), Timer::after(deadline)).await, Either::First(()));
    note_wait_edge(st, edge);
}

/// Log the TX-Ready and poll-fallback paths the first time each is seen. The fallback is the normal
/// path on a board that does not break TX-Ready out, and points at the P1.05 wiring or the PIO
/// number on one that does.
fn note_wait_edge(st: &mut FixState, txready_edge: bool) {
    if txready_edge {
        if !st.txready_seen {
            info!("sensors: first TX-Ready edge seen — event-driven path live");
            st.txready_seen = true;
        }
    } else if !st.txready_seen && !st.noted_poll_fallback {
        info!("sensors: TX-Ready not seen — using the DDC-poll fallback at the fix rate (expected without a TX-Ready line)");
        st.noted_poll_fallback = true;
    }
}

/// One DDC drain, parse and publish cycle. Publishes the resolved UTC time, which is independent of
/// the position fix so the clock can set during acquisition, and, on a valid fix, the datapoint.
/// Returns whether a valid position fix was published.
async fn drain_and_publish(
    bus: &mut Bus,
    acc: &mut [u8; ACC_CAP],
    acc_len: &mut usize,
    st: &mut FixState,
    link: SensorTaskLink<'static>,
) -> bool {
    let n = read_ddc(bus, &mut acc[*acc_len..]).await;
    if n == 0 {
        return false;
    }
    *acc_len += n;
    let res = ubx::parse_stream(&acc[..*acc_len]);
    if res.consumed > 0 {
        acc.copy_within(res.consumed..*acc_len, 0);
        *acc_len -= res.consumed;
    } else if *acc_len == ACC_CAP {
        // Full buffer, no complete frame: noise on the bus. Reset rather than wedge.
        warn!("sensors: UBX accumulator full with no frame ({} B) — resetting", *acc_len);
        *acc_len = 0;
    }

    let Some(pvt) = res.nav_pvt else {
        debug!("sensors: {=usize} DDC bytes, no NAV-PVT yet", n);
        return false;
    };

    debug!(
        "NAV-PVT iTOW={=u32} fix={=u8} sats={=u8} hAcc={=u32}mm pDOP={=u16} lat={=i32} lon={=i32}",
        pvt.itow, pvt.fix_type, pvt.num_sv, pvt.hacc_mm, pvt.pdop, pvt.lat, pvt.lon
    );

    // The receiver's UTC time is published before the position-fix gate below, so the clock is set
    // during acquisition, while there is still no usable fix. An unresolved time publishes nothing.
    if let Some(t) = pvt.utc_time() {
        link.dispatch_time(t);
    }

    let Some(fix) = pvt.to_fix() else {
        // No usable fix this epoch, so publish nothing and `poll()` stays `None`.
        if st.had_fix {
            warn!("GPS fix LOST (fixType={=u8} sats={=u8})", pvt.fix_type, pvt.num_sv);
            st.had_fix = false;
        }
        return false;
    };

    // A fallback poll can re-read the same epoch. Skip a repeat so the app never integrates one fix
    // twice; distinct stationary epochs have a new iTOW and still pass.
    if st.last_itow == Some(pvt.itow) {
        return false;
    }
    st.last_itow = Some(pvt.itow);

    link.dispatch_fix(fix);
    // Motion state for the compass gate: the app uses the magnetometer heading only when the GPS
    // gives no course.
    st.stationary = fix.course.is_none();
    if !st.had_fix {
        info!("GPS FIX acquired: fixType={=u8} sats={=u8} hAcc={=u32}mm", pvt.fix_type, pvt.num_sv, pvt.hacc_mm);
        st.had_fix = true;
    }
    true
}

/// A short defmt-printable name for a [`GpsPower`]; the cross-crate enum has no `Format`.
fn power_name(p: GpsPower) -> &'static str {
    match p {
        GpsPower::Active => "full",
        GpsPower::LowPower => "low (PSMCT)",
        GpsPower::Sleep => "sleep",
    }
}

/// Send a controlled GNSS start/stop without clearing receiver configuration or navigation data.
/// CFG-RST has no ACK. Returns whether the write went out, which confirms only that the command
/// was sent.
async fn set_gnss_running(bus: &mut Bus, running: bool) -> bool {
    let mut frame = [0u8; 12];
    let Some(n) = ubx::cfg_gnss_running(&mut frame, running) else { return false };
    let action = if running { "start" } else { "stop" };
    let sent = bus.write(M10_ADDR, &frame[..n]).await.is_ok();
    if sent {
        info!("sensors: CFG-RST GNSS {=str} sent", action);
    } else {
        warn!("sensors: CFG-RST GNSS {=str} write failed", action);
    }
    sent
}

/// Start GNSS processing and configure the receiver for the fix interval and the power mode.
/// Returns whether every write went out.
async fn start_gnss(bus: &mut Bus, interval_s: u16, power: GpsPower) -> bool {
    let started = set_gnss_running(bus, true).await;
    configure_m10(bus, interval_s, power).await && started
}

/// Probe the BMP581 at its two possible addresses, returning the one that answers. `None` means
/// climb simply does not accumulate.
async fn probe_bmp581(bus: &mut Bus) -> Option<u8> {
    for addr in [bmp581::ADDR_DEFAULT, bmp581::ADDR_ALT] {
        let mut id = [0u8; 1];
        if bus.write_read(addr, &[bmp581::CHIP_ID], &mut id).await.is_ok() {
            if id[0] == bmp581::CHIP_ID_BMP581 {
                info!("BMP581 found @ {=u8:#04x} (chip_id {=u8:#04x})", addr, id[0]);
            } else {
                // Answered with an unexpected id: use it anyway, but flag the mismatch.
                warn!(
                    "BMP581 @ {=u8:#04x} chip_id {=u8:#04x} (expected {=u8:#04x}) — using anyway",
                    addr,
                    id[0],
                    bmp581::CHIP_ID_BMP581
                );
            }
            return Some(addr);
        }
    }
    // Absent chips are probed again on every fix cycle; the presence report carries the absence.
    debug!("BMP581 not found at {=u8:#04x} or {=u8:#04x}", bmp581::ADDR_DEFAULT, bmp581::ADDR_ALT);
    None
}

/// Probe the SAM-M10Q by reading its DDC byte-count register.
async fn probe_m10(bus: &mut Bus) -> bool {
    let mut cnt = [0u8; 2];
    if bus.write_read(M10_ADDR, &[DDC_COUNT_REG], &mut cnt).await.is_ok() {
        info!("SAM-M10Q alive @ {=u8:#04x} ({=u16} DDC bytes pending)", M10_ADDR, u16::from_be_bytes(cnt));
        true
    } else {
        false
    }
}

/// Write the BMP581 oversampling config. Each reading is then triggered forced in
/// [`read_bmp581_forced`]. On-chip oversampling is the smoothing. Returns whether it took.
async fn configure_bmp581(bus: &mut Bus, addr: u8) -> bool {
    let osr = bus.write(addr, &[bmp581::OSR_CONFIG, bmp581::OSR_DEFAULT]).await;
    // Enable the data-ready interrupt source, so that its bit shows up in INT_STATUS. It is off
    // after reset, so without this the forced-read poll never sees a completed conversion.
    let src = bus.write(addr, &[bmp581::INT_SOURCE, bmp581::INT_SRC_DRDY_EN]).await;
    if osr.is_err() || src.is_err() {
        warn!("BMP581: config write failed (OSR/INT_SOURCE)");
        return false;
    }
    info!("BMP581 configured (OSR press ×8 / temp ×1, drdy source on, forced-per-fix)");
    true
}

/// Send the M10 VALSET config sequence (RAM layer), confirming each with its UBX-ACK-ACK so a bad
/// key is visible on RTT. Enables NAV-PVT on I²C at `interval_s`, disables NMEA, arms TX-Ready and
/// sets the tracking power mode, which also decides how the interval is reached. Returns whether
/// every write went out.
async fn configure_m10(bus: &mut Bus, interval_s: u16, power: GpsPower) -> bool {
    let (mode, (period_s, every)) = match power {
        GpsPower::LowPower => (ubx::PM_CYCLIC, ubx::cyclic_rate(interval_s)),
        GpsPower::Active | GpsPower::Sleep => (ubx::PM_FULL, (interval_s, 1)),
    };
    let meas_ms = period_s.saturating_mul(1000).max(1000); // CFG-RATE-MEAS is the measurement period
    let mut ok = valset8(bus, "I2COUTPROT-UBX", ubx::KEY_I2COUTPROT_UBX, 1).await;
    ok &= valset8(bus, "I2COUTPROT-NMEA", ubx::KEY_I2COUTPROT_NMEA, 0).await;
    ok &= valset8(bus, "MSGOUT-NAV_PVT_I2C", ubx::KEY_MSGOUT_NAV_PVT_I2C, every).await;
    ok &= valset16(bus, "RATE-MEAS", ubx::KEY_RATE_MEAS, meas_ms).await;
    ok &= valset16(bus, "RATE-NAV", ubx::KEY_RATE_NAV, 1).await;
    ok &= valset8(bus, "TXREADY-ENABLED", ubx::KEY_TXREADY_ENABLED, 1).await;
    ok &= valset8(bus, "TXREADY-POLARITY", ubx::KEY_TXREADY_POLARITY, 0).await; // active-high
    ok &= valset8(bus, "TXREADY-PIN", ubx::KEY_TXREADY_PIN, TXREADY_PIO).await;
    ok &= valset16(bus, "TXREADY-THRESHOLD", ubx::KEY_TXREADY_THRESHOLD, TXREADY_THRESHOLD).await;
    ok &= valset8(bus, "TXREADY-INTERFACE", ubx::KEY_TXREADY_INTERFACE, 0).await; // 0 = I²C
    ok &= valset8(bus, "PM-DONOTENTEROFF", ubx::KEY_PM_DONOTENTEROFF, 1).await;
    ok &= valset8(bus, "PM-OPERATEMODE", ubx::KEY_PM_OPERATEMODE, mode).await; // last, so the mode starts at its rate
    if ok {
        info!("SAM-M10Q configured: NAV-PVT @ {=u16}s on I²C, NMEA off, TX-Ready armed", interval_s);
    }
    ok
}

/// Build and send one single-key u8 VALSET, and read back its ACK. Returns whether the write went
/// out.
async fn valset8(bus: &mut Bus, name: &str, key: u32, val: u8) -> bool {
    let mut frame = [0u8; 20];
    let Some(n) = ubx::valset_u8(&mut frame, key, val) else { return false };
    send_valset(bus, name, &frame[..n]).await
}

/// Build and send one single-key u16 VALSET, and read back its ACK. Returns whether the write
/// went out.
async fn valset16(bus: &mut Bus, name: &str, key: u32, val: u16) -> bool {
    let mut frame = [0u8; 21];
    let Some(n) = ubx::valset_u16(&mut frame, key, val) else { return false };
    send_valset(bus, name, &frame[..n]).await
}

/// Write a VALSET frame to the M10, then read back and log its UBX-ACK-ACK or NAK. Returns whether
/// the write went out. A missing ACK is logged and not fatal; the receiver may still have applied
/// it.
async fn send_valset(bus: &mut Bus, name: &str, frame: &[u8]) -> bool {
    if bus.write(M10_ADDR, frame).await.is_err() {
        warn!("M10 VALSET {=str}: I²C write failed", name);
        return false;
    }
    // Give the receiver a moment to queue the ACK, then drain and scan for it.
    Timer::after_millis(20).await;
    let mut buf = [0u8; 64];
    let n = read_ddc(bus, &mut buf).await;
    match find_valset_ack(&buf[..n]) {
        Some(true) => info!("M10 VALSET {=str}: ACK", name),
        Some(false) => warn!("M10 VALSET {=str}: NAK (bad key/value?)", name),
        None => debug!("M10 VALSET {=str}: no ACK yet (continuing)", name),
    }
    true
}

/// Scan a DDC read for a UBX-ACK answering CFG-VALSET. `None` means no ACK frame is present.
fn find_valset_ack(buf: &[u8]) -> Option<bool> {
    let mut off = 0;
    while let ubx::Scan::Frame { frame, consumed } = ubx::scan_ubx(&buf[off..]) {
        if let Some(ok) = ubx::ack_status(&frame, ubx::CLASS_CFG, ubx::ID_CFG_VALSET) {
            return Some(ok);
        }
        off += consumed;
    }
    None
}

/// Read the DDC byte-count, then drain that many bytes (capped to `out`) from the data register.
/// Returns 0 on a NAK, on an empty or `0xFFFF` count, or when there is no room.
async fn read_ddc(bus: &mut Bus, out: &mut [u8]) -> usize {
    if out.is_empty() {
        return 0;
    }
    let mut cnt = [0u8; 2];
    if bus.write_read(M10_ADDR, &[DDC_COUNT_REG], &mut cnt).await.is_err() {
        warn!("sensors: DDC count read failed (I²C)");
        return 0;
    }
    let count = u16::from_be_bytes(cnt);
    if count == 0 || count == 0xFFFF {
        return 0; // no pending data (0xFFFF = the idle/over-read sentinel)
    }
    let n = (count as usize).min(out.len());
    if bus.write_read(M10_ADDR, &[DDC_DATA_REG], &mut out[..n]).await.is_err() {
        warn!("sensors: DDC data read failed (I²C)");
        return 0;
    }
    n
}

/// Trigger one BMP581 forced conversion, wait for it, and read pressure (Pa) and temperature
/// (°C). `None` only on an I²C error.
async fn read_bmp581_forced(bus: &mut Bus, addr: u8) -> Option<(f32, f32)> {
    // Deep standby is disabled, so the forced conversion starts at once.
    if bus.write(addr, &[bmp581::ODR_CONFIG, bmp581::ODR_FORCED_TRIGGER]).await.is_err() {
        warn!("BMP581: forced-trigger write failed");
        return None;
    }
    // The budget exceeds the worst-case OSR ×8 conversion time, so even if drdy never asserts the
    // data registers hold a valid sample. Read it rather than drop it.
    let mut ready = false;
    for _ in 0..10 {
        Timer::after_millis(3).await;
        let mut st = [0u8; 1];
        if bus.write_read(addr, &[bmp581::INT_STATUS], &mut st).await.is_ok() && st[0] & bmp581::STATUS_DRDY != 0 {
            ready = true;
            break;
        }
    }
    // The six data bytes are contiguous temp(3) then press(3) from TEMP_DATA_XLSB.
    let mut d = [0u8; 6];
    if bus.write_read(addr, &[bmp581::TEMP_DATA_XLSB], &mut d).await.is_err() {
        warn!("BMP581: data read failed");
        return None;
    }
    if !ready {
        debug!("BMP581: drdy didn't assert in budget — read the completed sample anyway");
    }
    let temp_raw = bmp581::raw24_signed(d[0], d[1], d[2]);
    let press_raw = bmp581::raw24_unsigned(d[3], d[4], d[5]);
    Some((bmp581::raw_to_pa(press_raw), bmp581::raw_to_c(temp_raw)))
}

/// Probe the ICM-20948 at its two strap addresses, returning the one whose `WHO_AM_I` reads the
/// expected value. Unlike the baro probe this is strict, because the whole bypass path below
/// assumes the part really is an ICM.
async fn probe_icm20948(bus: &mut Bus) -> Option<u8> {
    for addr in [icm20948::ADDR_AD0_HIGH, icm20948::ADDR_AD0_LOW] {
        // WHO_AM_I lives in bank 0; select it in case a stray reset left another bank.
        let _ = bus.write(addr, &[icm20948::REG_BANK_SEL, icm20948::BANK_0]).await;
        let mut id = [0u8; 1];
        if bus.write_read(addr, &[icm20948::WHO_AM_I], &mut id).await.is_ok() && id[0] == icm20948::WHO_AM_I_VAL {
            info!("ICM-20948 found @ {=u8:#04x} (who_am_i {=u8:#04x})", addr, id[0]);
            return Some(addr);
        }
    }
    debug!(
        "ICM-20948 not found at {=u8:#04x} or {=u8:#04x} (I²C NAK / bad id)",
        icm20948::ADDR_AD0_HIGH,
        icm20948::ADDR_AD0_LOW
    );
    None
}

/// Bring the ICM-20948 up for magnetometer-only use: wake it, because reset leaves it asleep, and
/// route its auxiliary I²C bus to the host pins, so the AK09916 answers directly at
/// [`icm20948::AK_ADDR`]. The internal I²C master is already off after reset, so bypass is that one
/// bit. Then soft-reset the AK09916 and confirm it answers through the bypass. Returns whether it
/// does.
async fn configure_icm20948(bus: &mut Bus, addr: u8) -> bool {
    let wake = bus.write(addr, &[icm20948::PWR_MGMT_1, icm20948::PWR_MGMT_1_WAKE]).await;
    let bypass = bus.write(addr, &[icm20948::INT_PIN_CFG, icm20948::INT_PIN_CFG_BYPASS_EN]).await;
    if wake.is_err() || bypass.is_err() {
        warn!("ICM-20948: config write failed (PWR_MGMT_1 / INT_PIN_CFG) — compass heading may be dead");
        return false;
    }
    Timer::after_millis(10).await; // let the bypass mux settle before touching the AK09916
    let _ = bus.write(icm20948::AK_ADDR, &[icm20948::AK_CNTL3, icm20948::AK_CNTL3_SRST]).await;
    Timer::after_millis(10).await;
    let mut wia = [0u8; 1];
    let up = bus.write_read(icm20948::AK_ADDR, &[icm20948::AK_WIA2], &mut wia).await.is_ok()
        && wia[0] == icm20948::AK_WIA2_VAL;
    if up {
        info!(
            "ICM-20948 magnetometer (AK09916) up via bypass @ {=u8:#04x} (wia2 {=u8:#04x})",
            icm20948::AK_ADDR,
            wia[0]
        );
    } else {
        warn!(
            "ICM-20948: AK09916 not answering through bypass @ {=u8:#04x} (got {=u8:#04x}) — compass heading may be dead",
            icm20948::AK_ADDR,
            wia[0]
        );
    }
    up
}

/// One compass cycle: read the AK09916 heading and publish it, dead-banded by
/// [`HEADING_DEADBAND_DEG`] so that magnetometer noise does not repaint the heading-up map. A read
/// failure or an overflow holds the last heading.
async fn read_and_publish_heading(bus: &mut Bus, st: &mut FixState, link: SensorTaskLink<'static>) {
    let Some(deg) = read_mag_heading(bus).await else { return };
    let moved = st.last_heading.is_none_or(|h| compass::angle_diff(h, deg) >= HEADING_DEADBAND_DEG);
    if moved {
        st.last_heading = Some(deg);
        debug!("compass: heading {=f32}° (AK09916)", deg);
        link.dispatch_heading(deg);
    }
}

/// Trigger one AK09916 single measurement (single-shot, auto power-down), wait for it, and return
/// the heading in degrees clockwise from north. `None` on an I²C error or a saturated sample. The
/// axis remap and hard-iron offset put the sample in the device frame; [`compass::heading_deg`]
/// then does the chip-agnostic geometry.
async fn read_mag_heading(bus: &mut Bus) -> Option<f32> {
    if bus.write(icm20948::AK_ADDR, &[icm20948::AK_CNTL2, icm20948::AK_CNTL2_SINGLE]).await.is_err() {
        warn!("compass: AK09916 single-measure trigger failed");
        return None;
    }
    // The budget exceeds the worst-case measurement time, so even if the bit never shows we read
    // the completed sample anyway.
    let mut ready = false;
    for _ in 0..MAG_POLL_TRIES {
        Timer::after_millis(MAG_POLL_MS).await;
        let mut st = [0u8; 1];
        if bus.write_read(icm20948::AK_ADDR, &[icm20948::AK_ST1], &mut st).await.is_ok()
            && st[0] & icm20948::AK_ST1_DRDY != 0
        {
            ready = true;
            break;
        }
    }
    // Burst HXL up to ST2 in one transaction: the read of ST2, the last byte, is what releases the
    // measurement for the next cycle.
    let mut d = [0u8; icm20948::AK_DATA_LEN];
    if bus.write_read(icm20948::AK_ADDR, &[icm20948::AK_HXL], &mut d).await.is_err() {
        warn!("compass: AK09916 data read failed");
        return None;
    }
    if !ready {
        debug!("compass: AK09916 DRDY didn't assert in budget — read the sample anyway");
    }
    if icm20948::overflowed(&d) {
        debug!("compass: AK09916 magnetic overflow — dropping sample");
        return None;
    }
    let (sx, sy, sz) = icm20948::axes_ut(&d)?;
    Some(compass::heading_deg(mag_to_device(sx, sy, sz), DECLINATION_DEG))
}

/// Remap the AK09916's own axes (µT) into the device frame ([`compass::MagSample`]: X forward, Y
/// right, Z down) and remove the [`HARD_IRON_UT`] offset. The remap is identity for now. Verify on
/// glass: rotate the device, confirm the heading tracks and increases clockwise, and fix any axis
/// swap or sign flip here. This is the one board-mounting-specific knob.
fn mag_to_device(sx: f32, sy: f32, sz: f32) -> compass::MagSample {
    compass::MagSample::new(sx - HARD_IRON_UT.0, sy - HARD_IRON_UT.1, sz - HARD_IRON_UT.2)
}
