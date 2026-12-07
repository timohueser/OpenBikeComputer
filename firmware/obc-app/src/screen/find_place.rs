//! Production Find card geometry, backed by prepared place and visit facts.
use super::{
    palette::*,
    vocab::{
        chrome::{at_cap, title_frame, LIST_TOP},
        fmt::spaced_unit,
        list, rows,
    },
    Ctx, RenderFrame, Screen, Transition,
};
use crate::{
    find_place::{Action, Costs, State},
    navigator::ReviewStatus,
    Gesture, Msg,
};
use core::fmt::Write;
use embedded_graphics::{draw_target::DrawTarget, prelude::Point, primitives::Rectangle};
use obc_reader::PoiCategory;
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Canvas, Surface, Viewport,
};

#[derive(Debug)]
pub struct FindPlaceScreen {
    category: Option<PoiCategory>,
    selected: usize,
}
impl Default for FindPlaceScreen {
    fn default() -> Self {
        Self::new()
    }
}
impl FindPlaceScreen {
    pub fn new() -> Self {
        Self { category: None, selected: 0 }
    }
    pub(crate) fn refresh_selection(&mut self) {
        self.selected = 0;
    }
    pub(crate) fn choices(&self) -> bool {
        self.category.is_some()
    }
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        if let Some(category) = self.category {
            let len = cx.find.results.len().max(1);
            match g {
                Gesture::Step(n) => {
                    self.selected = list::step_selection(self.selected, n, len + 1);
                }
                Gesture::Back => {
                    self.category = None;
                    self.selected = 0;
                }
                Gesture::Press if self.selected == len => {
                    cx.find.action = Action::More;
                    self.selected = 0;
                }
                Gesture::Press
                    if cx.find.state == State::Ready
                        && cx.find.selected(self.selected, cx.poi_scratch, cx.corridor).is_some() =>
                {
                    cx.find.action = Action::Preview(self.selected as u8);
                }
                _ => {}
            }
            cx.find.category = category;
        } else {
            match g {
                Gesture::Step(n) => self.selected = list::step_selection(self.selected, n, PoiCategory::ALL.len()),
                Gesture::Press => {
                    let cat = PoiCategory::ALL[self.selected];
                    self.category = Some(cat);
                    if cx.find.category != cat || cx.find.state != State::Ready {
                        cx.find.action = Action::Refresh;
                    }
                    cx.find.category = cat;
                    self.selected = 0;
                }
                Gesture::Back => return Transition::Pop,
                _ => {}
            }
        }
        Transition::None
    }
    pub fn draw<D, F>(&self, cv: &mut Canvas<D, F>, rx: &mut RenderFrame<'_, '_>)
    where
        D: DrawTarget,
        F: Fn(u16) -> D::Color,
    {
        let Some(category) = self.category else {
            title_frame(cv, rx.w, rx.h, rx.t(Msg::AssistantFind), "");
            let first = list::window_start(self.selected, 6, PoiCategory::ALL.len());
            for (slot, cat) in PoiCategory::ALL.iter().skip(first).take(6).enumerate() {
                let area =
                    rows::row_rect(LIST_TOP + 1 + slot as i32 * (rows::ROW_ONE + rows::ROW_GAP), rx.w, rows::ROW_ONE);
                let selected = first + slot == self.selected;
                let ink = rows::raised(cv, area, selected, rows::Guard::Press, 0.0);
                let face = if selected { AMBER } else { PARCHMENT };
                let cy = area.center().y;
                super::poi_menu::draw_category_icon(cv, *cat, Point::new(area.top_left.x + 16, cy), ink, face);
                let label = rx.t(super::poi_menu::category_msg(*cat));
                let x = area.top_left.x + 36;
                // The label ends clear of the chevron, 18 px in from the row's right edge.
                let room = area.top_left.x + area.size.width as i32 - 18 - 6 - x;
                let font = rows::label_font(label, room);
                cv.text_vcentered(label, x, (area.top_left.y, rows::ROW_ONE), font, TextAlign::Left, ink);
                rows::chevron(cv, area, ink);
            }
            return;
        };
        let mut min = rx.find.origin;
        let mut max = min;
        for i in 0..rx.find.results.len() {
            if let Some(p) = rx.find.selected(i, rx.poi_scratch, rx.corridor) {
                min = (min.0.min(p.lon), min.1.min(p.lat));
                max = (max.0.max(p.lon), max.1.max(p.lat));
            }
        }
        let vp = fit(min, max, rx.w, rx.h, RESULTS_PANEL_TOP);
        let chrome = [super::landmarks::header_box(rx.w), panel(rx.w, rx.h, RESULTS_PANEL_TOP)];
        let _ = super::map::draw_map_scene(cv, rx, &vp, None, &chrome);
        // The selected pin is drawn last, so a neighbour never covers it. It is inverted, which
        // keeps it legible on an amber road.
        let count = rx.find.results.len();
        let sel = self.selected;
        for i in (0..count).filter(|&i| i != sel).chain((sel < count).then_some(sel)) {
            if let Some(p) = rx.find.selected(i, rx.poi_scratch, rx.corridor) {
                let (x, y) = vp.to_screen(p.lon, p.lat);
                let (ring, fill, ink) = if i == sel { (PARCHMENT, INK, PARCHMENT) } else { (INK, PARCHMENT, INK) };
                cv.round(rect(x - 13, y - 14, 27, 28), 5, ring);
                cv.round(rect(x - 11, y - 12, 23, 24), 4, fill);
                cv.text(letter(i), Point::new(x, y - 12), Font::Label, TextAlign::Center, ink);
            }
        }
        super::landmarks::map_title(cv, rx.w, rx.t(super::poi_menu::category_msg(category)), "");
        cv.fill(panel(rx.w, rx.h, RESULTS_PANEL_TOP), PARCHMENT);
        let Some(poi) =
            rx.find.selected(self.selected, rx.poi_scratch, rx.corridor).filter(|_| rx.find.state == State::Ready)
        else {
            if self.selected >= count.max(1) && count > 0 {
                door_card(cv, rx.w, rx.t(Msg::AssistantMorePlaces), rx.t(Msg::AssistantBrowsePlaces));
                return;
            }
            let title = match rx.find.state {
                State::NoFix => Some(Msg::AssistantNoFix),
                State::NoMap => Some(Msg::AssistantNoMap),
                State::NoAccess => Some(Msg::AssistantNoGraph),
                State::Failed => Some(Msg::AssistantDataError),
                State::Stale => Some(Msg::AssistantSearchChanged),
                State::Ready => Some(Msg::AssistantNoChoices),
                State::Empty => Some(Msg::AssistantNoneFound),
                // The map's waiting sheet says that the search runs.
                _ => None,
            };
            let hint = matches!(rx.find.state, State::Empty | State::Ready).then(|| rx.t(Msg::AssistantPartial));
            if let Some(title) = title {
                panel_status(cv, CARD_X, STATUS_CAP, rx.t(title), hint);
            }
            let more = rows::row_rect(PANEL_ROW_TOP, rx.w, rows::ROW_ONE);
            rows::nav_row(cv, more, rx.t(Msg::AssistantMorePlaces), None, self.selected >= count.max(1), true, true);
            return;
        };
        let Some(cost) = rx.find.costs(self.selected) else { return };
        let area = card(cv, rx.w);
        let mut number = heapless::String::<8>::new();
        let _ = write!(number, "{}/{}", self.selected + 1, count);
        card_badge(cv, area, letter(self.selected), &number);
        if poi.opening == obc_reader::hours::OpeningStatus::Closed {
            let right = area.top_left.x + area.size.width as i32 - 6;
            at_cap(cv, rx.t(Msg::AssistantClosed), right, BADGE_CAP, Font::Caption, TextAlign::Right, ON_ACCENT);
        }
        let name = if poi.name.is_empty() {
            obc_formats::obcm::poi_label_of(poi.subtype).unwrap_or(rx.t(Msg::AssistantPlace))
        } else {
            poi.name.as_str()
        };
        let room = area.size.width as i32 - 2 * CARD_PAD;
        let name_row = rect(CARD_X, NAME_CAP - Font::Body.cap_top() as i32, room, Font::Body.line_height() as i32);
        let name = rx.marquee.fit(name, room, Font::Body, Some(name_row));
        at_cap(cv, &name, CARD_X, NAME_CAP, Font::Body, TextAlign::Left, ON_ACCENT);
        figures(cv, cost.arrival_m, cost.arrival_ascent_m, 271, rx.settings.units);
        let mut line = heapless::String::<32>::new();
        if let Some(extra) = cost.added_m {
            let mut extra_m = heapless::String::<16>::new();
            super::vocab::fmt::write_distance_coarse(&mut extra_m, "+", extra, rx.settings.units);
            let extra_m: heapless::String<16> = spaced_unit(&extra_m);
            let _ = write!(line, "{extra_m} {}", rx.t(Msg::AssistantExtra));
        } else {
            let _ = line.push_str(rx.t(Msg::AssistantDestination));
        }
        at_cap(cv, &line, CARD_X, 294, Font::Caption, TextAlign::Left, SUBTEXT_ON_ACCENT);
        rows::chevron(cv, rect(area.top_left.x, 266, area.size.width as i32, 40), ON_ACCENT);
    }
}

/// The panel's raised card: the cursor is always on it.
pub(super) const CARD_TOP: i32 = 211;
const CARD_H: i32 = 100;
/// The text inset inside the card.
const CARD_PAD: i32 = 4;
pub(super) const CARD_X: i32 = rows::ROW_X + CARD_PAD;
/// The cap tops of the badge line and of the name line.
const BADGE_CAP: i32 = 220;
pub(super) const NAME_CAP: i32 = 248;
/// The top of the one row under a status in the panel.
pub(super) const PANEL_ROW_TOP: i32 = 270;

/// The focused card of a map panel. Returns its area.
pub(super) fn card(cv: &mut impl Surface, w: i32) -> Rectangle {
    let area = rows::row_rect(CARD_TOP, w, CARD_H);
    rows::raised(cv, area, true, rows::Guard::Press, 0.0);
    area
}

/// The map letter of the card's place, in a dark tile as on the map, and a caption beside it.
pub(super) fn card_badge(cv: &mut impl Surface, area: Rectangle, letter: &str, caption: &str) {
    let tile = rect(CARD_X, area.top_left.y + 5, 24, 26);
    cv.round(tile, 4, INK);
    cv.text_vcentered(letter, CARD_X + 12, (tile.top_left.y, 26), Font::Label, TextAlign::Center, PARCHMENT);
    at_cap(cv, caption, CARD_X + 36, BADGE_CAP, Font::Caption, TextAlign::Left, ON_ACCENT);
}

/// A card that opens more: its name, a line under it and the chevron.
pub(super) fn door_card(cv: &mut impl Surface, w: i32, title: &str, line2: &str) {
    let area = card(cv, w);
    at_cap(cv, title, CARD_X, 232, Font::Body, TextAlign::Left, ON_ACCENT);
    at_cap(cv, line2, CARD_X, 271, Font::Label, TextAlign::Left, SUBTEXT_ON_ACCENT);
    rows::chevron(cv, rect(area.top_left.x, 266, area.size.width as i32, 24), ON_ACCENT);
}

/// A panel with nothing to show: what happened, with its capitals' top at `cap`, and an olive
/// hint under it.
pub(super) fn panel_status(cv: &mut impl Surface, x: i32, cap: i32, title: &str, hint: Option<&str>) {
    let room = 240 - 2 * x;
    let font =
        [Font::Body, Font::Label].into_iter().find(|&f| text_width(title, f) as i32 <= room).unwrap_or(Font::Caption);
    at_cap(cv, title, x, cap, font, TextAlign::Left, INK);
    if let Some(hint) = hint {
        at_cap(cv, hint, x, cap + 27, Font::Caption, TextAlign::Left, SUBTEXT);
    }
}

/// The cap top of a status in a map panel.
pub(super) const STATUS_CAP: i32 = 219;

#[derive(Debug)]
pub struct VisitReviewScreen {
    pub(crate) accepted: bool,
    pub(crate) returning: bool,
    pub(crate) error: Option<crate::navigator::VisitUnavailable>,
    cancel_selected: bool,
    route_choices: bool,
    pub(crate) destination: bool,
    pub(crate) pending_target: Option<obc_route::visit::VisitTarget>,
    name: heapless::String<32>,
}
impl VisitReviewScreen {
    pub fn new(name: &str) -> Self {
        let mut title = heapless::String::new();
        for c in name.chars() {
            if title.push(c).is_err() {
                break;
            }
        }
        Self {
            name: title,
            accepted: false,
            returning: false,
            error: None,
            cancel_selected: false,
            route_choices: false,
            destination: false,
            pending_target: None,
        }
    }
    pub(crate) fn route_choices(mut self, available: bool) -> Self {
        self.route_choices = available;
        self
    }
    pub(crate) fn accepted(name: &str) -> Self {
        let mut screen = Self::new(name);
        screen.accepted = true;
        screen
    }
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Back if self.error.is_some() => {
                self.error = None;
                Transition::None
            }
            Gesture::Back if self.accepted => Transition::Pop,
            Gesture::Step(n) if self.route_choices && cx.find.review == ReviewStatus::Preview && n % 2 != 0 => {
                cx.find.action = Action::RouteMode(!self.destination);
                Transition::None
            }
            Gesture::Step(_) if self.accepted && cx.find.review == ReviewStatus::Accepted => {
                self.cancel_selected = !self.cancel_selected;
                Transition::None
            }
            Gesture::Press if self.accepted && self.cancel_selected && cx.find.review == ReviewStatus::Accepted => {
                cx.find.action = Action::CancelVisit;
                Transition::None
            }
            Gesture::Back
                if self.returning && matches!(cx.find.review, ReviewStatus::Saving | ReviewStatus::Unresolved) =>
            {
                Transition::Pop
            }
            Gesture::Back => {
                cx.find.action = Action::Cancel;
                Transition::Pop
            }
            Gesture::Press if cx.find.review == ReviewStatus::Preview => {
                cx.find.action = Action::Accept;
                Transition::None
            }
            Gesture::Press if cx.find.review == ReviewStatus::Accepted => {
                Transition::Root(Screen::Map(super::MapScreen::new()))
            }
            _ => Transition::None,
        }
    }
    pub fn draw<D, F>(&self, cv: &mut Canvas<D, F>, rx: &mut RenderFrame<'_, '_>)
    where
        D: DrawTarget,
        F: Fn(u16) -> D::Color,
    {
        let points = rx.nav_preview;
        let visible = matches!(rx.find.review, ReviewStatus::Preview | ReviewStatus::Saving)
            || (self.accepted && rx.find.review == ReviewStatus::Accepted);
        let gap = rx.visit_target.and_then(|target| {
            let approach = target.metadata.approach?;
            let endpoint = (approach.lon, approach.lat);
            let meters = obc_map_scene::ground_dist_m(target.display, endpoint) as u32;
            (!self.accepted && meters > 100).then_some((endpoint, meters))
        });
        let vp = if !points.is_empty() && visible {
            let (mut min, mut max) = (points[0], points[0]);
            for &(lon, lat) in points {
                min = (min.0.min(lon), min.1.min(lat));
                max = (max.0.max(lon), max.1.max(lat));
            }
            if let Some(target) = rx.visit_target {
                min = (min.0.min(target.display.0), min.1.min(target.display.1));
                max = (max.0.max(target.display.0), max.1.max(target.display.1));
            }
            fit(min, max, rx.w, rx.h, REVIEW_PANEL_TOP)
        } else {
            rx.state.viewport(rx.w as f32, rx.h as f32)
        };
        let hours = opening_hours(rx.poi_scratch.detail_schedule.as_ref(), rx.place_local);
        let hours_label = (!self.accepted && !self.returning).then(|| {
            let closed = rx
                .poi_scratch
                .detail_schedule
                .is_some_and(|s| s.status(rx.place_local) == obc_reader::hours::OpeningStatus::Closed);
            hours.as_ref().map_or_else(
                || rx.t(if closed { Msg::AssistantClosed } else { Msg::PoiDetailHoursNotListed }),
                |hours| hours.as_str(),
            )
        });
        let chrome = [super::landmarks::header_box(rx.w), panel(rx.w, rx.h, REVIEW_PANEL_TOP)];
        let marker_color = super::map::draw_map_scene(cv, rx, &vp, None, &chrome);
        if visible {
            if let Some(scratch) = rx.scratch.as_deref_mut() {
                let (target, color) = cv.split();
                scratch.stroke_path(target, &vp, points.iter().copied(), color(DETOUR), 9);
            }
            if let Some(target) = rx.visit_target {
                let (x, y) = vp.to_screen(target.display.0, target.display.1);
                let place = Point::new(x, y);
                if let Some((endpoint, _)) = gap {
                    let (x, y) = vp.to_screen(endpoint.0, endpoint.1);
                    let end = Point::new(x, y);
                    dotted_connector(cv, end, place);
                    cv.disc(end, 7, PARCHMENT);
                    cv.disc(end, 5, DETOUR);
                    cv.disc(end, 2, PARCHMENT);
                }
                destination_pin(cv, place);
            }
            if let (Some(fix), Some(color), Some(scratch)) =
                (rx.state.user_fix, marker_color, rx.scratch.as_deref_mut())
            {
                let (target, colors) = cv.split();
                scratch.draw_marker(target, &vp, fix.lon, fix.lat, fix.course, colors(color));
            }
        }
        cv.fill(super::landmarks::header_box(rx.w), PARCHMENT);
        super::landmarks::name_header(cv, &self.name, None, Some(&rx.marquee));
        cv.fill(panel(rx.w, rx.h, REVIEW_PANEL_TOP), PARCHMENT);
        cv.hline(0, REVIEW_PANEL_TOP, rx.w, RULE);
        let x = rows::ROW_X;
        if let Some(Costs { arrival_m, arrival_ascent_m, added_m, added_ascent_m }) = rx.find.review_costs {
            let title = if self.accepted {
                Msg::AssistantCurrentLeg
            } else if added_m.is_some() {
                Msg::AssistantReturnExtra
            } else {
                Msg::AssistantDirect
            };
            let title = rx.t(title);
            let font = if text_width(title, Font::Body) as i32 <= rx.w - 2 * x { Font::Body } else { Font::Label };
            at_cap(cv, title, x, 171, font, TextAlign::Left, INK);
            // The way there in Body; a detour adds what it costs on an olive line under it.
            let units = rx.settings.units;
            let figure = |prefix: &str, m: u32, climb: bool| -> heapless::String<20> {
                let mut text = heapless::String::<20>::new();
                if climb {
                    let _ = write!(text, "{prefix}{}", super::vocab::fmt::elevation_short(Some(m), units));
                } else {
                    super::vocab::fmt::write_distance_coarse(&mut text, prefix, m, units);
                }
                spaced_unit(&text)
            };
            let columns = [
                (Msg::AssistantRide, Some(arrival_m), added_m, false, x, VALUE_X2 - 8),
                (Msg::AssistantClimb, arrival_ascent_m, added_m.and(added_ascent_m), true, VALUE_X2, rx.w - 14),
            ];
            for (caption, value, extra, climb, left, right) in columns {
                let Some(value) = value else { continue };
                at_cap(cv, rx.t(caption), left, 193, Font::Caption, TextAlign::Left, SUBTEXT);
                let value = figure("", value, climb);
                let font = [Font::Body, Font::Label]
                    .into_iter()
                    .find(|&f| text_width(&value, f) as i32 <= right - left)
                    .unwrap_or(Font::Caption);
                // Every font sits on the Body line's baseline.
                let cap = 209 + (Font::Body.cap_height() - font.cap_height()) as i32;
                at_cap(cv, &value, left, cap, font, TextAlign::Left, INK);
                if let Some(extra) = extra {
                    at_cap(cv, &figure("+", extra, climb), left, 232, Font::Caption, TextAlign::Left, SUBTEXT);
                }
            }
        }
        let rows_shown = self.accepted && rx.find.review == ReviewStatus::Accepted && self.error.is_none();
        if let Some(label) = hours_label.filter(|_| !rows_shown) {
            clock(cv, Point::new(x + 6, 255));
            at_cap(cv, label, x + 20, 249, Font::Caption, TextAlign::Left, SUBTEXT);
        }
        if rows_shown {
            let items = [
                rows::MenuItem { label: rx.t(Msg::ExitOk), guard: rows::Guard::Press },
                rows::MenuItem { label: rx.t(Msg::AssistantCancelVisit), guard: rows::Guard::Press },
            ];
            let geo = rows::GuardedRowsGeometry::panel(rx.w, 246, 30, 4);
            rows::draw_guarded_rows(cv, &items, usize::from(self.cancel_selected), 0.0, geo);
            return;
        }
        let label = if self.error.is_some() {
            rx.t(if self.returning { Msg::AssistantUnavailable } else { Msg::AssistantVisitUnavailable })
        } else {
            match rx.find.review {
                ReviewStatus::Planning => rx.t(Msg::AssistantCalculating),
                ReviewStatus::Preview if self.returning => rx.t(Msg::AssistantUseRoute),
                ReviewStatus::Preview if rx.find.review_costs.is_some_and(|c| c.added_m.is_some()) => {
                    rx.t(Msg::AssistantAddStop)
                }
                ReviewStatus::Preview => rx.t(Msg::AssistantGoHere),
                ReviewStatus::Saving => rx.t(Msg::AssistantSaving),
                ReviewStatus::Unresolved => rx.t(Msg::AssistantSaveUnknown),
                ReviewStatus::Accepted => rx.t(Msg::ExitOk),
                _ => rx.t(Msg::AssistantVisitUnavailable),
            }
        };
        let live = self.error.is_none() && matches!(rx.find.review, ReviewStatus::Preview | ReviewStatus::Accepted);
        let button = rows::row_rect(275, rx.w, 34);
        rows::action_row(cv, button, label, None, true, live, rows::Guard::Press, 0.0);
        if self.route_choices && rx.find.review == ReviewStatus::Preview && self.error.is_none() {
            let cy = button.center().y;
            cv.triangle(Point::new(20, cy), Point::new(26, cy - 6), Point::new(26, cy + 6), ON_ACCENT);
            cv.triangle(Point::new(220, cy), Point::new(214, cy - 6), Point::new(214, cy + 6), ON_ACCENT);
        }
    }
}

/// The left edge of the review's second figure column.
const VALUE_X2: i32 = 132;

/// A small clock face, the mark of opening hours, centred at `c`.
fn clock(cv: &mut impl Surface, c: Point) {
    cv.round_outline(rect(c.x - 6, c.y - 6, 13, 13), 6, SUBTEXT);
    cv.vline(c.x, c.y - 4, 5, 1, SUBTEXT);
    cv.hline(c.x, c.y, 4, SUBTEXT);
}

fn opening_hours(
    schedule: Option<&obc_reader::WeeklySchedule>,
    local: Option<(u8, u16)>,
) -> Option<heapless::String<16>> {
    let schedule = schedule.filter(|s| s.status(local) == obc_reader::hours::OpeningStatus::Open)?;
    let (day, minute) = local?;
    let ranges = schedule.intervals_on_day(day);
    let range =
        ranges.iter().find(|range| u16::from(range.open_q) * 15 <= minute && minute < u16::from(range.close_q) * 15)?;
    let (open, close) = (u16::from(range.open_q) * 15, u16::from(range.close_q) * 15);
    let mut label = heapless::String::new();
    let _ = write!(label, "{:02}:{:02}-{:02}:{:02}", open / 60, open % 60, close / 60, close % 60);
    Some(label)
}

fn destination_pin(cv: &mut impl Surface, point: Point) {
    let head = Point::new(point.x, point.y - 10);
    cv.triangle(point, Point::new(point.x - 7, point.y - 10), Point::new(point.x + 7, point.y - 10), INK);
    cv.disc(head, 9, PARCHMENT);
    cv.disc(head, 7, INK);
    cv.disc(head, 3, PARCHMENT);
}

fn dotted_connector(cv: &mut impl Surface, start: Point, end: Point) {
    let delta = end - start;
    let steps = delta.x.abs().max(delta.y.abs()).max(1);
    for step in (0..steps).step_by(6) {
        cv.disc(Point::new(start.x + delta.x * step / steps, start.y + delta.y * step / steps), 1, INK);
    }
}

fn letter(i: usize) -> &'static str {
    ["A", "B", "C", "D", "E", "F"][i.min(5)]
}

/// Top row of the results list's opaque bottom panel.
pub(super) const RESULTS_PANEL_TOP: i32 = 208;
/// Top row of the visit review's opaque bottom panel.
const REVIEW_PANEL_TOP: i32 = 163;

/// The opaque panel a map-over-list screen fills from `top` to the bottom edge. Both the box it
/// reserves from the settlement names and the box it fills come from here, so they cannot drift.
pub(super) fn panel(w: i32, h: i32, top: i32) -> Rectangle {
    rect(0, top, w, h - top)
}

pub(super) fn fit(min: (i32, i32), max: (i32, i32), w: i32, h: i32, bottom: i32) -> Viewport {
    let lat = min.1 + (max.1 - min.1) / 2;
    let aspect = obc_map_scene::cos_lat(lat);
    let zoom = ((w - 48) as f32 / ((max.0 - min.0).max(200) as f32 * aspect))
        .min((bottom - 84) as f32 / (max.1 - min.1).max(200) as f32);
    Viewport::new(
        w as f32,
        h as f32,
        min.0 + (max.0 - min.0) / 2,
        lat - ((h as f32 / 2.0 - (40 + bottom) as f32 / 2.0) / zoom) as i32,
        zoom,
    )
}
/// The way to a place on its card: the distance, then the climb.
/// The card's way there: the distance, then the climb figure, in Label, or in Caption when they
/// would reach the chevron.
fn figures(cv: &mut impl Surface, distance: u32, climb: Option<u32>, cap: i32, units: crate::settings::Units) {
    let mut d = heapless::String::<20>::new();
    super::vocab::fmt::write_distance_coarse(&mut d, "", distance, units);
    let d: heapless::String<20> = spaced_unit(&d);
    let up: heapless::String<16> = spaced_unit(&super::vocab::fmt::elevation_short(climb, units));
    let width = |font: Font| {
        let climb_w =
            if climb.is_some() { 12 + super::poi_display::CLIMB_TEXT_DX + text_width(&up, font) as i32 } else { 0 };
        text_width(&d, font) as i32 + climb_w
    };
    let room = 240 - rows::ROW_X - 18 - 6 - CARD_X;
    let font = if width(Font::Label) <= room { Font::Label } else { Font::Caption };
    // Both fonts sit on the Label line's baseline.
    let font_cap = cap + (Font::Label.cap_height() - font.cap_height()) as i32;
    at_cap(cv, &d, CARD_X, font_cap, font, TextAlign::Left, ON_ACCENT);
    if climb.is_some() {
        let x = CARD_X + text_width(&d, font) as i32 + 12;
        super::poi_display::draw_climb_figure(cv, x, cap - Font::Label.cap_top() as i32, &up, font, ON_ACCENT);
    }
}

#[cfg(test)]
mod tests {
    use super::opening_hours;

    #[test]
    fn hours_pill_uses_the_current_interval_and_requires_trusted_hours() {
        let mut bytes = [0; 29];
        bytes[1..5].copy_from_slice(&[32, 48, 56, 72]);
        let schedule = obc_reader::WeeklySchedule::decode(&bytes).unwrap();
        assert_eq!(opening_hours(Some(&schedule), Some((0, 600))).unwrap(), "08:00-12:00");
        assert_eq!(opening_hours(Some(&schedule), Some((0, 900))).unwrap(), "14:00-18:00");
        assert!(opening_hours(Some(&schedule), Some((0, 780))).is_none());
        assert!(opening_hours(Some(&schedule), None).is_none());
        assert!(opening_hours(None, Some((0, 600))).is_none());
        bytes[0] = 1;
        let uncertain = obc_reader::WeeklySchedule::decode(&bytes).unwrap();
        assert!(opening_hours(Some(&uncertain), Some((0, 600))).is_none());
        bytes[0] = 0;
        bytes[1..5].copy_from_slice(&[88, 8, 0, 0]);
        let overnight = obc_reader::WeeklySchedule::decode(&bytes).unwrap();
        assert_eq!(opening_hours(Some(&overnight), Some((1, 60))).unwrap(), "00:00-02:00");
    }
}
