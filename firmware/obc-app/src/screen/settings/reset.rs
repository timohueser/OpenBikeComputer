//! The Factory Reset screen. The long-press threshold is about 500 ms, which is too short to feel
//! safe alone, so a reset takes two steps: a press to arm, then a hold to erase. A hold on an
//! un-armed screen does nothing. A paired device waits for bond removal before it clears the
//! settings. Unconfirmed controller clearance asks for a restart before first-use setup. The
//! reset keeps maps and deletes personal card data before it clears settings.

use embedded_graphics::prelude::Point;
use obc_render::{
    text::{text_width, Font, TextAlign},
    Surface,
};

use crate::ble::BondStatus;
use crate::input::Gesture;
use crate::screen::vocab::chrome::{title_frame, wrapped_aligned};
use crate::screen::vocab::rows::{action_row, row_rect, Guard};
use crate::screen::{palette, Ctx, QuickDrawerScreen, Render, Screen, Transition};
use crate::Msg;

#[derive(Debug, Default, PartialEq, Eq)]
enum DataReset {
    #[default]
    Waiting,
    Requested,
    Running,
    Failed,
    Done,
    Committed,
}

/// `armed` is set by the first press, and only an armed screen can erase.
#[derive(Debug, Default)]
pub struct ResetScreen {
    armed: bool,
    removing: bool,
    data: DataReset,
}

impl ResetScreen {
    pub fn new() -> Self {
        Self::default()
    }

    /// True while the hold-to-erase bar is on screen and fills with the live hold progress.
    pub(crate) fn hold_fill_active(&self) -> bool {
        self.armed && !self.removing
    }

    pub(crate) fn removing(&self) -> bool {
        self.removing
    }

    pub(crate) fn request_data_clear(&mut self) {
        if self.removing && self.data == DataReset::Waiting {
            self.data = DataReset::Requested;
        }
    }

    pub(crate) fn data_clear_requested(&self) -> bool {
        self.removing && self.data == DataReset::Requested
    }

    pub(crate) fn data_clear_started(&mut self) {
        self.data = DataReset::Running;
    }

    pub(crate) fn data_clear_finished(&mut self, success: bool) {
        self.data = if success { DataReset::Done } else { DataReset::Failed };
    }

    pub(crate) fn data_cleared(&self) -> bool {
        self.data == DataReset::Done
    }

    pub(crate) fn committed(&mut self) {
        self.data = DataReset::Committed;
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        if self.removing {
            if self.data == DataReset::Failed && g == Gesture::Press {
                self.data = DataReset::Requested;
                return Transition::None;
            }
            if matches!(self.data, DataReset::Requested | DataReset::Running | DataReset::Failed) {
                return Transition::None;
            }
            return match (g, cx.state.bond_status) {
                (Gesture::Press, BondStatus::Failed(_)) => {
                    cx.state.ble_forget_requested = true;
                    Transition::None
                }
                (Gesture::Back, BondStatus::Failed(_)) => Transition::Pop,
                (Gesture::Press, BondStatus::RestartRequired) => {
                    Transition::Push(Screen::QuickDrawer(QuickDrawerScreen::power_confirmation()))
                }
                _ => Transition::None,
            };
        }
        match g {
            Gesture::Press if !self.armed => {
                self.armed = true;
                Transition::None
            }
            Gesture::Hold if self.armed && cx.state.bond_status == BondStatus::RestartRequired => {
                self.removing = true;
                self.data = DataReset::Requested;
                Transition::None
            }
            // Keep the settings until bond removal succeeds. A failed clear must not boot setup
            // with the old phone still paired. The App commits the reset on its removal receipt.
            Gesture::Hold
                if self.armed
                    && cx.state.bonding
                    && (cx.state.device.ble_paired
                        || matches!(cx.state.bond_status, BondStatus::Pending | BondStatus::Failed(_))) =>
            {
                self.removing = true;
                cx.state.ble_forget_requested = true;
                Transition::None
            }
            Gesture::Hold if self.armed => {
                self.removing = true;
                self.data = DataReset::Requested;
                Transition::None
            }
            Gesture::Back => Transition::Pop,
            _ => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        title_frame(cv, w, h, rx.t(Msg::ResetTitle), "");
        let button = row_rect(h - 58, w, 42);

        if self.removing {
            // What the step is about, then where it stands, then its one action.
            let (about, message, note, action) = if self.data == DataReset::Failed {
                (Msg::ResetCard, Msg::ResetIncomplete, Some(Msg::ResetCheckCard), Some(Msg::ResetRetry))
            } else if matches!(self.data, DataReset::Requested | DataReset::Running) {
                (Msg::ResetCard, Msg::ResetErasing, None, None)
            } else {
                match rx.state.bond_status {
                    BondStatus::Failed(_) => (Msg::ResetPhone, Msg::ResetPhoneFailed, None, Some(Msg::ResetRetry)),
                    BondStatus::RestartRequired => {
                        (Msg::ResetFactory, Msg::BluetoothRestart, Some(Msg::ResetPowerCycle), Some(Msg::QuickPower))
                    }
                    _ => (Msg::ResetPhone, Msg::BluetoothRemoving, None, None),
                }
            };
            cv.text(rx.t(about), Point::new(X, 58), Font::Label, TextAlign::Left, SUBTEXT);
            cv.hline(X - 2, 89, w - 2 * X + 4, RULE);
            let message = rx.t(message);
            let font = whole_words(message, w - 2 * X);
            let y = wrapped_aligned(cv, message, X, 104, w - 2 * X, font, TextAlign::Left, INK);
            if let Some(note) = note {
                wrapped_aligned(cv, rx.t(note), X, y + 27, w - 2 * X, Font::Label, TextAlign::Left, INK);
            }
            if let Some(action) = action {
                action_row(cv, button, rx.t(action), None, true, true, Guard::Press, 0.0);
            }
            return;
        }

        // What leaves the device, and what stays.
        cv.text(rx.t(Msg::ResetErase), Point::new(X, 47), Font::Body, TextAlign::Left, WOOD);
        let mut y = 80;
        for line in rx.t(Msg::ResetEraseList).lines() {
            cv.text(line, Point::new(X, y), Font::Label, TextAlign::Left, INK);
            y += 23;
        }
        cv.hline(X - 2, y + 11, w - 2 * X + 4, RULE);
        cv.text(rx.t(Msg::ResetKeep), Point::new(X, y + 22), Font::Body, TextAlign::Left, SUBTEXT);
        cv.text(rx.t(Msg::ResetKeepList), Point::new(X, y + 50), Font::Label, TextAlign::Left, INK);

        if !self.armed {
            action_row(cv, button, rx.t(Msg::ResetPrepare), None, true, true, Guard::Press, 0.0);
            return;
        }
        let p = rx.hold_progress.clamp(0.0, 1.0);
        let label = if p > 0.02 { rx.t(Msg::ResetKeepHolding) } else { rx.t(Msg::ResetHoldToErase) };
        action_row(cv, button, label, None, true, true, Guard::HoldLoses, p);
    }
}

/// The left edge of the page text.
const X: i32 = 18;

/// The largest font in which each word of `text` fits `width`, so that the wrap breaks no word.
fn whole_words(text: &str, width: i32) -> Font {
    [Font::Display, Font::Body]
        .into_iter()
        .find(|&f| text.split(' ').all(|word| text_width(word, f) as i32 <= width))
        .unwrap_or(Font::Label)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::Activity;
    use crate::screen::test_ctx;
    use crate::settings::Settings;
    use crate::{AppState, Mode, Units};

    fn run(scr: &mut ResetScreen, s: &mut Settings, g: Gesture) -> Transition {
        run_in(scr, s, &mut AppState::new(0, 0, 1.0), g)
    }

    fn run_in(scr: &mut ResetScreen, s: &mut Settings, st: &mut AppState, g: Gesture) -> Transition {
        let mut act = Activity::new(Mode::Idle);
        let mut cx = test_ctx(st, &mut act, s);
        scr.handle(g, &mut cx)
    }

    #[test]
    fn arm_then_hold_waits_for_personal_data_clear_on_an_unpaired_device() {
        let mut s = Settings { units: Units::Imperial, power_saver: true, fix_interval_s: 30, ..Settings::default() };
        let before = s;
        let mut st = AppState::new(0, 0, 1.0);
        let mut scr = ResetScreen::new();

        let t = run_in(&mut scr, &mut s, &mut st, Gesture::Hold);
        assert!(matches!(t, Transition::None), "an un-armed hold does nothing");
        assert_eq!((s, st.ble_forget_requested), (before, false), "and changes no settings");

        run_in(&mut scr, &mut s, &mut st, Gesture::Press);
        assert!(scr.armed);
        let t = run_in(&mut scr, &mut s, &mut st, Gesture::Hold);
        assert!(matches!(t, Transition::None));
        assert_eq!(s, before, "settings wait for confirmed deletion");
        assert!(scr.data_clear_requested());
        assert!(!st.ble_forget_requested, "there is no phone to forget");
    }

    /// The step messages are large, and the notes under them Label: no word of either breaks.
    #[test]
    fn no_step_message_breaks_a_word_in_any_language() {
        use crate::i18n::t;
        use crate::settings::Language;
        let width = 240 - 2 * X;
        for lang in Language::ALL {
            for msg in [
                Msg::ResetIncomplete,
                Msg::ResetErasing,
                Msg::ResetPhoneFailed,
                Msg::BluetoothRestart,
                Msg::BluetoothRemoving,
            ] {
                let text = t(msg, lang);
                assert_ne!(whole_words(text, width), Font::Label, "{lang:?}: a word of {text:?} breaks even in Body");
            }
            for msg in [Msg::ResetCheckCard, Msg::ResetPowerCycle] {
                let text = t(msg, lang);
                assert!(
                    text.split(' ').all(|word| text_width(word, Font::Label) as i32 <= width),
                    "{lang:?}: {text:?}"
                );
            }
        }
    }

    #[test]
    fn back_exits_without_erasing() {
        let mut s = Settings { units: Units::Imperial, ..Settings::default() };
        let before = s;
        let mut scr = ResetScreen::new();
        assert!(matches!(run(&mut scr, &mut s, Gesture::Back), Transition::Pop));
        assert_eq!(s, before, "back from the prompt left the settings untouched");

        run(&mut scr, &mut s, Gesture::Press);
        assert!(matches!(run(&mut scr, &mut s, Gesture::Back), Transition::Pop), "…and back still exits");
        assert_eq!(s, before, "still nothing erased");
    }
}
