//! Storage-full dialog: choose an age, then explicitly confirm route deletion.
use core::fmt::Write as _;

use super::vocab::{
    art::{self, Sign, LEAF_NUMBER_CAP, LEAF_W},
    card::{ActionRows, CardEvent},
    chrome::{at_cap, fit_font, line_count, lines_at_caps, title_frame, WrappedLines, TITLE_BAR_H},
    rows::{draw_guarded_rows, raised, sub_ink, Guard, GuardedRowsGeometry, MenuItem, DIAL_DX, ROW_X, TEXT_DX},
};
use super::{palette, Ctx, Render, Transition};
use crate::device_core::StoreIdentity;
use crate::settings::{month_name, DateTime};
use crate::{input::Gesture, Msg};
use embedded_graphics::{prelude::Point, primitives::Rectangle};
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Surface,
};

const WEEKS: [u32; 6] = [1, 2, 4, 8, 12, 26];
const GUARDS: [Guard; 3] = [Guard::Press, Guard::HoldLoses, Guard::Press];

/// The picker's layout, top down: the cutoff caption, the calendar leaf with the date and the time
/// beside it, the Age row, the note on rides, and the two buttons.
const CUTOFF_CAP: i32 = TITLE_BAR_H + 13;
const LEAF: Point = Point::new(16, TITLE_BAR_H + 30);
const MONTH_CAP: i32 = TITLE_BAR_H + 44;
const TIME_CAP: i32 = TITLE_BAR_H + 70;
const AGE_TOP: i32 = TITLE_BAR_H + 97;
const AGE_H: i32 = 42;
const NOTE_CAP: i32 = TITLE_BAR_H + 147;
const BUTTONS_TOP: i32 = TITLE_BAR_H + 169;

/// A result page: a heading, the count beside its words, the message, and one button at the foot.
const HEAD_CAP: i32 = TITLE_BAR_H + 20;
const COUNT_CAP: i32 = TITLE_BAR_H + 64;
const MESSAGE_CAP: i32 = TITLE_BAR_H + 131;
/// Without a date the page has no count, so its heading and message stand lower.
const CLOCK_CAP: i32 = TITLE_BAR_H + 29;
const RESULT_BUTTON_TOP: i32 = TITLE_BAR_H + 224;
const TEXT_X: i32 = 17;

#[derive(Debug)]
pub struct RouteCleanupScreen {
    now_utc: Option<u32>,
    store: StoreIdentity,
    age: usize,
    result: Option<bool>,
    running: bool,
    removed: u16,
    actions: ActionRows,
}

impl RouteCleanupScreen {
    pub fn new(now_utc: Option<u32>, store: StoreIdentity) -> Self {
        Self { now_utc, store, age: 2, result: None, running: false, removed: 0, actions: ActionRows::new(2) }
    }
    pub fn selection_is_guarded(&self) -> bool {
        !self.running && self.result.is_none() && self.actions.selection_is_guarded(&GUARDS)
    }
    pub(crate) fn cancel(&mut self) {
        self.running = false;
        self.result = Some(false);
    }
    pub(crate) fn progress(&mut self, outcome: crate::catalog_state::CatalogOutcome) {
        use crate::catalog_state::CatalogOutcome::*;
        if !self.running {
            return;
        }
        match outcome {
            ObjectRemoved { .. } => self.removed = self.removed.saturating_add(1),
            CleanupFinished { .. } => {
                self.running = false;
                self.result = Some(true);
            }
            Failed { .. } | Cancelled { .. } => {
                self.running = false;
                self.result = Some(false);
            }
            _ => {}
        }
    }
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        if self.running {
            return Transition::None;
        }
        if self.result == Some(true) && self.removed == 0 && matches!(g, Gesture::Press) {
            self.result = None;
            return Transition::None;
        }
        if self.result.is_some() || self.now_utc.is_none() {
            return if matches!(g, Gesture::Press | Gesture::Hold | Gesture::Back) {
                Transition::Pop
            } else {
                Transition::None
            };
        }
        match self.actions.handle(g, &GUARDS) {
            CardEvent::Activate(0) => {
                self.age = (self.age + 1) % WEEKS.len();
                Transition::None
            }
            CardEvent::Activate(1) => {
                let Some(before_utc) = self.cutoff() else { return Transition::None };
                cx.activity.cleanup_routes =
                    Some(crate::catalog_state::CatalogIntent::CleanupRoutes { before_utc, store: self.store });
                self.running = true;
                Transition::None
            }
            CardEvent::Activate(2) | CardEvent::Dismiss => Transition::Pop,
            _ => Transition::None,
        }
    }
    /// The moment the chosen age reaches back to, in Unix seconds, or `None` while the date is
    /// unknown.
    fn cutoff(&self) -> Option<u32> {
        Some(self.now_utc?.saturating_sub(WEEKS[self.age] * 7 * 86400))
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        title_frame(cv, w, h, rx.t(Msg::RouteCleanupTitle), "");
        let room = w - 2 * TEXT_X;
        if self.running {
            lines_at_caps(
                cv,
                rx.t(Msg::RouteCleanupWorking),
                TEXT_X,
                &[HEAD_CAP + 60, HEAD_CAP + 83],
                room,
                Font::Body,
                INK,
            );
            return;
        }
        if let Some(done) = self.result {
            if done {
                at_cap(
                    cv,
                    rx.t(Msg::RouteCleanupKicker),
                    TEXT_X - 1,
                    HEAD_CAP,
                    Font::Caption,
                    TextAlign::Left,
                    SUBTEXT,
                );
            } else {
                heading(cv, rx.t(Msg::RouteCleanupStopped), w, HEAD_CAP);
            }
            // A failed run counts only the removals the store confirmed: the route it stopped on
            // can already be gone.
            let words = match (done, self.removed == 1) {
                (true, true) => Msg::RouteCleanupDeletedOne,
                (true, false) => Msg::RouteCleanupDeleted,
                (false, true) => Msg::RouteCleanupConfirmedOne,
                (false, false) => Msg::RouteCleanupConfirmed,
            };
            count(cv, self.removed, rx.t(words), w);
            let (text, exit) = match done {
                false => (Msg::RouteCleanupFailed, Msg::ExitOk),
                true if self.removed == 0 => (Msg::RouteCleanupNoMatches, Msg::RouteCleanupReview),
                true => (Msg::RouteCleanupDone, Msg::ExitOk),
            };
            message(cv, rx.t(text), w, MESSAGE_CAP);
            return result_button(cv, rx, exit);
        }
        let Some(cutoff) = self.cutoff() else {
            heading(cv, rx.t(Msg::RouteCleanupClockTitle), w, CLOCK_CAP);
            message(cv, rx.t(Msg::RouteCleanupUnknownClock), w, CLOCK_CAP + 48);
            return result_button(cv, rx, Msg::ExitOk);
        };

        let caption = rx.t(Msg::RouteCleanupCutoff);
        at_cap(cv, caption, TEXT_X - 1, CUTOFF_CAP, Font::Caption, TextAlign::Left, SUBTEXT);
        let date = DateTime::from_unix(cutoff);
        art::sign(cv, Sign::DayLeaf, LEAF.x, LEAF.y, &[]);
        let mut s: heapless::String<24> = heapless::String::new();
        let _ = write!(s, "{}", date.day);
        at_cap(cv, &s, LEAF.x + LEAF_W / 2, LEAF.y + LEAF_NUMBER_CAP, Font::Display, TextAlign::Center, INK);
        let x = LEAF.x + LEAF_W + 16;
        s.clear();
        let _ = write!(s, "{} {}", month_name(date, rx.settings.language), date.year);
        at_cap(cv, &s, x, MONTH_CAP, Font::Body, TextAlign::Left, INK);
        s.clear();
        let _ = write!(s, "{:02}:{:02} {}", date.hour, date.minute, rx.t(Msg::DatetimeUtc).trim_end());
        at_cap(cv, &s, x, TIME_CAP, Font::Label, TextAlign::Left, SUBTEXT);

        let selected = self.actions.selected();
        let age = rx.t([
            Msg::RouteCleanupAge1,
            Msg::RouteCleanupAge2,
            Msg::RouteCleanupAge4,
            Msg::RouteCleanupAge8,
            Msg::RouteCleanupAge12,
            Msg::RouteCleanupAge26,
        ][self.age]);
        age_row(cv, rect(ROW_X, AGE_TOP, w - 2 * ROW_X, AGE_H), rx.t(Msg::RouteCleanupAge), age, selected == 0);

        let note = rx.t(Msg::RouteCleanupRidesStay);
        at_cap(cv, note, TEXT_X, NOTE_CAP, Font::Caption, TextAlign::Left, SUBTEXT);
        let items = [
            MenuItem { label: rx.t(Msg::RouteCleanupDelete), guard: GUARDS[1] },
            MenuItem { label: rx.t(Msg::ExitCancel), guard: GUARDS[2] },
        ];
        let geo = GuardedRowsGeometry::card(w, BUTTONS_TOP);
        draw_guarded_rows(cv, &items, selected.wrapping_sub(1), rx.hold_progress, geo);
    }
}

/// The Age row: it holds the value, and Select turns it to the next age.
fn age_row(cv: &mut impl Surface, area: Rectangle, label: &str, value: &str, selected: bool) {
    let ink = raised(cv, area, selected, Guard::Press, 0.0);
    let (x, y, w, h) = (area.top_left.x, area.top_left.y, area.size.width as i32, area.size.height as i32);
    let lx = x + TEXT_DX;
    cv.text_vcentered(label, lx, (y, h), Font::Caption, TextAlign::Left, sub_ink(ink));
    let right = x + w - 2 * DIAL_DX + 4;
    let left = lx + text_width(label, Font::Caption) as i32 + 8;
    let font = fit_font(value, right - left, &[Font::Body, Font::Label, Font::Caption]);
    cv.text_vcentered(value, right, (y, h), font, TextAlign::Right, ink);
    let bg = if selected { palette::AMBER } else { palette::PARCHMENT };
    art::sign(cv, Sign::Turn, x + w - DIAL_DX, y + h / 2, &[bg, if selected { ink } else { sub_ink(ink) }]);
}

/// A result page's heading, in Body where it fits.
fn heading(cv: &mut impl Surface, text: &str, w: i32, cap: i32) {
    let font = fit_font(text, w - 2 * TEXT_X, &[Font::Body, Font::Label]);
    at_cap(cv, text, TEXT_X - 1, cap, font, TextAlign::Left, palette::INK);
}

/// A result page's message, wrapped from `cap` in up to four lines.
fn message(cv: &mut impl Surface, text: &str, w: i32, cap: i32) {
    let pitch = Font::Label.line_height() as i32;
    let caps = [cap, cap + pitch, cap + 2 * pitch, cap + 3 * pitch];
    lines_at_caps(cv, text, TEXT_X, &caps, w - 2 * TEXT_X, Font::Label, palette::INK);
}

/// The count of routes the cleanup removed in the large figures, and beside it `words`.
fn count(cv: &mut impl Surface, removed: u16, words: &str, w: i32) {
    let mut figure: heapless::String<6> = heapless::String::new();
    let _ = write!(figure, "{removed}");
    let font = if figure.len() > 2 { Font::Display } else { Font::Huge };
    at_cap(cv, &figure, TEXT_X - 2, COUNT_CAP, font, TextAlign::Left, palette::INK);
    let x = TEXT_X + text_width(&figure, font) as i32 + 8;
    let room = w - 8 - x;
    let pitch = Font::Label.line_height() as i32 - 5;
    let lines = line_count(words, room, Font::Label).min(2);
    let mid = COUNT_CAP + Font::Huge.cap_height() as i32 / 2;
    let first = mid - ((lines - 1) * pitch + Font::Label.cap_height() as i32) / 2;
    let mut wrap = WrappedLines::new(words, room, Font::Label);
    for cap in [first, first + pitch] {
        let Some(line) = wrap.next() else { break };
        at_cap(cv, line, x, cap, Font::Label, TextAlign::Left, palette::INK);
    }
}

/// The one button at a result page's foot, focused, that leaves the page.
fn result_button(cv: &mut impl Surface, rx: &Render, label: Msg) {
    let items = [MenuItem { label: rx.t(label), guard: Guard::Press }];
    draw_guarded_rows(cv, &items, 0, 0.0, GuardedRowsGeometry::card(rx.w, RESULT_BUTTON_TOP));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        activity::{Activity, Mode},
        AppState, Settings,
    };

    #[test]
    fn age_picker_requires_an_explicit_hold_and_defaults_to_cancel() {
        let mut screen = RouteCleanupScreen::new(Some(10_000_000), StoreIdentity::new(1));
        let mut state = AppState::new(0, 0, 1.0);
        let mut activity = Activity::new(Mode::Idle);
        let mut settings = Settings::default();
        let mut cx = super::super::test_ctx(&mut state, &mut activity, &mut settings);
        assert!(!screen.selection_is_guarded());
        assert!(matches!(screen.handle(Gesture::Press, &mut cx), Transition::Pop));
        screen.handle(Gesture::Step(1), &mut cx); // Cancel -> age picker
        screen.handle(Gesture::Press, &mut cx); // four -> eight weeks
        screen.handle(Gesture::Step(1), &mut cx);
        screen.handle(Gesture::Press, &mut cx);
        assert!(cx.activity.cleanup_routes.is_none());
        screen.handle(Gesture::Hold, &mut cx);
        assert_eq!(
            cx.activity.cleanup_routes,
            Some(crate::catalog_state::CatalogIntent::CleanupRoutes {
                before_utc: 10_000_000 - 8 * 7 * 86400,
                store: StoreIdentity::new(1),
            })
        );
    }

    #[test]
    fn unknown_clock_never_offers_deletion() {
        let mut screen = RouteCleanupScreen::new(None, StoreIdentity::new(1));
        let mut state = AppState::new(0, 0, 1.0);
        let mut activity = Activity::new(Mode::Idle);
        let mut settings = Settings::default();
        let mut cx = super::super::test_ctx(&mut state, &mut activity, &mut settings);
        screen.handle(Gesture::Step(-1), &mut cx);
        screen.handle(Gesture::Hold, &mut cx);
        assert!(cx.activity.cleanup_routes.is_none());
    }
}
