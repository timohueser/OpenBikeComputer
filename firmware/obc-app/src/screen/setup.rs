//! First-use setup. A new device, and one after a factory reset, boots into it instead of Home.
//! The step is persisted in [`Settings::setup`](crate::Settings), so setup resumes at its step
//! after a power loss. Each step is a screen: [`screen`] maps a step to it. Select ends the step
//! through [`finish`], and Back returns to the step before through [`back`]. Both pass by a step
//! that does not show (see [`shows`]). A new step is a [`SetupStep`] variant, its place in
//! `SetupStep::ORDER`, its screen, and its arm in [`screen`].
//!
//! The first step is Hello: a greeting in the four UI languages, because the language is not chosen
//! yet. Every step after it is a titled page with [`title_bar`] at its head. Each counted step has
//! the foot under it. The last step, All set, sums up the setup and ends in its one button, which
//! opens Home. The pairing step is in [`pairing`], the sensors step in [`sensors`], and the
//! drawings of the steps in [`art`].

mod art;
mod pairing;
mod sensors;

use core::fmt::Write;

use embedded_graphics::{prelude::Point, primitives::Rectangle};
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Surface,
};

use crate::effort::Metric;
use crate::i18n::t;
use crate::input::Gesture;
use crate::settings::{Language, Settings, SetupStep, Theme, Units};
use crate::{AppState, Msg};

pub use pairing::{SetupNoAppScreen, SetupPairedScreen, SetupQrScreen};
pub use sensors::{SetupSensorScanScreen, SetupSensorsScreen};

use super::context_drawer::{ContextDrawerScreen, ContextValue};
use super::home::contours;
use super::settings::LanguageScreen;
use super::vocab::chrome::{copy_w, row_check, title_frame, LIST_TOP, TITLE_BAR_H};
use super::vocab::flags::{FLAG_H, FLAG_W};
use super::vocab::foot::{foot, Part, FOOT_H};
use super::vocab::list::on_step;
use super::vocab::rows::{
    action_row, choice_row, nav_row, raised, row_rect, row_tick, Guard, Line2, ROW_GAP, ROW_ONE, ROW_TWO, ROW_X,
};
use super::{palette, Ctx, Render, Screen, Transition};

/// The screen of the current setup step, or `None` once setup is done.
pub(crate) fn screen(s: &Settings) -> Option<Screen> {
    match s.setup {
        SetupStep::Hello => Some(Screen::Hello(HelloScreen)),
        SetupStep::Language => Some(Screen::SetupLanguage(SetupLanguageScreen::new(s.language))),
        SetupStep::Buttons => Some(Screen::SetupButtons(SetupButtonsScreen::default())),
        SetupStep::Units => Some(Screen::SetupUnits(SetupUnitsScreen(s.units))),
        SetupStep::Theme => Some(Screen::SetupTheme(SetupThemeScreen(s.theme))),
        SetupStep::Qr => Some(Screen::SetupQr(SetupQrScreen)),
        SetupStep::Sensors => Some(Screen::SetupSensors(SetupSensorsScreen::new(s))),
        SetupStep::Effort => Some(Screen::SetupEffort(SetupEffortScreen::default())),
        SetupStep::AllSet => Some(Screen::SetupAllSet(SetupAllSetScreen)),
        SetupStep::Done => None,
    }
}

/// Go to the current setup step: its screen over Home, or Home once setup is done.
pub(crate) fn go_to(s: &Settings) -> Transition {
    screen(s).map_or(Transition::Home, Transition::Root)
}

/// Whether `step` shows. The pairing step shows only on a platform that bonds, and only while the
/// bond slot is empty (BLE spec §9.3), so a bonded device passes it by.
fn shows(step: SetupStep, state: &AppState) -> bool {
    step != SetupStep::Qr || (state.bonding && !state.device.ble_paired)
}

/// The first step that shows as `walk` leaves `step`.
fn walk_to_shown(step: SetupStep, state: &AppState, walk: fn(SetupStep) -> SetupStep) -> SetupStep {
    let mut to = walk(step);
    while !shows(to, state) {
        to = walk(to);
    }
    to
}

/// The first step after `step` that shows.
pub(crate) fn after(step: SetupStep, state: &AppState) -> SetupStep {
    walk_to_shown(step, state, SetupStep::next)
}

/// End setup step `step`: persist the next step that shows and go to it.
fn finish(step: SetupStep, cx: &mut Ctx) -> Transition {
    cx.settings.setup = after(step, cx.state);
    go_to(cx.settings)
}

/// Leave setup step `step` for the one before it that shows. The persisted step follows, so a
/// power loss resumes on the step the rider sees.
fn back(step: SetupStep, cx: &mut Ctx) -> Transition {
    cx.settings.setup = walk_to_shown(step, cx.state, SetupStep::prev);
    go_to(cx.settings)
}

/// The greeting, two languages a line. The language is not chosen yet, so it is not a catalog
/// string.
const GREETING: [(&str, &str); 2] = [("Hello", "Hallo"), ("Bonjour", "Hola")];

/// The contour backdrop's seed: Home's massif, drifted so that the signpost stands on its summit.
const BACKDROP_SEED: u32 = 20;

#[derive(Debug)]
pub struct HelloScreen;

impl HelloScreen {
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Press => finish(SetupStep::Hello, cx),
            _ => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        cv.clear(HUD);
        contours(cv, w, h, BACKDROP_SEED);

        signpost(cv, w / 2, 14);
        cv.text("OpenBikeComputer", Point::new(w / 2, 112), Font::Body, TextAlign::Center, PARCHMENT);

        // Each pair is centred as one group round a drawn dot. A ` · ` in text takes three Display
        // cells, and "Bonjour · Hola" then fills the panel edge to edge.
        let gap = 26;
        for (i, (a, b)) in GREETING.into_iter().enumerate() {
            let y = 158 + i as i32 * (Font::Display.line_height() as i32 + 4);
            let (wa, wb) = (text_width(a, Font::Display) as i32, text_width(b, Font::Display) as i32);
            let left = (w - wa - gap - wb) / 2;
            cv.text(a, Point::new(left, y), Font::Display, TextAlign::Left, PARCHMENT);
            cv.disc(Point::new(left + wa + gap / 2, y + Font::Display.cap_mid() as i32), 3, AMBER);
            cv.text(b, Point::new(left + wa + gap, y), Font::Display, TextAlign::Left, PARCHMENT);
        }

        let label = rx.t(Msg::SetupOk);
        let (bw, bh) = (136, 44);
        let by = h - 20 - bh;
        cv.round(rect(w / 2 - bw / 2, by, bw, bh), 8, AMBER);
        cv.text_vcentered(label, w / 2, (by, bh), Font::Body, TextAlign::Center, ON_ACCENT);
    }
}

/// The brand signpost from `tools/brand/signpost.svg`, its 100-unit view box drawn at one pixel
/// a unit with the top-left at `(cx - 50, top)`: an olive post under two amber arrow boards, each
/// tilted 4° about its own centre line.
fn signpost(cv: &mut impl Surface, cx: i32, top: i32) {
    use palette::*;
    let (x0, y0) = (cx - 50, top);
    cv.fill(rect(x0 + 44, y0 + 10, 12, 81), SUBTEXT);
    // `sin` and `cos` of 4°, because `core` has no trigonometry.
    const S: f32 = 0.069_756;
    const C: f32 = 0.997_564;
    let board = |pts: &[(f32, f32)], pivot: (f32, f32), sin: f32| -> [Point; 5] {
        core::array::from_fn(|i| {
            let (dx, dy) = (pts[i].0 - pivot.0, pts[i].1 - pivot.1);
            let (x, y) = (pivot.0 + dx * C - dy * sin, pivot.1 + dx * sin + dy * C);
            Point::new(x0 + (x + 0.5) as i32, y0 + (y + 0.5) as i32)
        })
    };
    // Each board is a five-point arrow: the tip, then the body's corners in order round the outline.
    let left = board(&[(13.0, 29.0), (27.0, 18.0), (78.0, 18.0), (78.0, 40.0), (27.0, 40.0)], (50.0, 29.0), S);
    let right = board(&[(88.0, 63.0), (74.0, 74.0), (22.0, 74.0), (22.0, 52.0), (74.0, 52.0)], (50.0, 63.0), -S);
    for [tip, a, b, c, d] in [left, right] {
        cv.triangle(tip, a, d, AMBER);
        cv.triangle(a, b, c, AMBER);
        cv.triangle(a, c, d, AMBER);
    }
}

/// The language step: the Settings pick list, where Select also ends the step. The page speaks the
/// language under the cursor, so a rider finds their own by reading it. Only Select commits it.
#[derive(Debug)]
pub struct SetupLanguageScreen(LanguageScreen);

impl SetupLanguageScreen {
    pub fn new(current: Language) -> Self {
        SetupLanguageScreen(LanguageScreen::new(current))
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Press => {
                cx.settings.language = self.0.cursor();
                finish(SetupStep::Language, cx)
            }
            Gesture::Back => back(SetupStep::Language, cx),
            _ => self.0.handle(g, cx),
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        let lang = self.0.cursor();
        title_bar(cv, rx.w, rx.h, SetupStep::Language, t(Msg::LanguageTitle, lang));
        self.0.draw_list(cv, rx);
        foot(cv, rx.w, rx.h, lang, &[Part::UpDown, Part::Text(t(Msg::SetupChoose, lang)), Part::Ok]);
    }
}

/// The lesson's buttons, in the order of [`SetupButtonsScreen::pressed`]: the left flank top to
/// bottom, then the right. They are English in every language, so they are not catalog strings.
const BUTTON_NAMES: [&str; 4] = ["UP", "DOWN", "SELECT", "BACK"];

/// The button lesson: a drawing of the device that counts the buttons tried, each lit on its flank
/// once pressed. Until all four are pressed every press only lights its button, Back included, so
/// the lesson cannot be left by a press it asks for. Then the page names the one gesture worth
/// knowing for later and acts as every setup page: Select continues and Back returns to the
/// language step.
#[derive(Debug, Default)]
pub struct SetupButtonsScreen {
    /// Up, Down, Select and Back.
    pressed: [bool; 4],
}

/// The top of the device drawing: under the title, and lower once the lesson names the Back hold
/// over it.
const DEVICE_TOP: [i32; 2] = [TITLE_BAR_H + 56, TITLE_BAR_H + 82];
/// The capital tops of the two lines of the Back hold.
const HOLD_LINES: [i32; 2] = [TITLE_BAR_H + 23, TITLE_BAR_H + 47];

impl SetupButtonsScreen {
    fn learnt(&self) -> bool {
        self.pressed == [true; 4]
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        if self.learnt() {
            return match g {
                Gesture::Press => finish(SetupStep::Buttons, cx),
                Gesture::Back => back(SetupStep::Buttons, cx),
                _ => Transition::None,
            };
        }
        // Back-hold never arrives: the app answers it, and setup refuses it.
        let button = match g {
            Gesture::Step(n) if n < 0 => 0,
            Gesture::Step(_) => 1,
            Gesture::Press | Gesture::Hold => 2,
            Gesture::Back | Gesture::BackHold => 3,
        };
        self.pressed[button] = true;
        Transition::None
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        title_bar(cv, w, h, SetupStep::Buttons, rx.t(Msg::SetupButtonsTitle));
        let learnt = self.learnt();
        if learnt {
            let after = rx.t(Msg::SetupAfterSetup);
            cv.text(after, cap_at(w / 2, HOLD_LINES[0], Font::Caption), Font::Caption, TextAlign::Center, SUBTEXT);
            let hold = rx.t(Msg::SetupHoldBackMenu);
            let font = fit_font(hold, copy_w(w), &[Font::Label, Font::Caption]);
            cv.text(hold, cap_at(w / 2, HOLD_LINES[1], font), font, TextAlign::Center, INK);
        }
        let mut count = heapless::String::<8>::new();
        let _ = write!(count, "{}/4", self.pressed.iter().filter(|&&p| p).count());
        let at = (w / 2 - 41, DEVICE_TOP[learnt as usize]);
        art::lesson_device(cv, at, BUTTON_NAMES, self.pressed, &count, rx.t(Msg::SetupTried));
        if learnt {
            foot(cv, w, h, rx.settings.language, &[Part::Text(rx.t(Msg::SetupContinue)), Part::Ok]);
        } else {
            foot(cv, w, h, rx.settings.language, &[Part::Text(rx.t(Msg::SetupPressEach))]);
        }
    }
}

/// The units step: Metric and Imperial as two cards, each with the symbols it reads in and the
/// sample ride in its own units, so the rider compares 86.4 km with 53.7 mi before choosing.
#[derive(Debug)]
pub struct SetupUnitsScreen(pub(crate) Units);

impl SetupUnitsScreen {
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Step(n) => {
                self.0 = self.0.stepped(n);
                Transition::None
            }
            Gesture::Press => {
                cx.settings.units = self.0;
                finish(SetupStep::Units, cx)
            }
            Gesture::Back => back(SetupStep::Units, cx),
            Gesture::Hold | Gesture::BackHold => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        title_bar(cv, w, h, SetupStep::Units, rx.t(Msg::SetupUnits));
        let lang = rx.settings.language;
        // The symbols start in one column, past the longer name.
        let names = Units::ALL.map(|u| u.name(lang));
        let symbols_dx = 10 + names.iter().map(|n| text_width(n, Font::Label) as i32).max().unwrap_or(0) + 10;
        for ((units, name), card) in Units::ALL.into_iter().zip(names).zip(two_cards(w, h)) {
            let selected = units == self.0;
            let ink = raised(cv, card, selected, Guard::Press, 0.0);
            let sub = if selected { SUBTEXT_ON_ACCENT } else { SUBTEXT };
            let (x, y, cw) = (card.top_left.x, card.top_left.y, card.size.width as i32);
            cv.text(name, cap_at(x + 10, y + 8, Font::Label), Font::Label, TextAlign::Left, ink);
            let symbols = if units.is_imperial() { "mi \u{b7} ft" } else { "km \u{b7} m" };
            cv.text(symbols, cap_at(x + symbols_dx, y + 10, Font::Caption), Font::Caption, TextAlign::Left, sub);
            if units == rx.settings.units {
                row_tick(cv, rect(x, y + 2, cw, 27), selected);
            }
            cv.hline(x + 11, y + 33, cw - 22, if selected { WOOD } else { RULE });
            for (i, (value, caption)) in sample_ride(units).into_iter().enumerate() {
                let cx = x + cw / 4 + i as i32 * cw / 2;
                cv.text(&value, cap_at(cx, y + 43, Font::Display), Font::Display, TextAlign::Center, ink);
                cv.text(caption, cap_at(cx, y + 73, Font::Label), Font::Label, TextAlign::Center, sub);
            }
        }
        foot(cv, w, h, rx.settings.language, &[Part::UpDown, Part::Text(rx.t(Msg::SetupChoose)), Part::Ok]);
    }
}

/// The theme step: Light or Dark. The whole page draws in the theme under the cursor (see
/// [`App::theme`](crate::App::theme)), and only Select commits it.
#[derive(Debug)]
pub struct SetupThemeScreen(pub(crate) Theme);

impl SetupThemeScreen {
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Step(n) => {
                self.0 = self.0.stepped(n);
                Transition::None
            }
            Gesture::Press => {
                cx.settings.theme = self.0;
                finish(SetupStep::Theme, cx)
            }
            Gesture::Back => back(SetupStep::Theme, cx),
            Gesture::Hold | Gesture::BackHold => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        let (w, h) = (rx.w, rx.h);
        title_bar(cv, w, h, SetupStep::Theme, rx.t(Msg::SetupTheme));
        for (i, theme) in Theme::ALL.into_iter().enumerate() {
            let area = row_rect(LIST_TOP + i as i32 * (ROW_ONE + ROW_GAP), w, ROW_ONE);
            let name = theme.name(rx.settings.language);
            let committed = theme == rx.settings.theme;
            choice_row(cv, area, name, theme == self.0, committed, |cv, x, y| swatch(cv, x, y, theme));
        }
        for (i, (value, caption)) in sample_ride(rx.settings.units).into_iter().enumerate() {
            example_tile(cv, example_area(w, h, i, 62), (&value, ""), caption, None);
        }
        foot(cv, w, h, rx.settings.language, &[Part::UpDown, Part::Text(rx.t(Msg::SetupChoose)), Part::Ok]);
    }
}

/// A theme's page in the flag slot: its paper, its ink round the edge, and two lines of text. The
/// colours are ones the theme mapping keeps, so each swatch shows its own theme on either page.
fn swatch(cv: &mut impl Surface, x: i32, y: i32, theme: Theme) {
    use palette::*;
    let (paper, ink) = match theme {
        Theme::Light => (ART_WHITE, ON_ACCENT),
        Theme::Dark => (ON_ACCENT, ART_WHITE),
    };
    cv.fill(rect(x, y, FLAG_W, FLAG_H), ink);
    cv.fill(rect(x + 1, y + 1, FLAG_W - 2, FLAG_H - 2), paper);
    cv.fill(rect(x + 4, y + 3, FLAG_W - 8, 2), ink);
    cv.fill(rect(x + 4, y + 7, FLAG_W - 12, 2), ink);
}

/// The effort step: the two limits the effort zones are cut from, and a row that continues. A
/// value row opens the drawer editor as a sheet over the page, as on the Ride settings page, and
/// the editor's Select commits and saves the value. The last row reads Skip while neither limit
/// is set, and opens the All set page. Under Ride examples, a sample heart rate and power take the
/// colour and the number of their zone once their own limit is set.
#[derive(Debug, Default)]
pub struct SetupEffortScreen {
    selected: usize,
}

/// The value rows, then the continue row at `LIMITS.len()`.
const LIMITS: [(Msg, ContextValue); 2] = [(Msg::RideMaxHr, ContextValue::MaxHr), (Msg::RideFtp, ContextValue::Ftp)];

/// The sample efforts the examples show, with their units.
const SAMPLE_EFFORT: [(Metric, u32, &str); 2] = [(Metric::Hr, 152, "bpm"), (Metric::Power, 210, "W")];

impl SetupEffortScreen {
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Step(n) => on_step(&mut self.selected, n, LIMITS.len() + 1),
            Gesture::Press => match LIMITS.get(self.selected) {
                Some(&(label, value)) => Transition::Push(Screen::ContextDrawer(ContextDrawerScreen::editor(
                    value,
                    label,
                    &cx.context_facts(),
                ))),
                None => finish(SetupStep::Effort, cx),
            },
            Gesture::Back => back(SetupStep::Effort, cx),
            Gesture::Hold | Gesture::BackHold => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        title_bar(cv, w, h, SetupStep::Effort, rx.t(Msg::SetupEffort));
        let facts = rx.context_facts();
        let mut y = LIST_TOP;
        for (i, (label, value)) in LIMITS.into_iter().enumerate() {
            let mut buf = heapless::String::<24>::new();
            let text = value.choice_label(value.committed(&facts), rx, &mut buf);
            nav_row(cv, row_rect(y, w, ROW_TWO), rx.t(label), Some(Line2::text(text)), i == self.selected, true, true);
            y += ROW_TWO + ROW_GAP;
        }
        continue_row(cv, rx, y, any_limit_set(rx.settings), self.selected == LIMITS.len());

        let heading = y + ROW_ONE + 3;
        let examples = rx.t(Msg::SetupRideExamples);
        cv.text(examples, cap_at(ROW_X + 2, heading, Font::Caption), Font::Caption, TextAlign::Left, SUBTEXT);
        let tile_h = body_bottom(h) - (heading + 17);
        let limits = rx.settings.effort_limits();
        for (i, (metric, value, unit)) in SAMPLE_EFFORT.into_iter().enumerate() {
            let caption = rx.t(if metric == Metric::Hr { Msg::TileHr } else { Msg::TilePwr });
            let mut text = heapless::String::<8>::new();
            let _ = write!(text, "{value}");
            let zone = metric.limit(limits).map(|limit| metric.zone_of(value, limit));
            example_tile(cv, example_area(w, h, i, tile_h), (&text, unit), caption, zone);
        }
        foot(cv, w, h, rx.settings.language, &[Part::UpDown, Part::Text(rx.t(Msg::SetupChoose)), Part::Ok]);
    }
}

/// The last step: what setup saved, then what it skipped under Add later in Settings, so the rider
/// sees both. The parked bike stands beside Open Home, the page's one button: Select ends setup
/// and opens Home, and Back returns to the effort step.
#[derive(Debug)]
pub struct SetupAllSetScreen;

/// The rule over the bike and the button.
const ALL_SET_RULE: i32 = 242;

impl SetupAllSetScreen {
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Press => finish(SetupStep::AllSet, cx),
            Gesture::Back => back(SetupStep::AllSet, cx),
            _ => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        title_frame(cv, w, h, rx.t(Msg::SetupAllSet), "");
        let lines = summary(rx.settings, rx.state.device.ble_paired);
        let saved = lines.iter().filter(|l| l.done).count() as i32;
        let later = lines.len() as i32 - saved;
        // A section is its heading, then its lines. One section spreads its lines; two sit closer.
        let two = saved > 0 && later > 0;
        let pitch = if two { 28 } else { 35 };
        let section = |n: i32| if n == 0 { 0 } else { 25 + (n - 1) * pitch };
        let block = section(saved) + section(later) + if two { pitch + 8 } else { 0 };
        let mut y = (TITLE_BAR_H + ALL_SET_RULE) / 2 - 7 - (block + Font::Label.cap_height() as i32) / 2;
        for (heading, done) in [(Msg::SetupSaved, true), (Msg::SetupAddLater, false)] {
            if !lines.iter().any(|l| l.done == done) {
                continue;
            }
            let heading = rx.t(heading);
            cv.text(heading, cap_at(ROW_X + 2, y, Font::Caption), Font::Caption, TextAlign::Left, SUBTEXT);
            y += 25;
            for line in lines.iter().filter(|l| l.done == done) {
                let mid = Point::new(ROW_X + 13, y + Font::Label.cap_height() as i32 / 2);
                if done {
                    row_check(cv, mid, INK);
                } else {
                    cv.fill(rect(mid.x - 6, mid.y - 1, 12, 2), SUBTEXT);
                }
                let font = fit_font(&line.text, w - ROW_X - 40, &[Font::Label, Font::Caption]);
                cv.text(&line.text, cap_at(40, y, font), font, TextAlign::Left, INK);
                y += pitch;
            }
            y += 8;
        }
        cv.hline(ROW_X, ALL_SET_RULE, w - 2 * ROW_X, RULE);
        art::parked_bike(cv, ROW_X + 2, h - 24, rx.settings.bike_type);
        let button = rect(w - ROW_X - 127, h - 60, 127, 43);
        action_row(cv, button, rx.t(Msg::SetupOpenHome), None, true, true, Guard::Press, 0.0);
    }
}

/// One part of setup on the All set page: whether the rider set it up, and its line.
struct SummaryLine {
    done: bool,
    text: heapless::String<24>,
}

/// The All set page's parts: the phone, the saved sensors and the effort limits. A part that is
/// set reads what it holds, and a skipped one is named for Settings.
fn summary(s: &Settings, paired: bool) -> [SummaryLine; 3] {
    let line = |msg| heapless::String::try_from(t(msg, s.language)).unwrap_or_default();
    let sensors = sensors::saved(s);
    let mut counted = heapless::String::new();
    let _ =
        write!(counted, "{sensors} {}", t(if sensors == 1 { Msg::SetupSensor } else { Msg::SetupSensors }, s.language));
    let zones = any_limit_set(s);
    [
        SummaryLine { done: paired, text: line(if paired { Msg::SetupPhonePaired } else { Msg::ConnectionsPhone }) },
        SummaryLine { done: sensors > 0, text: if sensors > 0 { counted } else { line(Msg::ConnectionsSensors) } },
        SummaryLine { done: zones, text: line(if zones { Msg::SetupZonesSet } else { Msg::SetupEffortZones }) },
    ]
}

fn any_limit_set(s: &Settings) -> bool {
    s.max_hr != 0 || s.ftp_w != 0
}

/// A step's last row at `y`: Skip, or Continue once the step holds a `chosen` value. It acts, so it
/// is a button.
fn continue_row(cv: &mut impl Surface, rx: &Render, y: i32, chosen: bool, selected: bool) {
    let label = rx.t(if chosen { Msg::SetupContinue } else { Msg::SetupSkip });
    action_row(cv, row_rect(y, rx.w, ROW_ONE), label, None, selected, true, Guard::Press, 0.0);
}

/// The bottom of a titled page's body, 12 px over the foot.
fn body_bottom(h: i32) -> i32 {
    h - 8 - FOOT_H - 12
}

/// The two tall choice cards of a step that compares two choices, between the title bar and the
/// body's bottom.
fn two_cards(w: i32, h: i32) -> [Rectangle; 2] {
    const GAP: i32 = 8;
    let top = LIST_TOP + 2;
    let card_h = (body_bottom(h) - top - GAP) / 2;
    [row_rect(top, w, card_h), row_rect(top + card_h + GAP, w, card_h)]
}

/// The top-left of `font` text anchored at `x` whose capitals start at `y`.
fn cap_at(x: i32, y: i32, font: Font) -> Point {
    Point::new(x, y - font.cap_top() as i32)
}

/// The first of `fonts` that fits `text` in `room` pixels, or the last.
fn fit_font(text: &str, room: i32, fonts: &[Font]) -> Font {
    let last = fonts.last().copied().unwrap_or(Font::Caption);
    fonts.iter().copied().find(|&f| text_width(text, f) as i32 <= room).unwrap_or(last)
}

/// The sample ride the steps show, in `units`: a speed and a distance, each with its caption.
fn sample_ride(units: Units) -> [(heapless::String<8>, &'static str); 2] {
    const SAMPLE: (f32, f32) = (24.5, 86.4);
    let (mut speed, mut dist) = (heapless::String::new(), heapless::String::new());
    let _ = write!(speed, "{:.1}", units.speed(SAMPLE.0));
    let _ = write!(dist, "{:.1}", units.dist(SAMPLE.1));
    [(speed, units.speed_label()), (dist, units.dist_label())]
}

/// The left (`i` 0) or right example tile, `tile_h` tall, on the body's bottom.
fn example_area(w: i32, h: i32, i: usize, tile_h: i32) -> Rectangle {
    let gap = 6;
    let tile_w = (w - 2 * ROW_X - gap) / 2;
    rect(ROW_X + i as i32 * (tile_w + gap), body_bottom(h) - tile_h, tile_w, tile_h)
}

/// An example of a ride figure: the value with its small unit, centred over its caption. A value in
/// an effort `zone` takes the zone's colour and number. The zone colours stay in either theme, so
/// their ink does too.
fn example_tile(cv: &mut impl Surface, area: Rectangle, (value, unit): (&str, &str), caption: &str, zone: Option<u8>) {
    use palette::*;
    let (bg, ink) = match zone {
        Some(z) => (ZONE[z as usize], ON_ACCENT),
        None => (PARCHMENT_SHADE, INK),
    };
    cv.round(area, 5, bg);
    // The value's capitals, a gap, then the caption's capitals, centred in the tile.
    let (value_cap, caption_cap) = (Font::Display.cap_height() as i32, Font::Caption.cap_height() as i32);
    let top = area.top_left.y + (area.size.height as i32 - (value_cap + 8 + caption_cap)) / 2;
    let cx = area.center().x;
    let unit_w = if unit.is_empty() { 0 } else { text_width(unit, Font::Caption) as i32 + 2 };
    let left = cx - (text_width(value, Font::Display) as i32 + unit_w) / 2;
    let end = cv.text(value, cap_at(left, top, Font::Display), Font::Display, TextAlign::Left, ink);
    // The unit sits on the value's baseline.
    let unit_cap = top + value_cap - Font::Caption.cap_height() as i32;
    cv.text(unit, cap_at(end.x + 2, unit_cap, Font::Caption), Font::Caption, TextAlign::Left, ink);
    let mut line = heapless::String::<16>::new();
    let _ = line.push_str(caption);
    if let Some(z) = zone {
        let _ = write!(line, " Z{}", z + 1);
    }
    cv.text(&line, cap_at(cx, top + value_cap + 8, Font::Caption), Font::Caption, TextAlign::Center, ink);
}

/// A scan list's title: its sensor kind, short and in capitals as every setup title is, so it fits
/// beside the step count.
pub(crate) fn scan_title(slot: usize) -> Msg {
    match slot {
        0 => Msg::SetupHeartRate,
        1 => Msg::SetupPower,
        _ => Msg::SetupCadence,
    }
}

/// The rider's place among the counted steps, as `(n, of)`. The count leaves out the first step,
/// Hello, which has no title bar, and the last, All set, which is not a choice.
fn place(step: SetupStep) -> (usize, usize) {
    let counted = &SetupStep::ORDER[1..SetupStep::ORDER.len() - 1];
    (counted.iter().position(|&s| s == step).map_or(0, |i| i + 1), counted.len())
}

/// The head of a titled setup page: the framed title bar, with the rider's [`place`] in its right
/// slot.
fn title_bar(cv: &mut impl Surface, w: i32, h: i32, step: SetupStep, title: &str) {
    let (n, of) = place(step);
    let mut right = heapless::String::<8>::new();
    let _ = write!(right, "{n}/{of}");
    title_frame(cv, w, h, title, &right);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::Activity;
    use crate::screen::test_ctx;
    use crate::{AppState, Mode};

    /// Every press only fills its board until all four are filled, Back and Select included. Then
    /// Back returns to the language step, and the persisted step follows.
    #[test]
    fn the_lesson_takes_every_button_before_back_or_select_act() {
        let (mut st, mut act) = (AppState::new(0, 0, 1.0), Activity::new(Mode::Idle));
        let mut s = Settings { setup: SetupStep::Buttons, ..Settings::default() };
        let mut cx = test_ctx(&mut st, &mut act, &mut s);
        let mut lesson = SetupButtonsScreen::default();
        for g in [Gesture::Back, Gesture::Press, Gesture::Back, Gesture::Step(-2)] {
            assert!(matches!(lesson.handle(g, &mut cx), Transition::None), "{g:?} only fills its board");
        }
        assert_eq!(lesson.pressed, [true, false, true, true]);
        assert!(matches!(lesson.handle(Gesture::Step(1), &mut cx), Transition::None), "the last press fills");
        assert!(matches!(lesson.handle(Gesture::Back, &mut cx), Transition::Root(Screen::SetupLanguage(_))));
        assert_eq!(cx.settings.setup, SetupStep::Language);
    }

    /// The summary reads the bond, the saved sensors and either effort limit, and names each
    /// skipped part for Settings.
    #[test]
    fn the_all_set_summary_reads_what_setup_holds() {
        use crate::settings::SavedSensor;
        let read = |parts: [SummaryLine; 3]| parts.map(|p| (p.done, p.text));
        let mut s = Settings::default();
        let none = [(false, "Phone"), (false, "Sensors"), (false, "Effort zones")];
        assert_eq!(read(summary(&s, false)).each_ref().map(|(d, t)| (*d, t.as_str())), none);

        s.saved_sensors[2] = SavedSensor::saved(0, [1, 2, 3, 4, 5, 6]);
        s.ftp_w = 250;
        let set = [(true, "Phone paired"), (true, "1 sensor"), (true, "Zones set")];
        assert_eq!(read(summary(&s, true)).each_ref().map(|(d, t)| (*d, t.as_str())), set);
        s.saved_sensors[0] = SavedSensor::saved(1, [6, 5, 4, 3, 2, 1]);
        assert_eq!(summary(&s, true)[1].text, "2 sensors");
    }

    /// The count starts at the first titled step and ends at the last counted step, before All set.
    #[test]
    fn the_title_bar_counts_the_titled_steps() {
        let places = [
            SetupStep::Language,
            SetupStep::Buttons,
            SetupStep::Units,
            SetupStep::Theme,
            SetupStep::Qr,
            SetupStep::Sensors,
            SetupStep::Effort,
        ];
        assert_eq!(places.map(place), [(1, 7), (2, 7), (3, 7), (4, 7), (5, 7), (6, 7), (7, 7)]);
        assert_eq!(place(SetupStep::AllSet), (0, 7));
    }
}
