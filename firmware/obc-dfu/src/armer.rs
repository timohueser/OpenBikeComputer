//! The app-side armer: the staging scan, the arm sequence, and the trial confirm, as pure logic
//! over one IO trait. The board crate owns the store, card and RRAMC plumbing.
//!
//! The armer is the trust boundary: [`scan`] verifies the container's Ed25519 signature against a
//! caller-supplied key before an arm is possible, and rejects unsigned containers. The bootloader
//! does not verify, because it is flashed once and can never be updated, so the trust root lives in
//! the half that ships with every image (see [`crate::sig`]).
//!
//! The extent chain a [`StageIo`] resolves covers the whole staged object, header included, while
//! the [`StagedRef`]'s `len`/`crc32` stay raw-image values (`obcu-update.md`). The install engine
//! consumes it with the same skip arithmetic.

use crate::engine::IoError;
use crate::image::{ImageHeader, HEADER_LEN, MAX_IMAGE_LEN};
use crate::sig::{PublicKey, Verifier, SIG_LEN, SIG_SCHEME_ED25519};
use crate::state::{BootState, Extent, LastOutcome, OutcomeKind, StagedRef, MAX_EXTENTS};
use obc_crc::Crc32;

/// Why the staging scan rejected the staged update package. The UI shows these verbatim through
/// [`describe`](ScanError::describe), so the variants are user-actionable, not internal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanError {
    /// No update package is staged.
    Missing,
    /// The object is shorter than its own header claims: a torn upload.
    Truncated,
    /// The OBCU header did not decode: bad magic, wrong version, or a failed header CRC.
    BadHeader,
    /// The CRC-32 over the image body did not match the header: a corrupt copy.
    BadCrc,
    /// The container carries no signature this firmware can verify: an unsigned image, or a future
    /// scheme. Accepting these would make the signature bypassable by re-wrapping the payload.
    Unsigned,
    /// The signature does not verify against the key this firmware trusts.
    BadSignature,
    /// `image_len` exceeds [`MAX_IMAGE_LEN`], so the image can never be flashed.
    Oversize,
    /// A card read or the extent resolve failed; possibly transient.
    Io,
}

impl ScanError {
    /// A short user-facing phrase.
    pub fn describe(&self) -> &'static str {
        match self {
            ScanError::Missing => "no update package is staged on this device",
            ScanError::Truncated => "the update package is shorter than its header claims (torn upload?)",
            ScanError::BadHeader => "the update package is not a valid update image (bad header)",
            ScanError::BadCrc => "the update package failed its CRC check (corrupt upload?)",
            ScanError::Unsigned => "the update package is not signed — this device only installs signed updates",
            ScanError::BadSignature => "the update package's signature is not valid for this device",
            ScanError::Oversize => "update image is too large for this device",
            ScanError::Io => "card read failed — try again",
        }
    }
}

pub trait StageIo {
    /// The staged package's byte length, or `None` when no package is staged.
    fn stage_len(&mut self) -> Option<u32>;

    /// The scan never reads past [`stage_len`](StageIo::stage_len).
    fn read_stage(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), IoError>;

    /// Resolves the whole object, header included, to absolute 512-byte block runs in payload
    /// order. Returns the run count. Fails when a block read fails or the runs cannot be described
    /// safely.
    fn stage_extents(&mut self, out: &mut [Extent; MAX_EXTENTS]) -> Result<usize, IoError>;
}

/// Reads the staged package, decodes its header, gates the size and the signature scheme, CRCs and
/// verifies the body in one pass, then resolves the whole-object extent chain into the
/// [`StagedRef`] the arm records. Nothing is written, so a failed scan costs nothing.
///
/// `chunk` is the caller's staging buffer, of any non-empty size. The image is read once: every
/// byte feeds the CRC and the signature hash on the way past.
///
/// `key` is a plain parameter, never swapped behind a `cfg` or a feature, so the tests exercise the
/// path that ships. The board passes [`RELEASE_PUBKEY`](crate::sig::RELEASE_PUBKEY).
pub fn scan(io: &mut impl StageIo, chunk: &mut [u8], key: &PublicKey) -> Result<StagedRef, ScanError> {
    let mut scan = Scan::begin(io, key)?;
    loop {
        if let Some(verdict) = scan.step(io, chunk, u32::MAX) {
            return verdict;
        }
    }
}

/// [`scan`] in bounded steps, so a caller can keep its loop running between them. It holds no IO
/// resource and writes nothing, so dropping it mid-scan cancels the scan with nothing to undo.
pub struct Scan {
    header: ImageHeader,
    crc: Crc32,
    verifier: Verifier,
    /// Image bytes absorbed so far.
    done: u32,
}

impl Scan {
    /// Every check that needs no bulk read: the header, the size and signature-scheme gates, the
    /// container length, and the signature and key.
    pub fn begin(io: &mut impl StageIo, key: &PublicKey) -> Result<Scan, ScanError> {
        let file_len = io.stage_len().ok_or(ScanError::Missing)?;
        if (file_len as usize) < HEADER_LEN {
            return Err(ScanError::Truncated);
        }

        let mut hdr = [0u8; HEADER_LEN];
        io.read_stage(0, &mut hdr).map_err(|_| ScanError::Io)?;
        let header = ImageHeader::decode(&hdr).ok_or(ScanError::BadHeader)?;

        if header.image_len == 0 || header.image_len > MAX_IMAGE_LEN {
            return Err(ScanError::Oversize);
        }
        // The signature gate, before any bulk read: only the scheme this device verifies, at the
        // length it must have. An unsigned container and a future scheme both land here.
        if header.sig_scheme != SIG_SCHEME_ED25519 || header.sig_len as usize != SIG_LEN {
            return Err(ScanError::Unsigned);
        }
        // `container_len` counts the signature trailer, so a file that stops before it is truncated.
        if (file_len as u64) < header.container_len() {
            return Err(ScanError::Truncated);
        }

        // Read the trailer before the streaming pass, so a malformed signature or key costs nothing.
        let mut signature = [0u8; SIG_LEN];
        io.read_stage(header.sig_offset() as u32, &mut signature).map_err(|_| ScanError::Io)?;
        let verifier = Verifier::new(key, &header, &signature).map_err(|_| ScanError::BadSignature)?;
        Ok(Scan { header, crc: Crc32::new(), verifier, done: 0 })
    }

    /// Feeds at most `budget` more image bytes, read through `chunk`, to the CRC and the verifier.
    /// `None` while image bytes remain. The step that absorbs the last byte returns the verdict of
    /// [`scan`].
    pub fn step(
        &mut self,
        io: &mut impl StageIo,
        chunk: &mut [u8],
        budget: u32,
    ) -> Option<Result<StagedRef, ScanError>> {
        debug_assert!(!chunk.is_empty(), "scan needs a non-empty staging buffer");
        let header = self.header;
        let end = header.image_len.min(self.done.saturating_add(budget));
        while self.done < end {
            let n = chunk.len().min((end - self.done) as usize);
            if io.read_stage(HEADER_LEN as u32 + self.done, &mut chunk[..n]).is_err() {
                return Some(Err(ScanError::Io));
            }
            self.crc.update(&chunk[..n]);
            self.verifier.absorb(&chunk[..n]);
            self.done += n as u32;
        }
        if self.done < header.image_len {
            return None;
        }
        // Corruption first: it is the likelier failure and the more actionable message.
        if self.crc.finalize() != header.image_crc32 {
            return Some(Err(ScanError::BadCrc));
        }
        if self.verifier.finish().is_err() {
            return Some(Err(ScanError::BadSignature));
        }

        let mut extents = [Extent::default(); MAX_EXTENTS];
        let Ok(count) = io.stage_extents(&mut extents) else { return Some(Err(ScanError::Io)) };
        // A count past the table is a resolver bug; refuse it rather than slice past the end.
        Some(
            extents
                .get(..count)
                .and_then(|extents| StagedRef::new(header, header.image_len, header.image_crc32, extents))
                .ok_or(ScanError::Io),
        )
    }
}

/// What the arm recorded as its rollback, so the caller can warn on the paths without one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rollback {
    /// The running image was snapshotted into the rollback reserve; an unconfirmed trial restores it.
    Snapshot,
    /// First install: no snapshot exists, so an unconfirmed trial is accepted, not rolled back.
    FirstInstall,
    /// The boot-state page named an installed image, but the caller could not snapshot it — the app
    /// slot no longer holds those bytes, after an SWD reflash. A snapshot would record a rollback the
    /// bootloader could never verify, so the arm proceeds without one.
    RunningMismatch,
}

/// A successful arm: what was written to the boot-state page, without the bulky extents.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArmTicket {
    pub generation: u32,
    pub rollback: Rollback,
}

/// Why an arm failed. Scan errors never reach here: [`arm`] takes a validated [`StagedRef`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArmError {
    /// The storage-blob stage could not be written or verified. The arm aborts: an `Armed` page
    /// whose carve the bootloader cannot validate would only be given up on the next boot.
    BlobStage,
    /// The boot-state page write failed. Nothing was armed; a torn page decodes to `Idle`.
    StateWrite,
    /// The page is not `Idle`: the running update is not kept yet, and its trial still holds the
    /// only rollback. Nothing was touched; the arm can run after the keep.
    NotKept,
}

/// The board-side effects [`arm`] sequences.
pub trait ArmIo {
    /// Stages the sEMMC soft-peripheral image the bootloader boots the card through into the
    /// `SEMMC_STAGE` RRAM carve: blob body first, the CRC-framed header line last, then a readback.
    /// It is idempotent, and inert without an `Armed` record that points at it.
    fn stage_boot_blob(&mut self) -> Result<(), IoError>;

    fn write_state(&mut self, state: &BootState) -> Result<(), IoError>;
}

/// The arm sequence. The order is normative: the caller snapshots the rollback first, then this
/// stages the storage blob, then it writes the `Armed` page. A power cut before the page write means
/// nothing happened, because the snapshot and the staged blob are both inert without the record that
/// points at them. The order also means a valid `Armed` page implies a valid blob carve.
///
/// Only an `Idle` page arms. A `Trial` page refuses until the keep, so one proven image is always
/// in reserve.
///
/// `rollback` is the snapshot of the outgoing image the caller already wrote and resolved. It is
/// absent on a fresh device and when the app slot no longer holds the bytes the installed record
/// describes. The snapshot is an unsigned container: the device
/// cannot re-create the original signature from slot bytes, and nothing verifies one, because the
/// bootloader's rollback path checks it by CRC.
pub fn arm(
    io: &mut impl ArmIo,
    current: &BootState,
    update: StagedRef,
    rollback: Option<StagedRef>,
) -> Result<ArmTicket, ArmError> {
    let BootState::Idle { installed, last_outcome, .. } = *current else { return Err(ArmError::NotKept) };
    let kind = match (installed, rollback) {
        (None, _) => Rollback::FirstInstall,
        (Some(_), Some(_)) => Rollback::Snapshot,
        (Some(_), None) => Rollback::RunningMismatch,
    };
    // A rollback the state never implied would record extents nothing owns.
    let rollback = installed.and(rollback);
    // The blob stage is before the commit point, so a failed stage aborts with the page untouched.
    io.stage_boot_blob().map_err(|_| ArmError::BlobStage)?;
    // The count carries through `Idle` in its outcome record, so two arms in a row never share a
    // generation and an earlier arm's marker cannot match a later outcome.
    let generation = last_outcome.map_or(0, |o| o.generation).wrapping_add(1);
    io.write_state(&BootState::Armed { generation, update, rollback }).map_err(|_| ArmError::StateWrite)?;
    Ok(ArmTicket { generation, rollback: kind })
}

/// The trial confirm: a healthy app turns a `Trial` page into an `Idle` that records `Installed`
/// and keeps the trial's snapshot as `previous`. Any other state confirms nothing. Returns the
/// state to write and the confirmed image's header.
pub fn confirm_trial(current: &BootState) -> Option<(BootState, ImageHeader)> {
    match current {
        BootState::Trial { installed, generation, rollback } => {
            let last_outcome = Some(LastOutcome { kind: OutcomeKind::Installed, generation: *generation });
            Some((BootState::Idle { installed: Some(*installed), previous: *rollback, last_outcome }, *installed))
        }
        _ => None,
    }
}
