//! The app's side of an update: the armer scans the uploaded container, which is the one place
//! the signature is checked, and then arms the boot-state page.

use obc_dfu::armer::{arm, confirm_trial, scan, ArmError};
use obc_dfu::sig::test_key;
use obc_dfu::{
    crc32, matching_image, sign_image, ArmIo, BootState, Extent, ImageHeader, IoError, StageIo, HEADER_LEN, MAX_EXTENTS,
};

use crate::Input;

/// The staged object: the container bytes, with one read that fails.
struct Stage<'a> {
    bytes: &'a [u8],
    reads: u32,
    fail_at: u32,
    extents: usize,
}

impl StageIo for Stage<'_> {
    fn stage_len(&mut self) -> Option<u32> {
        Some(self.bytes.len() as u32)
    }

    fn read_stage(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), IoError> {
        self.reads += 1;
        if self.reads == self.fail_at {
            return Err(IoError);
        }
        let start = offset as usize;
        buf.copy_from_slice(self.bytes.get(start..start + buf.len()).ok_or(IoError)?);
        Ok(())
    }

    fn stage_extents(&mut self, out: &mut [Extent; MAX_EXTENTS]) -> Result<usize, IoError> {
        for (i, extent) in out.iter_mut().enumerate() {
            *extent = Extent { start_block: 4096 + 8 * i as u32, blocks: 8 };
        }
        Ok(self.extents)
    }
}

struct Arm(Option<BootState>);

impl ArmIo for Arm {
    fn stage_boot_blob(&mut self) -> Result<(), IoError> {
        Ok(())
    }

    fn write_state(&mut self, state: &BootState) -> Result<(), IoError> {
        self.0 = Some(state.clone());
        Ok(())
    }
}

fn stamp_header(container: &mut [u8]) {
    if container.len() >= HEADER_LEN {
        let crc = crc32(&container[..60]);
        container[60..64].copy_from_slice(&crc.to_le_bytes());
    }
}

fn stamp_image(container: &mut [u8]) {
    if container.len() < HEADER_LEN {
        return;
    }
    let len = u32::from_le_bytes([container[8], container[9], container[10], container[11]]) as usize;
    if let Some(image) = container.get(HEADER_LEN..HEADER_LEN.saturating_add(len)) {
        let crc = crc32(image);
        container[12..16].copy_from_slice(&crc.to_le_bytes());
    }
}

fn signed(image: &[u8], version: &str) -> Vec<u8> {
    let header = ImageHeader::new(image, version).signed();
    let mut container = header.encode().to_vec();
    container.extend_from_slice(image);
    container.extend_from_slice(&sign_image(&test_key::SEED, &header, image));
    container
}

pub fn run(data: &[u8]) {
    let mut input = Input(data);
    let mode = input.u8() % 4;
    let fail_at = input.u8() as u32;
    let extents = input.u8() as usize % (MAX_EXTENTS + 2);
    let chunk_len = 1 + input.u8() as usize * 4;
    let damage = input.u16() as usize;
    let mut container = match mode {
        // The image is the input's; the header, both CRCs and the signature are right.
        3 => signed(input.rest(), "fuzz"),
        _ => input.rest().to_vec(),
    };
    let mut intact = mode == 3 && container.len() > HEADER_LEN + 64;
    match mode {
        1 => stamp_header(&mut container),
        2 => {
            stamp_image(&mut container);
            stamp_header(&mut container);
        }
        3 if damage != 0 && !container.is_empty() => {
            let at = damage % container.len();
            container[at] ^= 1 << (damage % 8);
            intact = false;
        }
        _ => {}
    }

    let mut stage = Stage { bytes: &container, reads: 0, fail_at, extents };
    let mut chunk = vec![0u8; chunk_len];
    let scanned = scan(&mut stage, &mut chunk, &test_key::PUBLIC);
    if mode == 3 {
        // One flipped bit anywhere in a signed container must refuse it, and an untouched one
        // must pass unless a read failed or the store named too many extents.
        let readable = fail_at == 0 || fail_at > stage.reads;
        assert_eq!(scanned.is_ok(), intact && readable && extents <= MAX_EXTENTS, "{scanned:?}");
    }
    let Ok(update) = scanned else { return };

    let installed = Some(update.header);
    let _ = matching_image(installed.as_ref(), &container[HEADER_LEN.min(container.len())..]);
    for current in [
        BootState::Idle { installed: None, previous: None, last_outcome: None },
        BootState::Idle { installed, previous: None, last_outcome: None },
        BootState::Trial { generation: u32::MAX, installed: update.header, rollback: Some(update) },
    ] {
        let mut io = Arm(None);
        let _ = confirm_trial(&current);
        if matches!(current, BootState::Trial { .. }) {
            assert_eq!(arm(&mut io, &current, update, Some(update)), Err(ArmError::NotKept));
            assert!(io.0.is_none(), "a refused arm writes nothing");
            continue;
        }
        let ticket = arm(&mut io, &current, update, Some(update)).expect("an arm over working IO");
        let armed = io.0.expect("the armed state was written");
        assert_eq!(armed.generation(), ticket.generation);
        assert_eq!(BootState::decode(armed.encode().as_bytes()), armed);
    }
}

pub fn seeds() -> Vec<Vec<u8>> {
    let vector: &[u8] = include_bytes!("../../../specs/vectors/update-container.bin");
    let image: Vec<u8> = (0..300u32).map(|i| (i * 11) as u8).collect();
    let mut seeds = Vec::new();
    for mode in 0..3u8 {
        // mode, failing read, extent count, chunk size, damage.
        seeds.push([&[mode, 0, 2, 8, 0, 0][..], vector].concat());
        seeds.push([&[mode, 0, 1, 0, 0, 0][..], &signed(&image, "1.2.0")].concat());
    }
    seeds.push([&[3, 0, 3, 16, 0, 0][..], &image].concat());
    seeds.push([&[3, 0, 3, 16, 77, 1][..], &image].concat());
    seeds.push([&[3, 3, 1, 255, 0, 0][..], &image].concat());
    seeds
}
