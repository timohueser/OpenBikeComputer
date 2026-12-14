//! Engine tests. Every test drives `obc_dfu::engine::run` or `card_lost` against a `MockIo` that
//! models the card, the RRAM app slot and the boot-state page, and logs every operation. The
//! assertions pin the ordering, the retry counts, the byte math, and every failure edge.

use obc_dfu::engine::{
    card_lost, run, InstallIo, IoError, Outcome, Phase, Slot, FLASH_RETRIES, PAD_BYTE, RRAM_LINE_LEN,
};
use obc_dfu::{
    AttemptLines, BootState, Extent, ImageHeader, LastOutcome, OutcomeKind, StagedRef, APP_SLOT_BASE, ATTEMPT_LINES,
    LAST_PARK, MAX_EXTENTS, MAX_IMAGE_LEN, PAGE_LEN,
};
use std::collections::BTreeMap;

const BLOCK: usize = 512;
const HEADER_LEN: usize = 64;
/// A small model slot, so the sequencing tests stay cheap. Its base is the real one, because
/// the IO mock turns addresses into offsets.
const SLOT: Slot = Slot { base: APP_SLOT_BASE, len: 16 * 1024 };
/// The slot the bootloader really hands in.
const APP_SLOT: Slot = Slot { base: APP_SLOT_BASE, len: MAX_IMAGE_LEN };
/// Fills the flash model before any write; distinct from both image bytes and the 0xFF pad.
const FLASH_BLANK: u8 = 0xAA;
const BUF_LEN: usize = 4096;
/// A vector table the bootloader may jump through: SP in RAM, a Thumb reset vector in the slot.
const TABLE: [u8; 8] = {
    let sp = 0x2007_0000u32.to_le_bytes();
    let reset = (APP_SLOT_BASE + 0x201).to_le_bytes();
    [sp[0], sp[1], sp[2], sp[3], reset[0], reset[1], reset[2], reset[3]]
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    ReadBlocks { start: u32, blocks: u32 },
    WriteLines { addr: u32, len: u32 },
    ReadFlash,
    WritePageLines { offset: u32 },
    WriteState(&'static str),
}

struct MockIo {
    /// Absolute block index to block content.
    disk: BTreeMap<u32, [u8; BLOCK]>,
    flash: Vec<u8>,
    state_page: Vec<u8>,
    ops: Vec<Op>,
    /// Power-loss model: the write that dies mid-operation. It applies a partial prefix, then
    /// every later operation fails.
    kill_at_write: Option<usize>,
    writes_done: usize,
    dead: bool,
    /// Fail the Nth read_blocks call: a transient card error.
    fail_read_at: Option<usize>,
    reads_done: usize,
    /// Fail every read_blocks once a slot write has happened: a card that dies after the flash
    /// pass began.
    fail_read_after_write: bool,
    /// Flip the first byte of every write: a flash that never takes the data.
    corrupt_writes: bool,
    /// Every attempt-line write fails before it changes the page.
    fail_page_lines: bool,
}

impl MockIo {
    /// The slot holds an old image with a bootable vector table.
    fn new(state: &BootState, slot_len: u32) -> MockIo {
        let page = state.encode();
        let mut state_page = vec![0u8; PAGE_LEN];
        state_page[..page.len()].copy_from_slice(page.as_bytes());
        let mut flash = vec![FLASH_BLANK; slot_len as usize];
        flash[..8].copy_from_slice(&TABLE);
        MockIo {
            disk: BTreeMap::new(),
            flash,
            state_page,
            ops: Vec::new(),
            kill_at_write: None,
            writes_done: 0,
            dead: false,
            fail_read_at: None,
            reads_done: 0,
            fail_read_after_write: false,
            corrupt_writes: false,
            fail_page_lines: false,
        }
    }

    /// Lays `bytes` across `extents`, with slack in the final block, as an object sits in the
    /// extents it owns.
    fn load_file(&mut self, bytes: &[u8], extents: &[Extent]) {
        let mut off = 0usize;
        for e in extents {
            for b in 0..e.blocks {
                let mut block = [0xEEu8; BLOCK];
                if off < bytes.len() {
                    let n = BLOCK.min(bytes.len() - off);
                    block[..n].copy_from_slice(&bytes[off..off + n]);
                    off += n;
                }
                self.disk.insert(e.start_block + b, block);
            }
        }
        assert!(off >= bytes.len(), "extents must cover the file: {} of {} placed", off, bytes.len());
    }

    fn state(&self) -> BootState {
        BootState::decode(&self.state_page)
    }

    fn lines(&self) -> AttemptLines {
        AttemptLines::read(&self.state(), &self.state_page)
    }

    fn count_write_lines(&self) -> usize {
        self.ops.iter().filter(|o| matches!(o, Op::WriteLines { .. })).count()
    }

    fn writes(&self) -> Vec<Op> {
        self.ops.iter().copied().filter(|o| *o != Op::ReadFlash && !matches!(o, Op::ReadBlocks { .. })).collect()
    }

    /// Alive again, op log cleared, disk, flash and state kept.
    fn power_cycle(&mut self) {
        self.dead = false;
        self.kill_at_write = None;
        self.writes_done = 0;
        self.ops.clear();
    }

    /// One entry at count `attempts`, over the page as it is.
    fn run(&mut self, attempts: u32) -> Outcome {
        self.run_in(attempts, &SLOT)
    }

    fn run_in(&mut self, attempts: u32, slot: &Slot) -> Outcome {
        let page = self.state_page.clone();
        run(&page, attempts, slot, self, &mut [0u8; BUF_LEN])
    }

    fn card_lost(&mut self, attempts: u32) -> Outcome {
        let page = self.state_page.clone();
        card_lost(&page, attempts, &SLOT, self)
    }
}

impl InstallIo for MockIo {
    fn read_blocks(&mut self, start_block: u32, buf: &mut [u8]) -> Result<(), IoError> {
        assert!(!buf.is_empty() && buf.len().is_multiple_of(BLOCK), "engine must read whole blocks");
        if self.dead {
            return Err(IoError);
        }
        self.reads_done += 1;
        if self.fail_read_at == Some(self.reads_done) {
            return Err(IoError);
        }
        if self.fail_read_after_write && self.count_write_lines() > 0 {
            return Err(IoError);
        }
        let blocks = (buf.len() / BLOCK) as u32;
        self.ops.push(Op::ReadBlocks { start: start_block, blocks });
        for i in 0..blocks {
            let src = self.disk.get(&(start_block + i)).ok_or(IoError)?;
            buf[i as usize * BLOCK..(i as usize + 1) * BLOCK].copy_from_slice(src);
        }
        Ok(())
    }

    fn write_lines(&mut self, addr: u32, data: &[u8]) -> Result<(), IoError> {
        assert!(addr.is_multiple_of(16), "RRAM writes must be line-aligned");
        assert!(!data.is_empty() && data.len().is_multiple_of(16), "RRAM writes are whole 16-byte lines");
        let off = (addr - SLOT.base) as usize;
        assert!(off + data.len() <= self.flash.len(), "write past the app slot: {addr:#x}+{}", data.len());
        if self.dead {
            return Err(IoError);
        }
        self.writes_done += 1;
        if self.kill_at_write == Some(self.writes_done) {
            let torn = data.len() / 2 / 16 * 16;
            self.flash[off..off + torn].copy_from_slice(&data[..torn]);
            self.dead = true;
            return Err(IoError);
        }
        self.ops.push(Op::WriteLines { addr, len: data.len() as u32 });
        let mut written = data.to_vec();
        if self.corrupt_writes {
            written[0] ^= 0x01;
        }
        self.flash[off..off + data.len()].copy_from_slice(&written);
        Ok(())
    }

    fn read_flash(&mut self, addr: u32, buf: &mut [u8]) -> Result<(), IoError> {
        if self.dead {
            return Err(IoError);
        }
        self.ops.push(Op::ReadFlash);
        let off = (addr - SLOT.base) as usize;
        buf.copy_from_slice(&self.flash[off..off + buf.len()]);
        Ok(())
    }

    fn write_page_lines(&mut self, offset: u32, data: &[u8]) -> Result<(), IoError> {
        assert!(offset as usize >= PAGE_LEN - 2 * ATTEMPT_LINES * RRAM_LINE_LEN, "only the attempt lines");
        if self.dead || self.fail_page_lines {
            return Err(IoError);
        }
        self.writes_done += 1;
        let at = &mut self.state_page[offset as usize..][..data.len()];
        if self.kill_at_write == Some(self.writes_done) {
            at[0] = data[0];
            self.dead = true;
            return Err(IoError);
        }
        at.copy_from_slice(data);
        self.ops.push(Op::WritePageLines { offset });
        Ok(())
    }

    fn write_state(&mut self, state: &BootState) -> Result<(), IoError> {
        if self.dead {
            return Err(IoError);
        }
        state.write_to(|offset, bytes| {
            self.writes_done += 1;
            let start = offset as usize;
            if self.kill_at_write == Some(self.writes_done) {
                let torn = bytes.len() / 2 / 16 * 16;
                self.state_page[start..start + torn].copy_from_slice(&bytes[..torn]);
                self.dead = true;
                return Err(IoError);
            }
            self.state_page[start..start + bytes.len()].copy_from_slice(bytes);
            Ok(())
        })?;
        let tag = match state {
            BootState::Idle { .. } => "idle",
            BootState::Armed { .. } => "armed",
            BootState::Trial { .. } => "trial",
        };
        self.ops.push(Op::WriteState(tag));
        Ok(())
    }

    fn progress(&mut self, _phase: Phase, _done: u32, _total: u32) {}
}

/// Image bytes that begin with a bootable vector table.
fn image(len: usize) -> Vec<u8> {
    let mut img: Vec<u8> = (0..len).map(|i| (i as u32).wrapping_mul(2654435761).to_le_bytes()[1]).collect();
    let n = len.min(TABLE.len());
    img[..n].copy_from_slice(&TABLE[..n]);
    img
}

/// The extent chain covers the whole object, header included, as the armer resolves a package.
fn stage(img: &[u8], version: &str, extents: &[Extent]) -> (Vec<u8>, StagedRef) {
    let header = ImageHeader::new(img, version);
    let mut file = header.encode().to_vec();
    file.extend_from_slice(img);
    let total_blocks: u32 = extents.iter().map(|e| e.blocks).sum();
    assert!(
        (total_blocks as usize) * BLOCK >= file.len(),
        "test fixture: extents too short for the file ({total_blocks} blocks < {} bytes)",
        file.len()
    );
    let staged = StagedRef::new(header, header.image_len, header.image_crc32, extents).expect("consistent stage");
    (file, staged)
}

/// An extent chain with irregular run lengths and gaps between them, to exercise the chain walk.
/// It spreads the file over as many runs as the record holds, which is the worst case the installer
/// can be handed.
fn chain_for(file_len: usize, first_block: u32) -> Vec<Extent> {
    let need = file_len.div_ceil(BLOCK) as u32;
    let runs = (MAX_EXTENTS as u32).min(need);
    let mut out = Vec::new();
    let mut placed = 0u32;
    let mut at = first_block;
    for run in 0..runs {
        let left_after = runs - run - 1; // one block each for the runs still to come
        let blocks = ((need / runs) + run % 3).max(1).min(need - placed - left_after);
        out.push(Extent { start_block: at, blocks });
        placed += blocks;
        at += blocks + 7; // gaps between runs — fragmentation
    }
    // Whatever the uneven split left over rides on the last run.
    if placed < need {
        out.last_mut().expect("a non-empty file has at least one run").blocks += need - placed;
    }
    out
}

fn armed(img_len: usize, with_rollback: bool) -> (MockIo, BootState, Vec<u8>, StagedRef) {
    armed_in(SLOT, img_len, with_rollback)
}

fn armed_in(slot: Slot, img_len: usize, with_rollback: bool) -> (MockIo, BootState, Vec<u8>, StagedRef) {
    let img = image(img_len);
    let extents = chain_for(img_len + HEADER_LEN, 1000);
    let (file, update) = stage(&img, "v2.0.0-new", &extents);
    let rollback = if with_rollback {
        let rb_img = image(3333);
        let rb_extents = chain_for(rb_img.len() + HEADER_LEN, 90_000);
        let (rb_file, rb) = stage(&rb_img, "v1.0.0-old", &rb_extents);
        Some((rb_file, rb))
    } else {
        None
    };
    let state = BootState::Armed { generation: 7, update, rollback: rollback.as_ref().map(|(_, r)| *r) };
    let mut io = MockIo::new(&state, slot.len);
    io.load_file(&file, &extents);
    if let Some((rb_file, rb)) = &rollback {
        io.load_file(rb_file, rb.extents());
    }
    (io, state, img, update)
}

/// A snapshot on the card and the page that names it: a `Trial` with it as Rollback, or an `Idle`
/// with it as Previous.
fn with_snapshot(trial: bool) -> (MockIo, BootState, Vec<u8>, StagedRef, ImageHeader) {
    let rb_img = image(7003);
    let rb_extents = chain_for(rb_img.len() + HEADER_LEN, 50_000);
    let (rb_file, snapshot) = stage(&rb_img, "v1.0.0-known-good", &rb_extents);
    let running = ImageHeader::new(&image(9001), "v2.0.0-bad");
    let state = if trial {
        BootState::Trial { generation: 4, installed: running, rollback: Some(snapshot) }
    } else {
        BootState::Idle { installed: Some(running), previous: Some(snapshot), last_outcome: None }
    };
    let mut io = MockIo::new(&state, SLOT.len);
    io.load_file(&rb_file, &rb_extents);
    (io, state, rb_img, snapshot, running)
}

fn assert_flash_is(io: &MockIo, img: &[u8]) {
    assert_eq!(&io.flash[..img.len()], img, "slot bytes must be exactly the raw image (header skipped)");
    let padded = img.len().div_ceil(16) * 16;
    assert!(io.flash[img.len()..padded].iter().all(|&b| b == PAD_BYTE), "tail must be 0xFF-padded to a line");
    assert!(io.flash[padded..].iter().all(|&b| b == FLASH_BLANK), "nothing past the padded image may be written");
}

fn corrupt_block(io: &mut MockIo, nth: usize, byte: usize) {
    let key = *io.disk.keys().nth(nth).unwrap();
    io.disk.get_mut(&key).unwrap()[byte] ^= 0xFF;
}

/// Verify, flash, readback, then Trial, in that strict order.
#[test]
fn happy_path_ordering_and_bytes() {
    // 9001 bytes: three buffer fills, and not a multiple of 16, so the tail really pads.
    let (mut io, _state, img, update) = armed(9001, true);
    assert_eq!(io.run(1), Outcome::Installed);
    assert_flash_is(&io, &img);

    let first_write = io.ops.iter().position(|o| matches!(o, Op::WriteLines { .. })).expect("flashed");
    let bytes_before: u32 = io.ops[..first_write]
        .iter()
        .filter_map(|o| match o {
            Op::ReadBlocks { blocks, .. } => Some(*blocks * BLOCK as u32),
            _ => None,
        })
        .sum();
    assert!(bytes_before as usize >= HEADER_LEN + img.len(), "full verify stream before the first slot write");
    let line = io.ops.iter().position(|o| matches!(o, Op::WritePageLines { .. })).expect("an attempt line");
    assert!(line < first_write, "the attempt line precedes the first slot write");
    assert_eq!(io.ops.last(), Some(&Op::WriteState("trial")));
    let last_readback = io.ops.iter().rposition(|o| matches!(o, Op::ReadFlash)).expect("readback ran");
    assert_eq!(last_readback, io.ops.len() - 2);

    match io.state() {
        BootState::Trial { generation, installed, rollback } => {
            assert_eq!(generation, 7);
            assert_eq!(installed, update.header);
            assert!(rollback.is_some(), "rollback snapshot must ride into Trial");
        }
        s => panic!("expected Trial, got {s:?}"),
    }
}

/// A bad stage must never cost the running firmware.
#[test]
fn verify_crc_fail_gives_up_without_a_slot_write() {
    let (mut io, _state, _img, _update) = armed(9001, true);
    corrupt_block(&mut io, 2, 100);

    assert_eq!(io.run(1), Outcome::GaveUp);
    assert_eq!(io.count_write_lines(), 0, "verify failure must not touch the app slot");
    match io.state() {
        BootState::Idle { installed, last_outcome, .. } => {
            assert!(installed.is_some(), "outgoing header carried into Idle");
            assert_eq!(last_outcome, Some(LastOutcome { kind: OutcomeKind::StageRejected, generation: 7 }));
        }
        s => panic!("expected Idle, got {s:?}"),
    }
}

/// A header on card that differs from the armed record means the blocks are not the image this
/// arm described.
#[test]
fn verify_foreign_header_rejected() {
    let (mut io, _state, _img, _update) = armed(2000, false);
    let other = ImageHeader::new(&image(2000), "v9.9.9-foreign").encode();
    let first = *io.disk.keys().next().unwrap();
    io.disk.get_mut(&first).unwrap()[..HEADER_LEN].copy_from_slice(&other);

    assert_eq!(io.run(1), Outcome::GaveUp);
    assert_eq!(io.count_write_lines(), 0);
    assert_eq!(
        io.state(),
        BootState::Idle {
            installed: None,
            previous: None,
            last_outcome: Some(LastOutcome { kind: OutcomeKind::StageRejected, generation: 7 })
        },
        "no rollback ⇒ Idle carries no header, but records the reject"
    );
}

/// A chain that runs out is a bad stage, not an SD error.
#[test]
fn verify_truncated_chain_rejected() {
    let img = image(5000);
    let extents = chain_for(img.len() + HEADER_LEN, 1000);
    let (file, update) = stage(&img, "v2.0.0", &extents);
    let short = &extents[..extents.len() - 1];
    let staged_short = StagedRef::new(update.header, update.len, update.crc32, short).unwrap();
    let state = BootState::Armed { generation: 1, update: staged_short, rollback: None };
    let mut io = MockIo::new(&state, SLOT.len);
    io.load_file(&file, &extents);

    assert_eq!(io.run(1), Outcome::GaveUp);
    assert_eq!(io.count_write_lines(), 0);
    assert!(matches!(io.state(), BootState::Idle { .. }));
}

/// The pad must never write past the slot, and an image that fills the slot exactly is accepted.
#[test]
fn slot_bounds_gate() {
    let (mut io, _, img, _) = armed(SLOT.len as usize, false);
    assert_eq!(io.run(1), Outcome::Installed);
    assert_eq!(&io.flash[..], &img[..], "a slot-filling image is written wall to wall");

    let (mut io, _, _, _) = armed(SLOT.len as usize + 1, false);
    assert_eq!(io.run(1), Outcome::GaveUp);
    assert_eq!(io.count_write_lines(), 0);
}

/// `MAX_IMAGE_LEN` is the app slot, so the engine's two length gates coincide there.
#[test]
fn an_image_at_the_cap_fills_the_app_slot() {
    let (mut io, _, img, _) = armed_in(APP_SLOT, MAX_IMAGE_LEN as usize, false);
    assert_eq!(io.run_in(1, &APP_SLOT), Outcome::Installed);
    assert_eq!(&io.flash[..], &img[..], "a slot-filling image is written wall to wall");

    let (mut io, _, _, _) = armed_in(APP_SLOT, MAX_IMAGE_LEN as usize + 1, false);
    assert_eq!(io.run_in(1, &APP_SLOT), Outcome::GaveUp);
    assert_eq!(io.count_write_lines(), 0);
}

/// A transient SD read error in the verify pass leaves the arm untouched.
#[test]
fn sd_error_leaves_arm_intact() {
    for fail_at in [1, 3, 7] {
        let (mut io, state, _img, _update) = armed(9001, true);
        io.fail_read_at = Some(fail_at);
        assert_eq!(io.run(1), Outcome::SdError, "read #{fail_at}");
        assert!(io.writes().is_empty(), "no write after a transient SD error");
        assert_eq!(io.state(), state);
    }
}

/// The card lost before any attempt line: the give-up rule, and the old app boots.
#[test]
fn a_card_lost_before_any_line_write_gives_up() {
    for with_rollback in [true, false] {
        let (mut io, state, _img, _update) = armed(9001, with_rollback);
        io.fail_read_at = Some(1);
        assert_eq!(io.run(1), Outcome::SdError);
        assert_eq!(io.card_lost(1), Outcome::GaveUp);
        assert_eq!(io.count_write_lines(), 0, "the give-up never touches the app slot");
        let expected = match &state {
            BootState::Armed { rollback, .. } => rollback.map(|r| r.header),
            _ => unreachable!(),
        };
        match io.state() {
            BootState::Idle { installed, last_outcome, .. } => {
                assert_eq!(installed, expected, "installed = the outgoing image's header");
                assert_eq!(last_outcome, Some(LastOutcome { kind: OutcomeKind::ArmAbandoned, generation: 7 }));
            }
            s => panic!("expected Idle, got {s:?}"),
        }
    }
}

/// `may_jump` is decided at entry; once a line is set, the card lost parks, and the record stays
/// for the next entry to finish.
#[test]
fn a_card_lost_after_a_line_write_parks() {
    let (mut io, state, img, _update) = armed(9001, true);
    io.fail_read_after_write = true;
    assert_eq!(io.run(1), Outcome::SdError);
    assert!(io.count_write_lines() > 0);
    assert_eq!(io.card_lost(1), Outcome::Park);
    assert_eq!(io.state(), state, "a touched record is never given up");

    io.fail_read_after_write = false;
    io.power_cycle();
    assert_eq!(io.run(1), Outcome::Installed, "the next entry finishes the slot");
    assert_flash_is(&io, &img);
}

/// In the park band a lost card changes nothing: the entry parks and the record stays.
#[test]
fn a_card_lost_in_the_park_band_parks() {
    let (mut io, state, _img, _update) = armed(9001, true);
    assert_eq!(io.card_lost(6), Outcome::Park);
    assert!(io.writes().is_empty());
    assert_eq!(io.state(), state);
}

/// A failed attempt-line write leaves the slot untouched: the give-up rule, unless the vector
/// table is bad.
#[test]
fn a_failed_line_write_gives_up_while_untouched() {
    let (mut io, _state, _img, _update) = armed(9001, true);
    io.fail_page_lines = true;
    assert_eq!(io.run(1), Outcome::GaveUp);
    assert_eq!(io.count_write_lines(), 0);
    assert!(matches!(
        io.state(),
        BootState::Idle { last_outcome: Some(LastOutcome { kind: OutcomeKind::ArmAbandoned, .. }), .. }
    ));

    let (mut io, state, _img, _update) = armed(9001, true);
    io.fail_page_lines = true;
    io.flash[..8].fill(0);
    assert_eq!(io.run(1), Outcome::Park, "never a jump into a bad vector table");
    assert_eq!(io.state(), state);
}

/// A bad stage over a bad vector table parks rather than giving up onto it.
#[test]
fn a_bad_vector_table_turns_every_failure_into_a_park() {
    let (mut io, state, _img, _update) = armed(9001, false);
    io.flash[4..8].fill(0);
    corrupt_block(&mut io, 2, 100);
    assert_eq!(io.run(1), Outcome::Park);
    assert_eq!(io.state(), state);
    assert_eq!(io.card_lost(1), Outcome::Park);

    let state = BootState::Idle { installed: None, previous: None, last_outcome: None };
    let mut io = MockIo::new(&state, SLOT.len);
    io.flash[..4].fill(0);
    assert_eq!(io.run(1), Outcome::Park, "nothing to restore");
    assert!(io.writes().is_empty());
}

/// Kill the mock at every possible write, power-cycle, and re-run from whatever the page decodes
/// to at a power-on's count of 1. The system must converge to the new image with a sane state.
#[test]
fn power_loss_converges() {
    let (mut io, _state, img, update) = armed(9001, true);
    assert_eq!(io.run(1), Outcome::Installed);
    let total_writes = io.writes_done;
    assert!(total_writes > 3, "sweep needs several kill points, got {total_writes}");

    for kill in 1..=total_writes {
        let (mut io, state, ..) = armed(9001, true);
        io.kill_at_write = Some(kill);
        assert_ne!(io.run(1), Outcome::Installed, "kill at write {kill} cannot complete");
        if kill == 1 {
            assert_eq!(io.count_write_lines(), 0, "the attempt line precedes all slot writes");
            assert_eq!(io.state(), state, "a torn attempt line preserves the pending record");
            assert!(io.lines().touched(), "a torn line counts");
        }

        io.power_cycle();
        let second = io.run(1);
        assert_flash_is(&io, &img);
        match (second, io.state()) {
            (Outcome::Installed, BootState::Trial { installed, .. }) => assert_eq!(installed, update.header),
            // Only tearing the final state write, after a complete flash, lands in Idle.
            (Outcome::Jump, BootState::Idle { .. }) => assert_eq!(kill, total_writes),
            (o, s) => panic!("kill at {kill}: unexpected outcome {o:?} / state {s:?}"),
        }
    }
}

/// A readback that never matches parks with no state write, so the page still holds `Armed`.
#[test]
fn readback_fail_retries_then_parks() {
    let (mut io, state, _img, _update) = armed(9001, false);
    io.corrupt_writes = true;

    assert_eq!(io.run(1), Outcome::Park);
    let chunks_per_pass = 9001usize.div_ceil(BUF_LEN);
    assert_eq!(io.count_write_lines(), (1 + FLASH_RETRIES as usize) * chunks_per_pass, "flash retried exactly 3x");
    assert!(!io.ops.iter().any(|o| matches!(o, Op::WriteState(_))), "no state write on a failed install");
    assert_eq!(io.state(), state);
}

/// Each entry that writes the slot sets the next attempt line; with all eight set no entry writes
/// the slot, until the rewind at the band's end gives the record seven more.
#[test]
fn eight_lines_then_parks_until_the_rewind() {
    let (mut io, _state, _img, _update) = armed(9001, false);
    io.corrupt_writes = true;
    let first = io.lines().next().expect("a fresh record");
    for entry in 0..ATTEMPT_LINES as u32 {
        assert_eq!(io.lines().next(), Some(first + 16 * entry));
        assert_eq!(io.run(1), Outcome::Park, "entry {entry}");
    }
    assert!(io.lines().exhausted());
    io.ops.clear();
    assert_eq!(io.run(1), Outcome::Park);
    assert_eq!(io.count_write_lines(), 0, "an exhausted record writes the slot no more");

    assert_eq!(io.run(LAST_PARK), Outcome::Park);
    let lines = io.lines();
    assert!(lines.touched() && !lines.exhausted());
    assert_eq!(lines.next(), Some(first + 16), "the first line stays set");
}

/// The bootloader retries a card error inside one entry; each retry that flashes the slot again
/// sets its own line.
#[test]
fn a_card_retry_inside_one_entry_sets_another_line() {
    let (mut io, _state, img, _update) = armed(9001, false);
    let first = io.lines().next().unwrap();
    io.fail_read_after_write = true;
    assert_eq!(io.run(1), Outcome::SdError);
    assert_eq!(io.lines().next(), Some(first + 16));
    io.fail_read_after_write = false;
    assert_eq!(io.run(1), Outcome::Installed);
    assert_flash_is(&io, &img);
    let line = |i: u32| io.state_page[(first + 16 * i) as usize..][..RRAM_LINE_LEN].iter().any(|&b| b != 0);
    assert!(line(1) && !line(2), "two flashes, two lines");
}

/// An untouched `Armed` record at entry 2 means an earlier entry died in the install: give up.
#[test]
fn an_install_that_died_is_given_up() {
    let (mut io, _state, _img, _update) = armed(9001, true);
    assert_eq!(io.run(2), Outcome::GaveUp);
    assert_eq!(io.count_write_lines(), 0);
    assert!(matches!(
        io.state(),
        BootState::Idle { last_outcome: Some(LastOutcome { kind: OutcomeKind::ArmAbandoned, .. }), .. }
    ));
}

/// A trial is judged like any boot: it runs at 1–3 and rolls back at 4, ending in `Idle`.
#[test]
fn rollback_at_four() {
    let (mut io, state, rb_img, snapshot, _) = with_snapshot(true);
    for n in 1..4 {
        assert_eq!(io.run(n), Outcome::Jump);
    }
    assert_eq!(io.state(), state);
    assert_eq!(io.run(4), Outcome::Restored);
    assert_flash_is(&io, &rb_img);
    assert_eq!(io.ops.last(), Some(&Op::WriteState("idle")));
    assert_eq!(
        io.state(),
        BootState::Idle {
            installed: Some(snapshot.header),
            previous: None,
            last_outcome: Some(LastOutcome { kind: OutcomeKind::RolledBack, generation: 4 })
        }
    );
}

/// A corrupt snapshot must not flash garbage over the running trial image.
#[test]
fn rollback_bad_snapshot_keeps_trial_image() {
    let (mut io, _state, _rb_img, _snapshot, running) = with_snapshot(true);
    corrupt_block(&mut io, 1, 9);

    assert_eq!(io.run(4), Outcome::GaveUp);
    assert_eq!(io.count_write_lines(), 0, "a bad snapshot must not overwrite the running image");
    match io.state() {
        BootState::Idle { installed, last_outcome, .. } => {
            assert_eq!(installed, Some(running), "the trial image is accepted");
            assert_eq!(last_outcome, Some(LastOutcome { kind: OutcomeKind::Installed, generation: 4 }));
        }
        s => panic!("expected Idle, got {s:?}"),
    }
}

/// A trial with no snapshot is accepted at four: one `Idle` write, no card, no slot write.
#[test]
fn a_trial_without_a_snapshot_is_accepted() {
    let installed = ImageHeader::new(&image(1234), "v1.0.0-first");
    let state = BootState::Trial { generation: 1, installed, rollback: None };
    let mut io = MockIo::new(&state, SLOT.len);

    assert_eq!(io.run(4), Outcome::GaveUp);
    assert_eq!(io.writes(), vec![Op::WriteState("idle")]);
    assert_eq!(
        io.state(),
        BootState::Idle {
            installed: Some(installed),
            previous: None,
            last_outcome: Some(LastOutcome { kind: OutcomeKind::Installed, generation: 1 })
        }
    );
}

/// At 5 an `Idle` page restores its snapshot: the check, then a `Trial` to resume from, then the
/// rollback.
#[test]
fn restore_at_five() {
    let (mut io, _state, rb_img, snapshot, _) = with_snapshot(false);
    assert_eq!(io.run(5), Outcome::Restored);
    assert_flash_is(&io, &rb_img);
    let writes = io.writes();
    assert_eq!(writes.first(), Some(&Op::WriteState("trial")), "the page names the restore before the slot");
    assert_eq!(writes.last(), Some(&Op::WriteState("idle")));
    assert!(matches!(io.state(), BootState::Idle { installed: Some(h), previous: None, .. } if h == snapshot.header));
}

/// A restore whose attempt line does not take puts the `Idle` back, `previous` and all.
#[test]
fn a_restore_whose_line_fails_puts_the_idle_back() {
    let (mut io, state, _rb_img, _snapshot, _) = with_snapshot(false);
    io.fail_page_lines = true;
    assert_eq!(io.run(5), Outcome::GaveUp);
    assert_eq!(io.count_write_lines(), 0);
    assert_eq!(io.state(), state);
}

/// A power cut in the restore's flash resumes it as a rollback, at a power-on's count of 1.
#[test]
fn a_restore_cut_mid_flash_resumes() {
    let (mut io, _state, rb_img, _snapshot, _) = with_snapshot(false);
    io.kill_at_write = Some(4); // the trial's lines, its frame, the attempt line, then the slot
    assert_eq!(io.run(5), Outcome::SdError);
    assert!(io.lines().touched());
    io.power_cycle();
    assert_eq!(io.run(1), Outcome::Restored);
    assert_flash_is(&io, &rb_img);
}

/// A snapshot that fails its check, as one naming freed blocks does, is dropped and the image in
/// the slot runs; a card lost before the check leaves the page as it is.
#[test]
fn a_restore_that_cannot_run_jumps() {
    let (mut io, state, _rb_img, _snapshot, running) = with_snapshot(false);
    corrupt_block(&mut io, 1, 9);
    assert_eq!(io.run(5), Outcome::Jump);
    assert_eq!(io.count_write_lines(), 0);
    assert_eq!(io.state(), BootState::Idle { installed: Some(running), previous: None, last_outcome: None });

    let (mut io, _, _, _, _) = with_snapshot(false);
    io.fail_read_at = Some(1);
    assert_eq!(io.run(5), Outcome::SdError);
    assert_eq!(io.card_lost(5), Outcome::Jump);
    assert!(io.writes().is_empty());
    assert_eq!(io.state(), state);
}

#[test]
fn idle_jumps_untouched() {
    let state = BootState::Idle { installed: None, previous: None, last_outcome: None };
    let mut io = MockIo::new(&state, SLOT.len);
    assert_eq!(io.run(1), Outcome::Jump);
    assert!(io.writes().is_empty());
}

/// A single buffer fill with a tail shorter than a block: the small edge of the padding math.
#[test]
fn tiny_image_bytes_exact() {
    let (mut io, _, img, _) = armed(100, false);
    assert_eq!(io.run(1), Outcome::Installed);
    assert_flash_is(&io, &img);
}

#[test]
fn the_vector_table_check() {
    let table = |sp: u32, reset: u32| {
        let mut t = [0u8; 8];
        t[..4].copy_from_slice(&sp.to_le_bytes());
        t[4..].copy_from_slice(&reset.to_le_bytes());
        t
    };
    assert!(SLOT.boots(TABLE));
    assert!(!SLOT.boots(table(0x2007_0000, APP_SLOT_BASE + 0x200)), "an even reset vector");
    assert!(!SLOT.boots(table(0x2007_0000, APP_SLOT_BASE - 1)), "below the slot");
    assert!(!SLOT.boots(table(0x2007_0000, APP_SLOT_BASE + SLOT.len + 1)), "past the slot");
    assert!(!SLOT.boots(table(0x1000_0000, APP_SLOT_BASE + 0x201)), "SP outside RAM");
    assert!(!SLOT.boots([0xFF; 8]), "erased");
}
