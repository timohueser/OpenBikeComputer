#[path = "../src/present.rs"]
mod present;

use embedded_graphics::pixelcolor::raw::RawU16;
use embedded_graphics::pixelcolor::Rgb565;
use obc_display::display_contracts::conformance::{self, GlassProbe};
use obc_display::ls021::{FRAME_H, FRAME_W};
use pollster::block_on;

use obc_display::display_contracts::Device64Frame;
use obc_display::ls021::{row_hash, RowWindow};
use present::*;

/// The sim's glass is the RGB888 texture, read back in the draw colour space. The expansion is
/// bit-replication, so truncation inverts it exactly.
impl GlassProbe for Present {
    fn glass(&self, x: u32, y: u32) -> Rgb565 {
        let t = (y as usize * self.width + x as usize) * 3;
        let (r, g, b) = (self.texture()[t], self.texture()[t + 1], self.texture()[t + 2]);
        Rgb565::new(r >> 3, g >> 2, b >> 3)
    }
}

/// Drive a present over a freshly-filled device-64 frame `v`.
fn present_fill(fb: &mut [u8], p: &mut Present, v: u8, exclude: Option<(u16, u16)>) {
    fb.fill(v);
    p.present_now(fb, exclude);
}

fn rgb(raw: u16) -> Rgb565 {
    Rgb565::from(RawU16::new(raw))
}

// The conformance suite, the same checks the board-semantics double runs, against this
// backend: the simulator presenter paired with `Device64Frame`, through the real contract impls.

const CW: usize = 16;
const CH: usize = 16;
/// The reference overlay window: a right-edge window, which is the bulge shape scaled down.
const OVERLAY: RowWindow = RowWindow { x0: 12, y0: 4, w: 4, rows: 4 };
const RED: u16 = 0xF800;
const GREEN: u16 = 0x07E0;
const BLUE: u16 = 0x001F;

#[test]
fn conformance_full_present() {
    let mut buf = [0u8; CW * CH];
    let mut frame = Device64Frame::<CW, CH>::new(&mut buf);
    let mut p = Present::new(CW as u32, CH as u32);
    block_on(conformance::check_full_present(&mut frame, &mut p, rgb(RED), rgb(BLUE)));
}

#[test]
fn conformance_self_diff() {
    let mut buf = [0u8; CW * CH];
    let mut frame = Device64Frame::<CW, CH>::new(&mut buf);
    let mut p = Present::new(CW as u32, CH as u32);
    block_on(conformance::check_self_diff(&mut frame, &mut p, rgb(RED), rgb(BLUE)));
}

#[test]
fn conformance_overlay_backdrop() {
    let mut buf = [0u8; CW * CH];
    let mut frame = Device64Frame::<CW, CH>::new(&mut buf);
    let mut p = Present::new(CW as u32, CH as u32);
    block_on(conformance::check_overlay_backdrop(
        &mut frame,
        &mut p,
        rgb(RED),
        rgb(BLUE),
        OVERLAY,
        (13, 5),
        (14, 6),
        |f| f.bytes().to_vec(),
    ));
}

#[test]
fn conformance_overlay_exclusion() {
    let mut buf = [0u8; CW * CH];
    let mut frame = Device64Frame::<CW, CH>::new(&mut buf);
    let mut p = Present::new(CW as u32, CH as u32);
    block_on(conformance::check_overlay_exclusion(
        &mut frame,
        &mut p,
        rgb(RED),
        rgb(BLUE),
        rgb(GREEN),
        OVERLAY,
        (13, 5),
        (14, 6),
        (0, 0),
        |f| f.bytes().to_vec(),
    ));
}

#[test]
fn conformance_overlay_pop_retract_clear() {
    let mut buf = [0u8; CW * CH];
    let mut frame = Device64Frame::<CW, CH>::new(&mut buf);
    let mut p = Present::new(CW as u32, CH as u32);
    block_on(conformance::check_overlay_pop_retract_clear(
        &mut frame,
        &mut p,
        rgb(RED),
        rgb(BLUE),
        OVERLAY,
        (12, 5),
        (15, 6),
        |f| f.bytes().to_vec(),
    ));
}

/// The device-geometry contract pairing: the conformance exclusion check at the shipping
/// resolution with the real bulge window shape, so the trait path is proven at the geometry the GUI
/// runs.
#[test]
fn conformance_overlay_exclusion_at_device_geometry() {
    let mut buf = vec![0u8; FRAME_W * FRAME_H];
    let mut frame = Device64Frame::<FRAME_W, FRAME_H>::new(&mut buf);
    let mut p = Present::new(FRAME_W as u32, FRAME_H as u32);
    // The real bulge shape: a right-edge 16-column window.
    let overlay = RowWindow { x0: (FRAME_W - 16) as u16, y0: 60, w: 16, rows: 111 };
    block_on(conformance::check_overlay_exclusion(
        &mut frame,
        &mut p,
        rgb(RED),
        rgb(BLUE),
        rgb(GREEN),
        overlay,
        (FRAME_W as u32 - 8, 100),
        (FRAME_W as u32 - 2, 140),
        (0, 0),
        |f| f.bytes().to_vec(),
    ));
}

/// One failed oracle check must not desync later presents. This fabricates the aftermath of a
/// row-hash collision, a changed row whose store hash already matches, beside an honestly changed
/// row: the assert fires, but the honest row was pushed before it, and the stale row self-heals on
/// its next change.
#[test]
fn a_missed_row_cannot_poison_subsequent_presents() {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    let mut fb = vec![0u8; 4 * 6];
    let mut p = Present::new(4, 6);
    present_fill(&mut fb, &mut p, 0x01, None);
    // Row 2 changes but its store hash is already up to date: a simulated collision.
    fb[2 * 4..3 * 4].fill(0x22);
    p.hashes[2] = row_hash(&fb[2 * 4..3 * 4]);
    // Row 4 changes honestly in the same frame.
    fb[4 * 4..5 * 4].fill(0x2A);
    let outcome = catch_unwind(AssertUnwindSafe(|| p.present_now(&fb, None)));
    if cfg!(debug_assertions) {
        assert!(outcome.is_err(), "the oracle assert fires on the fabricated miss");
    }
    // The frame landed before the assert aborted the present.
    assert_eq!(&p.presented[4 * 4..5 * 4], &[0x2A; 4], "the honest row was pushed despite the failed oracle");
    // The stale row heals the moment it changes again, and nothing else re-asserts.
    fb[2 * 4..3 * 4].fill(0x30);
    p.present_now(&fb, None);
    assert_eq!(p.presented, fb, "one missed row healed itself; no cascade");
}

/// The oracle's miss diagnostics are deduped per row: a missed row on a parked screen stays
/// byte-different every frame, so the report must fire once when the miss appears, stay quiet while
/// it persists, and re-arm when the row heals.
#[test]
fn miss_diagnostics_are_deduped_per_row() {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    let mut fb = vec![0u8; 4 * 6];
    let mut p = Present::new(4, 6);
    present_fill(&mut fb, &mut p, 0x01, None);
    // Fabricate a persistent miss on row 2, as a collision would leave.
    fb[2 * 4..3 * 4].fill(0x22);
    p.hashes[2] = row_hash(&fb[2 * 4..3 * 4]);
    // On the first present the miss appears and is reported. The debug assert also fires.
    let _ = catch_unwind(AssertUnwindSafe(|| p.present_now(&fb, None)));
    assert!(p.miss_reported[2], "the new miss is reported");
    assert_eq!(p.misses_flagged, 1);
    // The screen stays parked and the same miss persists, so there is no re-report.
    for _ in 0..3 {
        let _ = catch_unwind(AssertUnwindSafe(|| p.present_now(&fb, None)));
        assert!(p.miss_reported[2], "the persisting miss stays flagged, not re-reported");
        assert_eq!(p.misses_flagged, 1, "no duplicate report accumulates");
    }
    // The row changes, is re-pushed and heals, so the report re-arms.
    fb[2 * 4..3 * 4].fill(0x30);
    p.present_now(&fb, None);
    assert!(!p.miss_reported[2], "a healed row re-arms its report");
    assert_eq!(p.misses_flagged, 0);
}
