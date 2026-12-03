//! Pair, view and forget the heart rate, power and cadence sensors. [`SensorsScreen`] lists the
//! three kinds, and [`SensorScanScreen`] is the scan page for one kind, which setup shares.
//!
//! A save or a forget is a plain [`Settings`](crate::Settings) edit. The host reconcile carries the
//! change to the radio and persists it, so there is one durable path. A scan runs while a scan list
//! is on the stack ([`App::sensor_scan_active`](crate::App::sensor_scan_active)).

use core::fmt::Write;

use embedded_graphics::primitives::Rectangle;
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Surface,
};

use crate::input::Gesture;
use crate::screen::palette;
use crate::screen::vocab::art;
use crate::screen::vocab::chrome::{cap_at, copy_w, fit_font, title_frame, wrapped, LIST_TOP, TITLE_BAR_H};
use crate::screen::vocab::fmt::write_ble_address;
use crate::screen::vocab::foot::{foot, Part};
use crate::screen::vocab::list::{scrollbar, window_start};
use crate::screen::vocab::marquee::fit;
use crate::screen::vocab::rows::{self, row_rect, Guard, ROW_GAP, ROW_ONE, ROW_X};
use crate::screen::{Ctx, Render, Screen, Transition};
use crate::sensors::{SensorPhase, SensorStatus};
use crate::settings::{Language, SavedSensor, SENSOR_SLOTS};
use crate::Msg;

/// The label key for a slot. The slot index is the sensor kind.
pub(crate) fn kind_msg(slot: usize) -> Msg {
    match slot {
        0 => Msg::SensorsHeartRate,
        1 => Msg::SensorsPower,
        _ => Msg::SensorsCadence,
    }
}

/// How the rider wakes a slot's sensor so a scan finds it: a strap wakes on the skin, a power or
/// cadence sensor on a crank turn.
pub(crate) fn wake_msg(slot: usize) -> Msg {
    match slot {
        0 => Msg::SensorsWakeStrap,
        _ => Msg::SensorsWakeCranks,
    }
}

#[derive(Debug, Default)]
pub struct SensorsScreen {
    selected: usize,
}

impl SensorsScreen {
    pub fn new() -> Self {
        SensorsScreen { selected: 0 }
    }

    /// True while a hold would forget the focused sensor, that is, the selected row has one.
    pub(crate) fn selection_is_guarded(&self, settings: &crate::Settings) -> bool {
        settings.saved_sensors.get(self.selected).is_some_and(|s| s.present)
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Step(n) => {
                self.selected = crate::screen::vocab::list::step_selection(self.selected, n, SENSOR_SLOTS);
                Transition::None
            }
            Gesture::Press => Transition::Push(Screen::SensorScan(SensorScanScreen::new(self.selected as u8))),
            // The guarded hold is the confirmation. There is no popup.
            Gesture::Hold if self.selection_is_guarded(cx.settings) => {
                cx.settings.saved_sensors[self.selected] = SavedSensor::EMPTY;
                Transition::None
            }
            Gesture::Back => Transition::Pop,
            _ => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        title_frame(cv, w, h, rx.t(Msg::SensorsTitle), "");

        let guarded = self.selection_is_guarded(rx.settings);
        for slot in 0..SENSOR_SLOTS {
            let row = row_rect(LIST_TOP + slot as i32 * (SENSOR_ROW + SENSOR_GAP), w, SENSOR_ROW);
            let present = rx.settings.saved_sensors[slot].present;
            let status = rx.sensor_status.get(slot).copied().unwrap_or_default();
            let selected = slot == self.selected;
            let ink = rows::raised(cv, row, selected, Guard::Press, 0.0);
            // The hold forgets the focused sensor, so the focused row is what fills.
            if selected && guarded {
                rows::hold_fill(cv, row, rx.hold_progress, Guard::HoldLoses);
                rows::focus_edge(cv, row);
            }
            let (x, y) = (row.top_left.x + 10, row.top_left.y);
            let right = row.top_left.x + row.size.width as i32 - 7;
            // Select opens the scan for the focused kind, so the focused row says so at its right
            // edge: the Scan tag, or a door's arrow when the label leaves no room for the tag. The
            // label keeps its font as the cursor moves.
            let (name, scan) = (rx.t(kind_msg(slot)), rx.t(Msg::SensorsScan));
            let beside = right - text_width(scan, Font::Caption) as i32 - 4 - x;
            let fonts = [Font::Body, Font::Label, Font::Caption];
            let (font, tag) = match fonts.into_iter().find(|&f| text_width(name, f) as i32 <= beside) {
                Some(font) => (font, true),
                None => (fit_font(name, right - ARROW_W - x, &fonts), false),
            };
            let base = y + 7 + Font::Body.cap_height() as i32;
            let label = fit(name, right - if tag { 0 } else { ARROW_W } - x, font);
            cv.text(&label, cap_at(x, base - font.cap_height() as i32, font), font, TextAlign::Left, ink);
            if selected && tag {
                cv.text(scan, cap_at(right, y + 11, Font::Caption), Font::Caption, TextAlign::Right, ink);
            } else if selected {
                // The arrow centres on the label's line, clear of the status under it.
                rows::chevron(
                    cv,
                    rect(row.top_left.x, y, row.size.width as i32, 2 * (base - y) - Font::Body.cap_height() as i32),
                    ink,
                );
            }
            let sub = if selected { SUBTEXT_ON_ACCENT } else { SUBTEXT };
            let word = rx.t(status_word(present, status));
            let line_y = y + 39;
            cv.text(word, cap_at(x, line_y, Font::Label), Font::Label, TextAlign::Left, sub);
            if let Some(pct) = charge(present, status) {
                // The charge takes the cells of a space, the glyph and its gap, then the percent.
                let cell = Font::Label.char_width() as i32;
                let gx = x + text_width(word, Font::Label) as i32 + cell;
                battery(cv, gx, line_y + 2, pct, sub);
                let mut text = heapless::String::<8>::new();
                let _ = write!(text, "{pct}%");
                cv.text(&text, cap_at(gx + 2 * cell, line_y, Font::Label), Font::Label, TextAlign::Left, sub);
            }
        }

        if guarded {
            foot(
                cv,
                w,
                h,
                rx.settings.language,
                &[Part::Text(rx.t(Msg::SensorsHold)), Part::Ok, Part::Text(rx.t(Msg::SensorsToForget))],
            );
        }
    }
}

/// The room a door's arrow takes at the right of a sensor row's label.
const ARROW_W: i32 = 21;

/// A sensor row's height and the gap under it: three rows of one size fill the page over the foot.
const SENSOR_ROW: i32 = 64;
const SENSOR_GAP: i32 = 8;

/// A battery, its top-left at `(x, y)`, filled to `pct`: an 18 x 11 body with its cap at the right.
fn battery(cv: &mut impl Surface, x: i32, y: i32, pct: u8, ink: u16) {
    cv.round_outline(rect(x, y, 18, 11), 0, ink);
    cv.fill(rect(x + 18, y + 3, 2, 5), ink);
    let fill = (14 * i32::from(pct.min(100)) + 50) / 100;
    if fill > 0 {
        cv.fill(rect(x + 2, y + 2, fill, 7), ink);
    }
}

/// The word for a slot's state. A saved slot whose status snapshot is not yet current reads
/// `Searching`, so the line does not contradict the foot that offers to forget it.
fn status_word(present: bool, status: SensorStatus) -> Msg {
    match status.phase {
        _ if !present => Msg::SensorsNotSet,
        SensorPhase::Connecting => Msg::SensorsConnecting,
        SensorPhase::Connected => Msg::SensorsConnected,
        // A stale snapshot (`NotSet`) reads the same as `Searching`.
        _ => Msg::SensorsSearching,
    }
}

/// The charge of a saved, connected sensor that reports one.
fn charge(present: bool, status: SensorStatus) -> Option<u8> {
    status.battery.filter(|_| present && status.phase == SensorPhase::Connected)
}

/// Compose one row's status line into `buf`: the state's word, and the charge of a connected
/// sensor that reports one.
pub(crate) fn status_line(buf: &mut heapless::String<24>, present: bool, status: SensorStatus, lang: Language) {
    let _ = buf.push_str(crate::t(status_word(present, status), lang));
    if let Some(pct) = charge(present, status) {
        let _ = write!(buf, " {pct}%");
    }
}

#[derive(Debug)]
pub struct SensorScanScreen {
    /// The kind being paired: 0 heart rate, 1 power, 2 cadence. It filters the scan hits.
    pub(crate) slot: u8,
    selected: usize,
}

impl SensorScanScreen {
    pub fn new(slot: u8) -> Self {
        SensorScanScreen { slot, selected: 0 }
    }

    pub(crate) fn hits<'a>(
        &self,
        all: &'a [crate::sensors::SensorScanHit],
    ) -> impl Iterator<Item = &'a crate::sensors::SensorScanHit> {
        let slot = self.slot;
        all.iter().filter(move |h| h.slot == slot)
    }

    fn count(&self, all: &[crate::sensors::SensorScanHit]) -> usize {
        self.hits(all).count()
    }

    /// The hit under the cursor among `len` hits.
    pub(crate) fn cursor(&self, len: usize) -> usize {
        self.selected.min(len.saturating_sub(1))
    }

    /// True while the scan has found nothing, so nothing can be selected and Back cancels it.
    pub(crate) fn searching(&self, all: &[crate::sensors::SensorScanHit]) -> bool {
        self.count(all) == 0
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        // The list refreshes under the cursor, so a shorter one moves it onto its last row, where
        // the draw puts it.
        let len = self.count(cx.sensor_scan_hits);
        self.selected = self.selected.min(len.saturating_sub(1));
        match g {
            Gesture::Step(n) => {
                if len > 0 {
                    self.selected = crate::screen::vocab::list::step_selection(self.selected, n, len);
                }
                Transition::None
            }
            // The settings write is the save. The host reconcile connects the sensor.
            Gesture::Press => {
                let picked = self.hits(cx.sensor_scan_hits).nth(self.selected).map(|h| (h.addr_kind, h.addr));
                if let Some((addr_kind, addr)) = picked {
                    cx.settings.saved_sensors[self.slot as usize] = SavedSensor::saved(addr_kind, addr);
                    Transition::Pop
                } else {
                    Transition::None
                }
            }
            Gesture::Back => Transition::Pop,
            _ => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        title_frame(cv, rx.w, rx.h, rx.t(kind_msg(self.slot as usize)), "");
        self.draw_body(cv, rx, rx.h - 6);
    }

    /// The page under the title, which setup shares. While the scan has found nothing, it says how
    /// to wake the sensor over a large drawing of it, and the foot says that Back cancels. Then a
    /// small drawing heads the hits, each with its signal before its name, down to `bottom`. More
    /// hits than fit scroll the window with the cursor.
    pub(crate) fn draw_body(&self, cv: &mut impl Surface, rx: &Render, bottom: i32) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        let slot = self.slot as usize;
        let searching = rx.t(Msg::SensorsScanning);
        let len = self.count(rx.sensor_scan_hits);
        if len == 0 {
            let wake = rx.t(wake_msg(slot));
            wrapped(cv, wake, w / 2, cap_at(0, TITLE_BAR_H + 29, Font::Body).y, copy_w(w), Font::Body, INK);
            let k = 3.0;
            let (aw, ah) = (art::SENSOR_UNITS.0 * k, art::SENSOR_UNITS.1 * k);
            art::sensor(cv, slot, w / 2 - aw as i32 / 2, TITLE_BAR_H + 107 - ah as i32 / 2, k, PARCHMENT);
            cv.text(searching, cap_at(w / 2, TITLE_BAR_H + 166, Font::Label), Font::Label, TextAlign::Center, SUBTEXT);
            foot(cv, w, h, rx.settings.language, &[Part::Text(rx.t(Msg::ExitCancel)), Part::Back]);
            return;
        }

        let k = 1.6;
        let art_x = ROW_X + 11;
        art::sensor(cv, slot, art_x, TITLE_BAR_H + 16, k, PARCHMENT);
        let text_x = art_x + (art::SENSOR_UNITS.0 * k) as i32 + 8;
        cv.text(searching, cap_at(text_x, TITLE_BAR_H + 27, Font::Caption), Font::Caption, TextAlign::Left, SUBTEXT);
        cv.hline(ROW_X, HITS_TOP - 14, w - 2 * ROW_X, RULE);

        let selected = self.cursor(len);
        let visible = ((bottom - HITS_TOP + ROW_GAP) / (ROW_ONE + ROW_GAP)).max(1) as usize;
        let first = window_start(selected, visible, len);
        for (i, hit) in self.hits(rx.sensor_scan_hits).enumerate().skip(first).take(visible) {
            let row = row_rect(HITS_TOP + (i - first) as i32 * (ROW_ONE + ROW_GAP), w, ROW_ONE);
            let mut addr = heapless::String::<24>::new();
            if hit.name.is_empty() {
                write_ble_address(&mut addr, &hit.addr);
            }
            let name = if hit.name.is_empty() { addr.as_str() } else { hit.name.as_str() };
            hit_row(cv, row, hit.rssi, name, i == selected);
        }
        scrollbar(cv, w - 8, HITS_TOP, bottom - HITS_TOP, len, first, visible);
    }
}

/// The top of the first hit, under the head and its rule.
const HITS_TOP: i32 = TITLE_BAR_H + 78;
/// The signal column's divider, from a hit's left edge.
const DIVIDER_DX: i32 = 80;

/// One hit: its signal in dBm, a divider, then its name.
fn hit_row(cv: &mut impl Surface, row: Rectangle, rssi: i8, name: &str, selected: bool) {
    use palette::*;
    let ink = rows::raised(cv, row, selected, Guard::Press, 0.0);
    let (x, span) = (row.top_left.x, (row.top_left.y, row.size.height as i32));
    let divider = x + DIVIDER_DX;
    let unit_x = divider - 34;
    let mut value = heapless::String::<8>::new();
    let _ = write!(value, "{rssi}");
    let font = fit_font(&value, unit_x - x - 6, &[Font::Label, Font::Caption]);
    cv.text_vcentered(&value, unit_x - 2, span, font, TextAlign::Right, ink);
    let sub = if selected { SUBTEXT_ON_ACCENT } else { SUBTEXT };
    cv.text_vcentered("dBm", unit_x, span, Font::Caption, TextAlign::Left, sub);
    cv.fill(rect(divider, span.0 + 7, 1, span.1 - 14), if selected { WOOD } else { RULE });
    let name_x = divider + 6;
    let room = x + row.size.width as i32 - 4 - name_x;
    let font = if text_width(name, Font::Label) as i32 <= room { Font::Label } else { Font::Caption };
    cv.text_vcentered(&fit(name, room, font), name_x, span, font, TextAlign::Left, ink);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::Activity;
    use crate::screen::test_ctx;
    use crate::sensors::SensorScanHit;
    use crate::settings::Settings;
    use crate::{AppState, Mode};

    fn hit(slot: u8, name: &str, rssi: i8) -> SensorScanHit {
        let mut n = heapless::String::new();
        let _ = n.push_str(name);
        SensorScanHit { slot, addr_kind: 1, addr: [1, 2, 3, 4, 5, 6], name: n, rssi }
    }

    fn run(
        scr: &mut SensorsScreen,
        st: &mut AppState,
        s: &mut Settings,
        hits: &[SensorScanHit],
        g: Gesture,
    ) -> Transition {
        let mut act = Activity::new(Mode::Idle);
        let mut cx = Ctx { sensor_scan_hits: hits, ..test_ctx(st, &mut act, s) };
        scr.handle(g, &mut cx)
    }

    fn run_scan(
        scr: &mut SensorScanScreen,
        st: &mut AppState,
        s: &mut Settings,
        hits: &[SensorScanHit],
        g: Gesture,
    ) -> Transition {
        let mut act = Activity::new(Mode::Idle);
        let mut cx = Ctx { sensor_scan_hits: hits, ..test_ctx(st, &mut act, s) };
        scr.handle(g, &mut cx)
    }

    #[test]
    fn press_opens_scan_for_the_selected_kind() {
        let mut st = AppState::new(0, 0, 1.0);
        let mut s = Settings::default();
        let mut scr = SensorsScreen::new();
        run(&mut scr, &mut st, &mut s, &[], Gesture::Step(1));
        match run(&mut scr, &mut st, &mut s, &[], Gesture::Press) {
            Transition::Push(Screen::SensorScan(scan)) => {
                assert_eq!(scan.slot, 1, "the Power slot travels with the scan")
            }
            _ => panic!("press should push the scan list"),
        }
    }

    #[test]
    fn forget_hold_is_guarded_and_clears_the_slot() {
        let mut st = AppState::new(0, 0, 1.0);
        let mut s = Settings::default();
        let mut scr = SensorsScreen::new();

        assert!(!scr.selection_is_guarded(&s));
        run(&mut scr, &mut st, &mut s, &[], Gesture::Hold);
        assert!(!s.saved_sensors[0].present, "nothing to forget on an empty row");

        s.saved_sensors[0] = SavedSensor::saved(1, [9, 9, 9, 9, 9, 9]);
        assert!(scr.selection_is_guarded(&s), "a saved row arms the footer");
        run(&mut scr, &mut st, &mut s, &[], Gesture::Hold);
        assert_eq!(s.saved_sensors[0], SavedSensor::EMPTY, "the hold forgets the sensor");
    }

    #[test]
    fn picking_a_hit_saves_and_pops() {
        let mut st = AppState::new(0, 0, 1.0);
        let mut s = Settings::default();
        let mut scr = SensorScanScreen::new(0);
        let hits = [hit(1, "PWR", -50), hit(0, "HRM", -60), hit(0, "Watch", -72)];

        // The press selects the first heart rate hit. The power hit is filtered out.
        let t = run_scan(&mut scr, &mut st, &mut s, &hits, Gesture::Press);
        assert!(matches!(t, Transition::Pop), "a pick pops back to the row list");
        assert!(s.saved_sensors[0].present, "the HR slot now holds a saved sensor");
        assert_eq!(s.saved_sensors[0].addr, [1, 2, 3, 4, 5, 6]);
    }

    /// A list that shrinks under the cursor leaves it on the last row, and Select picks that row.
    #[test]
    fn select_picks_the_last_row_after_the_list_shrinks_under_the_cursor() {
        let mut st = AppState::new(0, 0, 1.0);
        let mut s = Settings::default();
        let mut scr = SensorScanScreen::new(1);
        let hits: Vec<SensorScanHit> =
            (0..6u8).map(|i| SensorScanHit::new(1, 0, [i, 2, 3, 4, 5, 6], "PWR", -40)).collect();
        run_scan(&mut scr, &mut st, &mut s, &hits, Gesture::Step(-1));
        let t = run_scan(&mut scr, &mut st, &mut s, &hits[..3], Gesture::Press);
        assert!(matches!(t, Transition::Pop));
        assert_eq!(s.saved_sensors[1], SavedSensor::saved(0, [2, 2, 3, 4, 5, 6]));
    }

    #[test]
    fn scan_cursor_bounded_to_kind_and_empty_is_safe() {
        let mut st = AppState::new(0, 0, 1.0);
        let mut s = Settings::default();
        let mut scr = SensorScanScreen::new(2);
        let hits = [hit(0, "HRM", -60), hit(1, "PWR", -50)];

        run_scan(&mut scr, &mut st, &mut s, &hits, Gesture::Step(1));
        assert_eq!(scr.selected, 0, "no cadence hits → the cursor can't move");
        let t = run_scan(&mut scr, &mut st, &mut s, &hits, Gesture::Press);
        assert!(matches!(t, Transition::None), "a press with no hit does nothing");
        assert!(!s.saved_sensors[2].present, "and saves nothing");
    }

    #[test]
    fn status_line_reads_the_phase() {
        let en = Language::En;
        let mut b = heapless::String::<24>::new();

        status_line(&mut b, false, SensorStatus::default(), en);
        assert_eq!(b.as_str(), "Not set");

        b.clear();
        status_line(&mut b, true, SensorStatus { phase: SensorPhase::Searching, ..Default::default() }, en);
        assert_eq!(b.as_str(), "Searching");

        b.clear();
        status_line(&mut b, true, SensorStatus { phase: SensorPhase::NotSet, ..Default::default() }, en);
        assert_eq!(b.as_str(), "Searching");

        b.clear();
        status_line(&mut b, true, SensorStatus { phase: SensorPhase::Connecting, ..Default::default() }, en);
        assert_eq!(b.as_str(), "Connecting");

        b.clear();
        status_line(
            &mut b,
            true,
            SensorStatus { phase: SensorPhase::Connected, battery: Some(78), last_value_ms: 0 },
            en,
        );
        assert_eq!(b.as_str(), "Connected 78%");

        b.clear();
        status_line(&mut b, true, SensorStatus { phase: SensorPhase::Connected, battery: None, last_value_ms: 0 }, en);
        assert_eq!(b.as_str(), "Connected", "no battery → no percent tail");
    }

    /// More hits than fit scroll with the cursor, and no row reaches past the list's bottom: the
    /// outline in Settings, the foot in setup.
    #[test]
    fn the_scan_list_scrolls_with_the_cursor_and_stays_above_its_bottom() {
        use crate::harness::support::{build_min_obcm, Buf};
        use crate::screen::SetupSensorScanScreen;
        use crate::App;
        let bytes = build_min_obcm(0xF800);
        let src = obc_reader::SliceSource(&bytes);
        let tables = obc_reader::MapTables::parse(&src).expect("valid fixture");
        let cache = obc_reader::MapCache::new();
        let reader = obc_reader::Reader::new(&src, &tables, &cache);
        let hits: Vec<SensorScanHit> = (0..6).map(|i| hit(1, &format!("Meter {i}"), -40)).collect();
        for (screen, bottom) in [
            (Screen::SensorScan(SensorScanScreen::new(1)), 314),
            (Screen::SetupSensorScan(SetupSensorScanScreen::new(1)), 260),
        ] {
            let mut app = App::new_idle(AppState::new(0, 0, 1.0));
            assert!(app.ui.stack.push(screen).is_ok());
            app.set_sensor_scan_hits(&hits);
            app.apply_gesture(Gesture::Step(-1));
            let (mut scratch, mut buf) = (Box::new(obc_render::RenderScratch::new()), Buf::new(240, 320));
            let drawn = obc_render::text_tap::record(|| {
                app.render_frame(Some(&mut scratch), &mut buf, &reader, None, 240.0, 320.0, |c| {
                    let (r, g, b) = obc_reader::rgb565_to_rgb888(c);
                    embedded_graphics::pixelcolor::Rgb888::new(r, g, b)
                });
            });
            let names: Vec<_> = drawn.iter().filter(|d| d.text.starts_with("Meter")).collect();
            assert!(names.iter().any(|d| d.text == "Meter 5"), "the cursor wrapped to the last hit, and it shows");
            assert!(!names.iter().any(|d| d.text == "Meter 0"), "the window left the first hit");
            assert!(names.iter().all(|d| d.area.top_left.y + d.area.size.height as i32 <= bottom));
        }
    }
}
