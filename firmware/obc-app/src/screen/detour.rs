//! The Detour flow: pick a rejoin point on the active route, let the host plan an A* detour around
//! the skipped span, preview the detour's shape and cost, and commit a full-splice derived route.
//!
//! [`DetourScreen`] is the Up/Down-stepped rejoin chooser. It streams only the highlighted
//! interval, fits a local north-up camera, and Hold toggles a rejoin-inspection camera. Press posts
//! a plan request and pushes the shared planning spinner. [`DetourPreviewScreen`] draws the planned
//! detour over the map with its extra distance and climb; Press commits the splice, and Back cancels
//! back to the chooser with the steps intact.
//!
//! The chooser holds no route geometry: only the entry anchor, the step count, the inspection zoom
//! state, and one prepared coordinate and bounds record.

use core::fmt::Write as _;

use embedded_graphics::{draw_target::DrawTarget, prelude::Point, primitives::Rectangle};
use obc_map_scene::{cos_lat, BBox};
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Canvas, Surface, Viewport,
};

use crate::activity::DetourRequest;
use crate::app::{MAX_ZOOM, MIN_ZOOM, ZOOM_STEP};
use crate::host::DetourPreview;
use crate::input::Gesture;
use crate::navigator::NavigatorIntent;
use crate::navigator::RouteState;
use crate::settings::Language;
use crate::Msg;

use super::map::{draw_map_scene, DetourMapOverlay};
use super::nav_route::NavPlanningScreen;
use super::palette::*;
use super::vocab::chrome::wrapped;
use super::vocab::fmt::{elevation_delta, write_distance_split};
use super::vocab::rows::{self, Guard};
use super::{Ctx, Prepare, Render, RenderFrame, Screen, Transition};

/// One Up/Down step changes the requested along-route rejoin distance by 100 m. A detour is for
/// nearby closures and trail problems, so fine control matters more than spanning many kilometres.
/// The route-end clamp still shows and commits the exact remainder.
pub(crate) const DETOUR_STEP_M: u32 = 100;
/// The minimum rejoin distance. Below it the corridor's endpoint-exemption discs swallow the whole
/// span and a detour would only re-follow the route, so the chooser refuses shorter spans.
pub(crate) const MIN_DETOUR_M: u32 = obc_route::MIN_DETOUR_SPAN_M;
/// The chooser's lower step bound, in steps.
const MIN_STEPS: u16 = MIN_DETOUR_M.div_ceil(DETOUR_STEP_M) as u16;
/// Enter inspection at about 2.5 times the overview scale: enough to resolve the candidate's local
/// junction without making the Hold transition disorienting.
const INSPECT_MIN_EXP: i8 = -2;
const INSPECT_ENTRY_EXP: i8 = 5;
const INSPECT_MAX_EXP: i8 = 13;
const INSPECT_ENTRY_LEVEL: u8 = (INSPECT_ENTRY_EXP - INSPECT_MIN_EXP + 1) as u8;
const INSPECT_MAX_LEVEL: u8 = (INSPECT_MAX_EXP - INSPECT_MIN_EXP + 1) as u8;
const HUD_H: i32 = 116;
const HUD_MARGIN: i32 = 10;
const FIT_MARGIN: f32 = 24.0;
/// The sheet's button: its inset inside the sheet, its top and its height.
const BUTTON_DX: i32 = 11;
const BUTTON_DY: i32 = 76;
const BUTTON_H: i32 = 31;

/// The floating sheet both Detour screens draw over the map: the box a settlement name keeps off.
fn hud_box(w: i32, h: i32) -> Rectangle {
    rect(HUD_MARGIN, h - HUD_H - HUD_MARGIN, w - 2 * HUD_MARGIN, HUD_H)
}

/// Draw the floating sheet and return its left edge, top and width.
fn draw_sheet(cv: &mut impl Surface, w: i32, h: i32) -> (i32, i32, i32) {
    let sheet = hud_box(w, h);
    cv.round(sheet, 6, PARCHMENT);
    cv.round_outline(sheet, 6, INK);
    (sheet.top_left.x, sheet.top_left.y, sheet.size.width as i32)
}

/// The sheet's one button, which acts on Select. A button that cannot act now has no face.
fn draw_button(cv: &mut impl Surface, (x, y, w): (i32, i32, i32), label: &str, live: bool) {
    let area = rect(x + BUTTON_DX, y + BUTTON_DY, w - 2 * BUTTON_DX, BUTTON_H);
    rows::action_row(cv, area, label, None, live, live, Guard::Press, 0.0);
}

/// Draw `s` with its capitals' top at `cap_top`.
fn text_at_cap(cv: &mut impl Surface, s: &str, x: i32, cap_top: i32, font: Font, align: TextAlign, ink: u16) {
    cv.text(s, Point::new(x, cap_top - font.cap_top() as i32), font, align, ink);
}

/// Draw `s` with its baseline at `bottom`, the row under its capitals.
fn text_on_base(cv: &mut impl Surface, s: &str, x: i32, bottom: i32, font: Font, align: TextAlign, ink: u16) {
    cv.text(s, Point::new(x, bottom - font.cap_bottom() as i32), font, align, ink);
}

/// The chooser's step mark: a minus, or a plus with `plus`. It is solid while a step that way is
/// possible and an olive outline at the limit.
fn draw_step_mark(cv: &mut impl Surface, x: i32, cy: i32, plus: bool, open: bool) {
    let mut bars: heapless::Vec<Rectangle, 2> = heapless::Vec::new();
    let _ = bars.push(rect(x, cy - 3, 21, 6));
    if plus {
        let _ = bars.push(rect(x + 8, cy - 11, 5, 21));
    }
    for bar in &bars {
        cv.fill(*bar, if open { SUBTEXT } else { INK });
    }
    if open {
        for bar in &bars {
            cv.fill(
                rect(bar.top_left.x + 1, bar.top_left.y + 1, bar.size.width as i32 - 2, bar.size.height as i32 - 2),
                PARCHMENT,
            );
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct PreparedDetour {
    target_m: u32,
    candidate: (i32, i32),
    bounds: BBox,
}

/// Screen-local chooser state: the entry anchor, the step count, the inspection zoom state, and
/// one prepared coordinate and bounds record. `Copy`, so the planned-answer router can lift the
/// request context into the preview screen without a back-channel.
#[derive(Debug, Clone, Copy)]
pub struct DetourScreen {
    route: Option<crate::CatalogObjectId>,
    start_m: u32,
    total_m: u32,
    steps: u16,
    /// `0` is overview and distance adjustment; `1..=INSPECT_MAX_LEVEL` is rejoin inspection.
    /// Level one starts two zoom steps wider than the fitted overview, and higher levels move in.
    inspect_level: u8,
    prepared: Option<PreparedDetour>,
}

/// Whether the rejoin chooser can be entered at all: a ride is being recorded, the map carries a
/// nav graph, a route is active, and the rider is on it. The chooser's own
/// [`available`](DetourScreen::available) is this plus the two facts only an open chooser has.
///
/// It exists because the [ride context](super::context_drawer) draws a Detour row that opens the
/// chooser, and a row whose availability disagreed with its destination's would be an enabled door
/// onto an inert screen.
pub(crate) fn reachable(navigation: &RouteState, recording: bool, has_nav_graph: bool) -> bool {
    recording && has_nav_graph && navigation.active_route.is_some() && !navigation.off_route
}

impl DetourScreen {
    pub fn new(navigation: &RouteState) -> Self {
        DetourScreen {
            route: navigation.active_route,
            start_m: navigation.progress_m,
            total_m: navigation.route_total_m,
            steps: MIN_STEPS,
            inspect_level: 0,
            prepared: None,
        }
    }

    pub(crate) fn invalidate_geometry(&mut self) {
        self.prepared = None;
    }

    fn actual_detour_m(&self) -> Option<u32> {
        let remaining = self.total_m.saturating_sub(self.start_m);
        (remaining >= MIN_DETOUR_M).then_some((self.steps as u32).saturating_mul(DETOUR_STEP_M).min(remaining))
    }

    /// The step count that reaches the route's end, so a step past it would ask for no more.
    fn max_steps(&self) -> u16 {
        let remaining = self.total_m.saturating_sub(self.start_m);
        remaining.div_ceil(DETOUR_STEP_M).clamp(MIN_STEPS as u32, u16::MAX as u32) as u16
    }

    fn target_m(&self) -> Option<u32> {
        self.actual_detour_m().map(|d| self.start_m.saturating_add(d).min(self.total_m))
    }

    fn inspecting(&self) -> bool {
        self.inspect_level != 0
    }

    fn inspect_zoom(&self) -> f32 {
        let exponent = INSPECT_MIN_EXP + self.inspect_level.saturating_sub(1) as i8;
        let mut zoom = 1.0;
        if exponent >= 0 {
            for _ in 0..exponent {
                zoom *= ZOOM_STEP;
            }
        } else {
            for _ in exponent..0 {
                zoom /= ZOOM_STEP;
            }
        }
        zoom
    }

    /// Whether this chooser can act: the shared entry conditions ([`reachable`]) plus the two facts
    /// only an open chooser has, that its own route is still the active one and that a span
    /// has resolved.
    fn available(&self, navigation: &RouteState, recording: bool, has_nav_graph: bool) -> bool {
        reachable(navigation, recording, has_nav_graph)
            && navigation.active_route == self.route
            && self.actual_detour_m().is_some()
    }

    /// Move the selected stretch's start to the latest matched rider progress, keeping the step
    /// count. This keeps the HUD distance, the prepared ink and the Press aligned while the rider
    /// keeps moving with the chooser open.
    fn refresh_anchor(&mut self, navigation: &RouteState) {
        if navigation.active_route == self.route
            && (navigation.progress_m != self.start_m || navigation.route_total_m != self.total_m)
        {
            self.start_m = navigation.progress_m;
            self.total_m = navigation.route_total_m;
            self.prepared = None;
        }
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        self.refresh_anchor(cx.navigator.route_state());
        let available = self.available(cx.navigator.route_state(), cx.recorder.recording(), cx.state.has_nav_graph);
        match g {
            Gesture::Step(n) if available && self.inspecting() => {
                let next = (self.inspect_level as i32).saturating_add(n).clamp(1, INSPECT_MAX_LEVEL as i32);
                self.inspect_level = next as u8;
                Transition::None
            }
            Gesture::Step(n) if available => {
                let next = (self.steps as i32).saturating_add(n).clamp(MIN_STEPS as i32, self.max_steps() as i32);
                self.steps = next as u16;
                self.prepared = None;
                Transition::None
            }
            Gesture::Press if available => {
                // Derive from the current step count, never from `prepared`, which can still
                // describe the previous frame when Step and Press arrive in one input drain. The
                // request freezes the anchor at this instant; the host owns the `RouteReader` and
                // resolves the rejoin coordinate itself.
                if let (Some(route), Some(target), Some(fix)) = (self.route, self.target_m(), cx.state.user_fix) {
                    cx.navigator.admit_intent(NavigatorIntent::PlanDetour(DetourRequest {
                        route,
                        from: (fix.lon, fix.lat),
                        progress_m: self.start_m,
                        target_m: target,
                        leg: obc_route::Leg::Detour,
                    }));
                    // Push rather than Replace, so Back from the spinner or the preview returns
                    // here with the steps intact.
                    Transition::Push(Screen::NavPlanning(NavPlanningScreen::detour()))
                } else {
                    Transition::None
                }
            }
            // Toggle between the overview and a candidate-centred inspection camera, without
            // changing the selection.
            Gesture::Hold if available => {
                self.inspect_level = if self.inspecting() { 0 } else { INSPECT_ENTRY_LEVEL };
                Transition::None
            }
            // Cancel restores the riding view without planning anything, and without changing the
            // progress, the session or the mode.
            Gesture::Back => Transition::Pop,
            Gesture::Step(_) | Gesture::Press | Gesture::Hold | Gesture::BackHold => Transition::None,
        }
    }

    pub fn prepare(&mut self, px: &mut Prepare) {
        if px.active_route == self.route && (px.progress_m != self.start_m || px.route_total_m != self.total_m) {
            self.start_m = px.progress_m;
            self.total_m = px.route_total_m;
            self.prepared = None;
        }
        let Some(target_m) = self.target_m() else {
            self.prepared = None;
            return;
        };
        if self.prepared.is_some_and(|p| p.target_m == target_m) {
            return;
        }
        let Some(route) = px.route else {
            self.prepared = None;
            return;
        };
        let Some(candidate) = route.position_at(target_m) else {
            self.prepared = None;
            return;
        };
        let mut bounds =
            BBox { min_lon: candidate.lon, min_lat: candidate.lat, max_lon: candidate.lon, max_lat: candidate.lat };
        route.visit_points_between(self.start_m, target_m, |pts| {
            for &(lon, lat) in pts {
                extend_bounds(&mut bounds, lon, lat);
            }
        });
        if let Some(fix) = px.user_fix {
            extend_bounds(&mut bounds, fix.lon, fix.lat);
        }
        self.prepared = Some(PreparedDetour { target_m, candidate: (candidate.lon, candidate.lat), bounds });
    }

    pub fn draw<D, F>(&self, cv: &mut Canvas<D, F>, rx: &mut RenderFrame<'_, '_>)
    where
        D: DrawTarget,
        F: Fn(u16) -> D::Color,
    {
        let selected = self.prepared.filter(|_| self.available(rx.navigation, rx.recording, rx.state.has_nav_graph));
        let vp = selected.map_or_else(
            || rx.state.viewport(rx.w as f32, rx.h as f32),
            |p| {
                let overview = fit_viewport(rx.w, rx.h, p.bounds);
                if self.inspecting() {
                    inspect_viewport(rx.w, rx.h, p.candidate, overview.zoom, self.inspect_zoom())
                } else {
                    overview
                }
            },
        );
        let overlay = selected.map(|p| DetourMapOverlay {
            start_m: self.start_m,
            end_m: p.target_m,
            candidate: p.candidate,
            detour: &[],
        });
        let _ = draw_map_scene(cv, rx, &vp, overlay, &[hud_box(rx.w, rx.h)]);
        self.draw_hud(cv, rx);
    }

    fn draw_hud(&self, cv: &mut impl Surface, rx: &Render) {
        let (x, y, w) = draw_sheet(cv, rx.w, rx.h);
        let title = if self.inspecting() { rx.t(Msg::RideContextInspectRejoin) } else { rx.t(Msg::DetourRejoinPoint) };
        text_at_cap(cv, title, rx.w / 2, y + 7, Font::Label, TextAlign::Center, SUBTEXT);

        let status = if self.route.is_none() || rx.navigation.active_route != self.route {
            Err(rx.t(Msg::RideContextNoRoute))
        } else if !rx.state.has_nav_graph {
            Err(rx.t(Msg::RideContextNoNav))
        } else if rx.navigation.off_route {
            Err(rx.t(Msg::RideContextOffRoute))
        } else if let Some(m) = self.actual_detour_m() {
            Ok(m)
        } else {
            Err(rx.t(Msg::RideContextRouteEnd))
        };
        let live = status.is_ok();
        match status {
            Ok(m) => {
                draw_step_mark(cv, x + 13, y + 43, false, self.steps <= MIN_STEPS);
                draw_step_mark(cv, x + w - 34, y + 43, true, self.steps >= self.max_steps());
                let reach_m = self.total_m.saturating_sub(self.start_m);
                draw_rejoin_distance(cv, rx, m, reach_m, rx.w / 2, y + 52, w - 76);
            }
            Err(msg) => {
                let top = y + 36 - Font::Label.cap_top() as i32;
                wrapped(cv, msg, rx.w / 2, top, w - 26, Font::Label, WARNING);
            }
        }
        draw_button(cv, (x, y, w), rx.t(Msg::DetourPreview), live);
    }
}

/// A distance as its figure and unit, for example "600 m".
fn distance_figure(m: u32, rx: &Render) -> heapless::String<12> {
    let mut figure = heapless::String::new();
    let mut value: heapless::String<8> = heapless::String::new();
    let unit = write_distance_split(&mut value, m, rx.settings.units);
    let _ = write!(figure, "{value} {unit}");
    figure
}

/// The rejoin distance `m` centred on `cx` with its baseline at `bottom`: the figure, then the olive
/// word that says it is ahead. The font and the word fit the widest figure up to `reach_m`, the
/// farthest step, so neither changes while the rider steps: Display with the word, else Body with
/// the word, else Display alone. English metric fits each figure on its own, the approved layout.
fn draw_rejoin_distance(cv: &mut impl Surface, rx: &Render, m: u32, reach_m: u32, cx: i32, bottom: i32, room: i32) {
    const GAP: i32 = 5;
    let figure = distance_figure(m, rx);
    let widest = if rx.settings.language == Language::En && !rx.settings.units.is_imperial() {
        figure.clone()
    } else {
        // A figure widens with its value inside one unit, so the widest is the farthest step or
        // the last one before the unit changes: 999 m, or the last feet below a mile.
        [reach_m, reach_m.min(999), reach_m.min(1609)]
            .into_iter()
            .map(|m| distance_figure(m, rx))
            .max_by_key(|f| f.chars().count())
            .unwrap_or_default()
    };
    let ahead = rx.t(Msg::DetourAhead);
    let width = |figure: &str, font: Font, word: &str| {
        let word_w = if word.is_empty() { 0 } else { GAP + text_width(word, Font::Caption) as i32 };
        text_width(figure, font) as i32 + word_w
    };
    let (font, word) = [(Font::Display, ahead), (Font::Body, ahead)]
        .into_iter()
        .find(|(font, word)| width(&widest, *font, word) <= room)
        .unwrap_or((Font::Display, ""));
    let left = cx - width(&figure, font, word) / 2;
    text_on_base(cv, &figure, left, bottom, font, TextAlign::Left, INK);
    if !word.is_empty() {
        let word_x = left + text_width(&figure, font) as i32 + GAP;
        text_on_base(cv, word, word_x, bottom - 2, Font::Caption, TextAlign::Left, SUBTEXT);
    }
}

/// The planned-detour preview: the skipped span and the detour's decimated polyline over a fitted
/// map, with the extra distance and the climb change. Press commits the splice and Back cancels
/// to the chooser. The figures and the polyline describe the plan frozen at the chooser's Press;
/// the anchor is deliberately not re-derived here.
#[derive(Debug, Clone, Copy)]
pub struct DetourPreviewScreen {
    route: Option<crate::CatalogObjectId>,
    /// The frozen anchor, which is the chooser's `start_m` at Press: the splice seam the commit
    /// handler re-anchors the matcher at.
    anchor_m: u32,
    /// The chosen rejoin distance, for the skipped-span overlay and the staleness checks.
    target_m: u32,
    /// Where the plan rejoins: `target_m`, or farther when the approach was trimmed. The climb
    /// figure's replaced span is `[anchor_m, rejoin_m]`, so it prices exactly the swap the distance
    /// figure does. The overlay keeps drawing the chosen span, which is what the rider picked.
    rejoin_m: u32,
    /// The plan's cost delta in metres, signed.
    cost_delta_m: i32,
    /// The planned detour's own ascent, or `None` when the terrain never answered for it.
    detour_ascent_m: Option<u32>,
    /// Whether the original route carries elevation, read once in [`prepare`](Self::prepare) off
    /// the streamed route. The climb figure needs both sides, so either side missing renders
    /// `--`.
    route_has_elevation: bool,
    /// Press posted the commit, so further presses are no-ops while the host works.
    committing: bool,
    /// The commit failed on the host, so the old route is untouched. Shown inline on the HUD.
    error: bool,
    prepared: Option<PreparedDetour>,
}

impl DetourPreviewScreen {
    /// The preview for a completed plan: the request context lifted from the chooser still on the
    /// stack below, and the figures from the host's [`DetourPreview`] answer.
    pub(crate) fn new(chooser: &DetourScreen, preview: DetourPreview) -> Self {
        let target_m = chooser.target_m().unwrap_or(chooser.total_m);
        DetourPreviewScreen {
            route: chooser.route,
            anchor_m: chooser.start_m,
            target_m,
            // A trim only moves the rejoin forward, so clamp and the replaced span can never read
            // backwards.
            rejoin_m: preview.rejoin_m.max(target_m),
            cost_delta_m: preview.cost_delta_m,
            detour_ascent_m: preview.ascent_m,
            route_has_elevation: false,
            committing: false,
            error: false,
            prepared: None,
        }
    }

    pub(crate) fn invalidate_geometry(&mut self) {
        self.prepared = None;
        self.route_has_elevation = false;
    }

    /// The frozen splice-seam anchor the commit handler queues the matcher re-anchor at.
    pub(crate) fn anchor_m(&self) -> u32 {
        self.anchor_m
    }

    /// Mark the commit failed: stay up, show the inline error, and allow another Press or Back.
    pub(crate) fn set_commit_failed(&mut self) {
        self.committing = false;
        self.error = true;
    }

    /// The plan went stale under the preview: its route vanished or swapped, or the rider rode past
    /// the rejoin point or went off-route. The commit itself is safe under drift, because the splice
    /// uses the frozen anchor and the matcher re-locks from the live fix, so staleness only gates
    /// starting one.
    fn stale(&self, navigation: &RouteState) -> bool {
        self.route.is_none()
            || navigation.active_route != self.route
            || navigation.off_route
            || navigation.progress_m >= self.target_m
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        if self.stale(cx.navigator.route_state()) {
            // Cancel out to the chooser, which re-anchors to live progress. The host drops the
            // held detour bytes.
            cx.navigator.admit_intent(NavigatorIntent::CancelDetour);
            return Transition::Pop;
        }
        match g {
            Gesture::Press if !self.committing => {
                cx.navigator.admit_intent(NavigatorIntent::CommitDetour);
                self.committing = true;
                self.error = false;
                Transition::None
            }
            Gesture::Back => {
                cx.navigator.admit_intent(NavigatorIntent::CancelDetour);
                Transition::Pop
            }
            _ => Transition::None,
        }
    }

    pub fn prepare(&mut self, px: &mut Prepare) {
        if self.prepared.is_some() {
            return;
        }
        let Some(route) = px.route else { return };
        // The other half of the climb figure's elevation gate, read here with the streamed route
        // in hand rather than at draw time.
        self.route_has_elevation = route.has_elevation();
        let Some(candidate) = route.position_at(self.target_m) else { return };
        let mut bounds =
            BBox { min_lon: candidate.lon, min_lat: candidate.lat, max_lon: candidate.lon, max_lat: candidate.lat };
        route.visit_points_between(self.anchor_m, self.target_m, |pts| {
            for &(lon, lat) in pts {
                extend_bounds(&mut bounds, lon, lat);
            }
        });
        for &(lon, lat) in px.detour_preview {
            extend_bounds(&mut bounds, lon, lat);
        }
        if let Some(fix) = px.user_fix {
            extend_bounds(&mut bounds, fix.lon, fix.lat);
        }
        self.prepared =
            Some(PreparedDetour { target_m: self.target_m, candidate: (candidate.lon, candidate.lat), bounds });
    }

    pub fn draw<D, F>(&self, cv: &mut Canvas<D, F>, rx: &mut RenderFrame<'_, '_>)
    where
        D: DrawTarget,
        F: Fn(u16) -> D::Color,
    {
        let vp = self
            .prepared
            .map_or_else(|| rx.state.viewport(rx.w as f32, rx.h as f32), |p| fit_viewport(rx.w, rx.h, p.bounds));
        let overlay = self.prepared.map(|p| DetourMapOverlay {
            start_m: self.anchor_m,
            end_m: p.target_m,
            candidate: p.candidate,
            detour: rx.detour_preview,
        });
        let _ = draw_map_scene(cv, rx, &vp, overlay, &[hud_box(rx.w, rx.h)]);
        self.draw_hud(cv, rx);
    }

    fn draw_hud(&self, cv: &mut impl Surface, rx: &Render) {
        let (x, y, w) = draw_sheet(cv, rx.w, rx.h);
        // The legend: the replaced stretch of the route and the detour, in the colours the map
        // draws them in.
        cv.fill(rect(x + 12, y + 10, 20, 6), ROUTE);
        cv.fill(rect(x + 12, y + 12, 20, 2), WARNING);
        text_at_cap(cv, rx.t(Msg::DetourRoute), x + 37, y + 6, Font::Caption, TextAlign::Left, INK);
        cv.fill(rect(x + 114, y + 10, 20, 6), DETOUR);
        text_at_cap(cv, rx.t(Msg::DetourDetour), x + 139, y + 6, Font::Caption, TextAlign::Left, INK);

        if self.error {
            // The failure takes the place of both figures, because it can need two lines.
            wrapped(cv, rx.t(Msg::DetourCommitFailed), rx.w / 2, y + 26, w - 26, Font::Label, WARNING);
        } else {
            let mut line: heapless::String<32> = heapless::String::new();
            let mut value: heapless::String<8> = heapless::String::new();
            let unit = write_distance_split(&mut value, self.cost_delta_m.unsigned_abs(), rx.settings.units);
            let _ = write!(line, "{value} {unit}");
            if self.cost_delta_m != 0 {
                let word = if self.cost_delta_m < 0 { Msg::DetourShorter } else { Msg::DetourLonger };
                let _ = write!(line, " {}", rx.t(word));
            }
            let room = w - 26;
            let font = [Font::Body, Font::Label]
                .into_iter()
                .find(|f| text_width(&line, *f) as i32 <= room)
                .unwrap_or(Font::Caption);
            text_on_base(cv, &line, x + 12, y + 46, font, TextAlign::Left, INK);

            // The climb the detour costs, or dashes when either side of the swap is unknown.
            text_at_cap(cv, rx.t(Msg::DetourClimbChange), x + 13, y + 54, Font::Caption, TextAlign::Left, SUBTEXT);
            let delta = self.climb_delta_m(rx.profile, rx.navigation.route_total_m);
            let climb = elevation_delta(delta, rx.settings.units);
            text_on_base(cv, &climb, x + w - 13, y + 68, Font::Label, TextAlign::Right, INK);
        }

        draw_button(cv, (x, y, w), rx.t(Msg::DetourUse), true);
    }

    /// The climb the detour costs: its own ascent minus the replaced span's, or `None` when either
    /// side of that subtraction is missing.
    ///
    /// The replaced span is `[anchor_m, rejoin_m]`, read through
    /// [`Profile::ascent_between_m`](obc_route::Profile), which is the one lookup the Up-ahead
    /// rows, the `TO CLIMB` tile and the ETA model all share, so this figure cannot drift from
    /// them. Both terms are dead-banded the same way, so the difference is a like-for-like swap.
    fn climb_delta_m(&self, profile: Option<&obc_route::Profile>, route_total_m: u32) -> Option<i32> {
        let detour_m = self.detour_ascent_m?;
        let profile = profile.filter(|_| self.route_has_elevation)?;
        let replaced_m = profile.ascent_between_m(self.anchor_m, self.rejoin_m, route_total_m);
        Some(detour_m as i32 - replaced_m as i32)
    }
}

fn extend_bounds(b: &mut BBox, lon: i32, lat: i32) {
    b.min_lon = b.min_lon.min(lon);
    b.min_lat = b.min_lat.min(lat);
    b.max_lon = b.max_lon.max(lon);
    b.max_lat = b.max_lat.max(lat);
}

/// North-up camera fitting the whole selected path above the bottom HUD, with a fixed pixel
/// margin. The camera is shifted south, so the bounds centre lands in the usable map region rather
/// than behind the panel.
fn fit_viewport(w: i32, h: i32, b: BBox) -> Viewport {
    let cam_lon = b.min_lon + (b.max_lon - b.min_lon) / 2;
    let centre_lat = b.min_lat + (b.max_lat - b.min_lat) / 2;
    let aspect = cos_lat(centre_lat).abs().max(0.01);
    let span_x = (b.max_lon - b.min_lon).unsigned_abs() as f32 * aspect;
    let span_y = (b.max_lat - b.min_lat).unsigned_abs() as f32;
    let usable_w = (w as f32 - 2.0 * FIT_MARGIN).max(1.0);
    let usable_bottom = (h - HUD_H - 2 * HUD_MARGIN) as f32;
    let usable_h = (usable_bottom - FIT_MARGIN).max(1.0);
    let zx = if span_x > 0.0 { usable_w / span_x } else { MAX_ZOOM };
    let zy = if span_y > 0.0 { usable_h / span_y } else { MAX_ZOOM };
    let zoom = zx.min(zy).clamp(MIN_ZOOM, MAX_ZOOM);
    let desired_y = FIT_MARGIN + usable_h / 2.0;
    let cam_lat = centre_lat - ((h as f32 / 2.0 - desired_y) / zoom) as i32;
    Viewport::new(w as f32, h as f32, cam_lon, cam_lat, zoom)
}

/// Candidate-centred north-up camera for the inspection sub-mode. The ring sits at the same usable
/// map-area centre as the overview bounds, so it is never behind the floating HUD.
fn inspect_viewport(w: i32, h: i32, candidate: (i32, i32), overview_zoom: f32, factor: f32) -> Viewport {
    let zoom = (overview_zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    let usable_bottom = (h - HUD_H - 2 * HUD_MARGIN) as f32;
    let usable_h = (usable_bottom - FIT_MARGIN).max(1.0);
    let desired_y = FIT_MARGIN + usable_h / 2.0;
    let cam_lat = candidate.1 - ((h as f32 / 2.0 - desired_y) / zoom) as i32;
    Viewport::new(w as f32, h as f32, candidate.0, cam_lat, zoom)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_core::core_mode::CoreMode;
    use crate::navigator::{NavigatorEffect, NavigatorMachine, PlanFamily, PlannerWork};
    use crate::screen::test_ctx;
    use crate::{Activity, AppState, Settings};
    use obc_ports::Fix;

    fn with_ctx<T>(
        navigation: &mut RouteState,
        rec: &mut crate::RecorderMachine,
        nav: &mut NavigatorMachine,
        f: impl FnOnce(&mut Ctx) -> T,
    ) -> T {
        with_state_ctx(navigation, rec, nav, AppState::new(0, 0, 1.0), f)
    }

    /// A `Ctx` with a nav graph, a fix, and whatever the test staged, over the caller's own
    /// Navigator, so the test can read back the request the screen posted to it.
    fn with_state_ctx<T>(
        navigation: &mut RouteState,
        rec: &mut crate::RecorderMachine,
        nav: &mut NavigatorMachine,
        mut state: AppState,
        f: impl FnOnce(&mut Ctx) -> T,
    ) -> T {
        let mut settings = Settings::default();
        let mut activity = Activity::new(crate::activity::Mode::Riding);
        *nav.route_state_mut() = *navigation;
        let answer = {
            let mut cx = Ctx { navigator: nav, recorder: rec, ..test_ctx(&mut state, &mut activity, &mut settings) };
            f(&mut cx)
        };
        *navigation = *nav.route_state();
        answer
    }

    /// The detour-plan request Navigator holds, taken as an executor would. These tests read the
    /// request rather than the mode, so a scratch `CoreMode` is enough.
    fn drained_detour(nav: &mut NavigatorMachine) -> Option<DetourRequest> {
        match nav.next_plan_effect(PlanFamily::Detour, &mut CoreMode::new()) {
            Some(NavigatorEffect::Acquire { work: PlannerWork::Detour(req), .. }) => Some(req),
            other => {
                assert!(other.is_none(), "the detour arm only ever acquires a detour: {other:?}");
                None
            }
        }
    }

    fn drained_commit(nav: &mut NavigatorMachine) -> bool {
        nav.next_commit_effect().is_some()
    }

    fn nav_state() -> AppState {
        let mut s = AppState::new(0, 0, 1.0);
        s.has_nav_graph = true;
        s.user_fix = Some(Fix { lon: 7_800_000, lat: 48_000_000, course: None, speed_mps: None });
        s
    }

    fn tracking_activity(progress: u32, total: u32) -> RouteState {
        let mut a = RouteState::new();
        a.active_route = Some(2);
        a.progress_m = progress;
        a.route_total_m = total;
        a
    }

    /// A Recorder with a ride open, because the detour screen is only available mid-ride.
    fn recording() -> crate::RecorderMachine {
        let mut rec = crate::RecorderMachine::new();
        rec.test_open();
        rec
    }

    #[test]
    fn candidate_steps_clamp_to_actual_route_remainder() {
        let a = tracking_activity(200, 1_350);
        let mut s = DetourScreen::new(&a);
        assert_eq!(s.actual_detour_m(), Some(600), "opens at the minimum non-degenerate span");
        s.steps = 99;
        assert_eq!(s.actual_detour_m(), Some(1_150));
        assert_eq!(s.target_m(), Some(1_350));
    }

    #[test]
    fn near_end_has_no_rejoin_candidate() {
        // Below MIN_DETOUR_M of remaining route no detour is non-degenerate.
        let mut a = tracking_activity(950, 1_500);
        a.active_route = Some(0);
        assert_eq!(DetourScreen::new(&a).actual_detour_m(), None);
    }

    #[test]
    fn turn_then_press_posts_a_plan_request_and_pushes_planning() {
        let mut rec = recording();
        let mut nav_a = NavigatorMachine::new();
        let mut a = tracking_activity(1_000, 5_000);
        let session = rec.session();
        let mut s = DetourScreen::new(&a);
        with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| {
            assert!(matches!(s.handle(Gesture::Step(2), cx), Transition::None))
        });
        let t = with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| s.handle(Gesture::Press, cx));
        assert!(matches!(t, Transition::Push(Screen::NavPlanning(_))), "Press starts the plan flow");
        let req = drained_detour(&mut nav_a).expect("plan request queued");
        assert_eq!(
            (req.route, req.progress_m, req.target_m),
            (2, 1_000, 1_800),
            "minimum six steps plus two, from the live anchor"
        );
        assert_eq!(req.from, (7_800_000, 48_000_000), "the rider's fix rides the request");
        assert!(!nav_a.pending_seam(), "no floor/seam is installed at Press — only at commit");
        assert_eq!(a.progress_m, 1_000, "progress untouched until the commit re-adopts");
        assert_eq!(rec.session(), session, "same tracking session");
    }

    #[test]
    fn press_without_nav_graph_or_fix_is_guarded() {
        let mut rec = recording();
        let mut nav_a = NavigatorMachine::new();
        let mut a = tracking_activity(1_000, 5_000);
        let mut s = DetourScreen::new(&a);
        // No nav graph, so the screen is unavailable outright.
        assert!(matches!(with_ctx(&mut a, &mut rec, &mut nav_a, |cx| s.handle(Gesture::Press, cx)), Transition::None));
        assert!(drained_detour(&mut nav_a).is_none());
        // A graph but no fix: `available` passes, and the Press guard refuses a garbage start.
        let mut state = nav_state();
        state.user_fix = None;
        assert!(matches!(
            with_state_ctx(&mut a, &mut rec, &mut nav_a, state, |cx| s.handle(Gesture::Press, cx)),
            Transition::None
        ));
        assert!(drained_detour(&mut nav_a).is_none());
    }

    #[test]
    fn back_cancels_to_map_without_any_navigation_change() {
        let mut rec = recording();
        let mut nav_a = NavigatorMachine::new();
        let mut a = tracking_activity(800, 4_000);
        let before = a;
        let mut s = DetourScreen::new(&a);
        with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| {
            let _ = s.handle(Gesture::Step(3), cx);
        });
        let t = with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| s.handle(Gesture::Back, cx));
        assert!(matches!(t, Transition::Pop));
        assert_eq!(a.progress_m, before.progress_m);

        assert!(drained_detour(&mut nav_a).is_none());
    }

    #[test]
    fn route_less_off_route_and_near_end_press_are_guarded() {
        let mut rec = recording();
        let mut nav_end = NavigatorMachine::new();
        let mut nav_off = NavigatorMachine::new();
        let mut nav_route_less = NavigatorMachine::new();
        let mut route_less = tracking_activity(0, 0);
        route_less.active_route = None;
        let mut s = DetourScreen::new(&route_less);
        assert!(matches!(
            with_state_ctx(&mut route_less, &mut rec, &mut nav_route_less, nav_state(), |cx| s
                .handle(Gesture::Press, cx)),
            Transition::None
        ));

        let mut off = tracking_activity(100, 2_000);
        off.off_route = true;
        let mut s = DetourScreen::new(&off);
        assert!(matches!(
            with_state_ctx(&mut off, &mut rec, &mut nav_off, nav_state(), |cx| s.handle(Gesture::Press, cx)),
            Transition::None
        ));

        let mut end = tracking_activity(1_950, 2_000);
        let mut s = DetourScreen::new(&end);
        assert!(matches!(
            with_state_ctx(&mut end, &mut rec, &mut nav_end, nav_state(), |cx| s.handle(Gesture::Press, cx)),
            Transition::None
        ));
        assert!(
            drained_detour(&mut nav_route_less).is_none()
                && drained_detour(&mut nav_off).is_none()
                && drained_detour(&mut nav_end).is_none()
        );
    }

    #[test]
    fn moving_while_open_advances_highlight_and_plan_anchor() {
        let mut rec = recording();
        let mut nav_a = NavigatorMachine::new();
        let mut a = tracking_activity(1_000, 5_000);
        let mut s = DetourScreen::new(&a);
        // The rider advances before a Step, and that input refreshes the live anchor and adds
        // 100 m.
        a.progress_m = 1_200;
        with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| {
            let _ = s.handle(Gesture::Step(1), cx);
        });
        assert_eq!((s.start_m, s.target_m()), (1_200, Some(1_900)));
        // Another 100 m before Press: the request is still a 700 m span, but from 1.3 km.
        a.progress_m = 1_300;
        let t = with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| s.handle(Gesture::Press, cx));
        assert!(matches!(t, Transition::Push(Screen::NavPlanning(_))));
        let req = drained_detour(&mut nav_a).unwrap();
        assert_eq!((req.progress_m, req.target_m), (1_300, 2_000));
    }

    #[test]
    fn hold_toggles_candidate_inspection_and_turn_changes_only_zoom() {
        let mut rec = recording();
        let mut nav_a = NavigatorMachine::new();
        let mut a = tracking_activity(1_000, 5_000);
        let mut s = DetourScreen::new(&a);
        let target = s.target_m();

        assert!(matches!(
            with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| s.handle(Gesture::Hold, cx)),
            Transition::None
        ));
        assert!(s.inspecting());
        assert_eq!(s.inspect_level, INSPECT_ENTRY_LEVEL);
        let entry_zoom = s.inspect_zoom();

        let _ = with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| s.handle(Gesture::Step(-20), cx));
        assert!(s.inspect_zoom() < 1.0, "inspection can zoom a little wider than the fitted overview");
        assert_eq!(s.target_m(), target, "inspection never changes the selected rejoin point");

        let _ = with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| s.handle(Gesture::Step(20), cx));
        assert!(s.inspect_zoom() > entry_zoom, "a Step zooms back in while inspecting");

        let _ = with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| s.handle(Gesture::Hold, cx));
        assert!(!s.inspecting(), "a second Hold returns to the overview");
    }

    #[test]
    fn press_from_inspection_plans_the_unchanged_candidate() {
        let mut rec = recording();
        let mut nav_a = NavigatorMachine::new();
        let mut a = tracking_activity(1_000, 5_000);
        let mut s = DetourScreen::new(&a);
        let target = s.target_m().unwrap();
        let _ = with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| s.handle(Gesture::Hold, cx));
        let _ = with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| s.handle(Gesture::Step(3), cx));

        let t = with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| s.handle(Gesture::Press, cx));
        assert!(matches!(t, Transition::Push(Screen::NavPlanning(_))));
        assert_eq!(drained_detour(&mut nav_a).unwrap().target_m, target);
    }

    fn preview_for(a: &RouteState) -> DetourPreviewScreen {
        preview_with(a, DetourPreview { cost_delta_m: 4_200, total_distance_m: 5_000, rejoin_m: 0, ascent_m: None })
    }

    fn preview_with(a: &RouteState, preview: DetourPreview) -> DetourPreviewScreen {
        DetourPreviewScreen::new(&DetourScreen::new(a), preview)
    }

    fn preview_nav() -> NavigatorMachine {
        let mut nav = NavigatorMachine::new();
        nav.note_answer(PlanFamily::Detour, crate::navigator::PlanPhase::PreviewReady, &mut CoreMode::new());
        nav
    }

    #[test]
    fn preview_press_commits_once_and_back_cancels() {
        let mut rec = recording();
        let mut nav_a = preview_nav();
        let mut nav_b = preview_nav();
        let mut a = tracking_activity(1_000, 5_000);
        let mut p = preview_for(&a);
        assert_eq!(p.anchor_m(), 1_000);

        let t = with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| p.handle(Gesture::Press, cx));
        assert!(matches!(t, Transition::None), "commit keeps the preview up until the host answers");
        assert!(drained_commit(&mut nav_a), "the commit one-shot is queued");
        // A second Press while committing does nothing.
        let _ = with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| p.handle(Gesture::Press, cx));
        assert!(!drained_commit(&mut nav_a), "no double commit");

        let mut b = tracking_activity(1_000, 5_000);
        let mut p2 = preview_for(&b);
        let t = with_state_ctx(&mut b, &mut rec, &mut nav_b, nav_state(), |cx| p2.handle(Gesture::Back, cx));
        assert!(matches!(t, Transition::Pop));
        assert!(nav_b.cancel_pending(PlanFamily::Detour), "Back rings the host to drop the held detour");
    }

    #[test]
    fn preview_commit_failure_reopens_press() {
        let mut rec = recording();
        let mut nav_a = preview_nav();
        let mut a = tracking_activity(1_000, 5_000);
        let mut p = preview_for(&a);
        let _ = with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| p.handle(Gesture::Press, cx));
        assert!(drained_commit(&mut nav_a));
        // A failure answer returns the preview to the rider and frees Navigator, so the retry has
        // an operation slot to go out in.
        nav_a.note_commit(false);
        let mut mode = CoreMode::new();
        assert!(matches!(nav_a.next_effect(&mut mode), Some(NavigatorEffect::Release { .. })));
        nav_a.released(&mut mode);
        p.set_commit_failed();
        let _ = with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| p.handle(Gesture::Press, cx));
        assert!(drained_commit(&mut nav_a), "a failed commit can be retried");
    }

    #[test]
    fn preview_goes_stale_when_the_rider_passes_the_rejoin_or_route_vanishes() {
        let mut rec = recording();
        let mut nav_a = preview_nav();
        let mut nav_b = preview_nav();
        let mut a = tracking_activity(1_000, 5_000);
        let mut p = preview_for(&a);
        a.progress_m = p.target_m; // rode past the rejoin during the preview
        let t = with_state_ctx(&mut a, &mut rec, &mut nav_a, nav_state(), |cx| p.handle(Gesture::Press, cx));
        assert!(matches!(t, Transition::Pop), "stale preview cancels out instead of committing");
        assert!(nav_a.cancel_pending(PlanFamily::Detour));
        assert!(!drained_commit(&mut nav_a));

        let mut b = tracking_activity(1_000, 5_000);
        let mut p = preview_for(&b);
        b.active_route = None; // the planned route vanished from the catalog
        let t = with_state_ctx(&mut b, &mut rec, &mut nav_b, nav_state(), |cx| p.handle(Gesture::Step(1), cx));
        assert!(matches!(t, Transition::Pop));
        assert!(nav_b.cancel_pending(PlanFamily::Detour));
    }

    /// A 4 km route that climbs 200 m in its first half and comes back down in its second, so
    /// `ascent_between_m` over different spans gives different answers.
    const HILL_GPX: &str = r#"<gpx><trk><trkseg>
    <trkpt lat="47.0000" lon="8.0000"><ele>500</ele></trkpt>
    <trkpt lat="47.0000" lon="8.0130"><ele>600</ele></trkpt>
    <trkpt lat="47.0000" lon="8.0260"><ele>700</ele></trkpt>
    <trkpt lat="47.0000" lon="8.0390"><ele>600</ele></trkpt>
    <trkpt lat="47.0000" lon="8.0520"><ele>500</ele></trkpt>
  </trkseg></trk></gpx>"#;

    /// Convert [`HILL_GPX`] and run `f` with the route and its profile, as the App holds them.
    fn with_hill_route<R>(f: impl FnOnce(&obc_route::RouteReader, &obc_route::Profile) -> R) -> R {
        with_gpx_route(HILL_GPX, f)
    }

    fn with_gpx_route<R>(gpx: &str, f: impl FnOnce(&obc_route::RouteReader, &obc_route::Profile) -> R) -> R {
        use crate::harness::support::VecSink;
        use obc_formats::io::SliceSource;

        let mut sink = VecSink::default();
        obc_route::gpx_to_obcr(&SliceSource(gpx.as_bytes()), "Hill", &mut sink).unwrap();
        let src = SliceSource(&sink.0);
        let idx = obc_route::RouteIndex::read(&src).unwrap();
        let route = obc_route::RouteReader::new(&idx, &src);
        let profile = route.elevation_profile();
        f(&route, &profile)
    }

    #[test]
    fn same_id_route_replacement_refreshes_detour_geometry() {
        fn prepare(app: &mut crate::App, route: &obc_route::RouteReader) {
            let nav = *app.navigator.route_state();
            let mut px = Prepare {
                place_local: None,
                reader: None,
                route: Some(route),
                poi_scratch: &mut app.ui.poi_scratch,
                user_fix: None,
                active_route: nav.active_route,
                progress_m: nav.progress_m,
                route_total_m: nav.route_total_m,
                detour_preview: &[],
            };
            for screen in &mut app.ui.stack {
                screen.prepare(&mut px);
            }
        }
        fn screens(app: &crate::App) -> (&DetourScreen, &DetourPreviewScreen) {
            match app.ui.stack.as_slice() {
                [_, Screen::Detour(chooser), Screen::DetourPreview(preview), ..] => (chooser, preview),
                _ => panic!("the chooser and its preview stay on the stack"),
            }
        }
        let replacement = HILL_GPX
            .replace("lon=\"8.", "lon=\"9.")
            .replace("<ele>500</ele>", "")
            .replace("<ele>600</ele>", "")
            .replace("<ele>700</ele>", "");
        with_hill_route(|old, _| {
            with_gpx_route(&replacement, |new, _| {
                assert_eq!(old.total_distance_m, new.total_distance_m);
                for upload in [false, true] {
                    let mut app = crate::App::new_idle(AppState::new(0, 0, 1.0));
                    app.set_routes_with_ids(&[old.summary()], &[7]);
                    app.activate_route(0);
                    app.navigator.route_state_mut().route_total_m = old.total_distance_m;
                    let chooser = DetourScreen::new(app.navigator.route_state());
                    let preview = DetourPreviewScreen::new(
                        &chooser,
                        DetourPreview { cost_delta_m: 0, total_distance_m: 1_000, rejoin_m: 600, ascent_m: Some(40) },
                    );
                    assert!(app.ui.stack.push(Screen::Detour(chooser)).is_ok());
                    assert!(app.ui.stack.push(Screen::DetourPreview(preview)).is_ok());
                    prepare(&mut app, old);
                    let (chooser, preview) = screens(&app);
                    let before = chooser.prepared.unwrap();
                    assert_eq!(preview.prepared.unwrap().candidate, before.candidate);
                    assert!(preview.route_has_elevation);

                    if upload {
                        app.on_route_uploaded(7, true, None);
                    } else {
                        app.set_routes_with_ids(&[new.summary()], &[7]);
                    }
                    let (chooser, preview) = screens(&app);
                    assert_eq!((chooser.route, preview.route), (Some(7), Some(7)));
                    assert!(chooser.prepared.is_none() && preview.prepared.is_none());
                    assert!(!preview.route_has_elevation);

                    prepare(&mut app, new);
                    let (chooser, preview) = screens(&app);
                    let after = chooser.prepared.unwrap();
                    assert_eq!(after.target_m, before.target_m);
                    assert_ne!(after.candidate, before.candidate);
                    assert_ne!(after.bounds, before.bounds);
                    assert_eq!(preview.prepared.unwrap().candidate, after.candidate);
                    assert_eq!(preview.prepared.unwrap().bounds, after.bounds);
                    assert!(!preview.route_has_elevation);
                }
            })
        });
    }

    fn hill_preview(detour_ascent_m: Option<u32>, anchor_m: u32, rejoin_m: u32) -> DetourPreviewScreen {
        let a = tracking_activity(anchor_m, 4_000);
        let mut p = preview_with(
            &a,
            DetourPreview { cost_delta_m: 0, total_distance_m: 0, rejoin_m, ascent_m: detour_ascent_m },
        );
        // `prepare` reads the route's own elevation presence off the streamed route. Stage it
        // directly, so the arithmetic under test is not hidden behind a whole prepare pass.
        p.route_has_elevation = true;
        p.anchor_m = anchor_m;
        p.rejoin_m = rejoin_m;
        p
    }

    /// The figure is `detour ascent − replaced-span ascent`, signed, so a detour that climbs less
    /// than the stretch it replaces reads negative.
    #[test]
    fn climb_figure_prices_the_swap_against_the_replaced_span() {
        with_hill_route(|_, profile| {
            // The whole up-slope, about 2 km of route, so +200 m of it is replaced.
            let replaced = profile.ascent_between_m(0, 2_000, 4_000);
            assert!(replaced > 150, "fixture check: the replaced span really climbs (got {replaced})");

            let costly = hill_preview(Some(replaced + 120), 0, 2_000);
            assert_eq!(costly.climb_delta_m(Some(profile), 4_000), Some(120), "a hillier detour costs climb");
            assert_eq!(elevation_delta(Some(120), Settings::default().units).as_str(), "+120m");

            let cheaper = hill_preview(Some(replaced - 40), 0, 2_000);
            assert_eq!(cheaper.climb_delta_m(Some(profile), 4_000), Some(-40), "a flatter one saves it");
            assert_eq!(elevation_delta(Some(-40), Settings::default().units).as_str(), "-40m");

            // The descent-only second half books no ascent, so a flat detour around it costs
            // nothing.
            let wash = hill_preview(Some(0), 2_000, 4_000);
            assert_eq!(wash.climb_delta_m(Some(profile), 4_000), Some(0), "no climb either side is +0, not `--`");
        });
    }

    /// `--` only on an explicit signal: no terrain for the detour, or no elevation on the route. A
    /// flat detour still shows `+0`, because no climb is an answer and not a missing one.
    #[test]
    fn climb_figure_is_dashes_only_when_a_side_is_genuinely_missing() {
        with_hill_route(|_, profile| {
            let mut no_terrain = hill_preview(None, 0, 2_000);
            no_terrain.detour_ascent_m = None;
            assert_eq!(no_terrain.climb_delta_m(Some(profile), 4_000), None, "no terrain for the detour → no figure");

            let mut flat_route = hill_preview(Some(50), 0, 2_000);
            flat_route.route_has_elevation = false;
            assert_eq!(flat_route.climb_delta_m(Some(profile), 4_000), None, "an elevation-less route → no figure");

            let staged = hill_preview(Some(50), 0, 2_000);
            assert_eq!(staged.climb_delta_m(None, 4_000), None, "profile not built yet → no figure");

            assert_eq!(elevation_delta(None, Settings::default().units).as_str(), "--");
        });
    }

    /// A trim moves the rejoin forward, and the climb figure must price the span that is actually
    /// replaced, which is the one `cost_delta_m` prices, not the distance the rider dialled in.
    #[test]
    fn climb_figure_uses_the_trimmed_rejoin_not_the_chosen_target() {
        with_hill_route(|_, profile| {
            let chosen = hill_preview(Some(0), 0, 1_000);
            let trimmed = hill_preview(Some(0), 0, 2_000);
            let (a, b) = (chosen.climb_delta_m(Some(profile), 4_000), trimmed.climb_delta_m(Some(profile), 4_000));
            assert!(a > b, "a farther rejoin replaces more climb, so the same detour costs less ({a:?} vs {b:?})");
        });
    }

    /// The rejoin can never read behind the chosen target, whatever the host reports.
    #[test]
    fn rejoin_is_clamped_forward_of_the_chosen_target() {
        let a = tracking_activity(1_000, 5_000);
        let p = preview_with(&a, DetourPreview { cost_delta_m: 0, total_distance_m: 0, rejoin_m: 0, ascent_m: None });
        assert_eq!(p.rejoin_m, p.target_m, "a zero/stale rejoin clamps to the chosen one");
    }

    #[test]
    fn fitted_bounds_land_above_the_hud_with_margin() {
        let b = BBox { min_lon: 7_800_000, min_lat: 48_000_000, max_lon: 7_810_000, max_lat: 48_010_000 };
        let vp = fit_viewport(240, 320, b);
        for (lon, lat) in [(b.min_lon, b.min_lat), (b.max_lon, b.max_lat)] {
            let (x, y) = vp.to_screen(lon, lat);
            assert!(x >= FIT_MARGIN as i32 - 1 && x <= 240 - FIT_MARGIN as i32 + 1);
            assert!(y >= FIT_MARGIN as i32 - 1 && y <= 320 - HUD_H - 2 * HUD_MARGIN + 1);
        }
    }

    #[test]
    fn inspection_centres_the_candidate_above_the_hud_at_a_tighter_zoom() {
        let candidate = (7_805_000, 48_005_000);
        let vp = inspect_viewport(240, 320, candidate, 0.01, 2.5);
        let (x, y) = vp.to_screen(candidate.0, candidate.1);
        assert_eq!(x, 120);
        assert!(y >= FIT_MARGIN as i32 && y < 320 - HUD_H - 2 * HUD_MARGIN);
        assert!((vp.zoom - 0.025).abs() < 1e-6);
    }
}
