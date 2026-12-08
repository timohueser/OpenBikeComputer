//! Full-screen storage and map faults at boot, and safe mode. These render without an [`App`],
//! because no map has mounted. They cannot be dismissed, but USB recovery can replace them with
//! transfer status.
//!
//! A host draws [`draw_boot_fault`] for a static fault or uses [`BootRecovery`] while USB can
//! replace the map. The copy is a parallel two-line family: the ink line says what is
//! wrong, the olive line says the fix, and no jargon appears on either.
//!
//! It is kept in `obc-app` rather than the board crate, so the simulator draws the identical screen
//! and the copy is unit-tested here.

use embedded_graphics::{draw_target::DrawTarget, prelude::Point, primitives::Rectangle};
use obc_render::{
    rect,
    text::{Font, TextAlign},
    Canvas, Surface,
};

use crate::screen::palette;
use crate::screen::vocab::chrome::{title_frame, wrapped, TITLE_BAR_H};
use crate::screen::vocab::marquee::{Marquee, MarqueeFrame};
use crate::screen::vocab::rows::Guard;
use crate::screen::ScreenTick;
use crate::settings::Language;
use crate::{t, Msg};

/// A storage fault before the app exists: a card that will not mount, no map object, or a map
/// that fails [`obc_reader`]'s header parse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootFault {
    /// Card identification never completed: no card, an unpowered socket, or a broken bus. It is
    /// the narrow class — the host came up and the card did not answer. A storage subsystem that
    /// never got as far as asking is [`StorageFault`](Self::StorageFault), because telling a rider
    /// their card is missing when the reader never started sends them to the wrong place.
    NoCard,
    /// The card answered but is not an SDHC or SDXC card. SDSC is byte-addressed and caps at 2 GB,
    /// which no map this device stores fits, so it is rejected outright. It is distinct from
    /// [`NoCard`](Self::NoCard) because the card is present and working, just too small.
    CardUnsupported,
    /// The storage subsystem itself failed: the sEMMC soft peripheral would not boot, a barrier
    /// never echoed, or the flat store would not mount.
    StorageFault,
    /// The card mounted but holds no map object.
    NoMap,
    /// A map object is present but is not valid OBCM.
    BadMap,
}

impl BootFault {
    /// The card's `(title, what, fix)`: the wood-bar title, the ink what-is-wrong line, and the
    /// olive fix line, which is word-wrapped at draw time.
    ///
    /// The what and fix pair lives in the Msg catalog, but a boot fault is drawn before `App` and
    /// `Settings` exist, so there is no `settings.language` to read this early. It renders the
    /// English column in every language build.
    pub fn copy(self) -> (&'static str, &'static str, &'static str) {
        const EN: Language = Language::En;
        match self {
            BootFault::NoCard => ("NO SD CARD", t(Msg::FaultNocardWhat, EN), t(Msg::FaultNocardFix, EN)),
            BootFault::CardUnsupported => {
                ("CARD UNSUPPORTED", t(Msg::FaultCardtypeWhat, EN), t(Msg::FaultCardtypeFix, EN))
            }
            BootFault::StorageFault => {
                ("STORAGE FAULT", t(Msg::FaultStoragefaultWhat, EN), t(Msg::FaultStoragefaultFix, EN))
            }
            BootFault::NoMap => ("NO MAP", t(Msg::FaultNomapWhat, EN), t(Msg::FaultNomapFix, EN)),
            BootFault::BadMap => ("MAP UNREADABLE", t(Msg::FaultBadmapWhat, EN), t(Msg::FaultBadmapFix, EN)),
        }
    }
}

/// The boot fault gives way to USB progress and the result, without a mounted map.
#[derive(Debug)]
pub struct BootRecovery {
    fault: BootFault,
    transfer: Option<crate::screen::MapTransfer>,
}

impl BootRecovery {
    pub fn new(fault: BootFault) -> Self {
        Self { fault, transfer: None }
    }

    /// Return whether the visible state changed. Cancellation restores the boot fault.
    pub fn update(&mut self, transfer: Option<crate::screen::MapTransfer>) -> bool {
        let changed = self.transfer != transfer;
        self.transfer = transfer;
        changed
    }

    pub fn restart_requested(&self, gesture: crate::Gesture) -> bool {
        self.transfer == Some(crate::screen::MapTransfer::Installed) && gesture == crate::Gesture::Press
    }

    pub fn draw<D, F>(&self, target: &mut D, w: i32, h: i32, color_fn: F)
    where
        D: DrawTarget,
        F: Fn(u16) -> D::Color,
    {
        let Some(transfer) = self.transfer else {
            draw_boot_fault(target, w, h, color_fn, self.fault);
            return;
        };
        let mut cv = Canvas::new(target, &color_fn);
        transfer.draw(&mut cv, w, h, Language::En);
        if transfer == crate::screen::MapTransfer::Installed {
            cv.text("Press to restart", Point::new(w / 2, h - 32), Font::Label, TextAlign::Center, palette::INK);
        }
    }
}

/// Why safe mode opened: the reason letter of its code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafeCause {
    Crashed,
    Reverted,
    RevertFailed,
    BackHeld,
}

/// The computer row of safe mode: the card and the cable, or the map a computer sends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Computer {
    NoCard,
    NoCable,
    Connected,
    Map(crate::screen::MapTransfer),
}

/// What the rider chose in safe mode. The board writes the failed-boot count and resets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SafeAction {
    Restart,
    Previous,
}

/// Safe mode: the cause, the ways out as rows, and the computer as a row of the same list. It is
/// drawn before settings are read, in English like the boot faults. While the store takes a
/// transfer the ways out are greyed out. As in a list, the focused way out's hint scrolls when it
/// overflows, and every other line is cut.
#[derive(Debug)]
pub struct SafeMode {
    cause: SafeCause,
    /// The failed-boot count at entry.
    attempts: u32,
    running: crate::dfu::Version,
    previous: Option<crate::dfu::Version>,
    computer: Computer,
    /// The store takes a transfer.
    busy: bool,
    on_previous: bool,
    hold: f32,
    marquee: Marquee,
}

impl SafeMode {
    pub fn new(cause: SafeCause, attempts: u32, running: &str, previous: Option<&str>, computer: Computer) -> Self {
        let previous = previous.map(crate::dfu::clamp);
        let mut safe = SafeMode {
            cause,
            attempts,
            running: crate::dfu::clamp(running),
            previous,
            computer,
            busy: false,
            on_previous: false,
            hold: 0.0,
            marquee: Marquee::default(),
        };
        safe.update(computer, false, 0.0);
        safe
    }

    /// Return whether the visible state changed. `busy` says the store takes a transfer; `hold` is
    /// the Select hold's progress.
    pub fn update(&mut self, computer: Computer, busy: bool, hold: f32) -> bool {
        let busy = busy || matches!(computer, Computer::Map(t) if t.is_receiving());
        let hold = if self.on_previous && !busy { hold } else { 0.0 };
        let changed = self.computer != computer || self.busy != busy || self.hold != hold;
        (self.computer, self.busy, self.hold) = (computer, busy, hold);
        changed
    }

    /// Step the scrolling hint to `now_ms`. Idle while no hint scrolls.
    pub fn tick(&mut self, now_ms: u32) -> ScreenTick {
        self.marquee.tick(now_ms)
    }

    fn live(&self) -> bool {
        !self.busy
    }

    /// A step moves between Restart and Previous; a press restarts, and only a hold takes the older
    /// firmware.
    pub fn handle(&mut self, gesture: crate::Gesture) -> Option<SafeAction> {
        use crate::Gesture;
        if !self.live() {
            return None;
        }
        match gesture {
            Gesture::Step(_) if self.previous.is_some() => {
                self.on_previous = !self.on_previous;
                None
            }
            Gesture::Press | Gesture::Hold if !self.on_previous => Some(SafeAction::Restart),
            Gesture::Hold => Some(SafeAction::Previous),
            _ => None,
        }
    }

    /// Draw at `now_ms`, the clock of [`tick`](Self::tick).
    pub fn draw<D, F>(&mut self, target: &mut D, w: i32, h: i32, color_fn: F, now_ms: u32)
    where
        D: DrawTarget,
        F: Fn(u16) -> D::Color,
    {
        use crate::screen::vocab::rows::{self, ROW_GAP, ROW_TWO, ROW_X};
        use core::fmt::Write as _;
        let marquee = self.marquee.frame();
        let mut cv = Canvas::new(target, &color_fn);
        let cv = &mut cv;
        title_frame(cv, w, h, "SAFE MODE", "");
        let mut head: heapless::String<24> = heapless::String::new();
        let mut line: heapless::String<48> = heapless::String::new();
        let letter = match self.cause {
            SafeCause::Crashed => 'C',
            SafeCause::Reverted => 'R',
            SafeCause::RevertFailed => 'P',
            SafeCause::BackHeld => 'B',
        };
        let _ = match self.cause {
            SafeCause::Crashed => write!(head, "Crashed {} times", self.attempts.saturating_sub(1)),
            SafeCause::Reverted => write!(head, "Update reverted"),
            SafeCause::RevertFailed => write!(head, "Restore failed"),
            SafeCause::BackHeld => write!(head, "Opened by Back"),
        };
        // The code goes first: the panel cuts a long version at its tail, never the code.
        let _ = write!(line, "{letter}{} \u{b7} {}", self.attempts, self.running);
        let mut area = rows::row_rect(42, w, ROW_TWO);
        two_lines(cv, area, &head, &line, palette::INK, None);
        cv.hline(ROW_X, 99, w - 2 * ROW_X, palette::RULE);

        line.clear();
        let _ = match self.cause {
            SafeCause::Crashed => write!(line, "Try {} again", self.running),
            _ => write!(line, "Start {}", self.running),
        };
        area.top_left.y = 106;
        self.action(cv, area, SafeAction::Restart, &line, &marquee);
        if let Some(previous) = &self.previous {
            area.top_left.y += ROW_TWO + ROW_GAP;
            line.clear();
            let _ = write!(line, "Firmware {previous}");
            self.action(cv, area, SafeAction::Previous, &line, &marquee);
        }
        area.top_left.y += ROW_TWO + ROW_GAP;
        cv.hline(ROW_X, area.top_left.y + 3, w - 2 * ROW_X, palette::RULE);
        area.top_left.y += 8;
        line.clear();
        let (label, progress) = self.computer(&mut line);
        two_lines(cv, area, label, &line, palette::INK, None);
        if let Some(permille) = progress {
            let bar = rect(ROW_X + 10, area.top_left.y + ROW_TWO + 4, w - 2 * ROW_X - 20, 14);
            cv.round_outline(bar, 4, palette::SUBTEXT);
            let fill = (bar.size.width as i32 - 4) * permille / 1000;
            if fill > 0 {
                cv.round(rect(bar.top_left.x + 2, bar.top_left.y + 2, fill, 10), 2, palette::AMBER);
            }
        }
        self.marquee.adopt(marquee.request(), now_ms);
    }

    /// A way out: a raised row with what it does under its label, or a greyed one, which never
    /// scrolls, during a transfer.
    fn action(&self, cv: &mut impl Surface, area: Rectangle, way: SafeAction, hint: &str, marquee: &MarqueeFrame) {
        use crate::screen::vocab::rows;
        let (label, guard) = match way {
            SafeAction::Restart => ("Restart", Guard::Press),
            SafeAction::Previous => ("Previous", Guard::Hold),
        };
        let selected = self.on_previous == (way == SafeAction::Previous);
        if !self.live() {
            two_lines(cv, area, label, hint, palette::CONTOUR, None);
            return;
        }
        let ink = rows::raised(cv, area, selected, guard, self.hold);
        two_lines(cv, area, label, hint, ink, selected.then_some(marquee));
        if guard.needs_hold() {
            // Beside the label, so the version under it keeps the row's width.
            let y = area.top_left.y + 2 + Font::Body.line_height() as i32 / 2;
            let c = Point::new(area.top_left.x + area.size.width as i32 - rows::DIAL_DX, y);
            rows::hold_dial(cv, c, if selected { self.hold } else { 0.0 }, ink);
        }
    }

    /// The computer row's label, its second line written into `line`, and a transfer's progress in
    /// permille.
    fn computer(&self, line: &mut heapless::String<48>) -> (&'static str, Option<i32>) {
        use crate::screen::MapTransfer;
        use core::fmt::Write as _;
        const EN: Language = Language::En;
        let (label, state) = match self.computer {
            Computer::NoCard => ("Computer", "No card"),
            Computer::NoCable => ("Computer", "No cable"),
            Computer::Connected => ("Computer", "Connected"),
            Computer::Map(MapTransfer::Receiving { received_kib, total_kib }) => {
                let permille = (received_kib.min(total_kib) as u64 * 1000 / total_kib.max(1) as u64) as i32;
                let (mb, total_mb) = (received_kib / 1024, total_kib / 1024);
                let _ = write!(line, "{}% \u{b7} {mb}/{total_mb} MB", permille / 10);
                return (t(Msg::MapTransferReceiving, EN), Some(permille));
            }
            Computer::Map(MapTransfer::Installed) => (t(Msg::MapTransferInstalled, EN), "Restart to use it"),
            Computer::Map(MapTransfer::Failed(_)) => (t(Msg::MapTransferFailed, EN), "Send it again"),
        };
        let _ = line.push_str(state);
        (label, None)
    }
}

/// A row's label and the line under it, the line in the muted ink of `ink`, scrolled in the row by
/// `marquee` or else cut to it.
fn two_lines(
    cv: &mut impl Surface,
    area: Rectangle,
    label: &str,
    line: &str,
    ink: u16,
    marquee: Option<&MarqueeFrame>,
) {
    use crate::screen::vocab::{marquee::fit, rows};
    let (x, y) = (area.top_left.x + rows::TEXT_DX, area.top_left.y);
    let room = area.size.width as i32 - 2 * rows::TEXT_DX;
    cv.text(label, Point::new(x, y + 2), rows::label_font(label, room), TextAlign::Left, ink);
    let line = match marquee {
        Some(marquee) => marquee.fit(line, room, Font::Label, Some(area)),
        None => fit(line, room, Font::Label),
    };
    cv.text(&line, Point::new(x, y + 26), Font::Label, TextAlign::Left, rows::sub_ink(ink));
}

/// Draw a full-screen boot fault into `target`, with no [`App`](crate::App): the shared wood frame,
/// the SD-card glyph, and the centred what and fix pair. Push it once and hold it; it draws no
/// animation and expects no input.
pub fn draw_boot_fault<D, F>(target: &mut D, w: i32, h: i32, color_fn: F, fault: BootFault)
where
    D: DrawTarget,
    F: Fn(u16) -> D::Color,
{
    use palette::*;
    let mut cv = Canvas::new(target, &color_fn);
    let (title, what, fix) = fault.copy();
    title_frame(&mut cv, w, h, title, "");
    sd_card_glyph(&mut cv, Point::new(w / 2, TITLE_BAR_H + 56));
    let y = h * 42 / 100;
    cv.text(what, Point::new(w / 2, y), Font::Body, TextAlign::Center, INK);
    wrapped(&mut cv, fix, w / 2, y + Font::Body.line_height() as i32 + 6, w - 40, Font::Label, SUBTEXT);
}

/// The SD-card pictogram: a vertical rounded rectangle ≈28×36 px in a 2 px INK outline, the
/// top-right corner cut at 45° (the SD notch, re-stroked 2 px), and four short vertical contact
/// stripes hanging inside the top edge. Centred at `c`.
fn sd_card_glyph(cv: &mut impl Surface, c: Point) {
    use palette::*;
    const W: i32 = 28;
    const H: i32 = 36;
    const NOTCH: i32 = 10;
    let (x0, y0) = (c.x - W / 2, c.y - H / 2);
    // Body: a filled INK round-rect with the interior punched back out, leaving a 2 px outline.
    cv.round(rect(x0, y0, W, H), 4, INK);
    cv.round(rect(x0 + 2, y0 + 2, W - 4, H - 4), 3, PARCHMENT);
    // The notch: erase the top-right corner past the 45° cut, then re-stroke the cut edge 2 px.
    cv.triangle(
        Point::new(x0 + W - NOTCH, y0 - 1),
        Point::new(x0 + W + 1, y0 - 1),
        Point::new(x0 + W + 1, y0 + NOTCH),
        PARCHMENT,
    );
    for off in 0..2 {
        cv.line(Point::new(x0 + W - NOTCH - 1 + off, y0), Point::new(x0 + W - 1, y0 + NOTCH - off), INK);
    }
    // The contact stripes, clear of the notch.
    for i in 0..4 {
        cv.vline(x0 + 4 + i * 4, y0 + 2, 6, 2, INK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_shows_transfer_results_and_only_restarts_after_success() {
        use crate::screen::{MapTransfer, MapTransferError};
        use crate::Gesture;

        let mut panel = crate::harness::support::Buf::new(240, 320);
        let mut text = |recovery: &BootRecovery| {
            obc_render::text_tap::record(|| {
                recovery.draw(&mut panel, 240, 320, |color| {
                    let (r, g, b) = obc_reader::rgb565_to_rgb888(color);
                    embedded_graphics::pixelcolor::Rgb888::new(r, g, b)
                });
            })
            .into_iter()
            .map(|draw| draw.text)
            .collect::<Vec<_>>()
            .join(" ")
        };
        let mut recovery = BootRecovery::new(BootFault::BadMap);
        assert!(text(&recovery).contains("MAP UNREADABLE"));
        assert!(!recovery.restart_requested(Gesture::Press));

        let receiving = Some(MapTransfer::Receiving { received_kib: 50, total_kib: 100 });
        assert!(recovery.update(receiving));
        let progress = text(&recovery);
        assert!(progress.contains("Receiving map") && progress.contains("50%"));
        assert!(!progress.contains("MAP UNREADABLE"));
        assert!(!recovery.restart_requested(Gesture::Press));
        assert!(!recovery.update(receiving), "unchanged progress needs no redraw");

        assert!(recovery.update(None));
        assert!(text(&recovery).contains("MAP UNREADABLE"), "cancellation restores the fault");
        for error in
            [MapTransferError::Storage, MapTransferError::Damaged, MapTransferError::NotAMap, MapTransferError::Refused]
        {
            recovery.update(Some(MapTransfer::Failed(error)));
            assert!(text(&recovery).contains("Transfer failed"));
            assert!(!recovery.restart_requested(Gesture::Press));
        }

        recovery.update(receiving);
        recovery.update(Some(MapTransfer::Installed));
        let success = text(&recovery);
        assert!(success.contains("Map installed") && success.contains("Press to restart"));
        assert!(!success.contains("MAP UNREADABLE"));
        assert!(recovery.restart_requested(Gesture::Press));
        assert!(!recovery.restart_requested(Gesture::Back));
        recovery.update(receiving);
        assert!(!recovery.restart_requested(Gesture::Press), "a retry disables restart");
    }

    #[test]
    fn safe_mode_restarts_on_a_press_takes_previous_on_a_hold_and_waits_for_a_map() {
        use crate::screen::MapTransfer;
        use crate::Gesture;

        let mut safe = SafeMode::new(SafeCause::Crashed, 4, "v1.4.0", Some("v1.3.2"), Computer::NoCable);
        assert_eq!(safe.handle(Gesture::Press), Some(SafeAction::Restart));
        assert_eq!(safe.handle(Gesture::Step(1)), None);
        assert_eq!(safe.handle(Gesture::Press), None, "Previous needs a hold");
        assert_eq!(safe.handle(Gesture::Hold), Some(SafeAction::Previous));

        let receiving = Computer::Map(MapTransfer::Receiving { received_kib: 1, total_kib: 2 });
        for (computer, busy) in [(receiving, false), (Computer::Connected, true)] {
            assert!(safe.update(computer, busy, 0.5));
            assert_eq!(safe.hold, 0.0, "no dial fills during a transfer");
            for gesture in [Gesture::Press, Gesture::Hold, Gesture::Step(1)] {
                assert_eq!(safe.handle(gesture), None, "a transfer greys the ways out");
            }
            safe.update(Computer::Connected, false, 0.0);
        }

        let mut alone = SafeMode::new(SafeCause::Reverted, 4, "v1.3.2", None, Computer::NoCable);
        assert_eq!(alone.handle(Gesture::Step(1)), None);
        assert_eq!(alone.handle(Gesture::Hold), Some(SafeAction::Restart), "no Previous to step to");
    }

    #[test]
    fn safe_mode_scrolls_the_focused_hint_and_idles_when_every_line_fits() {
        use crate::screen::vocab::marquee::HEAD_REST_MS;

        let mut panel = crate::harness::support::Buf::new(240, 320);
        let mut lines = |safe: &mut SafeMode, now_ms: u32| {
            obc_render::text_tap::record(|| {
                safe.draw(
                    &mut panel,
                    240,
                    320,
                    |color| {
                        let (r, g, b) = obc_reader::rgb565_to_rgb888(color);
                        embedded_graphics::pixelcolor::Rgb888::new(r, g, b)
                    },
                    now_ms,
                );
            })
            .into_iter()
            .map(|draw| draw.text)
            .collect::<Vec<_>>()
        };
        let mut fits = SafeMode::new(SafeCause::Crashed, 4, "v1.4.0", Some("v1.3.2"), Computer::NoCable);
        lines(&mut fits, 0);
        assert_eq!(fits.tick(HEAD_REST_MS), ScreenTick::idle(), "nothing overflows, so nothing wakes");

        let mut long =
            SafeMode::new(SafeCause::RevertFailed, 4, "v0.0.5-lab-b5", Some("v0.0.4-lab-b4"), Computer::NoCable);
        let head = lines(&mut long, 0);
        assert!(head.iter().any(|l| l == "P4 \u{b7} v0.0.5-la.."), "the cause keeps its code first: {head:?}");
        assert!(head.iter().any(|l| l == "Start v0.0.5-lab"), "the focused hint rests on its head: {head:?}");
        assert!(long.tick(HEAD_REST_MS).changed);
        let step = lines(&mut long, HEAD_REST_MS);
        assert!(step.iter().any(|l| l == "tart v0.0.5-lab-"), "then steps one character: {step:?}");
        long.handle(crate::Gesture::Step(1));
        let moved = lines(&mut long, HEAD_REST_MS);
        assert!(moved.iter().any(|l| l == "Firmware v0.0.4-"), "the focus takes the scroll: {moved:?}");
        assert!(moved.iter().any(|l| l == "Start v0.0.5-l.."), "and the other hint is cut: {moved:?}");
        long.update(Computer::Connected, true, 0.0);
        lines(&mut long, HEAD_REST_MS);
        assert_eq!(long.tick(2 * HEAD_REST_MS), ScreenTick::idle(), "a transfer greys the hints and stills them");
    }

    /// The four shipped languages. Every catalogued fault line must fit in each, although the card
    /// renders English before the app exists.
    const LANGS: [Language; 4] = [Language::En, Language::De, Language::Fr, Language::Es];

    #[test]
    fn copy_is_present_and_distinct() {
        let all = [
            BootFault::NoCard,
            BootFault::CardUnsupported,
            BootFault::StorageFault,
            BootFault::NoMap,
            BootFault::BadMap,
        ];
        let keys = [
            (Msg::FaultNocardWhat, Msg::FaultNocardFix),
            (Msg::FaultCardtypeWhat, Msg::FaultCardtypeFix),
            (Msg::FaultStoragefaultWhat, Msg::FaultStoragefaultFix),
            (Msg::FaultNomapWhat, Msg::FaultNomapFix),
            (Msg::FaultBadmapWhat, Msg::FaultBadmapFix),
        ];
        for (f, (what_key, fix_key)) in all.into_iter().zip(keys) {
            let (title, what, fix) = f.copy();
            assert!(!title.is_empty() && !what.is_empty() && !fix.is_empty(), "{f:?} has empty copy");
            // Titles fit the wood bar (short, all-caps house style).
            assert!(title.len() <= 16, "{f:?} title too long for the bar: {title:?}");
            for lang in LANGS {
                let (what, fix) = (t(what_key, lang), t(fix_key, lang));
                // The what line draws unwrapped at Font::Body on the 240 px panel, where 16 cells
                // is the safe budget: 18 chars touched the border on glass.
                assert!(what.chars().count() <= 16, "{f:?}/{lang:?} what-line too wide: {what:?}");
                // The fix line word-wraps at Font::Label within `w - 40`, so no single word may
                // overflow a line.
                for word in fix.split(' ') {
                    assert!(word.chars().count() <= 16, "{f:?}/{lang:?} fix word too wide: {word:?}");
                }
                assert!(fix.chars().count() <= 56, "{f:?}/{lang:?} fix too long for the card: {fix:?}");
            }
            // The English column is what the pre-app card renders.
            assert_eq!((what, fix), (t(what_key, Language::En), t(fix_key, Language::En)));
        }
        // Distinct titles, so every fatal site is told apart on glass: a reader that never started
        // and a 2 GB card must not both read as "NO SD CARD".
        let titles: heapless::Vec<&str, 8> = all.into_iter().map(|f| f.copy().0).collect();
        for (i, a) in titles.iter().enumerate() {
            for b in titles.iter().skip(i + 1) {
                assert_ne!(a, b, "two boot faults share a title: {a:?}");
            }
        }
    }
}
