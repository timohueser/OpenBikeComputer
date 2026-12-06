//! SD-staged field updates: the OBCU byte formats and the pure update logic.
//!
//! `no_std` and `core`-only (no `alloc`, no `heapless`) so the 32 KB `obc-boot` bootloader links it
//! cheaply. Everything is little-endian. Every codec is CRC-framed: a valid CRC decodes, anything
//! else is rejected (the image header to `None`, the boot-state page to [`BootState::Idle`], the
//! failed-boot word to a count of 1).

#![cfg_attr(not(test), no_std)]

pub mod armer;
pub mod blobstage;
pub mod count;
pub mod crc32;
pub mod engine;
pub mod image;
pub mod ladder;
pub mod layout;
pub mod sig;
pub mod state;

pub use armer::{ArmError, ArmIo, ArmTicket, Rollback, ScanError, StageIo};
pub use blobstage::{
    encode_stage_header, sp_geometry, validate_stage, SpImageGeometry, SP_ID_SEMMC, STAGED_IMAGE_CRC32,
    STAGED_IMAGE_LEN, STAGE_HEADER_LEN, STAGE_LEN, STAGE_MAGIC, STAGE_VERSION,
};
pub use crc32::{crc32, Crc32};
pub use engine::{
    card_lost, entry, run, InstallIo, IoError, Outcome, Phase, Slot, FLASH_RETRIES, PAD_BYTE, SD_BLOCK_LEN,
};
pub use image::{
    looks_like_vector_table, matching_image, ImageHeader, FW_VERSION_LEN, HEADER_LEN, MAGIC, MAX_CONTAINER_LEN,
    MAX_IMAGE_LEN,
};
pub use ladder::{ladder, may_fall_back, previous, safe_mode, Rung, SafeCause, LAST_PARK};
pub use layout::{
    APP_SLOT_BASE, APP_SLOT_LEN, BOOT_STATE_BASE, COUNT_WORD, LINKED_RAM_START, RAM_END, RAM_START, SEMMC_STAGE_BASE,
    SETTINGS_BASE,
};
pub use sig::{
    public_key_of, sign_image, signing_prefix, verify_image, PublicKey, PUBKEY_LEN, RELEASE_PUBKEY, SEED_LEN,
    SIG_CONTEXT, SIG_LEN, SIG_PREFIX_LEN, SIG_SCHEME_ED25519, SIG_SCHEME_NONE,
};
pub use state::{
    verdict, AttemptLines, BootState, EncodedPage, Extent, LastOutcome, OutcomeKind, StagedRef, Verdict, ATTEMPT_LINES,
    MAX_ENCODED_LEN, MAX_EXTENTS, PAGE_LEN, WDT_TIMEOUT_TICKS,
};
