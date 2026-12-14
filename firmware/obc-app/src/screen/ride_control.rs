//! The Paused page: the pause sign in the title bar, and the ride so far as a stat ledger over the
//! Resume, Finish and Discard buttons.
//!
//! Resume is not guarded and fires on a press. Finish and Discard are irreversible, so they fire
//! only on a completed hold, and their row fills as the rider holds Select. Back resumes.

use embedded_graphics::prelude::Point;
use obc_render::{
    rect,
    text::{Font, TextAlign},
    Surface,
};

use super::vocab::fmt::{dist_unit, distance_figure, duration_hms, integer};
use crate::activity::Mode;
use crate::input::Gesture;
use crate::Msg;
use crate::RecorderIntent;

use super::vocab::card::{ActionRows, CardEvent};
use super::vocab::chrome::title_frame;
use super::vocab::marquee::fit;
use super::vocab::rows::{ledger_row, Guard, GuardedRowsGeometry, MenuItem};
use super::{palette, Ctx, Render, Transition};

/// The ride-so-far ledger: three caption/value rows under the title bar.
const ROWS_TOP: i32 = 44;
const ROW_PITCH: i32 = 42;

/// The option rows: sized so three rows end just above the bottom frame margin.
const OPTIONS_TOP: i32 = 171;
const OPTION_ROW_H: i32 = 39;
const OPTION_GAP: i32 = 6;

/// The pause sign in the title bar: two bars, and the title after them.
const PAUSE_X: i32 = 17;
const PAUSE_BAR_W: i32 = 5;
const PAUSE_BAR_GAP: i32 = 4;
const PAUSE_TITLE_X: i32 = 42;

/// Per-row guard flags. Finish and Discard are irreversible.
const GUARDS: [Guard; 3] = [Guard::Press, Guard::Hold, Guard::HoldLoses];

const FINISH: usize = 1;
const DISCARD: usize = 2;

#[derive(Debug, Default)]
pub struct RideControl {
    rows: ActionRows,
}

impl RideControl {
    pub fn new() -> Self {
        RideControl { rows: ActionRows::new(0) }
    }

    /// True when the highlighted row fills for a hold, which makes the app repaint that fill.
    pub fn selection_is_guarded(&self) -> bool {
        self.rows.selection_is_guarded(&GUARDS)
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match self.rows.handle(g, &GUARDS) {
            CardEvent::Activate(FINISH) => end_ride(cx, RecorderIntent::Save),
            CardEvent::Activate(DISCARD) => end_ride(cx, RecorderIntent::Discard),
            CardEvent::Activate(_) | CardEvent::Dismiss => {
                cx.activity.mode = Mode::Riding;
                Transition::Pop
            }
            CardEvent::None => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        title_frame(cv, w, h, "", "");
        for i in 0..2 {
            cv.fill(rect(PAUSE_X + i * (PAUSE_BAR_W + PAUSE_BAR_GAP), 14, PAUSE_BAR_W, 17), BAR_TEXT);
        }
        let title = fit(rx.t(Msg::RideControlTitle), w - 14 - PAUSE_TITLE_X, Font::Body);
        cv.text(&title, Point::new(PAUSE_TITLE_X, 8), Font::Body, TextAlign::Left, BAR_TEXT);

        let units = rx.settings.units;
        let ride = rx.recorder;
        let time = duration_hms(ride.moving_s());
        let dist = distance_figure(units.dist(ride.ridden_m() / 1000.0));
        let climb = integer(units.elev(ride.climb_m()) as u32);

        let rows: [(&str, &str, &str, Option<bool>); 3] = [
            (rx.t(Msg::RideControlRideTime), &time, "", None),
            (rx.t(Msg::RideControlDistance), &dist, dist_unit(units), None),
            (rx.t(Msg::RideControlClimb), &climb, units.elev_label(), Some(true)),
        ];
        for (i, (caption, value, unit, arrow)) in rows.iter().enumerate() {
            let y = ROWS_TOP + i as i32 * ROW_PITCH;
            ledger_row(cv, w, y, caption, value, unit, *arrow);
            if i + 1 < rows.len() {
                cv.hline(16, y + ROW_PITCH - 4, w - 32, RULE);
            }
        }

        let geo = GuardedRowsGeometry::panel(w, OPTIONS_TOP, OPTION_ROW_H, OPTION_GAP);
        let items = [
            MenuItem { label: rx.t(Msg::RideControlResume), guard: GUARDS[0] },
            MenuItem { label: rx.t(Msg::RideControlFinish), guard: GUARDS[1] },
            MenuItem { label: rx.t(Msg::RideControlDiscard), guard: GUARDS[2] },
        ];
        self.rows.draw(cv, &items, rx.hold_progress, geo);
    }
}

/// Close the ride: name the disposition to Recorder, go idle, clear the route, and return home. The
/// Paused page's Finish and Discard and the arrival view's Finish ride all end here, each on a
/// completed hold, so the hold-done cue is raised here. The session does not end here. Recorder
/// closes it when the store confirms the close, so a finalize that fails leaves a ride the rider
/// can still finish.
pub(super) fn end_ride(cx: &mut Ctx, intent: RecorderIntent) -> Transition {
    cx.cues.raise(obc_ports::Cue::HoldDone);
    cx.recorder.request(intent);
    cx.activity.mode = Mode::Idle;
    cx.navigator.note_ride_end();
    cx.navigator.set_active_route(None);
    Transition::Home
}
