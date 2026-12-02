//! The universal quick drawer: the top sheet the Up+Select chord opens from anywhere.
//!
//! The device-wide controls are unlabelled, because the symbols are established enough that four
//! captions would only add noise; the sheet names the selected one in a single line under the row
//! instead. Two of them open a nested page that slides in horizontally while the sheet adapts its
//! height: the brightness editor and the guarded power confirmation.
//!
//! The screen owns no device state. Brightness is a persisted [`Settings`](crate::Settings) row,
//! edited in place through [`Ctx`](super::Ctx) so the App's one `==` diff arms the save. The only
//! value that lives here is the brightness the editor has staged but not committed, which is what
//! makes a Back that cancels and reverts free.

use core::fmt::Write as _;

use embedded_graphics::prelude::Point;
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Surface,
};

use crate::input::Gesture;
use crate::Msg;

use super::vocab::chrome::stroke2;
use super::vocab::rows::{self, Guard};
use super::vocab::sheet::{self, Edge, SheetMotion, SheetTiming};
use super::{palette, Ctx, Render, Screen, ScreenTick, SettingsPage, Transition};

/// How long the sheet takes to slide down from the top edge on open (ms). A default to iterate on
/// glass, not a measurement.
pub(crate) const OPEN_MS: u32 = 440;
/// How long a nested page takes to slide in, and the sheet to grow into its height (ms).
const SLIDE_MS: u32 = 180;
/// How long one step of the open costs the panel, and therefore the cadence the sheet asks to be
/// woken at (ms). A step the panel can finish, so the host does not miss every other one.
const STEP_MS: u32 = 36;
/// The motion the shared sheet engine runs this sheet on.
pub(crate) const MOTION: SheetTiming = SheetTiming { open_ms: OPEN_MS, slide_ms: SLIDE_MS, step_ms: STEP_MS };

/// Sheet height per page, in device pixels. Adaptive: the sheet uses only what its page needs.
const ROOT_H: i32 = 104;
const BRIGHTNESS_H: i32 = 111;
const POWER_H: i32 = 84;
const POWERING_OFF_H: i32 = 84;

/// One device-wide control on the sheet's root row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Control {
    Brightness,
    Ble,
    Settings,
    Power,
}

/// The controls this device actually has, in row order. On a platform whose panel has no light the
/// brightness row is dropped, because a slider that moves over zero photons is a lie. The row comes
/// back the moment the hardware does, and nothing else about the sheet changes. While setup runs
/// the Settings row is dropped, because setup ends only on its own pages.
fn controls(backlight: bool, in_setup: bool) -> &'static [Control] {
    const ALL: [Control; 4] = [Control::Brightness, Control::Ble, Control::Settings, Control::Power];
    const SETUP: [Control; 3] = [Control::Brightness, Control::Ble, Control::Power];
    let row: &'static [Control] = if in_setup { &SETUP } else { &ALL };
    if backlight {
        row
    } else {
        &row[1..]
    }
}

/// How many discrete backlight steps the brightness editor offers. There is no "off": level 0 is
/// the dimmest lit step, because a rider who cannot see the screen cannot find the control that
/// turns it back on.
pub const BRIGHTNESS_LEVELS: u8 = obc_ports::BACKLIGHT_LEVELS;
/// The brightest level: the factory default, and the ceiling of the settings row.
pub const BRIGHTNESS_MAX: u8 = BRIGHTNESS_LEVELS - 1;

/// The percentage a level is captioned at. It is the rider's vocabulary for one of five steps, not
/// a duty cycle: a host's own PWM ladder is not linear, because evenly spaced duty is not evenly
/// spaced perceived brightness.
pub(crate) fn brightness_percent(level: u8) -> u16 {
    (level.min(BRIGHTNESS_MAX) as u16 + 1) * (100 / BRIGHTNESS_LEVELS as u16)
}

/// The sheet's pages. `Root` is the icon row; the others slide in horizontally over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Root,
    Brightness,
    PowerConfirm,
    /// The terminal frame: the rider completed the guarded hold and the host is about to call the
    /// power-off port. Nothing dismisses it.
    PoweringOff,
}

impl Page {
    fn height(self) -> i32 {
        match self {
            Page::Root => ROOT_H,
            Page::Brightness => BRIGHTNESS_H,
            Page::PowerConfirm => POWER_H,
            Page::PoweringOff => POWERING_OFF_H,
        }
    }
}

/// The quick drawer's whole state: which page, which icon, and the level the editor has staged.
pub struct QuickDrawerScreen {
    /// The open, the page slide and the base-draw debt, on this sheet's own [`MOTION`].
    pub(crate) motion: SheetMotion,
    page: Page,
    /// The page a running slide travels out of. Meaningful only while [`SheetMotion`] reports one.
    slide_from: Page,
    selected: u8,
    /// The brightness level the editor is previewing. Meaningful only on [`Page::Brightness`]: off
    /// that page every reader falls back to the committed settings row, which is why Back reverts
    /// the live preview without storing anything to undo.
    staged: u8,
}

impl QuickDrawerScreen {
    /// A drawer that has begun to open, with the first control selected. Its slide starts on the
    /// first frame that ticks it, not on the pass the chord was resolved in.
    pub fn opening() -> Self {
        QuickDrawerScreen {
            motion: SheetMotion::opening(),
            page: Page::Root,
            slide_from: Page::Root,
            selected: 0,
            staged: 0,
        }
    }

    /// The reset result's direct path to the existing guarded power-off control.
    pub(crate) fn power_confirmation() -> Self {
        Self { page: Page::PowerConfirm, slide_from: Page::PowerConfirm, ..Self::opening() }
    }

    /// The brightness the panel should show now: the editor's staged preview while it is open, and
    /// nothing, which means the committed row, everywhere else.
    pub(crate) fn staged_brightness(&self) -> Option<u8> {
        (self.page == Page::Brightness).then_some(self.staged)
    }

    /// Whether the guarded power confirmation is up, which is the page that draws the hold dial.
    pub(crate) fn selection_is_guarded(&self) -> bool {
        self.page == Page::PowerConfirm
    }

    /// Whether the rider completed the guarded hold: the host renders this frame and then calls the
    /// power-off port. The state is the page, so a host may poll it every frame.
    pub(crate) fn powering_off(&self) -> bool {
        self.page == Page::PoweringOff
    }

    /// The exact facts this drawer draws, for the pass's render key: the page, the selected icon,
    /// and the staged value. The committed value is the settings row, which the key names beside
    /// this; the sheet's animation is reported through [`ScreenTick`], not through the key.
    pub(crate) fn key(&self) -> (u8, u8, u8) {
        (self.page as u8, self.selected, self.staged)
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        // A page transition owns the input while it runs: acting on a half-drawn page would let a
        // fast double-press land on a row the rider cannot see yet.
        if self.motion.sliding(cx.now_ms, MOTION) {
            return Transition::None;
        }
        match self.page {
            Page::Root => self.handle_root(g, cx),
            Page::Brightness => self.handle_brightness(g, cx),
            Page::PowerConfirm => self.handle_power(g, cx.now_ms),
            // The device is going away; nothing here has a meaning any more.
            Page::PoweringOff => Transition::None,
        }
    }

    fn handle_root(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        let row = controls(cx.backlight, cx.settings.in_setup());
        match g {
            Gesture::Step(n) => {
                self.selected = super::vocab::list::step_selection(self.selected as usize, n, row.len()) as u8;
                Transition::None
            }
            Gesture::Press => match row.get(self.selected as usize) {
                Some(Control::Brightness) => {
                    self.staged = cx.settings.brightness.min(BRIGHTNESS_MAX);
                    self.slide_to(Page::Brightness, cx.now_ms);
                    Transition::None
                }
                Some(Control::Ble) => {
                    cx.settings.ble_enabled = !cx.settings.ble_enabled;
                    Transition::None
                }
                // Central settings start from the root, and the descent the squeeze came from
                // goes: the sheet reaches this row from inside settings too, so a row that kept
                // that descent would lay one way down on another. Back therefore leaves settings
                // for the view the rider rides on, not for a drawer they have finished with.
                Some(Control::Settings) => Transition::OverRoot(Screen::Settings(SettingsPage::hub())),
                Some(Control::Power) => {
                    self.slide_to(Page::PowerConfirm, cx.now_ms);
                    Transition::None
                }
                // Unreachable: the selection is stepped within `row`. A drawer opened with a light
                // and redrawn without one lands here rather than on a wrong row.
                None => Transition::None,
            },
            Gesture::Back => Transition::Pop,
            // Back-hold is the global escape, resolved above screen dispatch, so it never arrives.
            Gesture::Hold | Gesture::BackHold => Transition::None,
        }
    }

    fn handle_brightness(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            // A value axis, not a ring: the ends clamp, so a rider holding Up cannot wrap from the
            // brightest step round to the dimmest.
            Gesture::Step(n) => {
                self.staged = (self.staged as i32 + n).clamp(0, BRIGHTNESS_MAX as i32) as u8;
                Transition::None
            }
            Gesture::Press => {
                cx.settings.brightness = self.staged;
                self.slide_to(Page::Root, cx.now_ms);
                Transition::None
            }
            // Cancel: the staged value is abandoned, so the live preview reverts to the committed
            // row on the next frame.
            Gesture::Back => {
                self.slide_to(Page::Root, cx.now_ms);
                Transition::None
            }
            Gesture::Hold | Gesture::BackHold => Transition::None,
        }
    }

    fn handle_power(&mut self, g: Gesture, now_ms: u32) -> Transition {
        match g {
            // Only a completed hold shuts the device down.
            Gesture::Hold => {
                self.slide_to(Page::PoweringOff, now_ms);
                Transition::None
            }
            // A tap never shuts down: it cancels, exactly like Back.
            Gesture::Press | Gesture::Back => {
                self.slide_to(Page::Root, now_ms);
                Transition::None
            }
            Gesture::Step(_) | Gesture::BackHold => Transition::None,
        }
    }

    /// The sheet's animation: the open slide, then any page slide, at the panel's step cadence.
    pub fn tick_timers(&mut self, now_ms: u32) -> ScreenTick {
        let sheet_h = self.sheet_height(now_ms);
        self.motion.tick(now_ms, MOTION, sheet_h)
    }

    /// Begin a horizontal transition to `to`, which becomes the live page at once (so `handle`
    /// and the render key already speak about the destination) while the slide draws both.
    fn slide_to(&mut self, to: Page, now_ms: u32) {
        self.slide_from = self.page;
        self.page = to;
        self.motion.slide_to(now_ms);
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        let sheet_h = self.sheet_height(rx.now_ms);
        let visible = self.motion.visible_height(rx.now_ms, MOTION, sheet_h);
        if visible == 0 {
            return;
        }
        // The sheet hangs from the top edge: it slides down by drawing its full height with its
        // top off-screen.
        let top = visible - sheet_h;
        sheet::frame(cv, rx.w, top, sheet_h, Edge::Top);
        match self.motion.page_offsets(rx.now_ms, MOTION, rx.w, self.page == Page::Root) {
            Some((out, incoming)) => {
                self.draw_page(cv, rx, self.slide_from, top, out);
                self.draw_page(cv, rx, self.page, top, incoming);
            }
            None => self.draw_page(cv, rx, self.page, top, 0),
        }
    }

    /// The sheet height this frame: the page's own, or the interpolation between two pages' while a
    /// slide runs, which is how the sheet grows and shrinks with its content.
    fn sheet_height(&self, now_ms: u32) -> i32 {
        self.motion.height(now_ms, MOTION, self.slide_from.height(), self.page.height())
    }

    fn draw_page(&self, cv: &mut impl Surface, rx: &Render, page: Page, top: i32, x: i32) {
        match page {
            Page::Root => self.draw_root(cv, rx, top, x),
            Page::Brightness => self.draw_brightness(cv, rx, top, x),
            Page::PowerConfirm => draw_power_confirm(cv, rx, top, x),
            Page::PoweringOff => draw_powering_off(cv, rx, top, x),
        }
    }

    /// The unlabelled keys, plus one line naming the selected one. The Bluetooth key carries a
    /// lamp: filled while Bluetooth is on, a ring while it is off.
    fn draw_root(&self, cv: &mut impl Surface, rx: &Render, top: i32, x: i32) {
        const KEY: i32 = 42;
        const STEP: i32 = 54;
        let row = controls(rx.backlight, rx.settings.in_setup());
        let first = x + (rx.w - STEP * (row.len() as i32 - 1) - KEY) / 2;
        for (i, control) in row.iter().enumerate() {
            let key = rect(first + i as i32 * STEP, top + 17, KEY, KEY);
            let selected = i as u8 == self.selected;
            rows::raised(cv, key, selected, Guard::Press, 0.0);
            let (ink, face) =
                if selected { (palette::ON_ACCENT, palette::AMBER) } else { (palette::SUBTEXT, palette::PARCHMENT) };
            let c = Point::new(key.top_left.x + KEY / 2, key.top_left.y + KEY / 2);
            match control {
                Control::Brightness => draw_bulb(cv, c, ink, face),
                Control::Ble => {
                    draw_ble_rune(cv, c, ink);
                    let lamp = rect(key.top_left.x + KEY - 10, key.top_left.y + 6, 5, 5);
                    let lamp_ink = if selected { palette::ON_ACCENT } else { palette::INK };
                    cv.round(lamp, 2, if rx.settings.ble_enabled { lamp_ink } else { palette::PARCHMENT });
                    cv.round_outline(lamp, 2, lamp_ink);
                }
                Control::Settings => draw_gear(cv, c, ink, face),
                Control::Power => draw_power(cv, c, ink),
            }
        }

        let caption = match row.get(self.selected as usize) {
            Some(Control::Brightness) => rx.t(Msg::QuickBrightness),
            Some(Control::Ble) => {
                rx.t(if rx.settings.ble_enabled { Msg::QuickBluetoothOn } else { Msg::QuickBluetoothOff })
            }
            Some(Control::Settings) => rx.t(Msg::QuickSettings),
            Some(Control::Power) => rx.t(Msg::QuickPower),
            None => "",
        };
        let font = [Font::Body, Font::Label]
            .into_iter()
            .find(|f| text_width(caption, *f) as i32 <= rx.w - 24)
            .unwrap_or(Font::Caption);
        cv.text(caption, Point::new(x + rx.w / 2, top + 65), font, TextAlign::Center, palette::INK);
    }

    /// The nested value editor: the name and the staged percentage, and a five-notch slider whose
    /// tick marks the level already committed.
    fn draw_brightness(&self, cv: &mut impl Surface, rx: &Render, top: i32, x: i32) {
        let mut percent: heapless::String<8> = heapless::String::new();
        let _ = write!(percent, "{}%", brightness_percent(self.staged));
        cv.text(rx.t(Msg::QuickBrightness), Point::new(x + 22, top + 17), Font::Label, TextAlign::Left, palette::INK);
        cv.text(&percent, Point::new(x + rx.w - 24, top + 14), Font::Body, TextAlign::Right, palette::INK);
        draw_bulb(cv, Point::new(x + 36, top + 69), palette::WOOD, palette::PARCHMENT);

        let (x0, x1, y) = (x + 61, x + rx.w - 35, top + 66);
        cv.round(rect(x0, y - 2, x1 - x0, 5), 2, palette::PARCHMENT_SHADE);
        for level in 0..BRIGHTNESS_LEVELS {
            let px = sheet::notch_x(x0, x1, level, BRIGHTNESS_LEVELS);
            cv.vline(px, y - 6, 13, 1, palette::SUBTEXT);
            if level == rx.settings.brightness.min(BRIGHTNESS_MAX) {
                for dy in 0..2 {
                    sheet::committed_tick(cv, px, y + 19 + dy, palette::WOOD);
                }
            }
        }
        let knob = Point::new(sheet::notch_x(x0, x1, self.staged, BRIGHTNESS_LEVELS), y);
        cv.disc(knob, 8, palette::ON_ACCENT);
        cv.disc(knob, 7, palette::AMBER);
        cv.disc(knob, 2, palette::ON_ACCENT);
    }
}

/// The guarded confirmation: one raised key with the power symbol, its name and the hold dial.
/// Holding Select fills it amber, because powering off loses nothing.
fn draw_power_confirm(cv: &mut impl Surface, rx: &Render, top: i32, x: i32) {
    let key = rect(x + rows::ROW_X, top + 20, rx.w - 2 * rows::ROW_X, 44);
    let ink = rows::raised(cv, key, true, Guard::Hold, rx.hold_progress);
    let cy = key.center().y;
    // The symbol mirrors the dial, so the label centres on the key.
    draw_power(cv, Point::new(key.top_left.x + rows::DIAL_DX, cy), ink);
    rows::hold_dial(cv, Point::new(key.top_left.x + key.size.width as i32 - rows::DIAL_DX, cy), rx.hold_progress, ink);
    let label = rx.t(Msg::QuickPower);
    let room = key.size.width as i32 - 2 * rows::DIAL_W - 16;
    let font =
        [Font::Body, Font::Label].into_iter().find(|f| text_width(label, *f) as i32 <= room).unwrap_or(Font::Caption);
    cv.text_vcentered(label, x + rx.w / 2, (key.top_left.y, key.size.height as i32), font, TextAlign::Center, ink);
}

/// The last frame the panel holds while the host calls the power-off port: the symbol and the
/// words on one line.
fn draw_powering_off(cv: &mut impl Surface, rx: &Render, top: i32, x: i32) {
    const ICON_W: i32 = 21;
    const GAP: i32 = 12;
    let text = rx.t(Msg::QuickPoweringOff);
    let font = [Font::Body, Font::Label]
        .into_iter()
        .find(|f| text_width(text, *f) as i32 + ICON_W + GAP <= rx.w - 24)
        .unwrap_or(Font::Caption);
    let left = x + (rx.w - (text_width(text, font) as i32 + ICON_W + GAP)) / 2;
    draw_power(cv, Point::new(left + ICON_W / 2, top + 44), palette::WARNING);
    cv.text_vcentered(text, left + ICON_W + GAP, (top + 31, 26), font, TextAlign::Left, palette::INK);
}

/// A compact outline bulb with a filament and a screw base, at the sheet's 22 px icon scale.
fn draw_bulb(cv: &mut impl Surface, c: Point, color: u16, bg: u16) {
    let dome = Point::new(c.x, c.y - 4);
    cv.disc(dome, 9, color);
    cv.disc(dome, 6, bg);
    cv.fill(rect(c.x - 10, c.y + 1, 21, 12), bg);
    stroke2(cv, Point::new(c.x - 8, c.y - 1), Point::new(c.x - 4, c.y + 5), color);
    stroke2(cv, Point::new(c.x + 8, c.y - 1), Point::new(c.x + 4, c.y + 5), color);
    cv.line(Point::new(c.x - 3, c.y - 2), Point::new(c.x, c.y + 2), color);
    cv.line(Point::new(c.x + 3, c.y - 2), Point::new(c.x, c.y + 2), color);
    cv.hline(c.x - 4, c.y + 6, 9, color);
    cv.hline(c.x - 4, c.y + 9, 9, color);
    cv.hline(c.x - 2, c.y + 12, 5, color);
}

/// Bluetooth rune.
fn draw_ble_rune(cv: &mut impl Surface, c: Point, color: u16) {
    let (half, quarter) = (11, 5);
    let stem = c.x - 2;
    let (top, mid, bot) = (Point::new(stem, c.y - half), Point::new(stem, c.y), Point::new(stem, c.y + half));
    let up_tip = Point::new(c.x + 6, c.y - half + quarter);
    let lo_tip = Point::new(c.x + 6, c.y + half - quarter);
    let up_left = Point::new(c.x - 8, c.y - half + quarter);
    let lo_left = Point::new(c.x - 8, c.y + half - quarter);
    stroke2(cv, top, bot, color);
    stroke2(cv, top, up_tip, color);
    stroke2(cv, up_tip, mid, color);
    stroke2(cv, bot, lo_tip, color);
    stroke2(cv, lo_tip, mid, color);
    stroke2(cv, up_tip, lo_left, color);
    stroke2(cv, lo_tip, up_left, color);
}

/// A filled pixel gear: eight square teeth around a punched hub.
fn draw_gear(cv: &mut impl Surface, c: Point, color: u16, bg: u16) {
    const TOOTH: i32 = 5;
    const HALF: i32 = TOOTH / 2;
    for (dx, dy) in [(0, -9), (9, 0), (0, 9), (-9, 0), (-7, -7), (7, -7), (7, 7), (-7, 7)] {
        cv.fill(rect(c.x + dx - HALF, c.y + dy - HALF, TOOTH, TOOTH), color);
    }
    cv.disc(c, 9, color);
    cv.disc(c, 4, bg);
}

/// The universal power symbol: a ring broken at the top, and a heavy stem through the gap. It is
/// plotted without punching a background, so it sits on any face, a hold fill included.
fn draw_power(cv: &mut impl Surface, c: Point, color: u16) {
    let inside = |r: i32, dx: i32, dy: i32| dx * dx + dy * dy <= r * r + r;
    for dy in -10..=10 {
        for dx in -10..=10 {
            if inside(10, dx, dy) && !inside(7, dx, dy) && !(dx.abs() <= 3 && dy <= -5) {
                cv.fill(rect(c.x + dx, c.y + dy, 1, 1), color);
            }
        }
    }
    cv.vline(c.x - 1, c.y - 14, 11, 3, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::Mode;
    use crate::screen::test_ctx;
    use crate::{Activity, AppState, Settings};

    /// While setup runs the row has no Settings control, because setup ends only on its own pages.
    #[test]
    fn setup_drops_the_settings_control() {
        assert!(controls(true, false).contains(&Control::Settings));
        assert_eq!(controls(true, true), [Control::Brightness, Control::Ble, Control::Power]);
        assert_eq!(controls(false, true), [Control::Ble, Control::Power]);
    }

    /// A drawer with its animations already finished, so `handle` acts immediately. The first tick
    /// is the open's origin, so it is taken a whole [`OPEN_MS`] before `now_ms`.
    fn settled(now_ms: u32) -> QuickDrawerScreen {
        let mut d = QuickDrawerScreen::opening();
        d.tick_timers(now_ms.saturating_sub(OPEN_MS));
        d
    }

    struct World {
        state: AppState,
        activity: Activity,
        settings: Settings,
        now_ms: u32,
    }

    impl World {
        fn new() -> Self {
            World {
                state: AppState::new(0, 0, 1.0),
                activity: Activity::new(Mode::Idle),
                settings: Settings::default(),
                now_ms: 1_000,
            }
        }

        /// Apply one gesture, then step the clock past any slide it started.
        fn press(&mut self, d: &mut QuickDrawerScreen, g: Gesture) -> Transition {
            let now_ms = self.now_ms;
            let t =
                d.handle(g, &mut Ctx { now_ms, ..test_ctx(&mut self.state, &mut self.activity, &mut self.settings) });
            self.now_ms += SLIDE_MS;
            t
        }
    }

    /// The percentages the five levels are captioned at, and the absence of a zero.
    #[test]
    fn the_five_levels_span_twenty_to_a_hundred_percent() {
        let percents: heapless::Vec<u16, 8> = (0..BRIGHTNESS_LEVELS).map(brightness_percent).collect();
        assert_eq!(percents.as_slice(), [20, 40, 60, 80, 100]);
        assert!(percents.iter().all(|p| *p > 0), "no level turns the panel off");
    }

    #[test]
    fn bluetooth_toggles_in_place() {
        let mut w = World::new();
        let mut d = settled(w.now_ms);
        w.press(&mut d, Gesture::Step(1));
        assert!(matches!(w.press(&mut d, Gesture::Press), Transition::None));
        assert!(!w.settings.ble_enabled);
        assert!(matches!(w.press(&mut d, Gesture::Press), Transition::None));
        assert!(w.settings.ble_enabled);
    }

    /// Brightness stages, previews and commits, and Back cancels the commit and takes the live
    /// preview away with it.
    #[test]
    fn brightness_stages_a_live_preview_that_select_commits_and_back_reverts() {
        let mut w = World::new();
        w.settings.brightness = 2;
        let mut d = settled(w.now_ms);

        w.press(&mut d, Gesture::Press); // the editor opens on the committed level
        assert_eq!(d.staged_brightness(), Some(2), "the editor opens on what is committed");
        w.press(&mut d, Gesture::Step(1));
        assert_eq!(d.staged_brightness(), Some(3), "Up/Down previews live");
        assert_eq!(w.settings.brightness, 2, "…but commits nothing yet");

        w.press(&mut d, Gesture::Back);
        assert_eq!(d.staged_brightness(), None, "cancelled: the panel falls back to the committed row");
        assert_eq!(w.settings.brightness, 2, "Back cancels the edit");

        w.press(&mut d, Gesture::Press);
        w.press(&mut d, Gesture::Step(2));
        w.press(&mut d, Gesture::Press);
        assert_eq!(w.settings.brightness, 4, "Select commits the staged level");
        assert_eq!(d.staged_brightness(), None, "and the editor is closed");
    }

    /// The value axis clamps at both ends instead of wrapping, and never reaches an "off" step.
    #[test]
    fn the_brightness_axis_clamps_at_both_ends() {
        let mut w = World::new();
        w.settings.brightness = 0;
        let mut d = settled(w.now_ms);
        w.press(&mut d, Gesture::Press);
        w.press(&mut d, Gesture::Step(-3));
        assert_eq!(d.staged_brightness(), Some(0), "the dimmest lit level is the floor");
        w.press(&mut d, Gesture::Step(9));
        assert_eq!(d.staged_brightness(), Some(BRIGHTNESS_MAX), "…and the brightest is the ceiling");
    }

    /// Only `Hold` reaches the terminal page the host powers off from.
    #[test]
    fn power_requires_a_completed_hold_and_a_tap_cancels() {
        let mut w = World::new();
        let mut d = settled(w.now_ms);
        w.press(&mut d, Gesture::Step(3)); // the power control
        w.press(&mut d, Gesture::Press);
        assert!(d.selection_is_guarded(), "the confirmation is up and draws its hold dial");
        assert!(!d.powering_off());

        w.press(&mut d, Gesture::Press);
        assert_eq!(d.page, Page::Root, "a tap never shuts down");

        w.press(&mut d, Gesture::Press); // confirm again
        w.press(&mut d, Gesture::Back);
        assert_eq!(d.page, Page::Root, "and Back cancels too");

        w.press(&mut d, Gesture::Press);
        w.press(&mut d, Gesture::Hold);
        assert!(d.powering_off(), "only a completed hold gets there");
    }

    /// The settings icon asks for central settings on the root, so the descent the sheet opened
    /// over goes with the sheet.
    #[test]
    fn the_settings_icon_asks_for_settings_on_the_root() {
        let mut w = World::new();
        let mut d = settled(w.now_ms);
        w.press(&mut d, Gesture::Step(2)); // the settings control
        let t = w.press(&mut d, Gesture::Press);
        assert!(matches!(t, Transition::OverRoot(Screen::Settings(_))));
    }

    #[test]
    fn a_press_during_a_slide_is_ignored() {
        let mut w = World::new();
        let mut d = settled(w.now_ms);
        let now_ms = w.now_ms;
        d.handle(Gesture::Press, &mut Ctx { now_ms, ..test_ctx(&mut w.state, &mut w.activity, &mut w.settings) });
        // Still sliding into the editor: a step must not move the staged value.
        let staged = d.staged_brightness();
        d.handle(
            Gesture::Step(1),
            &mut Ctx { now_ms: now_ms + SLIDE_MS / 2, ..test_ctx(&mut w.state, &mut w.activity, &mut w.settings) },
        );
        assert_eq!(d.staged_brightness(), staged, "a mid-slide press acts on nothing");
    }
}
