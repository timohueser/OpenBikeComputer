//! Host tests for the armer: the scan validation matrix, the arm sequencing asserted on a mock's
//! call log, the generation bump, the first-install path, and the trial confirm.

use obc_dfu::armer::{arm, confirm_trial, ArmError, ArmIo, ArmTicket, Rollback, Scan, ScanError, StageIo};
use obc_dfu::engine::IoError;
use obc_dfu::sig::test_key;
use obc_dfu::{
    crc32, verdict, BootState, Extent, ImageHeader, LastOutcome, OutcomeKind, StagedRef, Verdict, HEADER_LEN,
    MAX_EXTENTS, MAX_IMAGE_LEN, SIG_LEN, SIG_SCHEME_ED25519,
};

/// An in-memory staged package: the object's bytes, a scripted extent resolve, and injected read
/// failures.
struct FakeStage {
    file: Option<Vec<u8>>,
    extents: Result<Vec<Extent>, IoError>,
    /// Fail every `read_stage` at or past this offset; `u32::MAX` never fails.
    fail_reads_from: u32,
    /// Bytes read so far.
    read: usize,
}

impl FakeStage {
    /// `image` wrapped in a signed container under the committed test key, as one whole-object
    /// extent. An unsigned container is not a happy stage; `scan` rejects it.
    fn happy(image: &[u8], version: &str) -> (FakeStage, ImageHeader) {
        let header = ImageHeader::new(image, version).signed();
        let mut file = header.encode().to_vec();
        file.extend_from_slice(image);
        file.extend_from_slice(&obc_dfu::sign_image(&test_key::SEED, &header, image));
        let blocks = (file.len() as u32).div_ceil(512);
        (
            FakeStage {
                file: Some(file),
                extents: Ok(vec![Extent { start_block: 100, blocks }]),
                fail_reads_from: u32::MAX,
                read: 0,
            },
            header,
        )
    }
}

impl StageIo for FakeStage {
    fn stage_len(&mut self) -> Option<u32> {
        self.file.as_ref().map(|f| f.len() as u32)
    }
    fn read_stage(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), IoError> {
        if offset >= self.fail_reads_from {
            return Err(IoError);
        }
        let f = self.file.as_ref().ok_or(IoError)?;
        let start = offset as usize;
        let end = start + buf.len();
        if end > f.len() {
            return Err(IoError);
        }
        buf.copy_from_slice(&f[start..end]);
        self.read += buf.len();
        Ok(())
    }
    fn stage_extents(&mut self, out: &mut [Extent; MAX_EXTENTS]) -> Result<usize, IoError> {
        let ext = self.extents.clone()?;
        out[..ext.len()].copy_from_slice(&ext);
        Ok(ext.len())
    }
}

fn scan_with(stage: &mut FakeStage) -> Result<StagedRef, ScanError> {
    crate::scan_both(stage, &test_key::PUBLIC)
}

#[test]
fn scan_happy_returns_a_coherent_staged_ref() {
    let image: Vec<u8> = (0..40_000u32).map(|i| (i % 251) as u8).collect();
    let (mut stage, header) = FakeStage::happy(&image, "v1.2.3-7-gabc1234");
    let staged = scan_with(&mut stage).expect("happy stage scans");
    assert_eq!(staged.header, header);
    assert_eq!(staged.len, image.len() as u32);
    assert_eq!(staged.crc32, crc32(&image));
    assert_eq!(staged.extent_count(), 1);
    assert_eq!(staged.extents()[0], Extent { start_block: 100, blocks: (64 + image.len() as u32).div_ceil(512) });
}

#[test]
fn scan_missing_file() {
    let (mut stage, _) = FakeStage::happy(b"img", "v1");
    stage.file = None;
    assert_eq!(scan_with(&mut stage), Err(ScanError::Missing));
}

#[test]
fn scan_rejects_bad_magic_and_torn_header() {
    let (mut stage, _) = FakeStage::happy(b"img", "v1");
    stage.file.as_mut().unwrap()[0] = b'X'; // bad magic
    assert_eq!(scan_with(&mut stage), Err(ScanError::BadHeader));

    let (mut stage, _) = FakeStage::happy(b"img", "v1");
    stage.file.as_mut().unwrap()[8] ^= 0xFF; // payload flip without fixing the header CRC
    assert_eq!(scan_with(&mut stage), Err(ScanError::BadHeader));

    let (mut stage, _) = FakeStage::happy(b"img", "v1");
    stage.file.as_mut().unwrap().truncate(HEADER_LEN - 1);
    assert_eq!(scan_with(&mut stage), Err(ScanError::Truncated));
}

/// The cap is the app slot, so a slot-filling image is a normal image: it must scan, not trip the
/// oversize gate one byte before the bootloader would have flashed it.
#[test]
fn scan_accepts_an_image_that_fills_the_slot() {
    let image = vec![0x5Au8; MAX_IMAGE_LEN as usize];
    let (mut stage, header) = FakeStage::happy(&image, "v9.9.9");
    let staged = scan_with(&mut stage).expect("an image the size of the slot scans");
    assert_eq!(staged.header, header);
    assert_eq!(staged.len, MAX_IMAGE_LEN);
}

#[test]
fn scan_rejects_oversize_before_any_bulk_read() {
    // A valid header CRC, an `image_len` over the cap, and no body: the scan must reject on the
    // length gate instead of reading.
    let header = ImageHeader {
        image_len: MAX_IMAGE_LEN + 1,
        image_crc32: 0,
        fw_version: [0; 32],
        sig_scheme: SIG_SCHEME_ED25519,
        sig_len: SIG_LEN as u16,
    };
    let mut stage = FakeStage {
        file: Some(header.encode().to_vec()),
        extents: Ok(vec![]),
        fail_reads_from: HEADER_LEN as u32, // any body read would fail loudly
        read: 0,
    };
    assert_eq!(scan_with(&mut stage), Err(ScanError::Oversize));
}

#[test]
fn scan_maps_read_failures_to_io() {
    let image = vec![9u8; 4000];
    let (mut stage, _) = FakeStage::happy(&image, "v1");
    stage.fail_reads_from = 2000; // mid-CRC-pass failure
    assert_eq!(scan_with(&mut stage), Err(ScanError::Io));

    let (mut stage, _) = FakeStage::happy(&image, "v1");
    stage.extents = Err(IoError);
    assert_eq!(scan_with(&mut stage), Err(ScanError::Io));
}

/// A step reads its budget and no more, so a caller can bound the time of one step.
#[test]
fn a_scan_step_reads_its_budget() {
    let image: Vec<u8> = (0..40_000u32).map(|i| (i % 253) as u8).collect();
    let (mut stage, _) = FakeStage::happy(&image, "v1");
    let mut scan = Scan::begin(&mut stage, &test_key::PUBLIC).expect("the header and signature pass");
    let checks = stage.read;
    assert_eq!(scan.step(&mut stage, &mut [0u8; 512], 8_192), None, "bytes remain");
    assert_eq!(stage.read - checks, 8_192);
}

/// What the mock observed, in order: the evidence for the sequencing assertion.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    StageBlob,
    WriteState(Box<BootState>),
}

#[derive(Default)]
struct FakeArmIo {
    calls: Vec<Call>,
    stage_fails: bool,
    write_fails: bool,
}

impl FakeArmIo {
    fn new() -> FakeArmIo {
        FakeArmIo::default()
    }
}

impl ArmIo for FakeArmIo {
    fn stage_boot_blob(&mut self) -> Result<(), IoError> {
        self.calls.push(Call::StageBlob);
        if self.stage_fails {
            Err(IoError)
        } else {
            Ok(())
        }
    }
    fn write_state(&mut self, state: &BootState) -> Result<(), IoError> {
        self.calls.push(Call::WriteState(Box::new(state.clone())));
        if self.write_fails {
            Err(IoError)
        } else {
            Ok(())
        }
    }
}

fn staged(tag: u8) -> StagedRef {
    let image = vec![tag; 1000];
    let header = ImageHeader::new(&image, "vNEXT");
    StagedRef::new(header, header.image_len, header.image_crc32, &[Extent { start_block: 8, blocks: 3 }]).unwrap()
}

fn installed_header() -> ImageHeader {
    ImageHeader::new(&[0xAAu8; 900], "vOLD")
}

#[test]
fn arm_stages_the_blob_before_the_page_write_and_bumps_the_generation() {
    let update = staged(1);
    let rollback = staged(2);
    let old = installed_header();
    let mut io = FakeArmIo::new();
    let current = BootState::Idle { installed: Some(old), previous: None, last_outcome: None };

    let ticket = arm(&mut io, &current, update, Some(rollback)).expect("arm succeeds");
    assert_eq!(ticket, ArmTicket { generation: 1, rollback: Rollback::Snapshot }, "Idle carries generation 0 → 1");

    // The ordering assertion: the blob stage, then the page write. The caller's rollback is already
    // on the card, so a power cut before the page write leaves nothing armed, and a valid Armed page
    // implies a staged blob.
    assert_eq!(io.calls.len(), 2);
    assert_eq!(io.calls[0], Call::StageBlob);
    match &io.calls[1] {
        Call::WriteState(s) => {
            assert_eq!(
                **s,
                BootState::Armed { generation: 1, update, rollback: Some(rollback) },
                "the written record carries the update, the snapshot, and the bumped generation"
            );
        }
        other => panic!("expected the page write last, got {other:?}"),
    }
}

#[test]
fn arm_is_refused_until_the_running_update_is_kept() {
    for current in [
        BootState::Trial { generation: 7, installed: installed_header(), rollback: Some(staged(3)) },
        BootState::Armed { generation: 7, update: staged(3), rollback: None },
    ] {
        let mut io = FakeArmIo::new();
        assert_eq!(arm(&mut io, &current, staged(1), Some(staged(2))), Err(ArmError::NotKept));
        assert!(io.calls.is_empty(), "a refused arm touches nothing");
    }
}

#[test]
fn arm_right_after_the_keep_names_the_kept_image_as_rollback() {
    let kept = installed_header();
    let trial = BootState::Trial { generation: 4, installed: kept, rollback: Some(staged(3)) };
    let (idle, _) = confirm_trial(&trial).expect("the keep confirms the trial");
    let snapshot =
        StagedRef::new(kept.unsigned(), kept.image_len, kept.image_crc32, &[Extent { start_block: 40, blocks: 2 }])
            .unwrap();
    let mut io = FakeArmIo::new();
    let ticket = arm(&mut io, &idle, staged(1), Some(snapshot)).expect("arm succeeds");
    assert_eq!(ticket, ArmTicket { generation: 5, rollback: Rollback::Snapshot });
    assert_eq!(
        io.calls[1],
        Call::WriteState(Box::new(BootState::Armed { generation: 5, update: staged(1), rollback: Some(snapshot) }))
    );
}

#[test]
fn two_arms_in_a_row_get_different_generations_and_a_stale_marker_is_refused() {
    let mut idle = BootState::Idle { installed: None, previous: None, last_outcome: None };
    let mut generations = Vec::new();
    for _ in 0..2 {
        let generation = arm(&mut FakeArmIo::new(), &idle, staged(1), None).expect("arm succeeds").generation;
        let trial = BootState::Trial { generation, installed: installed_header(), rollback: None };
        idle = confirm_trial(&trial).expect("the keep confirms the trial").0;
        generations.push(generation);
    }
    assert_ne!(generations[0], generations[1]);
    assert_eq!(verdict(&idle, Some(generations[1])), Verdict::Confirmed);
    assert_eq!(verdict(&idle, Some(generations[0])), Verdict::Reverted, "the first arm's marker");
}

#[test]
fn arm_first_install_records_no_rollback() {
    let update = staged(1);
    let mut io = FakeArmIo::new();
    let ticket = arm(&mut io, &BootState::Idle { installed: None, previous: None, last_outcome: None }, update, None)
        .expect("arm succeeds");
    assert_eq!(ticket, ArmTicket { generation: 1, rollback: Rollback::FirstInstall });
    assert_eq!(io.calls.len(), 2);
    assert_eq!(io.calls[0], Call::StageBlob);
    match &io.calls[1] {
        Call::WriteState(s) => {
            assert_eq!(**s, BootState::Armed { generation: 1, update, rollback: None });
        }
        other => panic!("expected the page write after the blob stage, got {other:?}"),
    }
}

#[test]
fn arm_running_mismatch_arms_without_a_rollback_and_says_so() {
    // The slot no longer matches the installed header, so the arm proceeds without a rollback and
    // flags it for the caller.
    let update = staged(1);
    let mut io = FakeArmIo::new();
    let ticket = arm(
        &mut io,
        &BootState::Idle { installed: Some(installed_header()), previous: None, last_outcome: None },
        update,
        None,
    )
    .expect("arm succeeds");
    assert_eq!(ticket.rollback, Rollback::RunningMismatch);
    match &io.calls[1] {
        Call::WriteState(s) => assert!(matches!(**s, BootState::Armed { rollback: None, .. })),
        other => panic!("expected the page write last, got {other:?}"),
    }
}

#[test]
fn arm_aborts_on_a_failed_blob_stage_without_touching_the_page() {
    // An Armed page whose blob carve cannot be validated would only be abandoned on the next
    // boot, so a failed stage aborts the arm here, where the app can say why.
    let update = staged(1);
    let mut io = FakeArmIo::new();
    io.stage_fails = true;
    let err = arm(
        &mut io,
        &BootState::Idle { installed: Some(installed_header()), previous: None, last_outcome: None },
        update,
        Some(staged(2)),
    )
    .unwrap_err();
    assert_eq!(err, ArmError::BlobStage);
    assert_eq!(io.calls.len(), 1, "the boot-state page is untouched after a failed blob stage");
    assert_eq!(io.calls[0], Call::StageBlob);
}

#[test]
fn arm_reports_a_failed_page_write() {
    let update = staged(1);
    let mut io = FakeArmIo::new();
    io.write_fails = true;
    let err = arm(
        &mut io,
        &BootState::Idle { installed: Some(installed_header()), previous: None, last_outcome: None },
        update,
        Some(staged(2)),
    )
    .unwrap_err();
    assert_eq!(err, ArmError::StateWrite);
}

#[test]
fn confirm_trial_writes_idle_with_the_installed_header_and_the_snapshot() {
    let installed = installed_header();
    let trial = BootState::Trial { generation: 4, installed, rollback: Some(staged(2)) };
    let (next, hdr) = confirm_trial(&trial).expect("a trial confirms");
    assert_eq!(
        next,
        BootState::Idle {
            installed: Some(installed),
            previous: Some(staged(2)),
            last_outcome: Some(LastOutcome { kind: OutcomeKind::Installed, generation: 4 })
        }
    );
    assert_eq!(hdr, installed);

    // What the confirm writes decodes back to the same Idle.
    let page = next.encode();
    assert_eq!(BootState::decode(page.as_bytes()), next);
}

#[test]
fn confirm_trial_is_a_noop_for_idle_and_armed() {
    assert_eq!(confirm_trial(&BootState::Idle { installed: None, previous: None, last_outcome: None }), None);
    assert_eq!(
        confirm_trial(&BootState::Idle { installed: Some(installed_header()), previous: None, last_outcome: None }),
        None
    );
    assert_eq!(confirm_trial(&BootState::Armed { generation: 1, update: staged(1), rollback: None }), None);
}
