//! The "route already active" prompt, shown when a new route is picked mid-ride. Loading a route
//! while tracking is ambiguous: keep recording and re-navigate, or save and begin fresh. Keep
//! recording keeps the session and changes only the navigated route, Start new ride saves the
//! current track and starts a new session, and Cancel returns. The two answers are rows that say
//! what each does under its name.
//!
//! The same screen serves the route that arrives over BLE mid-ride: the `received` constructor
//! retitles it and arms the auto-close of the popups. The two roles have identical semantics, so
//! the screen is parameterized instead of forked.

use obc_render::{
    rect,
    text::{Font, TextAlign},
    Surface,
};

use crate::activity::Mode;
use crate::card_scheduler::CardPermit;
use crate::input::Gesture;
use crate::Msg;

use super::route_received::{popup_expired, popup_tick};
use super::vocab::card::{ActionRows, CardEvent};
use super::vocab::chrome::{at_cap, fit_font, title_frame, TITLE_BAR_H};
use super::vocab::rows::{
    draw_guarded_rows, option_font, option_row, Guard, GuardedRowsGeometry, MenuItem, ROW_X, TEXT_DX,
};
use super::{palette, Ctx, MapScreen, Render, Screen, ScreenTick, Transition};

/// Per-row guards. Start new ride needs a hold, and nothing is lost.
const GUARDS: [Guard; 3] = [Guard::Press, Guard::Hold, Guard::Press];

const SWAP: usize = 0;
const FINISH_NEW: usize = 1;
const CANCEL: usize = 2;

/// The picked route's durable identity. Each action resolves it against the current catalog.
#[derive(Debug)]
pub struct RouteSwapScreen {
    pending: crate::CatalogObjectId,
    actions: ActionRows,
    /// `Some(opened_ms)` for the host-pushed prompt, which auto-closes. `None` for the manual
    /// prompt, which waits for the rider.
    received_ms: Option<u32>,
}

impl RouteSwapScreen {
    /// The manual prompt: the rider picked `pending` from the Route menu mid-ride.
    pub fn new(pending: crate::CatalogObjectId) -> Self {
        RouteSwapScreen { pending, actions: ActionRows::new(0), received_ms: None }
    }

    /// The host-pushed prompt for a route that arrived over BLE mid-ride, opened at `now_ms`.
    /// Only the framing and the timeout differ from the manual prompt.
    pub(crate) fn received(_permit: CardPermit, pending: crate::CatalogObjectId, now_ms: u32) -> Self {
        RouteSwapScreen { pending, actions: ActionRows::new(0), received_ms: Some(now_ms) }
    }

    /// True for the host-pushed popup, which the app's popup rules treat differently.
    pub(crate) fn is_received(&self) -> bool {
        self.received_ms.is_some()
    }

    /// Always `false` for the manual prompt, which waits for the rider.
    pub(crate) fn expired(&self, now_ms: u32) -> bool {
        self.received_ms.is_some_and(|t| popup_expired(t, now_ms))
    }

    pub(crate) fn tick_timers(&mut self, now_ms: u32) -> ScreenTick {
        match self.received_ms {
            Some(t) => popup_tick(t, now_ms),
            None => ScreenTick::idle(),
        }
    }

    /// True when the highlighted row fills for a hold, which makes the app repaint that fill.
    pub fn selection_is_guarded(&self) -> bool {
        self.actions.selection_is_guarded(&GUARDS)
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match self.actions.handle(g, &GUARDS) {
            // Swap keeps the session: nothing is named to Recorder.
            CardEvent::Activate(SWAP) => self.swap_route(cx),
            CardEvent::Activate(FINISH_NEW) => {
                // The picked route vanished, so do not finalise the ride for a swap that cannot
                // happen any more.
                if !cx.route_available(self.pending) {
                    return Transition::Pop;
                }
                // Recorder opens the new session only after the store answered for the old one.
                cx.recorder.save_and_restart();
                self.swap_route(cx)
            }
            CardEvent::Activate(CANCEL) | CardEvent::Dismiss => Transition::Pop,
            CardEvent::Activate(_) | CardEvent::None => Transition::None,
        }
    }

    /// Point navigation at the picked route and drop onto the riding Map. A pick that vanished or
    /// is unavailable cancels.
    fn swap_route(&self, cx: &mut Ctx) -> Transition {
        if !cx.route_available(self.pending) {
            return Transition::Pop;
        }
        let route = cx.route(self.pending).expect("the route was resolved");
        let (lon, lat) = (route.start_lon, route.start_lat);
        cx.state.enter_riding_view(lon, lat);
        cx.activity.mode = Mode::Riding;
        cx.navigator.load_route(self.pending);
        Transition::Root(Screen::Map(MapScreen::new()))
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);

        // The received prompt leads with the name of the arriving route, because the rider did
        // not pick it. The manual prompt states the ride instead.
        let title =
            if self.is_received() { rx.t(Msg::RouteSwapReceivedTitle) } else { rx.t(Msg::RouteSwapActiveTitle) };
        title_frame(cv, w, h, title, "");
        let route = rx.route(self.pending);
        let room = w - 24;
        let lead = match (self.is_received(), route) {
            (false, _) => rx.t(Msg::RouteSwapRecording),
            (true, Some(route)) => route.name.as_str(),
            (true, None) => rx.t(Msg::RouteSwapRouteRemoved),
        };
        let font = fit_font(lead, room, &[Font::Body, Font::Label]);
        let row = rect(12, LEAD_CAP - font.cap_top() as i32, room, font.line_height() as i32);
        let lead = rx.marquee.fit(lead, room, font, Some(row));
        at_cap(cv, &lead, w / 2, LEAD_CAP, font, TextAlign::Center, INK);
        if let Some(route) = route {
            let stats = super::route_received::route_stats(route);
            at_cap(cv, &stats, w / 2, STATS_CAP, Font::Label, TextAlign::Center, SUBTEXT);
        }

        let row_w = w - 2 * ROW_X;
        let answers = [
            (rx.t(Msg::RouteSwapSwap), rx.t(Msg::RouteSwapSwapHint)),
            (rx.t(Msg::RouteSwapFinishNew), rx.t(Msg::RouteSwapFinishHint)),
        ];
        let font = option_font(row_w, &[(answers[0].0, TEXT_DX), (answers[1].0, TEXT_DX)]);
        let selected = self.actions.selected();
        for (i, (label, hint)) in answers.into_iter().enumerate() {
            let area = rect(ROW_X, ANSWERS_TOP + i as i32 * ANSWER_PITCH, row_w, ANSWER_H);
            option_row(cv, area, (label, font), Some(hint), TEXT_DX, i == selected, GUARDS[i], rx.hold_progress);
        }
        let geo = GuardedRowsGeometry::panel(w, CANCEL_TOP, CANCEL_H, 0);
        let items = [MenuItem { label: rx.t(Msg::ExitCancel), guard: GUARDS[CANCEL] }];
        draw_guarded_rows(cv, &items, selected.wrapping_sub(CANCEL), rx.hold_progress, geo);
    }
}

/// The card's layout, top down: the lead line, the stats, the two answers, and Cancel.
const LEAD_CAP: i32 = TITLE_BAR_H + 13;
const STATS_CAP: i32 = TITLE_BAR_H + 43;
const ANSWERS_TOP: i32 = TITLE_BAR_H + 74;
const ANSWER_H: i32 = 62;
const ANSWER_PITCH: i32 = 71;
const CANCEL_TOP: i32 = TITLE_BAR_H + 227;
const CANCEL_H: i32 = 37;
