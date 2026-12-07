//! The boot-time recovered-ride decision card, in its five modes. A whole ride shows its recovered
//! distance over the moving time and the climb; a card in trouble names the trouble.
//!
//! A durable `RECORDING` object survived a reset, so the rider must choose what happens to it.
//! Continue ride attaches a new app session to the recovered recorder and keeps the restored
//! totals. Discard removes the object, and it fires only on a completed hold.
//!
//! When that removal fails, the card comes back in a terminal mode instead of repeating the
//! attempt: Repair failed offers one more guarded Retry, and Card needs service offers none,
//! because there is no safe object-level repair. Each terminal mode carries a labelled exit,
//! Cancel or OK, because the rider must see a way out, and Back does the same. The global escape
//! stays refused, and on a card that asks for a decision Back stays inert. An unfinished first-use
//! setup opens on its saved step once the card is answered.

use core::fmt::Write;

use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Surface,
};

use super::vocab::fmt::{distance_figure, duration_hms};
use crate::input::Gesture;
use crate::recorder::RideRecoveryState;
use crate::Msg;
use crate::RecorderIntent;

use super::vocab::chrome::{at_cap, fit_font, title_frame};
use super::vocab::list;
use super::vocab::marquee::fit;
use super::vocab::rows::{draw_guarded_rows, ledger_row, Guard, GuardedRowsGeometry, MenuItem};
use super::{palette, Ctx, MapScreen, Render, Screen, Transition};

/// The recovered distance: the figure's cap top, the decimal mark's cell and side, the gap to the
/// unit, and the cap top of the caption under it.
const FIGURE_CAP: i32 = 49;
const MARK_W: i32 = 22;
const UNIT_GAP: i32 = 8;
const MARK_SIDE: i32 = 6;
const FIGURE_CAPTION_CAP: i32 = 101;
/// The hairline under the distance, or under the line that names the trouble, and its inset.
const TOTALS_RULE: i32 = 125;
const TROUBLE_RULE: i32 = 100;
const RULE_X: i32 = 32;
/// The moving time and the climb in two columns: their figures' and their captions' cap tops, and
/// each column's centre from the middle.
const COLUMN_CAP: i32 = 136;
const COLUMN_CAPTION_CAP: i32 = 167;
const COLUMN_DX: i32 = 54;
/// The lines that name the trouble: the first, the one under the hairline, and the caption under
/// that.
const TROUBLE_CAP: i32 = 61;
const SECOND_CAP: i32 = 118;
const LONE_CAPTION_CAP: i32 = 121;
const SECOND_CAPTION_CAP: i32 = 151;
/// The ledger of a ride whose discard failed.
const LEDGER_TOP: i32 = 83;
const LEDGER_PITCH: i32 = 34;
const OPTIONS_TOP: i32 = 201;
const OPTION_H: i32 = 46;
const OPTION_GAP: i32 = 11;

/// What the card is asking, which is exactly what Recorder's recovery state has come to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecoveryMode {
    /// A whole recovered ride: continue it, or throw it away.
    #[default]
    Resumable,
    /// Logical damage on a writable catalog: the one hold-guarded removal.
    Damaged,
    /// The removal that would repair a damaged recording failed. The rider may try once more.
    RepairFailed,
    /// The rider's Discard of a whole recovered ride failed: nothing was damaged, but the store
    /// refused the removal.
    DiscardFailed,
    /// There is no safe operation to offer at all.
    Unrepairable,
}

/// One row of the card. A mode is the list of rows it offers, and each row carries its own guard,
/// so no arm of `handle` can make a tap remove bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Continue,
    Discard,
    Retry,
    /// Leave the decision for later: Cancel.
    Leave,
    /// Leave a card that has nothing to decide: OK.
    Ok,
}

impl Row {
    /// Whether choosing this row needs a completed Select hold. Everything that removes bytes does.
    fn guard(self) -> Guard {
        if matches!(self, Row::Discard | Row::Retry) {
            Guard::HoldLoses
        } else {
            Guard::Press
        }
    }

    fn label(self) -> Msg {
        match self {
            Row::Continue => Msg::RideRecoveryContinueRide,
            Row::Discard => Msg::RideRecoveryDiscard,
            Row::Retry => Msg::RideRecoveryRetry,
            Row::Leave => Msg::ExitCancel,
            Row::Ok => Msg::ExitOk,
        }
    }
}

impl RecoveryMode {
    /// The card's mode for a recovery state, or `None` when there is no decision to put.
    /// `Attempting` is an operation in flight, so it maps back to the card that ordered it.
    pub(crate) fn of(state: RideRecoveryState) -> Option<Self> {
        match state {
            RideRecoveryState::None => None,
            RideRecoveryState::Resumable | RideRecoveryState::Attempting(None) => Some(RecoveryMode::Resumable),
            RideRecoveryState::Repairable(_) | RideRecoveryState::Attempting(Some(_)) => Some(RecoveryMode::Damaged),
            RideRecoveryState::Latched(Some(_)) => Some(RecoveryMode::RepairFailed),
            RideRecoveryState::Latched(None) => Some(RecoveryMode::DiscardFailed),
            RideRecoveryState::Unrepairable => Some(RecoveryMode::Unrepairable),
        }
    }

    fn rows(self) -> &'static [Row] {
        match self {
            RecoveryMode::Resumable => &[Row::Continue, Row::Discard],
            RecoveryMode::Damaged => &[Row::Discard],
            RecoveryMode::RepairFailed | RecoveryMode::DiscardFailed => &[Row::Retry, Row::Leave],
            RecoveryMode::Unrepairable => &[Row::Ok],
        }
    }

    /// The line that names the trouble. A whole ride has none: its totals take the place.
    fn body(self) -> Option<Msg> {
        match self {
            RecoveryMode::Resumable => None,
            RecoveryMode::Damaged => Some(Msg::RideRecoveryDamaged),
            RecoveryMode::RepairFailed => Some(Msg::RideRecoveryRepairFailed),
            RecoveryMode::DiscardFailed => Some(Msg::RideRecoveryDiscardFailed),
            RecoveryMode::Unrepairable => Some(Msg::RideRecoveryUnrepairable),
        }
    }
}

/// Where an answer goes: to `to`, or to the saved setup step while setup is unfinished.
fn answered(to: Transition, s: &crate::Settings) -> Transition {
    super::setup::screen(s).map_or(to, Transition::Root)
}

#[derive(Debug, Default)]
pub struct RideRecoveryScreen {
    selected: usize,
    mode: RecoveryMode,
}

impl RideRecoveryScreen {
    pub fn new(mode: RecoveryMode) -> Self {
        Self { selected: 0, mode }
    }

    fn row(&self) -> Row {
        let rows = self.mode.rows();
        rows[self.selected.min(rows.len() - 1)]
    }

    pub fn selection_is_guarded(&self) -> bool {
        self.row().guard().needs_hold()
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        let rows = self.mode.rows();
        match (g, self.row()) {
            (Gesture::Step(n), _) if rows.len() > 1 => list::on_step(&mut self.selected, n, rows.len()),
            (Gesture::Press, Row::Continue) => {
                // Tell Recorder that the next Start continues the recovered session, so it keeps
                // the restored accumulators instead of applying a fresh-session reset.
                let (lon, lat) = cx.state.user_fix.map_or((cx.state.cam_lon, cx.state.cam_lat), |f| (f.lon, f.lat));
                cx.state.enter_riding_view(lon, lat);
                cx.activity.mode = crate::activity::Mode::Riding;
                cx.navigator.suspend_for_recording_recovery();
                cx.recorder.continue_recovered();
                answered(Transition::Root(Screen::Map(MapScreen::new())), cx.settings)
            }
            // The only way out of a terminal mode, and Back takes it too. The decision waits.
            (Gesture::Press, Row::Leave | Row::Ok) => answered(Transition::Home, cx.settings),
            (Gesture::Back, _) if rows.iter().any(|r| matches!(r, Row::Leave | Row::Ok)) => {
                answered(Transition::Home, cx.settings)
            }
            (Gesture::Hold, Row::Discard | Row::Retry) => {
                cx.recorder.request(RecorderIntent::Discard);
                cx.activity.mode = crate::activity::Mode::Idle;
                cx.navigator.suspend_for_recording_recovery();
                answered(Transition::Home, cx.settings)
            }
            // Press on a guarded row is deliberately inert, and Back cannot skip a decision.
            _ => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        let title =
            if self.mode == RecoveryMode::Resumable { Msg::RideRecoveryTitle } else { Msg::RideRecoveryTrouble };
        title_frame(cv, w, h, rx.t(title), "");

        // The totals the continuation keeps. A partly restored summary draws zero here, never
        // invented data.
        let units = rx.settings.units;
        let ride = rx.recorder;
        let time = duration_hms(ride.moving_s());
        let distance = distance_figure(units.dist(ride.ridden_m() / 1000.0));
        let distance_unit = if units.is_imperial() { "mi" } else { "km" };
        let mut climb: heapless::String<12> = heapless::String::new();
        let _ = write!(climb, "{}", units.elev(ride.climb_m()) as u32);
        let line = |cv: &mut _, msg: Msg, cap: i32| {
            let text = rx.t(msg);
            at_cap(cv, text, w / 2, cap, fit_font(text, w - 20, &[Font::Label, Font::Caption]), TextAlign::Center, INK);
        };
        if let Some(body) = self.mode.body() {
            line(cv, body, TROUBLE_CAP);
        }
        let caption = |cv: &mut _, text: &str, x: i32, cap: i32, room: i32| {
            at_cap(cv, &fit(text, room, Font::Caption), x, cap, Font::Caption, TextAlign::Center, SUBTEXT);
        };
        match self.mode {
            RecoveryMode::Resumable => {
                figure(cv, w, &distance, distance_unit);
                caption(cv, rx.t(Msg::RideRecoveryDistance), w / 2, FIGURE_CAPTION_CAP, w - 20);
                cv.hline(RULE_X, TOTALS_RULE, w - 2 * RULE_X, RULE);
                let _ = write!(climb, " {}", units.elev_label());
                for (x, value, msg) in [
                    (w / 2 - COLUMN_DX, time.as_str(), Msg::RideRecoveryMovingTime),
                    (w / 2 + COLUMN_DX, climb.as_str(), Msg::RideRecoveryClimb),
                ] {
                    let font = fit_font(value, 2 * COLUMN_DX + 4, &[Font::Display, Font::Body]);
                    let cap = COLUMN_CAP + (Font::Display.cap_height() - font.cap_height()) as i32;
                    at_cap(cv, value, x, cap, font, TextAlign::Center, INK);
                    caption(cv, rx.t(msg), x, COLUMN_CAPTION_CAP, 2 * COLUMN_DX + 4);
                }
            }
            RecoveryMode::DiscardFailed => {
                let rows: [(&str, &str, &str, Option<bool>); 3] = [
                    (rx.t(Msg::RideControlRideTime), &time, "", None),
                    (rx.t(Msg::RideControlDistance), &distance, distance_unit, None),
                    (rx.t(Msg::RideControlClimb), &climb, units.elev_label(), Some(true)),
                ];
                for (i, (caption, value, unit, arrow)) in rows.iter().enumerate() {
                    let y = LEDGER_TOP + i as i32 * LEDGER_PITCH;
                    ledger_row(cv, w, y, caption, value, unit, *arrow);
                    // The rule clears the caps, which bottom out 32 px into the row.
                    if i + 1 < rows.len() {
                        cv.hline(16, y + LEDGER_PITCH, w - 32, RULE);
                    }
                }
            }
            RecoveryMode::RepairFailed => {
                cv.hline(RULE_X, TROUBLE_RULE, w - 2 * RULE_X, RULE);
                line(cv, Msg::RideRecoveryDamaged, SECOND_CAP);
                caption(cv, rx.t(Msg::RideRecoveryNoTotals), w / 2, SECOND_CAPTION_CAP, w - 20);
            }
            RecoveryMode::Damaged | RecoveryMode::Unrepairable => {
                cv.hline(RULE_X, TROUBLE_RULE, w - 2 * RULE_X, RULE);
                caption(cv, rx.t(Msg::RideRecoveryNoTotals), w / 2, LONE_CAPTION_CAP, w - 20);
            }
        }

        let mut items: heapless::Vec<MenuItem, 2> = heapless::Vec::new();
        for row in self.mode.rows() {
            let _ = items.push(MenuItem { label: rx.t(row.label()), guard: row.guard() });
        }
        draw_guarded_rows(
            cv,
            &items,
            self.selected.min(items.len().saturating_sub(1)),
            rx.hold_progress,
            GuardedRowsGeometry::panel(w, OPTIONS_TOP, OPTION_H, OPTION_GAP),
        );
    }
}

/// The recovered distance in the clock face, centred with its unit. The face has no decimal mark,
/// so the mark is a square on the baseline in a narrow cell of its own.
fn figure(cv: &mut impl Surface, w: i32, figure: &str, unit: &str) {
    use palette::INK;
    let (whole, tenths) = figure.split_once('.').unwrap_or((figure, ""));
    let cell = Font::Huge.char_width() as i32;
    let mark = if tenths.is_empty() { 0 } else { MARK_W };
    let figure_w = (whole.len() + tenths.len()) as i32 * cell + mark;
    let unit_w = text_width(unit, Font::Label) as i32;
    let x = (w - figure_w - UNIT_GAP - unit_w) / 2;
    at_cap(cv, whole, x, FIGURE_CAP, Font::Huge, TextAlign::Left, INK);
    let base = FIGURE_CAP + Font::Huge.cap_height() as i32;
    let tx = x + whole.len() as i32 * cell;
    if mark > 0 {
        cv.fill(rect(tx + (MARK_W - MARK_SIDE) / 2, base - MARK_SIDE, MARK_SIDE, MARK_SIDE), INK);
        at_cap(cv, tenths, tx + mark, FIGURE_CAP, Font::Huge, TextAlign::Left, INK);
    }
    let unit_cap = base - Font::Label.cap_height() as i32;
    at_cap(cv, unit, x + figure_w + UNIT_GAP, unit_cap, Font::Label, TextAlign::Left, INK);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::{Activity, Mode};
    use crate::screen::test_ctx;
    use crate::{AppState, Settings};

    fn handle(
        screen: &mut RideRecoveryScreen,
        activity: &mut Activity,
        rec: &mut crate::RecorderMachine,
        navigator: &mut crate::navigator::NavigatorMachine,
        gesture: Gesture,
    ) -> Transition {
        let mut state = AppState::new(0, 0, 1.0);
        let mut settings = Settings::default();
        screen.handle(gesture, &mut Ctx { recorder: rec, navigator, ..test_ctx(&mut state, activity, &mut settings) })
    }

    #[test]
    fn continue_mints_a_session_and_uses_the_recovery_transition() {
        let mut rec = crate::RecorderMachine::new();
        let mut activity = Activity::new(Mode::Idle);
        let mut navigator = crate::navigator::NavigatorMachine::new();
        let mut screen = RideRecoveryScreen::new(RecoveryMode::Resumable);
        let transition = handle(&mut screen, &mut activity, &mut rec, &mut navigator, Gesture::Press);
        assert!(matches!(transition, Transition::Root(Screen::Map(_))));
        assert_eq!(rec.test_take_intent(), Some(crate::RecorderIntent::Start), "Continue names a session");
        assert_eq!(activity.mode, Mode::Riding);
        assert_eq!(navigator.route_state().active_route, None);
    }

    #[test]
    fn discard_needs_a_hold_and_posts_the_existing_action() {
        let mut rec = crate::RecorderMachine::new();
        let mut activity = Activity::new(Mode::Idle);
        let mut navigator = crate::navigator::NavigatorMachine::new();
        let mut screen = RideRecoveryScreen::new(RecoveryMode::Resumable);
        handle(&mut screen, &mut activity, &mut rec, &mut navigator, Gesture::Step(1));
        assert!(screen.selection_is_guarded());
        assert!(matches!(
            handle(&mut screen, &mut activity, &mut rec, &mut navigator, Gesture::Press),
            Transition::None
        ));
        assert_eq!(rec.test_take_intent(), None, "a tap cannot discard recovered bytes");

        assert!(matches!(
            handle(&mut screen, &mut activity, &mut rec, &mut navigator, Gesture::Hold),
            Transition::Home
        ));
        assert_eq!(rec.test_take_intent(), Some(crate::RecorderIntent::Discard));
        assert!(!rec.recording());
        assert_eq!(activity.mode, Mode::Idle);
    }

    #[test]
    fn back_cannot_strand_the_recovered_recording() {
        let mut rec = crate::RecorderMachine::new();
        let mut activity = Activity::new(Mode::Idle);
        let mut navigator = crate::navigator::NavigatorMachine::new();
        let mut screen = RideRecoveryScreen::new(RecoveryMode::Resumable);
        assert!(matches!(
            handle(&mut screen, &mut activity, &mut rec, &mut navigator, Gesture::Back),
            Transition::None
        ));
        let mut failed = RideRecoveryScreen::new(RecoveryMode::RepairFailed);
        assert!(matches!(
            handle(&mut failed, &mut activity, &mut rec, &mut navigator, Gesture::Back),
            Transition::Home
        ));
        assert_eq!(rec.test_take_intent(), None, "Back is Cancel: nothing is removed");
    }

    #[test]
    fn damaged_recording_can_only_be_discarded() {
        let mut rec = crate::RecorderMachine::new();
        let mut activity = Activity::new(Mode::Idle);
        let mut navigator = crate::navigator::NavigatorMachine::new();
        let mut screen = RideRecoveryScreen::new(RecoveryMode::Damaged);
        assert!(screen.selection_is_guarded());
        assert!(matches!(
            handle(&mut screen, &mut activity, &mut rec, &mut navigator, Gesture::Press),
            Transition::None
        ));
        assert!(!rec.recording());
        assert_eq!(rec.test_take_intent(), None);
        assert!(matches!(
            handle(&mut screen, &mut activity, &mut rec, &mut navigator, Gesture::Hold),
            Transition::Home
        ));
        assert_eq!(rec.test_take_intent(), Some(crate::RecorderIntent::Discard));
    }

    #[test]
    fn each_recovery_mode_offers_exactly_its_own_actions() {
        let mut rec = crate::RecorderMachine::new();
        let mut activity = Activity::new(Mode::Idle);
        let mut nav = crate::navigator::NavigatorMachine::new();

        assert_eq!(RecoveryMode::Resumable.rows(), &[Row::Continue, Row::Discard]);
        assert_eq!(RecoveryMode::Damaged.rows(), &[Row::Discard]);
        assert_eq!(RecoveryMode::RepairFailed.rows(), &[Row::Retry, Row::Leave]);
        // The two failed-removal modes share their rows and differ only in the line above them.
        assert_eq!(RecoveryMode::DiscardFailed.rows(), &[Row::Retry, Row::Leave]);
        assert_ne!(
            RecoveryMode::DiscardFailed.body().map(|m| crate::i18n::t(m, crate::settings::Language::En)),
            RecoveryMode::RepairFailed.body().map(|m| crate::i18n::t(m, crate::settings::Language::En)),
            "a failed discard of a whole ride does not claim a repair was attempted"
        );
        assert_eq!(RecoveryMode::Unrepairable.rows(), &[Row::Ok]);
        assert!(
            Row::Discard.guard() == Guard::HoldLoses && Row::Retry.guard() == Guard::HoldLoses,
            "everything that removes bytes is held"
        );
        assert!(
            [Row::Continue, Row::Leave, Row::Ok].iter().all(|row| !row.guard().needs_hold()),
            "and nothing that does not is"
        );

        let mut failed = RideRecoveryScreen::new(RecoveryMode::RepairFailed);
        assert!(failed.selection_is_guarded(), "Retry is entered on, and it is guarded");
        assert!(matches!(handle(&mut failed, &mut activity, &mut rec, &mut nav, Gesture::Press), Transition::None));
        assert_eq!(rec.test_take_intent(), None, "a tap cannot re-attempt a removal");
        assert!(matches!(handle(&mut failed, &mut activity, &mut rec, &mut nav, Gesture::Hold), Transition::Home));
        assert_eq!(rec.test_take_intent(), Some(crate::RecorderIntent::Discard), "the hold posts exactly one");

        let mut failed = RideRecoveryScreen::new(RecoveryMode::RepairFailed);
        handle(&mut failed, &mut activity, &mut rec, &mut nav, Gesture::Step(1));
        assert!(!failed.selection_is_guarded(), "Cancel is a plain press");
        assert!(matches!(handle(&mut failed, &mut activity, &mut rec, &mut nav, Gesture::Press), Transition::Home));
        assert_eq!(rec.test_take_intent(), None, "leaving the card orders nothing");

        let mut service = RideRecoveryScreen::new(RecoveryMode::Unrepairable);
        assert!(!service.selection_is_guarded());
        assert!(matches!(handle(&mut service, &mut activity, &mut rec, &mut nav, Gesture::Hold), Transition::None));
        assert_eq!(rec.test_take_intent(), None, "a hold on the service card removes nothing");
        assert!(matches!(handle(&mut service, &mut activity, &mut rec, &mut nav, Gesture::Step(1)), Transition::None));
        assert!(matches!(handle(&mut service, &mut activity, &mut rec, &mut nav, Gesture::Press), Transition::Home));
        assert_eq!(rec.test_take_intent(), None);
    }
}
