//! The shared sensor bus (TWIM22, SDA P1.04 / SCL P1.03): every transfer has a deadline, the bus
//! must be idle before a transfer starts, and a stuck bus is freed without a device reset.
//!
//! The TWIM driver's wait ends only on STOPPED or an error, so a chip that holds SCL low parks a
//! transfer for good, and a chip that holds SDA low reads as zeros. Before each transfer both lines
//! must read high. A chip holding SDA gets the standard release: up to nine SCL clocks, then a
//! STOP. A chip holding SCL is left alone until it lets go.
//!
//! nRF54LM20A anomaly 105: a TWIM disabled while a peer stretches the clock in a transaction stops
//! responding until a device reset. So the peripheral is disabled only after SCL read high on
//! every one of [`SCL_SAMPLES`] samples: to reset it after a transfer it abandoned, and to drive
//! the lines as GPIO for the release.
//!
//! A transfer abandoned at its deadline may still finish once the clock is let go, and its DMA
//! then writes the read buffer. Reads therefore land in a buffer this bus owns and copy out. The
//! write side of an abandoned transfer needs no such buffer: the pending STOP ends the transfer
//! after the byte in flight, which the DMA fetched before the caller's frame was released. At
//! worst a chip sees a truncated write, a UBX frame without its checksum or a register address
//! without its value, and all three chips discard both.
//!
//! Each outcome feeds [`Health`]: a finished or timed-out transfer counts for the chip at its
//! address, so a chip that stalls its own transfers does not take the others with it. A bus that
//! cannot be freed counts against all three, and is then left alone for [`BUS_HOLD`], so a dead
//! bus costs one recovery attempt a second.

use defmt::{info, warn};
use embassy_nrf::pac;
use embassy_nrf::pac::twim::vals::Enable;
use embassy_nrf::twim::{self, Twim};
use embassy_time::{block_for, with_timeout, Duration, Instant, Timer};
use obc_sensors::health::{Chip, Health};
use obc_sensors::{bmp581, icm20948};

/// One transfer's deadline: about 3× the longest transfer, a 300 B DDC drain at 400 kHz (303
/// bytes × 9 clocks ≈ 6.8 ms). The margin is chosen, not measured.
const BUS_TIMEOUT: Duration = Duration::from_millis(20);
/// After a bus fault, transfers are refused this long.
const BUS_HOLD: Duration = Duration::from_secs(1);
/// The largest read is a DDC drain that fills the UBX accumulator.
const RX_CAP: usize = crate::sensors::ACC_CAP;

/// The bus pins on P1.
const SDA: usize = 4;
const SCL: usize = 3;
/// Half an SCL period of the release, about 100 kHz on the 1 MHz timer tick.
const HALF_CLOCK: Duration = Duration::from_micros(5);
/// SCL must read high this many times, [`HALF_CLOCK`] apart, before the TWIM is disabled, so a
/// clock stretch in progress is not missed between two pulses. Bounded at about 100 µs.
const SCL_SAMPLES: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
pub(crate) enum BusError {
    /// The chip refused or the transfer failed on the wire.
    Twim(twim::Error),
    /// The transfer did not end within [`BUS_TIMEOUT`].
    Timeout,
    /// A line is held low and the bus could not be freed.
    Stuck,
    /// Refused: the bus is waiting out [`BUS_HOLD`] after a fault.
    Held,
}

pub(crate) struct Bus {
    twim: Twim<'static>,
    pub(crate) health: Health,
    rx: [u8; RX_CAP],
    /// A transfer was abandoned at its deadline and may not have stopped.
    abandoned: bool,
    held_until: Instant,
}

impl Bus {
    pub(crate) fn new(twim: Twim<'static>) -> Self {
        Bus { twim, health: Health::new(), rx: [0; RX_CAP], abandoned: false, held_until: Instant::MIN }
    }

    pub(crate) async fn write(&mut self, addr: u8, wr: &[u8]) -> Result<(), BusError> {
        self.transfer(addr, wr, 0).await
    }

    pub(crate) async fn write_read(&mut self, addr: u8, wr: &[u8], rd: &mut [u8]) -> Result<(), BusError> {
        self.transfer(addr, wr, rd.len()).await?;
        rd.copy_from_slice(&self.rx[..rd.len()]);
        Ok(())
    }

    async fn transfer(&mut self, addr: u8, wr: &[u8], rd_len: usize) -> Result<(), BusError> {
        if Instant::now() < self.held_until {
            return Err(BusError::Held);
        }
        if let Err(e) = self.make_idle().await {
            warn!("sensor bus: {} (SCL {=bool}, SDA {=bool}); holding off", e, line(SCL), line(SDA));
            self.health.bus_fault();
            self.held_until = Instant::now() + BUS_HOLD;
            return Err(e);
        }
        let twim = &mut self.twim;
        let rx = &mut self.rx[..rd_len];
        let done = with_timeout(BUS_TIMEOUT, async move {
            if rx.is_empty() {
                twim.write(addr, wr).await
            } else {
                twim.write_read(addr, wr, rx).await
            }
        })
        .await;
        match done {
            Ok(result) => {
                if let Some(chip) = chip_at(addr) {
                    self.health.note(chip, result.is_ok());
                }
                result.map_err(BusError::Twim)
            }
            Err(_) => {
                // A clock held low keeps the STOP pending until it is let go. The timeout counts
                // against the addressed chip only; whether the bus is still stuck is the next
                // transfer's check.
                pac::TWIM22.tasks_stop().write_value(1);
                self.abandoned = true;
                warn!("sensor bus: transfer to {=u8:#04x} timed out (SCL {=bool})", addr, line(SCL));
                if let Some(chip) = chip_at(addr) {
                    self.health.note(chip, false);
                }
                Err(BusError::Timeout)
            }
        }
    }

    /// Leave the bus idle with both lines high, or say why it cannot be.
    async fn make_idle(&mut self) -> Result<(), BusError> {
        let twim = pac::TWIM22;
        if self.abandoned && line(SCL) {
            // A transfer resumed by a released clock ends its byte and the STOP well within this.
            Timer::after_millis(1).await;
        }
        if !line(SCL) {
            return Err(BusError::Stuck);
        }
        if self.abandoned {
            if twim.events_stopped().read() == 0 {
                if !scl_steady_high() {
                    return Err(BusError::Stuck);
                }
                info!("sensor bus: resetting TWIM22 after an abandoned transfer");
                twim.enable().write(|w| w.set_enable(Enable::Disabled));
                twim.enable().write(|w| w.set_enable(Enable::Enabled));
            }
            self.abandoned = false;
        }
        if !line(SDA) {
            if !scl_steady_high() {
                return Err(BusError::Stuck);
            }
            release_sda();
            if !line(SDA) {
                return Err(BusError::Stuck);
            }
            info!("sensor bus: SDA released");
        }
        Ok(())
    }
}

/// The chip a transfer to `addr` talks to.
fn chip_at(addr: u8) -> Option<Chip> {
    match addr {
        crate::sensors::M10_ADDR => Some(Chip::Gps),
        bmp581::ADDR_DEFAULT | bmp581::ADDR_ALT => Some(Chip::Altimeter),
        icm20948::ADDR_AD0_HIGH | icm20948::ADDR_AD0_LOW | icm20948::AK_ADDR => Some(Chip::Compass),
        _ => None,
    }
}

fn line(pin: usize) -> bool {
    pac::P1.in_().read().pin(pin)
}

fn scl_steady_high() -> bool {
    (0..SCL_SAMPLES).all(|_| {
        block_for(HALF_CLOCK);
        line(SCL)
    })
}

/// Clock SCL until the chip holding SDA lets go, at most nine times, then send a STOP. Called with
/// SCL steadily high and no transaction in progress, so disabling the TWIM cannot meet anomaly
/// 105. It relies on the pins falling back, while the TWIM is disabled, to the open-drain GPIO
/// outputs the driver set up at high. If they do not, the clocks never reach the wire, SDA stays
/// low, and the transfer returns `Stuck` and the bus holds off as for any bus it cannot free.
fn release_sda() {
    let twim = pac::TWIM22;
    let p1 = pac::P1;
    let set = |pin: usize, high: bool| {
        if high {
            p1.outset().write(|w| w.set_pin(pin, true));
        } else {
            p1.outclr().write(|w| w.set_pin(pin, true));
        }
        block_for(HALF_CLOCK);
    };
    twim.enable().write(|w| w.set_enable(Enable::Disabled));
    for _ in 0..9 {
        if line(SDA) {
            break;
        }
        set(SCL, false);
        set(SCL, true);
    }
    set(SCL, false);
    set(SDA, false);
    set(SCL, true);
    set(SDA, true);
    twim.enable().write(|w| w.set_enable(Enable::Enabled));
}
