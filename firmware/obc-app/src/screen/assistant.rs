//! The ordinary Ride Assistant question list.
mod icons;
use super::{
    palette::*,
    vocab::{
        chrome::title_frame,
        list,
        rows::{self, Guard, GuardedRowsGeometry, MenuItem},
    },
    Ctx, Render, Transition,
};
use crate::{navigator::VisitUnavailable, Gesture, Msg};
use embedded_graphics::prelude::Point;
use obc_render::{
    text::{text_width, Font, TextAlign},
    Surface,
};

/// The questions, followed by Help.
pub(crate) const QUESTIONS: [Msg; 5] =
    [Msg::AssistantFind, Msg::AssistantNext, Msg::AssistantEasier, Msg::AssistantLandmarks, Msg::HelpTitle];
const FIRST_TOP: i32 = 50;
const ROW_PITCH: i32 = 51;
/// The extra gap that sets Help apart from the questions.
const HELP_GAP: i32 = 8;
const ICON_X: i32 = 24;
const TEXT_X: i32 = 51;

#[derive(Debug, Default)]
pub struct AssistantScreen {
    pub(crate) selected: usize,
    pub(crate) error: Option<VisitUnavailable>,
}
impl AssistantScreen {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn handle(&mut self, g: Gesture, _: &mut Ctx) -> Transition {
        match g {
            Gesture::Back if self.error.is_some() => self.error = None,
            Gesture::Back => return Transition::Pop,
            Gesture::Step(n) if self.error.is_none() => {
                self.selected = list::step_selection(self.selected, n, QUESTIONS.len())
            }
            _ => {}
        }
        Transition::None
    }
    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        title_frame(cv, rx.w, rx.h, rx.t(Msg::AssistantTitle), "");
        let question = QUESTIONS[self.selected];
        if let Some(error) = self.error {
            self.draw_error(cv, rx, question, error);
            return;
        }
        // One font for the whole list: Body when every question fits, else the Label cut.
        let room = rx.w - rows::ROW_X - TEXT_X - 4;
        let font = if QUESTIONS.iter().all(|q| text_width(rx.t(*q), Font::Body) as i32 <= room) {
            Font::Body
        } else {
            Font::Label
        };
        for (i, question) in QUESTIONS.iter().enumerate() {
            let help_gap = if matches!(question, Msg::HelpTitle) { HELP_GAP } else { 0 };
            let area = rows::row_rect(FIRST_TOP + i as i32 * ROW_PITCH + help_gap, rx.w, rows::ROW_ONE);
            let ink = rows::raised(cv, area, i == self.selected, Guard::Press, 0.0);
            let cy = area.center().y;
            icons::draw(cv, *question, Point::new(ICON_X, cy - 10), ink);
            cv.text_vcentered(rx.t(*question), TEXT_X, (area.top_left.y, rows::ROW_ONE), font, TextAlign::Left, ink);
        }
    }

    /// A failed question keeps its name above the reason, and Retry asks it again.
    fn draw_error(&self, cv: &mut impl Surface, rx: &Render, question: Msg, error: VisitUnavailable) {
        icons::draw(cv, question, Point::new(20, 73), SUBTEXT);
        cv.text(rx.t(question), Point::new(54, 74), Font::Label, TextAlign::Left, SUBTEXT);
        let message = rx.t(match error {
            VisitUnavailable::NoFix => Msg::AssistantNoFix,
            VisitUnavailable::Unmatched => Msg::AssistantNoRoute,
            VisitUnavailable::Busy => Msg::AssistantBusy,
            _ => Msg::AssistantUnavailable,
        });
        let font = if text_width(message, Font::Body) as i32 <= rx.w - 38 { Font::Body } else { Font::Label };
        cv.text(message, Point::new(19, 115), font, TextAlign::Left, INK);
        let retry = [MenuItem { label: rx.t(Msg::AssistantRetry), guard: Guard::Press }];
        rows::draw_guarded_rows(cv, &retry, 0, 0.0, GuardedRowsGeometry::card(rx.w, 259));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{input::Chord, screen::Screen, settings::Language, App, AppState};

    fn open() -> App {
        let mut app = App::new_idle(AppState::new(0, 0, 1.0));
        assert!(app.apply_chord(Chord::Assistant));
        assert!(matches!(app.top_screen(), Screen::Assistant(_)));
        app
    }
    #[test]
    fn held_shortcut_reaches_every_question_and_up_wraps_to_help() {
        for (selected, expected) in [(0, "FindPlace"), (1, "WhatsNext"), (3, "Landmarks"), (-1, "Help")] {
            let mut app = open();
            app.apply_gesture(Gesture::Step(selected));
            app.apply_gesture(Gesture::Press);
            assert_eq!(app.top_screen().name(), expected);
            app.apply_gesture(Gesture::Back);
            let cursor = selected.rem_euclid(QUESTIONS.len() as i32) as usize;
            assert!(matches!(app.top_screen(), Screen::Assistant(s) if s.selected == cursor));
            assert!(app.settings().ble_enabled);
        }
        let mut app = open();
        app.apply_gesture(Gesture::Step(2));
        app.apply_gesture(Gesture::Press);
        assert!(matches!(app.top_screen(), Screen::Assistant(s) if s.error.is_some()));
        app.apply_gesture(Gesture::Back);
        assert!(matches!(app.top_screen(), Screen::Assistant(s) if s.error.is_none()));
    }
    #[test]
    fn question_and_photo_labels_fit_all_supported_languages() {
        for language in Language::ALL {
            // The icon column leaves the same label width in every language.
            for message in QUESTIONS {
                let text = crate::i18n::t(message, language);
                assert!(
                    obc_render::text::text_width(text, Font::Label) <= (240 - rows::ROW_X - TEXT_X - 4) as u32,
                    "{language:?}: {text}"
                );
            }
            for message in [Msg::AssistantArrival, Msg::AssistantResumeNavigation] {
                let text = crate::i18n::t(message, language);
                assert!(obc_render::text::text_width(text, Font::Body) <= 212, "{language:?}: {text}");
            }
            for message in [Msg::AssistantMorePlaces, Msg::AssistantSearchChanged] {
                let text = crate::i18n::t(message, language);
                assert!(obc_render::text::text_width(text, Font::Body) <= 212, "{language:?}: {text}");
            }
            let text = crate::i18n::t(Msg::AssistantBrowsePlaces, language);
            assert!(obc_render::text::text_width(text, Font::Label) <= 204, "{language:?}: {text}");
            for message in [
                Msg::AssistantPhotoVisit,
                Msg::AssistantPhotoNoAccess,
                Msg::AssistantPhotoUnavailableHint,
                Msg::AssistantPhotoMissing,
                Msg::AssistantPhotoUnavailable,
            ] {
                let text = crate::i18n::t(message, language);
                assert!(obc_render::text::text_width(text, Font::Label) <= 228, "{language:?}: {text}");
            }
            for message in [
                Msg::AssistantCalculating,
                Msg::AssistantAddStop,
                Msg::AssistantGoHere,
                Msg::AssistantSaving,
                Msg::ExitOk,
                Msg::AssistantCancelVisit,
                Msg::AssistantResumeRoute,
                Msg::AssistantVisitUnavailable,
                Msg::AssistantUseRoute,
                Msg::AssistantPreviewRoute,
            ] {
                let text = crate::i18n::t(message, language);
                assert!(obc_render::text::text_width(text, Font::Body) <= 216, "{language:?}: {text}");
            }
            for message in [Msg::AssistantAddStop, Msg::AssistantGoHere] {
                let text = crate::i18n::t(message, language);
                assert!(obc_render::text::text_width(text, Font::Body) <= 180, "{language:?}: {text}");
            }
            for message in
                [Msg::AssistantVisit, Msg::AssistantClosed, Msg::AssistantNoAccess, Msg::AssistantAccessUnavailable]
            {
                let text = crate::i18n::t(message, language);
                assert!(
                    obc_render::text::text_width(text, Font::Label) + 4 * Font::Label.char_width() <= 228,
                    "{language:?}: {text} plus page count"
                );
            }
        }
    }
}
