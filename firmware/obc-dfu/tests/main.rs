//! `obc-dfu`'s integration tests: one binary, one module per case file.

use obc_dfu::armer::{scan, Scan, ScanError, StageIo};
use obc_dfu::{PublicKey, StagedRef};

#[path = "cases/armer.rs"]
mod armer;
#[path = "cases/blobstage.rs"]
mod blobstage;
#[path = "cases/boot_state.rs"]
mod boot_state;
#[path = "cases/count.rs"]
mod count;
#[path = "cases/engine.rs"]
mod engine;
#[path = "cases/ladder.rs"]
mod ladder;
#[path = "cases/layout.rs"]
mod layout;
#[path = "cases/signature.rs"]
mod signature;
#[path = "cases/vectors.rs"]
mod vectors;

/// The one-shot scan, checked against the same scan in steps that end mid-chunk. Every scan case
/// goes through here, so the two cannot disagree on a report or a refusal.
fn scan_both(io: &mut impl StageIo, key: &PublicKey) -> Result<StagedRef, ScanError> {
    // An awkward chunk size on purpose: the signature hash and the CRC must agree about the tail.
    let mut chunk = [0u8; 96];
    let one_shot = scan(io, &mut chunk, key);
    let stepped = Scan::begin(io, key).and_then(|mut scan| loop {
        if let Some(verdict) = scan.step(io, &mut chunk, 1_000) {
            break verdict;
        }
    });
    assert_eq!(stepped, one_shot, "the stepped scan returns what the one-shot scan returns");
    one_shot
}
