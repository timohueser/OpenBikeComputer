//! Informational arrival and explicit recovery of the saved route, ordinary or Assistant.
use super::{
    palette::*,
    vocab::{
        card::{ActionRows, CardEvent},
        chrome::{at_cap, fit_font, title_frame, WrappedLines},
        library::folded_sheet,
        rows::{row_rect, Guard, GuardedRowsGeometry, MenuItem},
    },
    Ctx, Render, Transition,
};
use crate::{find_place::Action, navigator::ReviewStatus, Gesture, Msg};
use embedded_graphics::prelude::Point;
use obc_render::{
    text::{Font, TextAlign},
    Surface,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JourneyError {
    NoFix,
    Unmatched,
    SourceChanged,
}
impl JourneyError {
    /// What went wrong, and when to try again.
    fn message(self) -> (Msg, Option<Msg>) {
        match self {
            Self::NoFix => (Msg::JourneyNoFix, Some(Msg::JourneyNoFixHint)),
            Self::Unmatched => (Msg::JourneyUnmatched, Some(Msg::JourneyUnmatchedHint)),
            Self::SourceChanged => (Msg::AssistantUnavailable, None),
        }
    }
}
#[derive(Debug)]
pub struct JourneyScreen {
    pub(crate) resume: bool,
    rows: ActionRows,
    pub(crate) error: Option<JourneyError>,
}
impl JourneyScreen {
    pub(crate) fn new(resume: bool) -> Self {
        Self { resume, rows: ActionRows::new(0), error: None }
    }
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match self.rows.handle(g, &[Guard::Press]) {
            CardEvent::Dismiss => {
                cx.find.action = if self.resume { Action::DismissResume } else { Action::DismissArrival };
                Transition::Pop
            }
            CardEvent::Activate(_) if !self.resume => {
                cx.find.action = Action::DismissArrival;
                Transition::Pop
            }
            CardEvent::Activate(_) if cx.find.review == ReviewStatus::ResumeAvailable => {
                cx.find.action = Action::Resume;
                Transition::None
            }
            _ => Transition::None,
        }
    }
    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        let w = rx.w;
        title_frame(
            cv,
            w,
            rx.h,
            rx.t(if self.resume { Msg::AssistantResumeNavigation } else { Msg::AssistantArrival }),
            "",
        );
        if !self.resume {
            visit_pin(cv, Point::new(38, 112));
            let mut lines = WrappedLines::new(rx.t(Msg::AssistantGuidanceContinues), w - 80, Font::Display);
            let mut cap = 98;
            while let Some(line) = lines.next() {
                at_cap(cv, line, 66, cap, Font::Display, TextAlign::Left, INK);
                cap += 36;
            }
            let ok = [MenuItem { label: rx.t(Msg::ExitOk), guard: Guard::Press }];
            self.rows.draw(cv, &ok, 0.0, GuardedRowsGeometry::panel(w, BUTTON_TOP, BUTTON_H, 0));
            return;
        }
        let label = rx.t(match rx.find.review {
            ReviewStatus::ResumeAvailable => Msg::AssistantResumeRoute,
            ReviewStatus::Saving => Msg::AssistantSaving,
            ReviewStatus::Unresolved => Msg::AssistantSaveUnknown,
            _ => Msg::AssistantVisitUnavailable,
        });
        if let Some(error) = self.error {
            // An error replaces the sheet: what went wrong over a rule, then when to try again.
            let (headline, hint) = error.message();
            let headline = rx.t(headline);
            let font = fit_font(headline, w - TEXT_X - 12, &[Font::Body, Font::Label, Font::Caption]);
            at_cap(cv, headline, TEXT_X, 80, font, TextAlign::Left, INK);
            cv.hline(TEXT_X - 1, 111, w - 2 * TEXT_X, RULE);
            if let Some(hint) = hint {
                let mut lines = WrappedLines::new(rx.t(hint), w - 2 * TEXT_X, Font::Caption);
                for cap in [129, 151, 173] {
                    let Some(line) = lines.next() else { break };
                    at_cap(cv, line, TEXT_X, cap, Font::Caption, TextAlign::Left, INK);
                }
            }
            let item = [MenuItem { label, guard: Guard::Press }];
            self.rows.draw(cv, &item, 0.0, GuardedRowsGeometry::panel(w, BUTTON_TOP, BUTTON_H, 0));
            return;
        }
        // The saved route's sheet, with its own name, so the offer says what it would resume. A
        // catalog that has not been fed yet names nothing.
        let sheet = row_rect(SHEET_TOP, w, SHEET_H);
        folded_sheet(cv, sheet, label, true);
        let x = sheet.top_left.x + 12;
        at_cap(cv, rx.t(Msg::AssistantSavedRoute), x, 79, Font::Caption, TextAlign::Left, SUBTEXT);
        let name = rx.find.resume_route.and_then(|row| rx.routes.get(usize::from(row))).map_or("", |r| r.name.as_str());
        let mut lines = WrappedLines::new(name, sheet.size.width as i32 - 24, Font::Display);
        for cap in [113, 142, 171, 200] {
            let Some(line) = lines.next() else { break };
            at_cap(cv, line, x, cap, Font::Display, TextAlign::Left, INK);
        }
    }
}

/// The one key of the card, and the sheet of the saved route.
const BUTTON_TOP: i32 = 235;
const BUTTON_H: i32 = 42;
const SHEET_TOP: i32 = 48;
const SHEET_H: i32 = 228;
/// The left edge of an error's lines.
const TEXT_X: i32 = 23;

/// The stop marker of an arrival: a pin with its point at the foot, centred on `c`.
fn visit_pin(cv: &mut impl Surface, c: Point) {
    cv.triangle(Point::new(c.x - 9, c.y + 6), Point::new(c.x + 9, c.y + 6), Point::new(c.x, c.y + 22), INK);
    cv.disc(c, 13, INK);
    cv.disc(c, 10, PARCHMENT_SHADE);
    cv.disc(c, 5, INK);
    cv.disc(c, 3, PARCHMENT);
}
