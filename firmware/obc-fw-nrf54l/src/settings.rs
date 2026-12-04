//! Persistent settings over the nRF54L's on-chip RRAM: the device side of
//! [`obc_ports::SettingsStore`], the SD-independent store the simulator mirrors with a file.
//!
//! The nRF54L's program memory is RRAM, not NOR flash: it overwrites in place with no erase, in
//! 16-byte lines. Each line endures a limited number of writes, and a write of unchanged bytes
//! still counts, so [`RramSettingsStore::write`] skips every line that already holds its bytes.
//! The controller runs buffered with a one-line buffer: a line is committed whole, as one write.
//! Unbuffered, each 32-bit word commits on its own and costs the line a write.
//!
//! `build.rs` carves the top 4 KB of the RRAM image as the named `SETTINGS` region and exports
//! `__settings_base`, which [`region_offset`] reads at runtime, so no address is hard-coded here.
//! Its low half holds the settings in the ring of [`obc_app::settings_ring`], so a reset in the
//! middle of a save leaves the previous settings.
//!
//! Writes need no cache maintenance. The instruction cache also serves data reads of RRAM, but it
//! sees every RRAM write on its bus, and a read right after a write returns the new bytes.

use embassy_nrf::peripherals::RRAMC;
use embassy_nrf::rramc::{self, Buffered, Rramc};
use embassy_nrf::Peri;
use embedded_storage::nor_flash::{NorFlash, ReadNorFlash};
use obc_app::settings_ring::{self, AREA_LEN};
use obc_app::Settings;
use obc_ports::SettingsStore;
use trouble_host::prelude::{
    AddrKind, Address, BdAddr, BondInformation, Identity, IdentityResolvingKey, LongTermKey, SecurityLevel,
};

/// Bytes the linker reserves for the whole settings page. The linker script is the authority, and
/// this mirror is what the ceiling asserts below hold the carve's last resident against.
const SETTINGS_PAGE_LEN: u32 = 4096;

/// RRAM write granularity (one 128-bit line). Every write is a whole number of these, or
/// [`Rramc::write`] rejects it as unaligned.
const RRAM_WRITE_LINE: usize = 16;

/// Byte offset of the reserved settings page within the RRAM image: the address of the
/// `__settings_base` linker symbol, read at runtime so the address lives only in the linker script.
fn region_offset() -> u32 {
    extern "C" {
        static __settings_base: u8;
    }
    core::ptr::addr_of!(__settings_base) as u32
}

/// Base address of the DFU boot-state page, from the `__boot_state_base` linker symbol. RRAM starts
/// at 0, so the address doubles as the [`Rramc`] write offset.
fn boot_state_base() -> u32 {
    extern "C" {
        static __boot_state_base: u8;
    }
    core::ptr::addr_of!(__boot_state_base) as u32
}

fn decode_boot_state() -> obc_dfu::BootState {
    // SAFETY: the linker reserves the 4 KB BOOT_STATE region; RRAM is memory-mapped and always
    // readable, and its one writer is the settings store, on the one thread-mode executor.
    let page = unsafe { core::slice::from_raw_parts(boot_state_base() as *const u8, obc_dfu::PAGE_LEN) };
    obc_dfu::BootState::decode(page)
}

/// Whether the running image is an unconfirmed update trial. It needs no store: the page is read in
/// place. `#[inline(never)]` keeps the decoded state out of the caller's frame.
#[inline(never)]
pub(crate) fn trial_boot() -> bool {
    matches!(decode_boot_state(), obc_dfu::BootState::Trial { .. })
}

/// Base address of the blob-stage carve, from the `__semmc_stage_base` linker symbol.
fn semmc_stage_base() -> u32 {
    extern "C" {
        static __semmc_stage_base: u8;
    }
    core::ptr::addr_of!(__semmc_stage_base) as u32
}

// The armer writes whole 16-byte RRAMC lines with no read-modify-write, because the shared codec
// pads every encoded blob to a line multiple. Mirrored here so a codec change fails loud.
const _: () = assert!(
    obc_dfu::MAX_ENCODED_LEN.is_multiple_of(RRAM_WRITE_LINE),
    "boot-state blobs must stay 16-byte-line aligned for RRAMC",
);
const _: () = assert!(obc_dfu::MAX_ENCODED_LEN <= obc_dfu::PAGE_LEN);

/// The settings area at the page base, in the memory map.
fn settings_area() -> &'static [u8; AREA_LEN] {
    // SAFETY: the linker reserves the 4 KB SETTINGS region; RRAM is memory-mapped and always
    // readable, and this store is the sole writer, on the one thread-mode executor.
    unsafe { &*(region_offset() as *const [u8; AREA_LEN]) }
}

/// The carve layout is: settings ring @0 (2 KB), @2048 retired, arm marker @2064 (48 B), @2560
/// and @2576 retired, BLE bond @3072 (64 B). A retired offset must not be reused without a fresh
/// magic, because a device that carries the old bytes would decode them as the new record.
const RETIRED_ID_MARKS_OFFSET: u32 = 2560;

/// Byte offset of the DFU arm-marker slot: the armer's breadcrumb, written right after the `Armed`
/// boot-state write and consumed by the boot-outcome reconcile on the next boot. A torn slot reads
/// as "no arm happened".
const ARM_MARKER_OFFSET: u32 = 2064;
/// The marker is whole RRAM write lines by construction, and must stay clear of retired records.
const _: () = assert!(obc_app::dfu::ARM_MARKER_LEN.is_multiple_of(RRAM_WRITE_LINE));
const _: () = assert!(ARM_MARKER_OFFSET + obc_app::dfu::ARM_MARKER_LEN as u32 <= RETIRED_ID_MARKS_OFFSET);

/// Byte offset of the BLE bond slot: the one bonded peer's identity and keys (LTK and IRK),
/// persisted so a power cycle or a firmware reflash lands straight back in the bonded and encrypted
/// link. One slot: a fresh pairing replaces it.
const BOND_OFFSET: u32 = 3072;
const _: () = assert!(RETIRED_ID_MARKS_OFFSET + RRAM_WRITE_LINE as u32 <= BOND_OFFSET);
/// The bond slot's tag; anything else there reads as "no bond" rather than garbage, and the device
/// falls back to open pairing. `OBCP` is distinct from the other RRAM records' magics.
const BOND_MAGIC: [u8; 4] = *b"OBCP";

const _: () = assert!(AREA_LEN as u32 <= ARM_MARKER_OFFSET);
const _: () = assert!(BOND_OFFSET + BOND_SLOT_LEN as u32 <= SETTINGS_PAGE_LEN);
/// Bond blob layout version (bump on any field change — an old version reads as no bond).
const BOND_VERSION: u8 = 1;
/// The bond slot's fixed length: 4 RRAM lines (a whole number of the 16-byte write granularity).
/// Layout: `magic(4) · version(1) · is_bonded(1) · security_level(1) · addr_kind(1) · addr(6) ·
/// irk_present(1) · pad(1) · LTK(16) · IRK(16) · pad(12) · crc32(4)` over bytes `[0..60]`.
const BOND_SLOT_LEN: usize = 64;

/// RRAM-backed settings store: owns the [`Rramc`] controller and reads/writes the carved page.
pub struct RramSettingsStore {
    // The driver writes this parameter to `CONFIG.WRITEBUFSIZE`, which counts 16-byte lines, not
    // bytes. A larger buffer would hang the driver's per-line wait for an empty buffer.
    rram: Rramc<'static, Buffered<1>>,
}

impl RramSettingsStore {
    /// Take the `RRAMC` peripheral and build the controller. Reads are plain memory-mapped reads.
    pub fn new(rram: Peri<'static, RRAMC>) -> Self {
        RramSettingsStore { rram: Rramc::new_buffered(rram) }
    }

    /// Write whole lines at `off` in address order, skipping each line that already holds its
    /// bytes. Every RRAM write of this store goes through here.
    fn write(&mut self, off: u32, bytes: &[u8]) -> Result<(), rramc::Error> {
        #[cfg(feature = "debug-uart")]
        let tear_after = crate::fault_inject::take_tear();
        for (i, line) in bytes.chunks(RRAM_WRITE_LINE).enumerate() {
            let at = off + (i * RRAM_WRITE_LINE) as u32;
            let mut stored = [0u8; RRAM_WRITE_LINE];
            self.rram.read(at, &mut stored[..line.len()])?;
            if stored[..line.len()] != *line {
                self.rram.write(at, line)?;
            }
            #[cfg(feature = "debug-uart")]
            if tear_after == Some(i + 1) {
                defmt::warn!("settings: fault tear reset after line {=usize} @ {=u32:#010x}", i + 1, at);
                cortex_m::peripheral::SCB::sys_reset();
            }
        }
        Ok(())
    }

    /// Decode the DFU boot-state page: a plain memory-mapped read, because RRAM is XIP-readable.
    /// Anything torn, blank or foreign decodes to `Idle { installed: None }`.
    pub fn read_boot_state(&mut self) -> obc_dfu::BootState {
        decode_boot_state()
    }

    /// Zero every settings record but the newest, so no earlier settings stay readable: a factory
    /// reset does it after its save.
    pub fn erase_stale_settings(&mut self) -> Result<(), obc_ports::SettingsSaveError> {
        for at in settings_ring::stale_records(settings_area()) {
            if let Err(e) = self.write(region_offset() + at as u32, &[0; settings_ring::RECORD_LEN]) {
                defmt::warn!("settings: RRAM erase failed: {}", e);
                return Err(obc_ports::SettingsSaveError::Backend);
            }
        }
        defmt::info!("settings: erased the stale settings records");
        Ok(())
    }

    /// Persist a DFU boot state to the BOOT_STATE page, through the same line-write path as the
    /// settings. Returns `false` on a controller error, and the caller must then not
    /// proceed to the reset: an unwritten arm must never reboot the device into the bootloader.
    pub fn write_boot_state(&mut self, state: &obc_dfu::BootState) -> bool {
        let off = boot_state_base();
        match state.write_to(|offset, data| self.write(off + offset, data)) {
            Ok(()) => {
                defmt::info!("dfu: wrote boot state to RRAM @ {=u32:#010x}", off);
                true
            }
            Err(e) => {
                defmt::warn!("dfu: boot-state RRAM write failed: {}", e);
                false
            }
        }
    }

    /// Stage the sEMMC soft-peripheral image into the `SEMMC_STAGE` carve: the armer's blob handoff
    /// to the bootloader, which boots the card through this copy.
    ///
    /// The write order inside the carve is the commit story. The blob body lands first, in 16-byte
    /// RRAMC lines with a zero-padded tail, and the CRC-framed header line lands last, so a power
    /// cut mid-stage leaves a carve that fails [`obc_dfu::validate_stage`] and is indistinguishable
    /// from "never staged". When the carve already validates to these exact bytes, nothing is
    /// written. Returns `false` on a controller error or a failed readback, and the armer then
    /// aborts with the boot-state page untouched.
    pub fn stage_semmc_blob(&mut self, blob: &[u8]) -> bool {
        let base = semmc_stage_base();
        // SAFETY: the linker reserves the SEMMC_STAGE carve; RRAM is memory-mapped and always
        // readable, and this store is the sole writer.
        let carve = unsafe { core::slice::from_raw_parts(base as *const u8, obc_dfu::STAGE_LEN) };
        if obc_dfu::validate_stage(carve) == Some(blob) {
            defmt::info!("dfu: sEMMC blob already staged ({=usize} B) — skipping the write", blob.len());
            return true;
        }
        let Some(header) = obc_dfu::encode_stage_header(blob) else {
            defmt::warn!("dfu: sEMMC blob ({=usize} B) is not the image the bootloader runs", blob.len());
            return false;
        };
        // Blob body first, in whole 16-byte lines; the tail line is zero-padded.
        let mut off = base + obc_dfu::STAGE_HEADER_LEN as u32;
        for chunk in blob.chunks(256) {
            let mut lines = [0u8; 256];
            lines[..chunk.len()].copy_from_slice(chunk);
            let padded = chunk.len().div_ceil(RRAM_WRITE_LINE) * RRAM_WRITE_LINE;
            if let Err(e) = self.write(off, &lines[..padded]) {
                defmt::warn!("dfu: sEMMC blob stage write failed @ {=u32:#010x}: {}", off, e);
                return false;
            }
            off += padded as u32;
        }
        // The header line is the commit point.
        if let Err(e) = self.write(base, &header) {
            defmt::warn!("dfu: sEMMC blob stage header write failed: {}", e);
            return false;
        }
        // Readback through the same validator the bootloader uses: a stage the bootloader would
        // reject must fail the arm here, where the app can say so.
        let ok = obc_dfu::validate_stage(carve) == Some(blob);
        if ok {
            defmt::info!("dfu: staged sEMMC blob ({=usize} B) to RRAM @ {=u32:#010x}", blob.len(), base);
        } else {
            defmt::warn!("dfu: sEMMC blob stage readback mismatch @ {=u32:#010x}", base);
        }
        ok
    }

    /// Persist the DFU arm marker: the armer's breadcrumb, written right after the `Armed`
    /// boot-state write, so the next boot can tell a failed install from a plain boot. Best-effort,
    /// and the caller proceeds to the reboot either way.
    pub fn write_arm_marker(&mut self, marker: &obc_app::dfu::ArmMarker) -> bool {
        let off = region_offset() + ARM_MARKER_OFFSET;
        match self.write(off, &obc_app::dfu::encode_arm_marker(marker)) {
            Ok(()) => true,
            Err(e) => {
                defmt::warn!("dfu: arm-marker RRAM write failed: {}", e);
                false
            }
        }
    }

    /// Load the DFU arm marker, or `None` when the slot is blank, torn or a foreign layout, which
    /// means no arm happened.
    pub fn read_arm_marker(&mut self) -> Option<obc_app::dfu::ArmMarker> {
        let off = region_offset() + ARM_MARKER_OFFSET;
        let mut buf = [0u8; obc_app::dfu::ARM_MARKER_LEN];
        match self.rram.read(off, &mut buf) {
            Ok(()) => obc_app::dfu::decode_arm_marker(&buf),
            Err(e) => {
                defmt::warn!("dfu: arm-marker RRAM read failed: {} → treating as no marker", e);
                None
            }
        }
    }

    /// Clear the DFU arm marker. Called wherever a boot-outcome verdict is delivered, so each
    /// arm's card shows exactly once.
    pub fn clear_arm_marker(&mut self) {
        let off = region_offset() + ARM_MARKER_OFFSET;
        if let Err(e) = self.write(off, &[0u8; obc_app::dfu::ARM_MARKER_LEN]) {
            defmt::warn!("dfu: arm-marker RRAM clear failed: {}", e);
        }
    }

    /// Load the stored BLE bond, or `None` when the slot is blank, torn or CRC-bad, in which case
    /// the device advertises open and pairs afresh. Reconstructs the full [`BondInformation`] the
    /// host adds to its resolving list, so the bonded phone's rotating address resolves silently.
    pub fn load_bond(&mut self) -> Option<BondInformation> {
        let off = region_offset() + BOND_OFFSET;
        let mut buf = [0u8; BOND_SLOT_LEN];
        match self.rram.read(off, &mut buf) {
            Ok(()) => {
                let bond = decode_bond(&buf);
                match &bond {
                    Some(_) => defmt::info!("settings: loaded BLE bond from RRAM @ {=u32:#010x}", off),
                    None => defmt::info!("settings: no valid BLE bond @ {=u32:#010x} → open pairing", off),
                }
                bond
            }
            Err(e) => {
                defmt::warn!("settings: bond RRAM read failed: {} → open pairing", e);
                None
            }
        }
    }

    /// Persist the single BLE bond; a fresh pairing replaces whatever was here.
    pub fn save_bond(&mut self, bond: &BondInformation) {
        let off = region_offset() + BOND_OFFSET;
        let bytes = encode_bond(bond);
        match self.write(off, &bytes) {
            Ok(()) => defmt::info!("settings: wrote BLE bond to RRAM @ {=u32:#010x}", off),
            Err(e) => defmt::warn!("settings: bond RRAM write failed: {}", e),
        }
    }

    /// Clear the stored BLE bond, so [`load_bond`](Self::load_bond) reads "no bond" and the device
    /// returns to open pairing. Used when the peer signals it lost its keys.
    pub fn clear_bond(&mut self) -> Result<(), obc_app::ble::BondError> {
        let off = region_offset() + BOND_OFFSET;
        let zero = [0u8; BOND_SLOT_LEN];
        match self.write(off, &zero) {
            Ok(()) => {
                let mut check = [0xff; BOND_SLOT_LEN];
                if self.rram.read(off, &mut check).is_err() || check != zero {
                    return Err(obc_app::ble::BondError::StoreVerifyFailed);
                }
                defmt::info!("settings: cleared BLE bond @ {=u32:#010x}", off);
                Ok(())
            }
            Err(e) => {
                defmt::warn!("settings: bond RRAM clear failed: {}", e);
                Err(obc_app::ble::BondError::StoreWriteFailed)
            }
        }
    }
}

/// Serialize a [`BondInformation`] into the fixed [`BOND_SLOT_LEN`] slot, with a trailing CRC-32
/// over the payload so a torn write reads back invalid.
fn encode_bond(bond: &BondInformation) -> [u8; BOND_SLOT_LEN] {
    let mut buf = [0u8; BOND_SLOT_LEN];
    buf[0..4].copy_from_slice(&BOND_MAGIC);
    buf[4] = BOND_VERSION;
    buf[5] = bond.is_bonded as u8;
    buf[6] = match bond.security_level {
        SecurityLevel::NoEncryption => 0,
        SecurityLevel::Encrypted => 1,
        SecurityLevel::EncryptedAuthenticated => 2,
    };
    buf[7] = bond.identity.addr.kind.into_inner();
    buf[8..14].copy_from_slice(bond.identity.addr.addr.raw());
    match bond.identity.irk {
        Some(irk) => {
            buf[14] = 1;
            buf[32..48].copy_from_slice(&irk.to_le_bytes());
        }
        None => buf[14] = 0,
    }
    buf[16..32].copy_from_slice(&bond.ltk.to_le_bytes());
    let mut crc = obc_crc::Crc32::new();
    crc.update(&buf[..BOND_SLOT_LEN - 4]);
    buf[BOND_SLOT_LEN - 4..].copy_from_slice(&crc.finalize().to_le_bytes());
    buf
}

/// Reconstruct a [`BondInformation`] from a slot, or `None` if the magic, version or CRC does not
/// check out.
fn decode_bond(buf: &[u8; BOND_SLOT_LEN]) -> Option<BondInformation> {
    if buf[0..4] != BOND_MAGIC || buf[4] != BOND_VERSION {
        return None;
    }
    let mut crc = obc_crc::Crc32::new();
    crc.update(&buf[..BOND_SLOT_LEN - 4]);
    let stored = u32::from_le_bytes([buf[60], buf[61], buf[62], buf[63]]);
    if crc.finalize() != stored {
        return None;
    }
    let is_bonded = buf[5] != 0;
    let security_level = match buf[6] {
        0 => SecurityLevel::NoEncryption,
        1 => SecurityLevel::Encrypted,
        _ => SecurityLevel::EncryptedAuthenticated,
    };
    let mut addr = [0u8; 6];
    addr.copy_from_slice(&buf[8..14]);
    let address = Address::new(AddrKind(buf[7]), BdAddr::new(addr));
    let irk = if buf[14] != 0 {
        let mut b = [0u8; 16];
        b.copy_from_slice(&buf[32..48]);
        IdentityResolvingKey::from_le_bytes(b)
    } else {
        None
    };
    let mut ltk = [0u8; 16];
    ltk.copy_from_slice(&buf[16..32]);
    let identity = Identity { addr: address, irk };
    Some(BondInformation::new(identity, LongTermKey::from_le_bytes(ltk), security_level, is_bonded))
}

impl SettingsStore for RramSettingsStore {
    type Value = Settings;

    fn load(&mut self) -> Option<Settings> {
        let Some((record, seq)) = settings_ring::newest(settings_area()) else {
            defmt::info!("settings: no valid record → booting factory settings");
            return None;
        };
        let settings = settings_ring::record_settings(settings_area(), record);
        match settings {
            Some(_) => defmt::info!("settings: loaded record {=usize} seq {=u32}", record, seq),
            None => {
                defmt::warn!("settings: record {=usize} seq {=u32} does not decode → factory settings", record, seq)
            }
        }
        settings
    }

    fn save(&mut self, s: &Settings) -> Result<(), obc_ports::SettingsSaveError> {
        let renamed = settings_ring::load(settings_area()).unwrap_or(Settings::FACTORY).device_name != s.device_name;
        if let Some((at, record)) = settings_ring::save(settings_area(), s) {
            let off = region_offset() + at as u32;
            if let Err(e) = self.write(off, &record) {
                defmt::warn!("settings: RRAM write failed: {}", e);
                return Err(obc_ports::SettingsSaveError::Backend);
            }
            defmt::info!("settings: wrote record @ {=u32:#010x}", off);
        }
        crate::link_control::mark_device_settings_changed(renamed);
        Ok(())
    }
}
