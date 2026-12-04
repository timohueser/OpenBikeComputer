//! Setup's pairing step: the code that opens the app on this OBC, the page that asks how to go on
//! without the app, and the page a bond opens.

use embedded_graphics::prelude::Point;
use obc_render::{
    rect,
    text::{Font, TextAlign},
    Surface,
};

use crate::input::Gesture;
use crate::settings::SetupStep;
use crate::Msg;

use super::super::pair_code::{draw_code, pairing_words, CODE_PX};
use super::super::vocab::art::{bike_computer, OBC_ICON};
use super::super::vocab::chrome::{copy_w, row_check, TITLE_BAR_H};
use super::super::vocab::foot::{foot, Part, FOOT_H};
use super::super::vocab::list::on_step;
use super::super::vocab::marquee::fit;
use super::super::vocab::rows::{raised, Guard, ROW_X};
use super::super::{palette, Ctx, Render, Screen, Transition};
use super::{art, back, cap_at, finish, fit_font, go_to, title_bar, two_cards};

/// The pairing step: the code that opens the app on this OBC (BLE spec §9), under the line that
/// says what to do with it, and over the name the phone lists. The OBC advertises and accepts
/// pairing while the step shows, and a bond ends the step (see
/// [`App::set_ble_status`](crate::App::set_ble_status)). Back asks whether to ride without the app.
#[derive(Debug)]
pub struct SetupQrScreen;

/// The top of the code. It sits at the right inset, so the bike computer beside the name clears
/// its lower left corner.
const CODE_TOP: i32 = TITLE_BAR_H + 24;

impl SetupQrScreen {
    pub fn handle(&mut self, g: Gesture, _cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Back => Transition::Push(Screen::SetupNoApp(SetupNoAppScreen::default())),
            _ => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        title_bar(cv, w, h, SetupStep::Qr, rx.t(Msg::SetupQr));
        let (name, line) = pairing_words(rx);
        let line = rx.t(line);
        cv.text(line, cap_at(w / 2, TITLE_BAR_H + 6, Font::Caption), Font::Caption, TextAlign::Center, INK);
        draw_code(cv, w - ROW_X - CODE_PX, CODE_TOP);
        let icon = (ROW_X - 2, CODE_TOP + CODE_PX - 11);
        bike_computer(cv, icon.0, icon.1);
        let name_x = icon.0 + OBC_ICON.0 + 10;
        let name = fit(name, w - ROW_X - name_x, Font::Body);
        cv.text(&name, cap_at(name_x, icon.1 + 14, Font::Body), Font::Body, TextAlign::Left, INK);
        foot(cv, w, h, rx.settings.language, &[Part::Text(rx.t(Msg::SetupNoApp)), Part::Back]);
    }
}

/// The pairing step's way out: show the code again, with what the app adds, or continue offline,
/// with what works without it. Continue offline ends the step. Back walks on to the step before
/// the pairing step, so that step stays one press away, as on every setup page.
#[derive(Debug, Default)]
pub struct SetupNoAppScreen {
    /// 0 returns to the code, 1 continues offline.
    selected: usize,
}

/// Each choice: its name, the heading over its items, and the two items, each with its mark.
const CHOICES: [(Msg, Option<Msg>, [Msg; 2]); 2] = [
    (Msg::SetupShowCode, Some(Msg::SetupWithApp), [Msg::MenuRoutes, Msg::SetupRideSync]),
    (Msg::SetupContinueOffline, None, [Msg::MenuMap, Msg::SetupRecording]),
];

impl SetupNoAppScreen {
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Step(n) => on_step(&mut self.selected, n, 2),
            Gesture::Press if self.selected == 0 => Transition::Pop,
            Gesture::Press => finish(SetupStep::Qr, cx),
            Gesture::Back => back(SetupStep::Qr, cx),
            Gesture::Hold | Gesture::BackHold => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        title_bar(cv, w, h, SetupStep::Qr, rx.t(Msg::SetupNoAppTitle));
        for (i, ((title, heading, items), card)) in CHOICES.into_iter().zip(two_cards(w, h)).enumerate() {
            let selected = i == self.selected;
            let ink = raised(cv, card, selected, Guard::Press, 0.0);
            let sub = if selected { SUBTEXT_ON_ACCENT } else { SUBTEXT };
            let (x, room) = (card.top_left.x + 10, card.size.width as i32 - 20);
            let mut y = card.top_left.y + 7;
            let title = rx.t(title);
            let font = fit_font(title, room, &[Font::Label, Font::Caption]);
            cv.text(title, cap_at(x, y, font), font, TextAlign::Left, ink);
            y += 26;
            // Without a heading, the items spread over the room it leaves.
            let pitch = match heading {
                Some(heading) => {
                    cv.text(rx.t(heading), cap_at(x, y, Font::Caption), Font::Caption, TextAlign::Left, sub);
                    y += 21;
                    22
                }
                None => {
                    y += 8;
                    27
                }
            };
            for item in items {
                let mid = y + Font::Label.cap_height() as i32 / 2;
                if heading.is_some() {
                    phone(cv, x + 6, mid, ink);
                } else {
                    row_check(cv, Point::new(x + 6, mid), ink);
                }
                let item = rx.t(item);
                let font = fit_font(item, room - 20, &[Font::Label, Font::Caption]);
                cv.text(item, cap_at(x + 20, y, font), font, TextAlign::Left, ink);
                y += pitch;
            }
        }
        foot(cv, w, h, rx.settings.language, &[Part::UpDown, Part::Text(rx.t(Msg::SetupChoose)), Part::Ok]);
    }
}

/// A phone centred on `(cx, cy)`, the height of a Label capital: the app. The outline is doubled
/// for a 2 px stroke, as the passkey card's phone is.
fn phone(cv: &mut impl Surface, cx: i32, cy: i32, ink: u16) {
    cv.round_outline(rect(cx - 5, cy - 8, 10, 17), 3, ink);
    cv.round_outline(rect(cx - 4, cy - 7, 8, 15), 2, ink);
    cv.hline(cx - 1, cy + 4, 2, ink);
}

/// The page a bond opens over the pairing step: the phone with a check, this bike computer beside
/// it, and "Phone paired" under them. The bond has already saved the next step, so a power loss
/// resumes there. Select goes on, and Back walks to the step before the pairing step, as on the
/// skip-app page.
#[derive(Debug)]
pub struct SetupPairedScreen;

impl SetupPairedScreen {
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Press => go_to(cx.settings),
            Gesture::Back => back(SetupStep::Qr, cx),
            _ => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        title_bar(cv, w, h, SetupStep::Qr, rx.t(Msg::SetupPairedTitle));
        let mid = (TITLE_BAR_H + h - 8 - FOOT_H) / 2;
        art::paired_phone(cv, w / 2 - 30, mid - 71);
        let paired = fit(rx.t(Msg::SetupPhonePaired), copy_w(w), Font::Body);
        cv.text(&paired, cap_at(w / 2, mid + 51, Font::Body), Font::Body, TextAlign::Center, INK);
        foot(cv, w, h, rx.settings.language, &[Part::Text(rx.t(Msg::SetupContinue)), Part::Ok]);
    }
}
