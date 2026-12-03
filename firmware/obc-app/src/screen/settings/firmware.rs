//! The Firmware page: the installed version, the loaded map, the free space on the card, and the
//! one button, which looks for an update on the card.

use core::fmt::Write as _;

use obc_render::{
    text::{text_width, Font, TextAlign},
    Surface,
};

use crate::input::Gesture;
use crate::screen::vocab::art;
use crate::screen::vocab::chrome::{at_cap, first_line_and_rest, fit_font, line_count, title_frame, WrappedLines};
use crate::screen::vocab::rows::{self, Guard, ROW_TWO};
use crate::screen::{palette, Ctx, DfuCheckScreen, Render, Screen, Transition};
use crate::Msg;

/// The left and right edges of the text.
const TEXT_X: i32 = 22;
/// The top of the Install update button.
const BUTTON_TOP: i32 = 253;
/// The least gap between the free-space caption and its figure.
const VALUE_GAP: i32 = 6;

#[derive(Debug, Default)]
pub struct FirmwareScreen;

impl FirmwareScreen {
    /// Select looks for an update on the card, except while a ride records, because the install
    /// restarts the device.
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Press if !cx.recorder.recording() => {
                cx.dfu.admit_intent(crate::dfu::DfuIntent::ScanRequested);
                Transition::Push(Screen::DfuCheck(DfuCheckScreen::new()))
            }
            Gesture::Back => Transition::Pop,
            _ => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        let right = w - TEXT_X;
        title_frame(cv, w, h, rx.t(Msg::FirmwareTitle), "");

        at_cap(cv, rx.t(Msg::FirmwareVersion), TEXT_X, 46, Font::Caption, TextAlign::Left, SUBTEXT);
        let version = if rx.fw_version.is_empty() { "--" } else { rx.fw_version };
        // The largest font that sets the version in two lines, its capitals centred on the block.
        let room = right - TEXT_X;
        let font =
            [Font::Display, Font::Body].into_iter().find(|&f| line_count(version, room, f) <= 2).unwrap_or(Font::Label);
        let pitch = font.cap_height() as i32 + 8;
        let mut cap = 94 - ((line_count(version, room, font) - 1) * pitch + font.cap_height() as i32) / 2;
        let mut lines = WrappedLines::new(version, room, font);
        while let Some(line) = lines.next() {
            at_cap(cv, line, TEXT_X, cap, font, TextAlign::Left, INK);
            cap += pitch;
        }
        cv.hline(TEXT_X, 133, right - TEXT_X, RULE);

        at_cap(cv, rx.t(Msg::FirmwareMap), TEXT_X, 146, Font::Caption, TextAlign::Left, SUBTEXT);
        art::memory_card(cv, right - 4 - art::CARD_ICON.0, 139);
        let mut map = heapless::String::<48>::new();
        if rx.map_name.is_empty() {
            let _ = map.push_str("--");
        } else {
            let _ = write!(map, "{} \u{00b7} v{}", rx.map_name, rx.map_obcm_version);
        }
        let (first, rest) = first_line_and_rest(&map, right - TEXT_X, Font::Body);
        at_cap(cv, &first, TEXT_X, 170, Font::Body, TextAlign::Left, INK);
        let rest = crate::screen::vocab::marquee::fit(rest, right - TEXT_X, Font::Body);
        at_cap(cv, &rest, TEXT_X, 194, Font::Body, TextAlign::Left, INK);

        let caption = rx.t(Msg::FirmwareCardFree);
        at_cap(cv, caption, TEXT_X, 225, Font::Caption, TextAlign::Left, SUBTEXT);
        let mut free = heapless::String::<16>::new();
        match rx.card_free_bytes {
            Some(bytes) => crate::screen::vocab::fmt::write_bytes_short(&mut free, bytes),
            None => {
                let _ = free.push_str("--");
            }
        }
        // A large card's figure takes the Caption font to clear the caption; the two share a base.
        let room = right - TEXT_X - text_width(caption, Font::Caption) as i32 - VALUE_GAP;
        let font = fit_font(&free, room, &[Font::Label, Font::Caption]);
        at_cap(cv, &free, right, 239 - font.cap_height() as i32, font, TextAlign::Right, INK);

        // While a ride records the button cannot act, so it has no face and no cursor.
        let live = !rx.recording;
        let hint = (!live).then(|| rx.t(Msg::FirmwareRecording));
        let area = rows::row_rect(BUTTON_TOP, w, ROW_TWO);
        rows::action_row(cv, area, rx.t(Msg::FirmwareInstallUpdate), hint, live, live, Guard::Press, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::{Activity, DfuAction};
    use crate::screen::test_ctx;
    use crate::{AppState, Mode, Settings};

    #[test]
    fn install_update_posts_a_scan_unless_a_ride_records() {
        let (mut st, mut s) = (AppState::new(0, 0, 1.0), Settings::default());
        let mut act = Activity::new(Mode::Idle);
        let mut rec = crate::RecorderMachine::new();
        let mut dfu = crate::dfu::DfuState::new();
        let mut press = |rec: &mut crate::RecorderMachine, dfu: &mut crate::dfu::DfuState| {
            let mut cx = Ctx { dfu, recorder: rec, ..test_ctx(&mut st, &mut act, &mut s) };
            FirmwareScreen.handle(Gesture::Press, &mut cx)
        };
        let posted = |dfu: &mut crate::dfu::DfuState| {
            dfu.next_effect().map(|effect| match effect {
                crate::dfu::DfuEffect::Scan { .. } => DfuAction::Scan,
                crate::dfu::DfuEffect::ArmInstall { .. } => DfuAction::Install,
            })
        };
        let t = press(&mut rec, &mut dfu);
        assert!(matches!(t, Transition::Push(Screen::DfuCheck(_))), "opens the scan wait");
        assert_eq!(posted(&mut dfu), Some(DfuAction::Scan), "and posts a Scan request");

        rec.test_open();
        assert!(matches!(press(&mut rec, &mut dfu), Transition::None), "disabled while recording");
        assert_eq!(posted(&mut dfu), None, "and nothing is posted");
    }

    /// The free-space caption leaves room, in every language, for the widest figure of a card up
    /// to the 2 TiB of SDXC, in the Caption font.
    #[test]
    fn the_free_space_caption_clears_its_figure() {
        let mut figure = heapless::String::<16>::new();
        crate::screen::vocab::fmt::write_bytes_short(&mut figure, 2 << 40);
        assert_eq!(figure, "2048.0 GB");
        let widest = text_width(&figure, Font::Caption) as i32;
        for lang in crate::settings::Language::ALL {
            let caption = crate::t(Msg::FirmwareCardFree, lang);
            let used = text_width(caption, Font::Caption) as i32 + VALUE_GAP + widest;
            assert!(used <= 240 - 2 * TEXT_X, "{lang:?}: {caption:?} and the figure need {used} px");
        }
    }
}
