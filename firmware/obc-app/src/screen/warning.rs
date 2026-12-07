//! The dismissable warning notice: the device runs, but something a rider must know is wrong — a
//! sensor that is not answering, a failed ride-log write, a failed settings write, or a ride that
//! a fault restart cut.
//! The device stays usable, so this card is advisory and any press dismisses it: OK holds the
//! cursor. Each alert is a headline over what it means.
//!
//! Alerts coalesce onto one card, and each alert shows once until its fault ends: a dismissed
//! notice does not nag, but a new alert re-opens the card. An alert whose fault ends leaves the
//! card.

use embedded_graphics::prelude::Point;
use obc_render::{
    text::{Font, TextAlign},
    Surface,
};

use crate::alert::{Alert, Alerts};
use crate::card_scheduler::CardPermit;
use crate::input::Gesture;

use super::vocab::chrome::{at_cap, card_triangle, fit_font, line_count, lines_at_caps, title_frame};
use super::vocab::rows::{action_row, row_rect, Guard, ROW_ONE};
use super::{palette, Ctx, Render, Transition};

/// The cap top of the first headline, and of a lone one, which sits higher on the empty card.
const FIRST_CAP: i32 = 53;
const LONE_CAP: i32 = 97;
/// The pitch of the lines of a notice, the tighter pitch of a stack that passes `LAST_CAP`, the
/// space between two notices, and the space a hairline between them takes instead.
const LINE_PITCH: i32 = 24;
const TIGHT_PITCH: i32 = 21;
const NOTICE_GAP: i32 = 6;
const RULE_GAP: i32 = 24;
/// The OK button, and the lowest cap top a line may take above it.
const OK_TOP: i32 = 267;
const LAST_CAP: i32 = 245;
/// The text's left edge.
const TEXT_X: i32 = 18;

#[derive(Debug)]
pub struct WarningScreen {
    alerts: Alerts,
}

impl WarningScreen {
    pub(crate) fn new(_permit: CardPermit, alerts: Alerts) -> Self {
        WarningScreen { alerts }
    }

    /// The alerts shown now, so the host can add a new alert to the live card instead of pushing
    /// a second one.
    pub fn alerts(&self) -> Alerts {
        self.alerts
    }

    pub fn add(&mut self, alerts: Alerts) {
        self.alerts.raise(alerts);
    }

    pub(crate) fn remove(&mut self, alerts: Alerts) {
        self.alerts = self.alerts.without(alerts);
    }

    pub fn handle(&mut self, g: Gesture, _cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Press | Gesture::Back => Transition::Pop,
            _ => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        // The copy is English and not in the message catalog on purpose: a hardware diagnostic
        // must read the same in every language build, and the sensor names must match the sheets.
        title_frame(cv, w, h, "WARNING", "");
        card_triangle(cv, Point::new(w - 32, 20), 10);

        // The text may run to the frame's inner edge.
        let room = w - TEXT_X - 10;
        let notices = self.notices();
        let widest = notices.iter().map(|(head, _)| *head).max_by_key(|head| head.len()).unwrap_or("");
        let head_font = fit_font(widest, room, &[Font::Body, Font::Label]);
        let lines = |sub: &str| 1 + line_count(sub, room, Font::Label);
        let count: i32 = notices.iter().map(|(_, sub)| lines(sub)).sum();
        let between = notices.len().saturating_sub(1) as i32;
        let last_cap = |pitch: i32, gap: i32| FIRST_CAP + (count - 1) * pitch + between * gap;
        // Hairlines part the notices while they fit with them; a stack that passes the floor
        // closes up.
        let ruled = last_cap(LINE_PITCH, NOTICE_GAP + RULE_GAP) <= LAST_CAP;
        let pitch = if last_cap(LINE_PITCH, NOTICE_GAP) <= LAST_CAP { LINE_PITCH } else { TIGHT_PITCH };
        let mut cap = if notices.len() == 1 { LONE_CAP } else { FIRST_CAP };
        for (i, (head, sub)) in notices.iter().enumerate() {
            if i > 0 {
                cap += NOTICE_GAP;
                if ruled {
                    cv.hline(TEXT_X, cap + RULE_GAP / 2 - 9, room, RULE);
                    cap += RULE_GAP;
                }
            }
            at_cap(cv, head, TEXT_X, cap, head_font, TextAlign::Left, INK);
            let n = lines(sub) - 1;
            let caps: heapless::Vec<i32, 3> = (1..=n.min(3)).map(|k| cap + k * pitch).collect();
            lines_at_caps(cv, sub, TEXT_X, &caps, room, Font::Label, SUBTEXT);
            cap += (n + 1) * pitch;
        }

        // Any press dismisses the card, so OK always holds the cursor.
        action_row(cv, row_rect(OK_TOP, w, ROW_ONE), "OK", None, true, true, Guard::Press, 0.0);
    }

    /// Each raised alert as a headline over what it means, the most severe first: with storage
    /// latched off, every other advisory is downstream of it.
    fn notices(&self) -> heapless::Vec<(&'static str, heapless::String<40>), 6> {
        let mut out = heapless::Vec::new();
        let on = |alert| self.alerts.contains(alert);
        let mut push = |head, sub: &str| {
            let _ = out.push((head, heapless::String::try_from(sub).unwrap_or_default()));
        };
        if on(Alert::StorageLost) {
            push("Storage stopped", "Check the card");
        }
        // A failed write now and an incomplete log found at boot read the same to the rider.
        if on(Alert::RecordingFailed) || on(Alert::RideRecoveredIncomplete) {
            push("Recording error", "Log incomplete");
        }
        if on(Alert::Restarted) {
            push("Restarted", "After an error. Your ride continues.");
        }
        if on(Alert::RouteNotRestored) {
            push("Route not restored", "Select it again");
        }
        if on(Alert::SettingsNotSaved) {
            push("Settings unsaved", "Retrying write");
        }
        let sensors = [(Alert::NoGps, "GPS"), (Alert::NoAltimeter, "Altimeter"), (Alert::NoCompass, "Compass")];
        let mut names: heapless::String<32> = heapless::String::new();
        let mut missing = sensors.iter().filter(|&&(alert, _)| on(alert)).map(|&(_, name)| name).peekable();
        let first = missing.next();
        let several = missing.peek().is_some();
        for name in first.into_iter().chain(missing) {
            let _ = names.push_str(if names.is_empty() { "" } else { ", " });
            let _ = names.push_str(name);
        }
        match first {
            Some(_) if several => push("Sensors missing", &names),
            Some(one) => push(one, "Not detected"),
            None => {}
        }
        out
    }
}
