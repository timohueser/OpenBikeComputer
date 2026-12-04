//! The bootloader's engine: one entry's rung (`obcu-update.md` §4), run over [`InstallIo`].
//!
//! All sequencing lives here as a pure driver, so `obc-boot` only wires real card block reads and
//! RRAMC line writes into it and maps the returned [`Outcome`] to an LED pattern, the count, and a
//! jump or a park.
//!
//! The armer resolves the whole staged object, so the extent chain reads as `64-byte OBCU
//! header ‖ raw image` (`obcu-update.md`). Both passes skip the first [`HEADER_LEN`] bytes: the
//! verify CRC covers the raw image only, and the flash pass writes the raw image to the app slot.
//!
//! The attempt lines live outside the CRC frame, so setting one preserves the pending record.

use crate::crc32::Crc32;
use crate::image::{looks_like_vector_table, ImageHeader, HEADER_LEN, MAX_IMAGE_LEN};
use crate::ladder::{ladder, may_fall_back, Rung};
use crate::state::{AttemptLines, BootState, Extent, LastOutcome, OutcomeKind, StagedRef};

pub const SD_BLOCK_LEN: usize = 512;

/// RRAMC write granularity. Every [`InstallIo::write_lines`] call is a whole number of these, at a
/// line-aligned address.
pub const RRAM_LINE_LEN: usize = 16;

/// Retries of the flash pass after a failed readback or RRAM write: `1 + FLASH_RETRIES` passes in
/// total, then [`Outcome::Park`].
pub const FLASH_RETRIES: u32 = 3;

/// The byte that pads the image tail up to a whole RRAM line; it matches erased RRAM.
pub const PAD_BYTE: u8 = 0xFF;

/// The bootloader passes the slot in, so the engine checks that the padded image fits without
/// knowing the board's memory map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Slot {
    /// First byte of the slot; 16-byte-line aligned.
    pub base: u32,
    pub len: u32,
}

impl Slot {
    /// Whether the slot's first two words make a vector table the bootloader may jump through:
    /// the initial SP in RAM, and a reset vector that is a Thumb address inside the slot.
    pub fn boots(&self, table: [u8; 8]) -> bool {
        let reset = u32::from_le_bytes([table[4], table[5], table[6], table[7]]);
        looks_like_vector_table(&table[..4]) && reset & 1 == 1 && reset.wrapping_sub(self.base) < self.len
    }
}

/// An IO operation failed. The engine maps a failure by which call failed, so the driver keeps the
/// error detail in its own log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IoError;

/// Which pass the engine is in; the driver uses it for the LED heartbeat and throughput.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Verify,
    Flash,
    Readback,
}

/// The IO the engine drives. The engine owns what each failure means.
pub trait InstallIo {
    /// Reads whole blocks from absolute SD block `start_block`. `buf.len()` is always a non-zero
    /// multiple of [`SD_BLOCK_LEN`].
    fn read_blocks(&mut self, start_block: u32, buf: &mut [u8]) -> Result<(), IoError>;

    /// Writes to absolute RRAM address `addr`, which is line-aligned; `data.len()` is a non-zero
    /// multiple of [`RRAM_LINE_LEN`].
    fn write_lines(&mut self, addr: u32, data: &[u8]) -> Result<(), IoError>;

    /// Reads back from absolute RRAM address `addr`. The read must observe what
    /// [`write_lines`](Self::write_lines) wrote.
    fn read_flash(&mut self, addr: u32, buf: &mut [u8]) -> Result<(), IoError>;

    /// Writes whole lines at `offset` in the boot-state page, outside its CRC frame (the attempt
    /// lines), and reads them back.
    fn write_page_lines(&mut self, offset: u32, data: &[u8]) -> Result<(), IoError>;

    fn write_state(&mut self, state: &BootState) -> Result<(), IoError>;

    /// Called at the start of each pass and after every chunk.
    fn progress(&mut self, _phase: Phase, _done: u32, _total: u32) {}
}

/// What the bootloader does after [`run`] or [`card_lost`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Boot the image in the slot.
    Jump,
    /// The give-up rule wrote its `Idle`: show it, then boot the image in the slot.
    GaveUp,
    /// An update is in the slot and its `Trial` is written: set the count to
    /// [`AFTER_INSTALL`](crate::count::AFTER_INSTALL) and jump straight into it.
    Installed,
    /// A snapshot is back in the slot and its `Idle` is written: set the count to
    /// [`AFTER_RESTORE`](crate::count::AFTER_RESTORE) and jump.
    Restored,
    /// A card read failed: back off, bring the card up again and [`run`] again, or give the card
    /// up with [`card_lost`].
    SdError,
    /// Wait for the watchdog without feeding it.
    Park,
}

/// This entry's decision from the page as it is now and the slot's first eight bytes.
pub fn entry(page: &[u8], attempts: u32, slot: &Slot, table: [u8; 8]) -> (BootState, AttemptLines, Rung) {
    let state = BootState::decode(page);
    let lines = AttemptLines::read(&state, page);
    let rung = ladder(&state, attempts, lines, slot.boots(table));
    (state, lines, rung)
}

/// [`entry`] with the vector table read through `io`; an unreadable table is a bad one.
fn decide(page: &[u8], attempts: u32, slot: &Slot, io: &mut impl InstallIo) -> (BootState, AttemptLines, Rung) {
    let mut table = [0u8; 8];
    if io.read_flash(slot.base, &mut table).is_err() {
        table = [0; 8];
    }
    entry(page, attempts, slot, table)
}

enum StreamError {
    /// The extent chain ran out before the requested bytes: a malformed stage.
    Exhausted,
    /// An SD read failed; possibly transient.
    Io,
}

/// Byte-stream reader over an extent chain. It hides the 512-byte block granularity, because the
/// header skip and the tail chunk do not align to blocks. Whole-block spans go straight into the
/// caller's buffer; shorter reads go through a one-block scratch.
struct ExtentStream<'a> {
    extents: &'a [Extent],
    idx: usize,
    blocks_done: u32,
    scratch: [u8; SD_BLOCK_LEN],
    scratch_pos: usize,
    scratch_len: usize,
}

impl<'a> ExtentStream<'a> {
    fn new(extents: &'a [Extent]) -> Self {
        ExtentStream { extents, idx: 0, blocks_done: 0, scratch: [0; SD_BLOCK_LEN], scratch_pos: 0, scratch_len: 0 }
    }

    /// The next absolute block, or `None` when the chain is exhausted. A block-index overflow from
    /// garbage extents also reads as exhaustion, so this never panics.
    fn next_block(&mut self) -> Option<(u32, u32)> {
        loop {
            let e = self.extents.get(self.idx)?;
            let left = e.blocks.saturating_sub(self.blocks_done);
            if left == 0 {
                self.idx += 1;
                self.blocks_done = 0;
                continue;
            }
            let start = e.start_block.checked_add(self.blocks_done)?;
            return Some((start, left));
        }
    }

    /// Fills `out` completely from the chain's byte stream.
    fn fill(&mut self, io: &mut impl InstallIo, out: &mut [u8]) -> Result<(), StreamError> {
        let mut w = 0;
        while w < out.len() {
            if self.scratch_pos < self.scratch_len {
                let n = (self.scratch_len - self.scratch_pos).min(out.len() - w);
                out[w..w + n].copy_from_slice(&self.scratch[self.scratch_pos..self.scratch_pos + n]);
                self.scratch_pos += n;
                w += n;
                continue;
            }
            let (start, left) = self.next_block().ok_or(StreamError::Exhausted)?;
            let whole = ((out.len() - w) / SD_BLOCK_LEN).min(left as usize);
            if whole > 0 {
                io.read_blocks(start, &mut out[w..w + whole * SD_BLOCK_LEN]).map_err(|_| StreamError::Io)?;
                self.blocks_done += whole as u32;
                w += whole * SD_BLOCK_LEN;
            } else {
                io.read_blocks(start, &mut self.scratch).map_err(|_| StreamError::Io)?;
                self.blocks_done += 1;
                self.scratch_pos = 0;
                self.scratch_len = SD_BLOCK_LEN;
            }
        }
        Ok(())
    }
}

enum VerifyError {
    /// The staged image does not match the record in the boot-state page.
    Mismatch,
    /// An SD read failed. It can be transient, so the arm must not be cleared.
    Io,
}

/// Streams the whole chain, checks the embedded header against the staged record, and CRCs the raw
/// image before this attempt writes to the slot. A zero or oversized image, or one whose padded length
/// exceeds the slot, is a mismatch here rather than a partial flash later.
fn verify(io: &mut impl InstallIo, staged: &StagedRef, slot: &Slot, buf: &mut [u8]) -> Result<(), VerifyError> {
    let len = staged.len;
    // The codec already pins len and crc32 against the header; these gates are about the slot.
    if len == 0 || len > MAX_IMAGE_LEN || padded_len(len) > slot.len {
        return Err(VerifyError::Mismatch);
    }
    let mut stream = ExtentStream::new(staged.extents());
    // The chain starts with the file's own OBCU header. It must match the header the armer
    // recorded, or the blocks on card are not the image this arm described.
    let mut hdr = [0u8; HEADER_LEN];
    match stream.fill(io, &mut hdr) {
        Ok(()) => {}
        Err(StreamError::Exhausted) => return Err(VerifyError::Mismatch),
        Err(StreamError::Io) => return Err(VerifyError::Io),
    }
    if ImageHeader::decode(&hdr) != Some(staged.header) {
        return Err(VerifyError::Mismatch);
    }
    io.progress(Phase::Verify, 0, len);
    let mut crc = Crc32::new();
    let mut done = 0usize;
    while done < len as usize {
        let n = buf.len().min(len as usize - done);
        match stream.fill(io, &mut buf[..n]) {
            Ok(()) => {}
            Err(StreamError::Exhausted) => return Err(VerifyError::Mismatch),
            Err(StreamError::Io) => return Err(VerifyError::Io),
        }
        crc.update(&buf[..n]);
        done += n;
        io.progress(Phase::Verify, done as u32, len);
    }
    if crc.finalize() != staged.crc32 {
        return Err(VerifyError::Mismatch);
    }
    Ok(())
}

enum PassError {
    /// An SD read failed; abort the run with the state untouched.
    Sd,
    /// An RRAM write or readback failed; retry the flash pass, then give up.
    Flash,
}

/// Re-streams the extents, skips the container header, and writes the raw image to the slot in
/// line-aligned chunks, with the tail padded with [`PAD_BYTE`].
fn flash_pass(io: &mut impl InstallIo, staged: &StagedRef, slot: &Slot, buf: &mut [u8]) -> Result<(), PassError> {
    let len = staged.len as usize;
    let mut stream = ExtentStream::new(staged.extents());
    // Skip the container header. An exhausted chain here means the card changed mid-install, so it
    // is an SD problem, not a bad stage.
    let mut hdr = [0u8; HEADER_LEN];
    stream.fill(io, &mut hdr).map_err(|_| PassError::Sd)?;
    io.progress(Phase::Flash, 0, len as u32);
    let mut done = 0usize;
    while done < len {
        let n = buf.len().min(len - done);
        stream.fill(io, &mut buf[..n]).map_err(|_| PassError::Sd)?;
        // Pad the tail chunk up to a whole RRAM line. Verify pinned padded_len <= slot.len, so the
        // pad never writes past the slot.
        let padded = n.div_ceil(RRAM_LINE_LEN) * RRAM_LINE_LEN;
        // An off-contract buffer fails the pass instead of panicking.
        let chunk = buf.get_mut(..padded).ok_or(PassError::Flash)?;
        chunk[n..].fill(PAD_BYTE);
        io.write_lines(slot.base + done as u32, chunk).map_err(|_| PassError::Flash)?;
        done += n;
        io.progress(Phase::Flash, done as u32, len as u32);
    }
    Ok(())
}

/// CRCs the just-written slot bytes, pad excluded, because the CRC is defined over the raw image.
fn readback(io: &mut impl InstallIo, staged: &StagedRef, slot: &Slot, buf: &mut [u8]) -> Result<bool, PassError> {
    let len = staged.len as usize;
    io.progress(Phase::Readback, 0, len as u32);
    let mut crc = Crc32::new();
    let mut done = 0usize;
    while done < len {
        let n = buf.len().min(len - done);
        io.read_flash(slot.base + done as u32, &mut buf[..n]).map_err(|_| PassError::Flash)?;
        crc.update(&buf[..n]);
        done += n;
        io.progress(Phase::Readback, done as u32, len as u32);
    }
    Ok(crc.finalize() == staged.crc32)
}

/// Up to `1 +` [`FLASH_RETRIES`] flash passes, each followed by a full readback. An SD read error
/// aborts immediately; a write or readback failure uses one retry.
fn flash_verified(io: &mut impl InstallIo, staged: &StagedRef, slot: &Slot, buf: &mut [u8]) -> Result<(), PassError> {
    let mut attempts_left = 1 + FLASH_RETRIES;
    loop {
        attempts_left -= 1;
        let failed = match flash_pass(io, staged, slot, buf) {
            Err(PassError::Sd) => return Err(PassError::Sd),
            Err(PassError::Flash) => true,
            Ok(()) => match readback(io, staged, slot, buf) {
                Err(PassError::Sd) => return Err(PassError::Sd),
                Err(PassError::Flash) => true,
                Ok(matched) => !matched,
            },
        };
        if !failed {
            return Ok(());
        }
        if attempts_left == 0 {
            return Err(PassError::Flash);
        }
    }
}

fn padded_len(len: u32) -> u32 {
    len.div_ceil(RRAM_LINE_LEN as u32) * RRAM_LINE_LEN as u32
}

// An image at `MAX_IMAGE_LEN` fills the slot, so its padded length must not spill past the end.
const _: () = assert!(crate::layout::APP_SLOT_LEN.is_multiple_of(RRAM_LINE_LEN as u32));

/// A failure before this run wrote the slot: the give-up `idle` and a jump while
/// [`may_fall_back`] allows it, else a park. A failed write of `idle` still jumps: the slot is
/// untouched, and the next entry decides again.
fn fall_back(rung: Rung, lines: AttemptLines, io: &mut impl InstallIo, idle: &BootState) -> Outcome {
    if !may_fall_back(rung, lines) {
        return Outcome::Park;
    }
    let _ = io.write_state(idle);
    Outcome::GaveUp
}

/// Sets the record's next attempt line, flashes `source`, then writes `done`. `lines` are the
/// record's attempt lines, and `undo` is what [`fall_back`] writes when the line does not take.
#[allow(clippy::too_many_arguments)]
fn flash(
    io: &mut impl InstallIo,
    source: &StagedRef,
    slot: &Slot,
    buf: &mut [u8],
    rung: Rung,
    mut lines: AttemptLines,
    undo: &BootState,
    done: &BootState,
) -> Outcome {
    // With every line set the record may write the slot no more.
    let Some(offset) = lines.next() else { return Outcome::Park };
    if io.write_page_lines(offset, &[0xFF; RRAM_LINE_LEN]).is_err() {
        return fall_back(rung, lines, io, undo);
    }
    lines.set_next();
    match flash_verified(io, source, slot, buf) {
        Err(PassError::Sd) => Outcome::SdError,
        Err(PassError::Flash) => Outcome::Park,
        Ok(()) if io.write_state(done).is_err() => Outcome::Park,
        Ok(()) if matches!(rung, Rung::Install { .. }) => Outcome::Installed,
        Ok(()) => Outcome::Restored,
    }
}

/// Runs this entry's rung over `io`, decided from `page` as it is now: the bootloader calls it
/// again after every [`Outcome::SdError`], and the retry sees the lines the last run set.
/// `attempts` is the entry's count and `buf` the staging buffer, a non-zero multiple of
/// [`SD_BLOCK_LEN`]. It never panics on any page content.
pub fn run(page: &[u8], attempts: u32, slot: &Slot, io: &mut impl InstallIo, buf: &mut [u8]) -> Outcome {
    debug_assert!(!buf.is_empty() && buf.len().is_multiple_of(SD_BLOCK_LEN), "buffer must be whole SD blocks");
    // Clamp to whole blocks; an unusable buffer parks instead of corrupting the arithmetic below.
    let whole = buf.len() - buf.len() % SD_BLOCK_LEN;
    if whole == 0 {
        return Outcome::Park;
    }
    let buf = &mut buf[..whole];
    let (state, lines, rung) = decide(page, attempts, slot, io);

    match (rung, &state) {
        (Rung::Jump, _) => Outcome::Jump,
        (Rung::GiveUp, _) => fall_back(rung, lines, io, &state.give_up()),
        (Rung::Park { rewind }, _) => {
            if rewind {
                let _ = lines.rewind(|offset, data| io.write_page_lines(offset, data));
            }
            Outcome::Park
        }

        (Rung::Install { .. }, BootState::Armed { generation, update, rollback }) => {
            match verify(io, update, slot, buf) {
                Err(VerifyError::Io) => return Outcome::SdError,
                // A bad stage never costs the running firmware.
                Err(VerifyError::Mismatch) => {
                    let rejected = BootState::Idle {
                        installed: rollback.map(|r| r.header),
                        previous: None,
                        last_outcome: Some(LastOutcome { kind: OutcomeKind::StageRejected, generation: *generation }),
                    };
                    return fall_back(rung, lines, io, &rejected);
                }
                Ok(()) => {}
            }
            // The snapshot rides into the Trial record, for a rollback.
            let trial = BootState::Trial { generation: *generation, installed: update.header, rollback: *rollback };
            flash(io, update, slot, buf, rung, lines, &state.give_up(), &trial)
        }

        (Rung::Rollback { .. }, BootState::Trial { generation, rollback: Some(snapshot), .. }) => {
            match verify(io, snapshot, slot, buf) {
                Err(VerifyError::Io) => return Outcome::SdError,
                // Never flash a bad snapshot over the trial image.
                Err(VerifyError::Mismatch) => return fall_back(rung, lines, io, &state.give_up()),
                Ok(()) => {}
            }
            let restored = BootState::Idle {
                installed: Some(snapshot.header),
                previous: None,
                last_outcome: Some(LastOutcome { kind: OutcomeKind::RolledBack, generation: *generation }),
            };
            flash(io, snapshot, slot, buf, rung, lines, &state.give_up(), &restored)
        }

        // A restore writes nothing until it can finish. `previous` can name freed card blocks, so
        // this header and CRC check is what makes the restore safe.
        (Rung::Restore { .. }, BootState::Idle { installed, previous: Some(previous), last_outcome }) => {
            let checked = match installed {
                Some(_) => verify(io, previous, slot, buf),
                None => Err(VerifyError::Mismatch),
            };
            match (checked, installed) {
                (Err(VerifyError::Io), _) => Outcome::SdError,
                (Ok(()), Some(installed)) => {
                    // From here it is a rollback, so a power cut resumes it.
                    let trial = BootState::Trial { generation: 0, installed: *installed, rollback: Some(*previous) };
                    // A failed write, here or of the attempt line, puts the page back as it was.
                    if io.write_state(&trial).is_err() {
                        return fall_back(rung, lines, io, &state);
                    }
                    let restored = BootState::Idle {
                        installed: Some(previous.header),
                        previous: None,
                        last_outcome: Some(LastOutcome { kind: OutcomeKind::RolledBack, generation: 0 }),
                    };
                    flash(io, previous, slot, buf, rung, AttemptLines::cleared(&trial), &state, &restored)
                }
                _ => {
                    let dropped =
                        BootState::Idle { installed: *installed, previous: None, last_outcome: *last_outcome };
                    let _ = io.write_state(&dropped);
                    if may_fall_back(rung, lines) {
                        Outcome::Jump
                    } else {
                        Outcome::Park
                    }
                }
            }
        }

        // The ladder never pairs a rung with a page that lacks its source.
        _ => Outcome::Park,
    }
}

/// The card cannot serve this entry's rung: the staged card driver is invalid, or the card stayed
/// dead past the bootloader's budget. Decided from `page` as it is now, like [`run`]: while
/// [`may_fall_back`] allows it, the give-up rule and a jump (a restore leaves the page unchanged);
/// else a park.
pub fn card_lost(page: &[u8], attempts: u32, slot: &Slot, io: &mut impl InstallIo) -> Outcome {
    let (state, lines, rung) = decide(page, attempts, slot, io);
    match rung {
        Rung::Install { .. } | Rung::Rollback { .. } | Rung::GiveUp => fall_back(rung, lines, io, &state.give_up()),
        _ if may_fall_back(rung, lines) => Outcome::Jump,
        _ => Outcome::Park,
    }
}
