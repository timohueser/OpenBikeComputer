//! Everything `obc-boot` links from `obc-dfu`, driven the way its `main` drives it: decode the
//! boot-state page and the count, take the ladder's rung, and run the install engine until it
//! stops asking for the card again.
//!
//! The bootloader is never updated in the field, so this target also holds the engine to what it
//! promises about the app slot: it writes only inside the slot, only after an attempt line, and
//! an outcome that boots the old app leaves the slot untouched and has a vector table to jump
//! through.

use std::collections::BTreeMap;

use obc_dfu::engine::{self, RRAM_LINE_LEN};
use obc_dfu::{
    crc32, encode_stage_header, sp_geometry, validate_stage, verdict, BootState, Extent, Rung,
    ImageHeader, InstallIo, IoError, LastOutcome, Outcome, OutcomeKind, Slot, StagedRef, APP_SLOT_BASE, APP_SLOT_LEN,
    ATTEMPT_LINES, HEADER_LEN, MAX_EXTENTS, PAD_BYTE, PAGE_LEN, SD_BLOCK_LEN, STAGE_HEADER_LEN, STAGE_LEN,
};

use crate::Input;

const SLOT: Slot = Slot { base: APP_SLOT_BASE, len: APP_SLOT_LEN };
/// `INSTALL_BUF_LEN`, `CARD_ROUNDS` and `SEMMC_RAM_CARVE` of `obc-boot`.
const BUF_LEN: usize = 4096;
const CARD_ROUNDS: u32 = 10;
const RAM_CARVE: usize = 20_480;
/// A vector table the bootloader may jump through.
const TABLE: [u8; 8] = [0x00, 0x00, 0x07, 0x20, 0x01, 0x82, 0x00, 0x00];
/// The CRC frame of the page, and the two banks of attempt lines at its end.
const FRAME: usize = 512;
const BANK_LEN: usize = ATTEMPT_LINES * RRAM_LINE_LEN;
const INSTALL_BANK: usize = PAGE_LEN - 2 * BANK_LEN;
const ROLLBACK_BANK: usize = PAGE_LEN - BANK_LEN;

pub fn run(data: &[u8]) {
    let mut input = Input(data);
    match input.u8() % 6 {
        0 => page(&mut input, false),
        1 => page(&mut input, true),
        2 => encoded(&mut input),
        3 => arm(&mut input),
        4 => blob(input.rest(), false),
        _ => blob(input.rest(), true),
    }
}

/// The card and the flash behind the engine.
struct Io<'a> {
    /// The card as the input gives it: block `b` is the `b`-th block of these bytes, wrapping.
    raw: &'a [u8],
    /// Blocks the harness laid along an extent chain.
    placed: BTreeMap<u32, [u8; SD_BLOCK_LEN]>,
    flash: Vec<u8>,
    page: [u8; PAGE_LEN],
    state: Option<BootState>,
    /// An attempt line was set; the slot must not be written before one.
    marked: bool,
    slot_writes: u32,
    ops: u32,
    /// Fail this operation (0 = never), and every later one when `dead`.
    fail_at: u32,
    dead: bool,
}

impl<'a> Io<'a> {
    fn new(raw: &'a [u8], fault: u16) -> Self {
        Io {
            raw,
            placed: BTreeMap::new(),
            flash: Vec::new(),
            page: [0; PAGE_LEN],
            state: None,
            marked: false,
            slot_writes: 0,
            ops: 0,
            fail_at: (fault & 0x7FFF) as u32,
            dead: fault & 0x8000 != 0,
        }
    }

    fn op(&mut self) -> Result<(), IoError> {
        self.ops += 1;
        let fails = self.fail_at != 0 && (self.ops == self.fail_at || (self.dead && self.ops > self.fail_at));
        if fails {
            Err(IoError)
        } else {
            Ok(())
        }
    }

    fn in_slot(addr: u32, len: usize) -> usize {
        let offset = addr.checked_sub(SLOT.base).expect("an address below the app slot") as usize;
        assert!(offset + len <= SLOT.len as usize, "{len} bytes at {addr:#x} leave the app slot");
        offset
    }
}

impl InstallIo for Io<'_> {
    fn read_blocks(&mut self, start_block: u32, buf: &mut [u8]) -> Result<(), IoError> {
        assert!(!buf.is_empty() && buf.len().is_multiple_of(SD_BLOCK_LEN), "a card read of {} bytes", buf.len());
        self.op()?;
        for (i, block) in buf.chunks_exact_mut(SD_BLOCK_LEN).enumerate() {
            let lba = start_block.checked_add(i as u32).ok_or(IoError)?;
            if let Some(placed) = self.placed.get(&lba) {
                block.copy_from_slice(placed);
                continue;
            }
            block.fill(0);
            let blocks = self.raw.len().div_ceil(SD_BLOCK_LEN);
            if blocks != 0 {
                let from = &self.raw[(lba as usize % blocks) * SD_BLOCK_LEN..];
                let n = from.len().min(SD_BLOCK_LEN);
                block[..n].copy_from_slice(&from[..n]);
            }
        }
        Ok(())
    }

    fn write_lines(&mut self, addr: u32, data: &[u8]) -> Result<(), IoError> {
        assert!(addr.is_multiple_of(RRAM_LINE_LEN as u32), "a slot write at {addr:#x}");
        assert!(!data.is_empty() && data.len().is_multiple_of(RRAM_LINE_LEN), "a slot write of {} bytes", data.len());
        let offset = Self::in_slot(addr, data.len());
        assert!(self.marked, "the slot was written before an attempt line");
        self.slot_writes += 1;
        self.op()?;
        if self.flash.len() < offset + data.len() {
            self.flash.resize(offset + data.len(), PAD_BYTE);
        }
        self.flash[offset..offset + data.len()].copy_from_slice(data);
        Ok(())
    }

    fn read_flash(&mut self, addr: u32, buf: &mut [u8]) -> Result<(), IoError> {
        let offset = Self::in_slot(addr, buf.len());
        self.op()?;
        for (i, byte) in buf.iter_mut().enumerate() {
            *byte = self.flash.get(offset + i).copied().unwrap_or(PAD_BYTE);
        }
        Ok(())
    }

    fn write_page_lines(&mut self, offset: u32, data: &[u8]) -> Result<(), IoError> {
        let offset = offset as usize;
        assert!(offset >= INSTALL_BANK && offset.is_multiple_of(RRAM_LINE_LEN), "attempt lines at {offset}");
        self.op()?;
        self.page[offset..offset + data.len()].copy_from_slice(data);
        self.marked |= data.len() == RRAM_LINE_LEN;
        Ok(())
    }

    fn write_state(&mut self, state: &BootState) -> Result<(), IoError> {
        self.op()?;
        let page = &mut self.page;
        state.write_to(|offset, bytes| {
            page[offset as usize..offset as usize + bytes.len()].copy_from_slice(bytes);
            Ok::<(), IoError>(())
        })?;
        self.state = Some(state.clone());
        Ok(())
    }
}

/// The count of this entry and whether the slot starts with a bootable vector table.
fn entry(input: &mut Input<'_>) -> (u32, bool) {
    let v = input.u16();
    ((v & 0xFF) as u32, v & 0x100 == 0)
}

/// The entry of `obc-boot/src/main.rs`, without the LED and the watchdog.
fn boot(page: &[u8; PAGE_LEN], (attempts, bootable): (u32, bool), io: &mut Io<'_>) -> (BootState, Rung, Outcome) {
    io.page = *page;
    if bootable && io.flash.is_empty() {
        io.flash = TABLE.to_vec();
    }
    let mut table = [PAD_BYTE; 8];
    let n = io.flash.len().min(8);
    table[..n].copy_from_slice(&io.flash[..n]);
    let state = BootState::decode(page);
    let _ = verdict(&state, Some(state.generation()));
    let _ = state.running_image();
    let (_, _, rung) = engine::entry(page, attempts, &SLOT, table);
    let mut outcome = Outcome::Jump;
    if rung != Rung::Jump {
        let mut buf = [0u8; BUF_LEN];
        for _ in 0..CARD_ROUNDS {
            let now = io.page;
            outcome = engine::run(&now, attempts, &SLOT, io, &mut buf);
            if outcome != Outcome::SdError {
                break;
            }
        }
        if outcome == Outcome::SdError {
            let now = io.page;
            outcome = engine::card_lost(&now, attempts, &SLOT, io);
        }
    }
    if matches!(outcome, Outcome::Jump | Outcome::GaveUp) {
        assert_eq!(io.slot_writes, 0, "{outcome:?} boots the old app, but the slot was written");
        assert!(SLOT.boots(table), "{outcome:?} jumps through a bad vector table");
    }
    (state, rung, outcome)
}

/// `lines` sets as many install lines as its low nibble says and rollback lines as its high one.
fn blank_page(frame: &[u8], lines: u8) -> [u8; PAGE_LEN] {
    let mut page = [0u8; PAGE_LEN];
    let n = frame.len().min(FRAME);
    page[..n].copy_from_slice(&frame[..n]);
    for (bank, set) in [(INSTALL_BANK, lines & 0x0F), (ROLLBACK_BANK, lines >> 4)] {
        page[bank..bank + (set as usize).min(ATTEMPT_LINES) * RRAM_LINE_LEN].fill(0xFF);
    }
    page
}

/// The page as the input gives it, over a card as the input gives it. `sealed` re-stamps the
/// page's CRC, so the mutation reaches the tags, flags and counts behind it.
fn page(input: &mut Input<'_>, sealed: bool) {
    let lines = input.u8();
    let fault = input.u16();
    let at = entry(input);
    let frame_len = input.u16() as usize % (FRAME + 1);
    let mut page = blank_page(input.take(frame_len), lines);
    if sealed {
        let blob_len = u32::from_le_bytes([page[8], page[9], page[10], page[11]]) as usize;
        if (4..=FRAME).contains(&blob_len) {
            let crc = crc32(&page[..blob_len - 4]);
            page[blob_len - 4..blob_len].copy_from_slice(&crc.to_le_bytes());
        }
    }
    let mut io = Io::new(input.rest(), fault);
    boot(&page, at, &mut io);
}

fn header(input: &mut Input<'_>) -> ImageHeader {
    let mut fw_version = [0u8; 32];
    let text = input.take(input.0.len().min(4));
    fw_version[..text.len()].copy_from_slice(text);
    ImageHeader {
        image_len: input.u32(),
        image_crc32: input.u32(),
        fw_version,
        sig_scheme: input.u8() as u16,
        sig_len: input.u8() as u16,
    }
}

fn staged(input: &mut Input<'_>) -> StagedRef {
    let header = header(input);
    let mut extents = [Extent::default(); MAX_EXTENTS];
    let count = input.u8() as usize % (MAX_EXTENTS + 1);
    for extent in extents.iter_mut().take(count) {
        *extent = Extent { start_block: input.u32(), blocks: input.u32() };
    }
    StagedRef::new(header, header.image_len, header.image_crc32, &extents[..count]).expect("a coherent record")
}

/// Any state the encoder can express, over a card as the input gives it: the lengths, the extent
/// chains and the header fields are the input's, and every CRC of the page is right.
fn encoded(input: &mut Input<'_>) {
    let lines = input.u8();
    let fault = input.u16();
    let at = entry(input);
    let kind = input.u8();
    let generation = input.u32();
    let rollback = (kind & 0x10 != 0).then(|| staged(input));
    let state = match kind % 3 {
        0 => BootState::Idle {
            installed: (kind & 0x20 != 0).then(|| header(input)),
            previous: (kind & 0x80 != 0).then(|| staged(input)),
            last_outcome: (kind & 0x40 != 0).then_some(LastOutcome { kind: OutcomeKind::RolledBack, generation }),
        },
        1 => BootState::Armed { generation, update: staged(input), rollback },
        _ => BootState::Trial { generation, installed: header(input), rollback },
    };
    let page = blank_page(state.encode().as_bytes(), lines);
    assert_eq!(BootState::decode(&page), state, "the page does not decode to the state it encodes");
    let mut io = Io::new(input.rest(), fault);
    boot(&page, at, &mut io);
}

/// Lays a container along an extent chain whose cuts and gaps come from the input.
fn stage(io: &mut Io<'_>, input: &mut Input<'_>, image: &[u8], first_block: u32) -> (StagedRef, u32) {
    let header = ImageHeader::new(image, "fuzz");
    let mut container = header.encode().to_vec();
    container.extend_from_slice(image);
    let blocks = container.len().div_ceil(SD_BLOCK_LEN) as u32;
    let mut extents = Vec::new();
    let (mut lba, mut placed) = (first_block, 0u32);
    while placed < blocks {
        let last = extents.len() == MAX_EXTENTS - 1;
        let run = if last { blocks - placed } else { (1 + input.u8() as u32 % 4).min(blocks - placed) };
        extents.push(Extent { start_block: lba, blocks: run });
        for i in 0..run {
            let mut block = [0u8; SD_BLOCK_LEN];
            let from = &container[(placed + i) as usize * SD_BLOCK_LEN..];
            let n = from.len().min(SD_BLOCK_LEN);
            block[..n].copy_from_slice(&from[..n]);
            io.placed.insert(lba + i, block);
        }
        placed += run;
        lba += run + input.u8() as u32 % 3;
    }
    (StagedRef::new(header, header.image_len, header.image_crc32, &extents).expect("a coherent record"), lba)
}

/// A coherent arm over the container it describes, so the verify, flash and read-back passes
/// run. Without a fault and without damage the install must succeed, byte for byte.
fn arm(input: &mut Input<'_>) {
    let kind = input.u8();
    let fault = input.u16();
    let at = entry(input);
    let damage = input.u16();
    let generation = input.u32();
    let cut = input.u16() as usize;
    let mut io = Io::new(&[], fault);
    let bytes = input.take(8192);
    let (image, other) = bytes.split_at(cut.min(bytes.len()));
    if image.is_empty() {
        return;
    }
    let (update, next) = stage(&mut io, input, image, 4096);
    let snapshot = (!other.is_empty()).then(|| stage(&mut io, input, other, next).0);
    // `Armed` installs the update; `Trial` with a snapshot rolls back to the snapshot.
    let (state, installs) = match (kind & 1 != 0, snapshot) {
        (true, Some(snapshot)) => {
            (BootState::Trial { generation, installed: update.header, rollback: Some(snapshot) }, snapshot)
        }
        (_, rollback) => (BootState::Armed { generation, update, rollback }, update),
    };
    if damage != 0 {
        let lba = *io.placed.keys().nth(damage as usize % io.placed.len()).expect("a placed block");
        io.placed.get_mut(&lba).expect("a placed block")[damage as usize % SD_BLOCK_LEN] ^= 0x80;
    }
    let page = blank_page(state.encode().as_bytes(), kind >> 1);
    let (decoded, rung, outcome) = boot(&page, at, &mut io);
    assert_eq!(decoded, state);
    if matches!(outcome, Outcome::Installed | Outcome::Restored) {
        let len = installs.len as usize;
        assert_eq!(crc32(&io.flash[..len]), installs.crc32, "installed, but the slot holds another image");
        assert!(io.flash[len..].iter().all(|&byte| byte == PAD_BYTE));
        assert!(io.state.is_some(), "installed, but no state was written");
    }
    if fault == 0 && damage == 0 {
        match rung {
            Rung::Install { .. } => assert_eq!(outcome, Outcome::Installed),
            Rung::Rollback { .. } => assert_eq!(outcome, Outcome::Restored),
            _ => {}
        }
    }
}

/// The staged sEMMC image in RRAM, which the bootloader runs on the coprocessor before it can
/// read the card. `sealed` writes the stage header over the blob, so its CRC is right.
fn blob(bytes: &[u8], sealed: bool) {
    let mut carve = vec![0u8; STAGE_LEN];
    let n = bytes.len().min(STAGE_LEN);
    carve[..n].copy_from_slice(&bytes[..n]);
    if sealed && n > STAGE_HEADER_LEN {
        if let Some(stage_header) = encode_stage_header(&bytes[STAGE_HEADER_LEN..n]) {
            carve[..STAGE_HEADER_LEN].copy_from_slice(&stage_header);
        }
    }
    let Some(blob) = validate_stage(&carve) else { return };
    let Some(geometry) = sp_geometry(blob, RAM_CARVE) else { return };
    // What `BootSemmc` relies on when it copies the image into the carve and clears the rest.
    assert!(blob.len() <= geometry.code_bytes && geometry.code_bytes <= geometry.vri_offset);
    assert!(geometry.vri_offset + geometry.vri_bytes == geometry.image_bytes && geometry.image_bytes <= RAM_CARVE);
}

/// A minimal sEMMC image header that `sp_geometry` accepts: 32 bytes of metadata, the code
/// region of two lines, one line of data and one of VRI.
fn sp_image() -> Vec<u8> {
    let words: [u32; 8] = [0xA005 | 2 << 16 | 1 << 20, 0xE33C, 0, 2 | 2 << 16, 0, 0, 1 | 16 << 16, 0];
    words.iter().flat_map(|word| word.to_le_bytes()).collect()
}

pub fn seeds() -> Vec<Vec<u8>> {
    let image: Vec<u8> = (0..700u32).map(|i| (i * 7) as u8).collect();
    let installed = ImageHeader::new(&image, "1.2.0");
    let update = StagedRef::new(
        installed,
        installed.image_len,
        installed.image_crc32,
        &[Extent { start_block: 0, blocks: 1 }, Extent { start_block: 1, blocks: 1 }],
    )
    .expect("a coherent record");
    let mut container = installed.encode().to_vec();
    container.extend_from_slice(&image);
    debug_assert!(container.len() > HEADER_LEN);

    let states = [
        BootState::Idle { installed: None, previous: None, last_outcome: None },
        BootState::Idle {
            installed: Some(installed),
            previous: Some(update),
            last_outcome: Some(LastOutcome { kind: OutcomeKind::Installed, generation: 3 }),
        },
        BootState::Armed { generation: 4, update, rollback: None },
        BootState::Armed { generation: 5, update, rollback: Some(update) },
        BootState::Trial { generation: 6, installed, rollback: None },
        BootState::Trial { generation: 7, installed, rollback: Some(update) },
    ];
    let mut seeds = Vec::new();
    for state in states {
        let frame = state.encode();
        for mode in [0u8, 1] {
            // mode, lines, fault, count, frame length, frame, card.
            let mut seed = vec![mode, 0, 0, 0, 1, 0];
            seed.extend_from_slice(&(frame.len() as u16).to_le_bytes());
            seed.extend_from_slice(frame.as_bytes());
            seed.extend_from_slice(&container);
            seeds.push(seed);
        }
    }
    // mode, lines, fault, count, kind, generation, then the fields `encoded` reads, then the card.
    for kind in [0x60u8, 0x01, 0x11, 0x02, 0x12] {
        let mut seed = vec![2, 0, 0, 0, 1, 0, kind, 9, 0, 0, 0];
        seed.extend_from_slice(&[0; 64]);
        seed.extend_from_slice(&container);
        seeds.push(seed);
    }
    // mode, kind, fault, count, damage, generation, cut, then the two images and the extent cuts.
    for (kind, count, cut) in [(0u8, 1u8, 700u16), (0, 1, 400), (1, 4, 400)] {
        let mut seed = vec![3, kind, 0, 0, count, 0, 0, 0, 1, 0, 0, 0];
        seed.extend_from_slice(&cut.to_le_bytes());
        seed.extend_from_slice(&image);
        seeds.push(seed);
    }
    let mut stage = vec![0u8; STAGE_HEADER_LEN];
    stage.extend_from_slice(&sp_image());
    seeds.push([vec![5], stage.clone()].concat());
    seeds.push([vec![4], stage].concat());
    seeds
}
