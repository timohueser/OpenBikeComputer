//! The storage-blob stage carve: the CRC frame the armer writes and the bootloader validates, plus
//! the soft-peripheral metadata parse. Valid bytes give `Some`, a tear or foreign bytes give
//! `None`, over any input.

use obc_dfu::blobstage::{
    encode_stage_header, sp_geometry, validate_stage, STAGE_HEADER_LEN, STAGE_LEN, STAGE_VERSION,
};

/// A synthetic soft-peripheral image whose metadata header declares the vendored image's
/// geometry, padded to `len` bytes.
fn synthetic_sp_image(len: usize) -> Vec<u8> {
    let mut blob = vec![0u8; len];
    let mut put = |i: usize, w: u32| blob[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    put(0, 0xA005 | 2 << 16 | 1 << 20); // magic · header v2 · comm REGIF · not self-boot
    put(1, 0x2208_E33C); // platform · softperiph_id (sEMMC)
    put(3, (15_360 / 16) | ((1_536 + 512) / 16) << 16); // code size · RAM-above-code footprint
    put(6, (512 / 16) | 1_536 << 16); // VRI size · VRI offset within the RAM region
    blob
}

/// The RAM carve the vendored image's geometry fits.
const RAM_CARVE: usize = 20_480;

/// The image the board crate ships and the armer stages.
fn vendored_image() -> Vec<u8> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../obc-fw-nrf54l/vendor/semmc/semmc_firmware_v1.0.0.bin");
    std::fs::read(path).expect("the vendored sEMMC image is in the board crate")
}

/// A carve as the armer leaves it: blank RRAM around the header line and the blob.
fn staged(header: &[u8; STAGE_HEADER_LEN], blob: &[u8]) -> Vec<u8> {
    let mut carve = vec![0xFFu8; STAGE_LEN];
    carve[..STAGE_HEADER_LEN].copy_from_slice(header);
    carve[STAGE_HEADER_LEN..STAGE_HEADER_LEN + blob.len()].copy_from_slice(blob);
    carve
}

/// A header whose length and CRC are right for `blob`, whatever the blob is.
fn consistent_header(blob: &[u8]) -> [u8; STAGE_HEADER_LEN] {
    let mut h = [0u8; STAGE_HEADER_LEN];
    h[..4].copy_from_slice(b"OBSB");
    h[4..6].copy_from_slice(&STAGE_VERSION.to_le_bytes());
    h[6..10].copy_from_slice(&(blob.len() as u32).to_le_bytes());
    h[10..14].copy_from_slice(&obc_crc::crc32(blob).to_le_bytes());
    h
}

#[test]
fn stage_roundtrips_the_vendored_image() {
    let blob = vendored_image();
    let header = encode_stage_header(&blob).expect("the vendored image is the staged image");
    assert_eq!(header, consistent_header(&blob));
    assert_eq!(validate_stage(&staged(&header, &blob)), Some(blob.as_slice()));
}

#[test]
fn stage_refuses_any_other_image() {
    // The same length with one bit changed, and the image of another length that the bootloaders
    // before this pin drove: neither can be staged, and a carve that frames one correctly does
    // not validate.
    let mut flipped = vendored_image();
    flipped[9_000] ^= 1;
    let older = synthetic_sp_image(13_636);
    for other in [flipped, older, Vec::new()] {
        assert_eq!(encode_stage_header(&other), None);
        assert_eq!(validate_stage(&staged(&consistent_header(&other), &other)), None);
    }
}

#[test]
fn stage_rejects_tears_and_foreign_bytes() {
    let blob = vendored_image();
    let carve = staged(&encode_stage_header(&blob).unwrap(), &blob);
    assert!(validate_stage(&carve).is_some(), "baseline must validate");

    // A blank page (never staged), a torn blob byte, a torn header byte, a foreign version, the
    // version of the bootloaders before the pin: every one reads as "no blob staged".
    assert_eq!(validate_stage(&vec![0u8; STAGE_LEN]), None, "blank");
    assert_eq!(validate_stage(&vec![0xFFu8; STAGE_LEN]), None, "erased");
    let mut torn = carve.clone();
    torn[STAGE_HEADER_LEN + 100] ^= 1;
    assert_eq!(validate_stage(&torn), None, "torn blob byte");
    let mut torn = carve.clone();
    torn[0] ^= 1;
    assert_eq!(validate_stage(&torn), None, "torn magic");
    for version in [STAGE_VERSION + 1, 1] {
        let mut torn = carve.clone();
        torn[4..6].copy_from_slice(&version.to_le_bytes());
        assert_eq!(validate_stage(&torn), None, "foreign version");
    }
    // Truncated mappings (a short slice) must not panic and must reject.
    assert_eq!(validate_stage(&carve[..STAGE_HEADER_LEN - 1]), None, "short slice");
    assert_eq!(validate_stage(&carve[..STAGE_HEADER_LEN + blob.len() - 1]), None, "carve shorter than the image");
}

#[test]
fn sp_geometry_derives_the_declared_layout() {
    let blob = synthetic_sp_image(13_636);
    let g = sp_geometry(&blob, RAM_CARVE).expect("the declared geometry parses");
    assert_eq!(g.code_bytes, 15_360);
    assert_eq!(g.vri_offset, 15_360 + 1_536);
    assert_eq!(g.vri_bytes, 512);
    assert_eq!(g.image_bytes, 15_360 + 1_536 + 512);
}

#[test]
fn sp_geometry_accepts_the_vendored_image() {
    // The same bytes `build.rs` asserts over.
    let blob = vendored_image();
    let g = sp_geometry(&blob, RAM_CARVE).expect("the vendored image validates at runtime");
    assert_eq!(g.image_bytes, 17_408, "the shipped image's runtime footprint");
    assert!(blob.len() <= g.code_bytes);
}

#[test]
fn sp_geometry_rejects_structural_lies() {
    let ok = synthetic_sp_image(13_636);
    assert!(sp_geometry(&ok, RAM_CARVE).is_some(), "baseline must parse");

    let word = |blob: &mut Vec<u8>, i: usize, w: u32| blob[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());

    // Wrong magic / header version / comm id / self-boot bit.
    let mut b = ok.clone();
    word(&mut b, 0, 0xA006 | 2 << 16 | 1 << 20);
    assert_eq!(sp_geometry(&b, RAM_CARVE), None, "magic");
    let mut b = ok.clone();
    word(&mut b, 0, 0xA005 | 3 << 16 | 1 << 20);
    assert_eq!(sp_geometry(&b, RAM_CARVE), None, "header version");
    let mut b = ok.clone();
    word(&mut b, 0, 0xA005 | 2 << 16 | 2 << 20);
    assert_eq!(sp_geometry(&b, RAM_CARVE), None, "comm id");
    let mut b = ok.clone();
    word(&mut b, 0, 0xA005 | 2 << 16 | 1 << 20 | 1 << 31);
    assert_eq!(sp_geometry(&b, RAM_CARVE), None, "self-boot");

    // A different soft peripheral entirely (a UART image booted as an SD host is a silent wedge).
    let mut b = ok.clone();
    word(&mut b, 1, 0x2208_0001);
    assert_eq!(sp_geometry(&b, RAM_CARVE), None, "softperiph id");
    // Another platform revision of the same peripheral parses: the stage frame pins the bytes.
    let mut b = ok.clone();
    word(&mut b, 1, 0x2209_E33C);
    assert!(sp_geometry(&b, RAM_CARVE).is_some(), "the platform half is not checked here");

    // Inconsistent RAM footprint declarations, a file longer than its own code region, and an
    // image that outgrows the execution carve.
    let mut b = ok.clone();
    word(&mut b, 6, (512 / 16) | 1_552 << 16);
    assert_eq!(sp_geometry(&b, RAM_CARVE), None, "w3/w6 footprint disagreement");
    let mut b = ok.clone();
    word(&mut b, 3, (13_636 / 16) | ((1_536 + 512) / 16) << 16);
    assert_eq!(sp_geometry(&b, RAM_CARVE), None, "file longer than its declared code region");
    assert_eq!(sp_geometry(&ok, 17_407), None, "image must fit the execution carve");
    assert!(sp_geometry(&ok, 17_408).is_some(), "…and exactly fitting is fitting");

    // Too short to carry a header at all.
    assert_eq!(sp_geometry(&ok[..31], RAM_CARVE), None, "short blob");
}
