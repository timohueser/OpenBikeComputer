//! The Route menu: pick a route, or open a trip. Two levels in one screen. The top level lists the
//! trips first and then the unfiled routes; a trip press pushes its day list, a second menu scoped
//! to that trip. A day row opens its route as a route row does, and never nests further.

use core::fmt::Write;

use embedded_graphics::{prelude::Point, primitives::Rectangle};
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Surface,
};

use crate::input::Gesture;
use crate::route::RouteSummary;
use crate::settings::Language;
use crate::trip::{TripProgress, TripSummary};
use crate::{t as tr, Msg};

use super::vocab::chrome::{at_cap, empty_state, fit_font, name_frame, row_check, title_frame};
use super::vocab::library::{
    self, FOLDER_H, FOLDER_LINE3_CAP, FOLDER_NAME_CAP, TAB_LINE1_CAP, TAB_LINE2_CAP, TAB_ROW_H,
};
use super::vocab::list;
use super::vocab::marquee::{fit, Fitted, MarqueeFrame};
use super::vocab::rows::{raised, sub_ink, window_by_height, Guard, ROW_GAP, ROW_X};
use super::{
    palette, Ctx, MapScreen, Render, RouteOverviewScreen, RouteSwapScreen, Screen, Transition, TripDeleteScreen,
};

/// The second line's font in every row.
const LINE2_FONT: Font = Font::Caption;

/// The climb triangle's side, and the triangle plus its gap to the climb figure.
const CLIMB_TRI: i32 = 10;
const CLIMB_GLYPH_W: i32 = 14;

/// The upper bound on rows: every trip folder plus every route, when nothing is filed.
const ROW_CAP: usize = crate::trip::MAX_TRIPS + crate::route::MAX_ROUTES;

/// Weekday catalog keys, Monday-first.
const WEEKDAYS: [Msg; 7] = [
    Msg::WeekdayMon,
    Msg::WeekdayTue,
    Msg::WeekdayWed,
    Msg::WeekdayThu,
    Msg::WeekdayFri,
    Msg::WeekdaySat,
    Msg::WeekdaySun,
];

/// One row of the menu: a trip folder by trip-catalog index, a route by route-catalog index, or a
/// day of the scoped trip with its route's catalog index.
#[derive(Clone, Copy)]
enum Row {
    Folder(usize),
    Route(usize),
    Day { day: u16, route: usize },
}

/// The identity of the highlighted row, so the highlight can follow it across a live catalog
/// rescan. Routes, days and folders keep their durable object ids.
#[derive(Debug, Clone, Copy)]
enum SelId {
    Folder(crate::CatalogObjectId),
    Route(crate::CatalogObjectId),
}

impl Row {
    /// This row's [`SelId`] — a folder resolves to its trip's durable id, a route to its durable id.
    fn identity(self, trips: &[TripSummary], route_ids: &[crate::CatalogObjectId]) -> Option<SelId> {
        match self {
            Row::Folder(ti) => trips.get(ti).map(|t| SelId::Folder(t.id)),
            Row::Route(ri) | Row::Day { route: ri, .. } => route_ids.get(ri).copied().map(SelId::Route),
        }
    }

    fn is(self, id: SelId, trips: &[TripSummary], route_ids: &[crate::CatalogObjectId]) -> bool {
        match (self, id) {
            (Row::Folder(ti), SelId::Folder(tid)) => trips.get(ti).is_some_and(|t| t.id == tid),
            (Row::Route(ri) | Row::Day { route: ri, .. }, SelId::Route(i)) => route_ids.get(ri) == Some(&i),
            _ => false,
        }
    }
}

/// What this menu instance lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RouteMenuScope {
    /// The top level: trip folders first, then the unfiled routes.
    TopLevel,
    /// One trip's day list. The durable id is resolved against the live trip catalog each frame,
    /// so a rescan that reorders the trips cannot mis-scope it.
    Trip { trip_id: crate::CatalogObjectId },
}

#[derive(Debug)]
pub struct RouteMenuScreen {
    selected: usize,
    /// Pinned each `handle` and `draw`, so a live rescan can follow the highlight to its new row.
    /// `None` before the first frame; a rescan then only clamps.
    sel_id: Option<SelId>,
    scope: RouteMenuScope,
}

impl Default for RouteMenuScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl RouteMenuScreen {
    /// The top-level menu (trip folders + unfiled routes).
    pub fn new() -> Self {
        RouteMenuScreen { selected: 0, sel_id: None, scope: RouteMenuScope::TopLevel }
    }

    /// The day list of trip `t`, with the cursor on the next day. A done trip opens on its first
    /// day.
    pub fn trip(t: &TripSummary, progress: Option<&TripProgress>) -> Self {
        let selected = t.next_day(progress).map_or(0, |next| t.days().take_while(|&(day, _)| day < next).count());
        RouteMenuScreen { selected, sel_id: None, scope: RouteMenuScope::Trip { trip_id: t.id } }
    }
    /// Resolve the highlighted subject in the rebuilt rows. A removed subject clamps the cursor.
    pub(crate) fn refresh_rows(
        &mut self,
        route_ids: &[crate::CatalogObjectId],
        trips: &[TripSummary],
        routes_len: usize,
        internal_routes: u64,
    ) {
        let mapped = self.sel_id;
        let mut rows: heapless::Vec<Row, ROW_CAP> = heapless::Vec::new();
        self.build_rows(trips, routes_len, internal_routes, &mut rows);
        self.selected = match mapped.and_then(|id| rows.iter().position(|r| r.is(id, trips, route_ids))) {
            Some(row) => row,
            None => self.selected.min(rows.len().saturating_sub(1)),
        };
        self.sel_id = rows.get(self.selected).and_then(|r| r.identity(trips, route_ids));
    }

    /// Pin the identity of the current selection, so rebuilt rows can restore the cursor.
    fn pin(&mut self, rows: &[Row], trips: &[TripSummary], route_ids: &[crate::CatalogObjectId]) {
        self.sel_id = rows.get(self.selected).and_then(|r| r.identity(trips, route_ids));
    }

    /// Build the current scope's rows into `out`. Internal Assistant routes are omitted, but the
    /// catalog indices used for navigation do not change.
    fn build_rows(
        &self,
        trips: &[TripSummary],
        routes_len: usize,
        internal_routes: u64,
        out: &mut heapless::Vec<Row, ROW_CAP>,
    ) {
        out.clear();
        match self.scope {
            RouteMenuScope::TopLevel => {
                for ti in 0..trips.len() {
                    let _ = out.push(Row::Folder(ti));
                }
                for ri in 0..routes_len {
                    // A filed route shows only inside its folder — skip it at the top level.
                    let filed = trips.iter().any(|t| t.stage_indices.contains(&(ri as u16)));
                    if !filed && internal_routes & (1 << ri) == 0 {
                        let _ = out.push(Row::Route(ri));
                    }
                }
            }
            RouteMenuScope::Trip { trip_id } => {
                if let Some(t) = trips.iter().find(|t| t.id == trip_id) {
                    for (day, idx) in t.days() {
                        if internal_routes & (1 << idx) == 0 {
                            let _ = out.push(Row::Day { day, route: usize::from(idx) });
                        }
                    }
                }
            }
        }
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        let mut rows: heapless::Vec<Row, ROW_CAP> = heapless::Vec::new();
        self.build_rows(cx.trips, cx.routes.len(), cx.navigator.internal_routes(), &mut rows);
        let len = rows.len();
        if len > 0 {
            self.selected = self.selected.min(len - 1);
        }
        self.pin(&rows, cx.trips, cx.route_ids);
        match g {
            Gesture::Step(n) => {
                let t = list::on_step(&mut self.selected, n, len);
                self.pin(&rows, cx.trips, cx.route_ids);
                t
            }
            Gesture::Press if len > 0 => match rows[self.selected.min(len - 1)] {
                Row::Folder(ti) => {
                    let t = &cx.trips[ti];
                    Transition::Push(Screen::RouteMenu(RouteMenuScreen::trip(t, t.progress_in(cx.trip_progress))))
                }
                Row::Route(ri) | Row::Day { route: ri, .. } => self.press_route(ri, cx),
            },
            // A long-press on a folder opens the cascade-delete confirm; on a route or a day it
            // does nothing, because a route is deleted from the Route overview.
            Gesture::Hold if len > 0 => match rows[self.selected.min(len - 1)] {
                Row::Folder(ti) => {
                    let t = &cx.trips[ti];
                    Transition::Push(Screen::TripDelete(TripDeleteScreen::new(t.id, &t.name)))
                }
                Row::Route(_) | Row::Day { .. } => Transition::None,
            },
            Gesture::Back => Transition::Pop, // top level → Home/Menu; day list → top level
            _ => Transition::None,
        }
    }

    /// The route-row press flow, shared by both scopes: mid-ride it asks whether to swap or
    /// re-ride; from Idle it opens the Route overview.
    fn press_route(&self, i: usize, cx: &mut Ctx) -> Transition {
        if cx.navigator.route_unaccepted(i) {
            return Transition::None;
        }
        let Some(&id) = cx.route_ids.get(i) else { return Transition::None };
        if cx.recorder.recording() {
            if cx.navigator.route_state().active_route == Some(id) {
                return Transition::Root(Screen::Map(MapScreen::new()));
            }
            return Transition::Push(Screen::RouteSwap(RouteSwapScreen::new(id)));
        }
        let prev = cx.navigator.replace_active_route(id);
        Transition::Push(Screen::RouteOverview(RouteOverviewScreen::new(id, prev)))
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        let (w, h) = (rx.w, rx.h);
        let routes = rx.routes;
        let trips = rx.trips;

        let mut rows: heapless::Vec<Row, ROW_CAP> = heapless::Vec::new();
        self.build_rows(trips, routes.len(), rx.internal_routes, &mut rows);
        let total = rows.len();
        // The window helper spaces rows by the kit's gap; these rows stand further apart.
        let heights: heapless::Vec<i32, ROW_CAP> = rows.iter().map(|row| row.height() + GAP - ROW_GAP).collect();
        let sel = self.selected.min(total.saturating_sub(1));
        let avail = h - TOP - 8;
        let (first, end) = window_by_height(&heights, sel, avail);

        // The title is "ROUTES" at the top level and the trip's name in a day list.
        let trip = match self.scope {
            RouteMenuScope::TopLevel => None,
            RouteMenuScope::Trip { trip_id } => trips.iter().find(|t| t.id == trip_id),
        };
        let counter = list::counter(if total == 0 { 0 } else { sel + 1 }, total, end - first);
        match trip {
            Some(t) => {
                // The title and the counter both keep 14 px from the bar's ends, and 8 px apart.
                let counter_w = if counter.is_empty() { 0 } else { text_width(&counter, Font::Label) as i32 + 8 };
                name_frame(cv, w, h, &fit(&t.name, w - 28 - counter_w, Font::Body), &counter);
            }
            None => title_frame(cv, w, h, rx.t(Msg::RouteMenuTitle), &counter),
        }

        if total == 0 {
            let sub = match self.scope {
                RouteMenuScope::TopLevel => rx.t(Msg::RouteMenuNoRoutesSub),
                RouteMenuScope::Trip { .. } => rx.t(Msg::RouteMenuFolderEmptySub),
            };
            empty_state(cv, w, h, rx.t(Msg::RouteMenuNoRoutes), sub);
            return;
        }

        if trip.is_some() && end > first {
            // The itinerary line joins the visible days' markers.
            let top = TOP + DAY_H / 2;
            let bottom =
                TOP + heights[first..end].iter().sum::<i32>() + (end - first) as i32 * ROW_GAP - GAP - DAY_H / 2;
            cv.vline(MARK_X, top, bottom - top, 2, palette::SUBTEXT);
        }
        let lang = rx.settings.language;
        let mut y = TOP;
        for i in first..end {
            let selected = i == sel;
            let unaccepted =
                |ri: usize| (rx.unaccepted_routes & (1 << ri) != 0).then(|| rx.t(Msg::RouteMenuUnaccepted));
            match rows[i] {
                Row::Folder(ti) => {
                    let t = &trips[ti];
                    let area = rect(ROW_X, y, w - 2 * ROW_X, FOLDER_H);
                    let ink = library::folder(cv, area, rx.t(Msg::RidesTrip), selected);
                    let x = ROW_X + library::TEXT_DX;
                    let (name, font) = row_name(&rx.marquee, &t.name, w - ROW_X - 1 - x, selected.then_some(area));
                    at_cap(cv, &name, x, y + FOLDER_NAME_CAP, font, TextAlign::Left, ink);
                    // The line may run to the face's edge, so the day count fits in every language.
                    let meta = trip_meta(t, t.progress_in(rx.trip_progress), lang, w - ROW_X - 2 - x);
                    at_cap(cv, &meta, x, y + FOLDER_LINE3_CAP, Font::Caption, TextAlign::Left, sub_ink(ink));
                }
                Row::Route(ri) => {
                    let r = &routes[ri];
                    let area = rect(ROW_X, y, w - 2 * ROW_X, TAB_ROW_H);
                    let mut figure: heapless::String<8> = heapless::String::new();
                    let _ = write!(figure, "{}", r.distance_km);
                    let ink = library::tab_row(cv, area, &figure, "km", TAB_W, selected);
                    let x = library::tab_row_text_x(area, TAB_W);
                    let (name, font) = row_name(&rx.marquee, &r.name, w - ROW_X - 1 - x, selected.then_some(area));
                    at_cap(cv, &name, x, y + TAB_LINE1_CAP, font, TextAlign::Left, ink);
                    route_stats(cv, x, y + TAB_LINE2_CAP, r, None, unaccepted(ri), sub_ink(ink));
                }
                Row::Day { day, route } => {
                    let Some(t) = trip else { return };
                    let progress = t.progress_in(rx.trip_progress);
                    let r = &routes[route];
                    let area = rect(DAY_X, y, w - ROW_X - DAY_X, DAY_H);
                    let ink = raised(cv, area, selected, Guard::Press, 0.0);
                    day_marker(cv, y + DAY_H / 2, selected, t.is_ticked(day, progress));
                    let x = DAY_X + library::TEXT_DX;
                    let mut head: heapless::String<24> = heapless::String::new();
                    let _ = write!(head, "{} {}", tr(Msg::RouteMenuDay, lang), day + 1);
                    if let Some(date) = t.day_date(day, progress) {
                        let _ = write!(head, " · {}", tr(weekday(date), lang));
                    }
                    at_cap(cv, &head, x, y + 5, Font::Caption, TextAlign::Left, sub_ink(ink));
                    let place = day_place(&r.name, day + 1).unwrap_or(&r.name);
                    let (name, font) = row_name(&rx.marquee, place, w - ROW_X - 1 - x, selected.then_some(area));
                    at_cap(cv, &name, x, y + 20, font, TextAlign::Left, ink);
                    let km = Some(r.distance_km);
                    route_stats(cv, x, y + 45, r, km, unaccepted(route), sub_ink(ink));
                }
            }
            y += rows[i].height() + GAP;
        }
        list::scrollbar(cv, w - 8, TOP, avail, total, first, end - first);
    }
}

/// A row's name, in Body or in Label when only that fits up to the face's edge, `room` wide.
/// A longer name scrolls inside `scroll`, or is cut.
fn row_name(marquee: &MarqueeFrame, name: &str, room: i32, scroll: Option<Rectangle>) -> (Fitted, Font) {
    let font = fit_font(name, room, &[Font::Body, Font::Label]);
    (marquee.fit(name, room, font, scroll), font)
}

impl Row {
    fn height(self) -> i32 {
        match self {
            Row::Folder(_) => FOLDER_H,
            Row::Route(_) => TAB_ROW_H,
            Row::Day { .. } => DAY_H,
        }
    }
}

/// The list's top, and the gap between rows.
const TOP: i32 = 44;
const GAP: i32 = 6;
/// The distance tab of a route row.
const TAB_W: i32 = 47;
/// A day row, right of the itinerary line, and the line's x.
const DAY_X: i32 = 32;
const DAY_H: i32 = 62;
const MARK_X: i32 = 17;

/// A day's marker on the itinerary line, centred at `cy`: a ring, amber under the cursor, with a
/// check once the day is ridden, and a stub to its row.
fn day_marker(cv: &mut impl Surface, cy: i32, selected: bool, ridden: bool) {
    use palette::*;
    let c = Point::new(MARK_X + 1, cy);
    cv.hline(c.x + 8, cy, DAY_X - c.x - 8, SUBTEXT);
    cv.disc(c, 8, SUBTEXT);
    cv.disc(c, 6, if selected { AMBER } else { PARCHMENT });
    if ridden {
        row_check(cv, c, if selected { ON_ACCENT } else { INK });
    }
}

/// The stats line of a route at the cap top `cap`: the climb, after the distance when `km` names
/// it. A route the rider has not accepted says so instead.
fn route_stats(
    cv: &mut impl Surface,
    x: i32,
    cap: i32,
    r: &RouteSummary,
    km: Option<u32>,
    unaccepted: Option<&str>,
    ink: u16,
) {
    let sy = cap - LINE2_FONT.cap_top() as i32;
    if let Some(label) = unaccepted {
        cv.text(label, Point::new(x, sy), LINE2_FONT, TextAlign::Left, ink);
        return;
    }
    let mut x = x;
    if let Some(km) = km {
        let mut dist: heapless::String<12> = heapless::String::new();
        let _ = write!(dist, "{km} km");
        cv.text(&dist, Point::new(x, sy), LINE2_FONT, TextAlign::Left, ink);
        x += text_width(&dist, LINE2_FONT) as i32 + 8;
    }
    climb_group(cv, x, sy, &climb_label(r.climb_m), ink);
}

fn climb_label(climb_m: u32) -> heapless::String<12> {
    let mut climb = heapless::String::new();
    let _ = write!(climb, "{climb_m} m");
    climb
}

/// Draw the climb group at `x`: the triangle, then `climb`. The triangle is drawn, because the
/// panel font has no `↑` glyph.
pub(super) fn climb_group(cv: &mut impl Surface, x: i32, sy: i32, climb: &str, color: u16) {
    // The base sits on the baseline, so the triangle reads as a capital.
    let base = sy + LINE2_FONT.cap_bottom() as i32 - 1;
    cv.triangle(
        Point::new(x, base),
        Point::new(x + CLIMB_TRI, base),
        Point::new(x + CLIMB_TRI / 2, base - CLIMB_TRI),
        color,
    );
    cv.text(climb, Point::new(x + CLIMB_GLYPH_W, sy), LINE2_FONT, TextAlign::Left, color);
}

/// The place in a day route's name: "Brig" in "Day 3 Brig", in any language, when the number is
/// `number`. The phone names day routes this way; any other name has no place.
pub(super) fn day_place(name: &str, number: u16) -> Option<&str> {
    let mut words = name.splitn(3, ' ');
    let (_, n, place) = (words.next()?, words.next()?, words.next()?.trim());
    (n.parse::<u16>().ok()? == number && !place.is_empty()).then_some(place)
}

/// The weekday of `date`, in days since 1970-01-01, which was a Thursday.
fn weekday(date: u16) -> Msg {
    WEEKDAYS[(usize::from(date) + 3) % 7]
}

/// Line 2 of a trip row: the next day, or done, then the day count when it fits `budget_px`. A
/// trip without a day to pick has neither.
fn trip_meta(t: &TripSummary, progress: Option<&TripProgress>, lang: Language, budget_px: i32) -> heapless::String<48> {
    let mut s = heapless::String::new();
    if t.is_empty_folder() {
        let _ = s.push_str(tr(Msg::RouteMenuNoDays, lang));
        return s;
    }
    match t.next_day(progress) {
        Some(k) => {
            let _ = write!(s, "{} {} {}", tr(Msg::RouteMenuDay, lang), k + 1, tr(Msg::RouteMenuDayNext, lang));
        }
        None => {
            let _ = s.push_str(tr(Msg::RouteMenuTripDone, lang));
        }
    }
    let n = t.stage_ids.len();
    let word = tr(if n == 1 { Msg::RouteMenuDayOne } else { Msg::RouteMenuDays }, lang);
    let mut count: heapless::String<24> = heapless::String::new();
    let _ = write!(count, " · {n} {word}");
    let chars = s.chars().count() + count.chars().count();
    if chars as i32 * LINE2_FONT.char_width() as i32 <= budget_px {
        let _ = s.push_str(&count);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::{Activity, Mode};
    use crate::screen::test_ctx;
    use crate::settings::Language;
    use crate::trip::TripInput;
    use crate::{AppState, Settings};
    use obc_map_scene::BBox;

    /// A minimal named route summary; `handle` only reads the name.
    fn summary(name: &str) -> RouteSummary {
        RouteSummary {
            name: heapless::String::try_from(name).unwrap(),
            distance_km: 10,
            climb_m: 100,
            bbox: BBox { min_lon: 0, min_lat: 0, max_lon: 0, max_lat: 0 },
            start_lon: 0,
            start_lat: 0,
        }
    }

    /// A resolved trip over the given catalog indices, against a catalog whose ids equal indices.
    fn trip(
        id: crate::CatalogObjectId,
        name: &str,
        stages: &[crate::CatalogObjectId],
        catalog: &[RouteSummary],
    ) -> TripSummary {
        let ids: heapless::Vec<crate::CatalogObjectId, { crate::route::MAX_ROUTES }> =
            (0..catalog.len() as crate::CatalogObjectId).collect();
        TripSummary::resolve(&TripInput { id, key: 1, name, start_date: 0, stage_ids: stages }, catalog, &ids)
    }

    fn run(
        scr: &mut RouteMenuScreen,
        act: &mut Activity,
        rec: &mut crate::RecorderMachine,
        routes: &[RouteSummary],
        trips: &[TripSummary],
        g: Gesture,
    ) -> Transition {
        let mut navigator = crate::navigator::NavigatorMachine::new();
        run_with_nav(scr, act, rec, &mut navigator, routes, trips, g)
    }

    fn run_with_nav(
        scr: &mut RouteMenuScreen,
        act: &mut Activity,
        rec: &mut crate::RecorderMachine,
        navigator: &mut crate::navigator::NavigatorMachine,
        routes: &[RouteSummary],
        trips: &[TripSummary],
        g: Gesture,
    ) -> Transition {
        let mut st = AppState::new(0, 0, 1.0);
        let mut settings = Settings::default();
        let mut cx = Ctx { routes, trips, recorder: rec, navigator, ..test_ctx(&mut st, act, &mut settings) };
        scr.handle(g, &mut cx)
    }

    #[test]
    fn picking_a_route_during_a_route_less_ride_opens_the_swap() {
        let mut rec = crate::RecorderMachine::new();
        let routes = [summary("A"), summary("B")];
        let mut act = Activity::new(Mode::Riding);
        let mut navigator = crate::navigator::NavigatorMachine::new();
        rec.test_open();
        assert_eq!(navigator.route_state().active_route, None);
        let mut scr = RouteMenuScreen::new();
        let t = run_with_nav(&mut scr, &mut act, &mut rec, &mut navigator, &routes, &[], Gesture::Press);
        assert!(matches!(t, Transition::Push(Screen::RouteSwap(_))), "the guarded swap card opens");
        assert_eq!(navigator.route_state().active_route, None);
    }

    #[test]
    fn top_level_lists_folders_then_unfiled_routes() {
        let mut rec = crate::RecorderMachine::new();
        let routes = [summary("A"), summary("B"), summary("C")];
        let trips = [trip(9, "Trip", &[0, 1], &routes)];
        // Row 0 is the folder; row 1 is the one unfiled route, catalog index 2.
        let mut scr = RouteMenuScreen::new();
        let mut act = Activity::new(Mode::Idle);
        let t = run(&mut scr, &mut act, &mut rec, &routes, &trips, Gesture::Press);
        assert!(
            matches!(t, Transition::Push(Screen::RouteMenu(_))),
            "pressing a folder opens its stage list (a scoped Route menu)"
        );
        let mut scr = RouteMenuScreen::new();
        run(&mut scr, &mut Activity::new(Mode::Idle), &mut rec, &routes, &trips, Gesture::Step(1)); // → row 1
        let mut act = Activity::new(Mode::Idle);
        let mut navigator = crate::navigator::NavigatorMachine::new();
        let t = run_with_nav(&mut scr, &mut act, &mut rec, &mut navigator, &routes, &trips, Gesture::Press);
        assert!(matches!(t, Transition::Push(Screen::RouteOverview(_))), "the loose route opens its overview");
        assert_eq!(
            navigator.route_state().active_route,
            Some(2),
            "and it's the unfiled catalog route (index 2), not a filed one"
        );
    }

    #[test]
    fn internal_routes_are_absent_from_both_scopes_and_selection_follows_the_saved_route() {
        let routes = [summary("Saved A"), summary("Visit"), summary("Saved B")];
        let mut rows = heapless::Vec::new();
        let mut menu = RouteMenuScreen::new();
        menu.build_rows(&[], routes.len(), 0b010, &mut rows);
        assert!(matches!(rows.as_slice(), [Row::Route(0), Row::Route(2)]));
        menu.selected = 1;
        menu.pin(&rows, &[], &[10, 20, 30]);
        menu.refresh_rows(&[5, 10, 20, 30], &[], 4, 0b0011);
        assert_eq!(menu.selected, 1);
        assert!(matches!(menu.sel_id, Some(SelId::Route(30))));

        let trips = [trip(9, "Tour", &[0, 1, 2], &routes)];
        RouteMenuScreen::trip(&trips[0], None).build_rows(&trips, routes.len(), 0b010, &mut rows);
        assert!(matches!(rows.as_slice(), [Row::Day { day: 0, route: 0 }, Row::Day { day: 2, route: 2 }]));
        RouteMenuScreen::new().build_rows(&[], 1, 1, &mut rows);
        assert!(rows.is_empty(), "an internal-only catalog has no saved routes");
    }

    #[test]
    fn long_press_folder_opens_the_delete_confirm() {
        let mut rec = crate::RecorderMachine::new();
        let routes = [summary("A"), summary("B")];
        let trips = [trip(42, "Trip", &[0, 1], &routes)];
        let mut scr = RouteMenuScreen::new();
        let t = run(&mut scr, &mut Activity::new(Mode::Idle), &mut rec, &routes, &trips, Gesture::Hold);
        assert!(matches!(t, Transition::Push(Screen::TripDelete(_))), "a folder long-press confirms a cascade delete");
    }

    #[test]
    fn long_press_route_does_nothing() {
        let mut rec = crate::RecorderMachine::new();
        let routes = [summary("A")];
        let mut scr = RouteMenuScreen::new();
        let t = run(&mut scr, &mut Activity::new(Mode::Idle), &mut rec, &routes, &[], Gesture::Hold);
        assert!(matches!(t, Transition::None));
    }

    #[test]
    fn a_day_press_opens_the_day_route() {
        let mut rec = crate::RecorderMachine::new();
        let routes = [summary("A"), summary("B"), summary("C")];
        let trips = [trip(9, "Trip", &[1, 2], &routes)]; // members: catalog indices 1, 2
        let mut scr = RouteMenuScreen::trip(&trips[0], None);
        let mut act = Activity::new(Mode::Idle);
        let mut navigator = crate::navigator::NavigatorMachine::new();
        let t = run_with_nav(&mut scr, &mut act, &mut rec, &mut navigator, &routes, &trips, Gesture::Press);
        assert!(matches!(t, Transition::Push(Screen::RouteOverview(_))));
        assert_eq!(navigator.route_state().active_route, Some(1), "Day 1 is catalog route 1");
    }

    #[test]
    fn empty_folder_has_no_rows_and_backs_out() {
        let mut rec = crate::RecorderMachine::new();
        let routes = [summary("A")];
        let trips = [trip(9, "Trip", &[99], &routes)]; // the only ref dangles
        assert!(trips[0].is_empty_folder());
        let mut scr = RouteMenuScreen::trip(&trips[0], None);
        let t = run(&mut scr, &mut Activity::new(Mode::Idle), &mut rec, &routes, &trips, Gesture::Back);
        assert!(matches!(t, Transition::Pop), "Back leaves the empty folder");
        let mut scr = RouteMenuScreen::trip(&trips[0], None);
        let t = run(&mut scr, &mut Activity::new(Mode::Idle), &mut rec, &routes, &trips, Gesture::Press);
        assert!(matches!(t, Transition::None), "a press in an empty folder does nothing");
    }

    /// Three days on catalog routes 0, 1 and 2, keyed 1, starting Monday 2025-09-29.
    fn three_days(routes: &[RouteSummary]) -> TripSummary {
        let ids = [0, 1, 2];
        TripSummary::resolve(&TripInput { id: 9, key: 1, name: "Alps", start_date: MON, stage_ids: &ids }, routes, &ids)
    }

    const MON: u16 = 20_360;

    fn finished(last: u16) -> TripProgress {
        TripProgress {
            key: 1,
            day: last,
            day_route: crate::trip::RouteVersion { id: u64::from(last), revision: 1 },
            metres: 0,
            last_finished: Some(last),
            dates: [0; obc_route::MAX_TRIP_DAYS],
        }
    }

    #[test]
    fn trip_row_says_what_is_next() {
        let t = three_days(&[]);
        let meta = |p: Option<&TripProgress>| trip_meta(&t, p, Language::En, 200);
        assert_eq!(meta(None), "Day 1 next · 3 days");
        assert_eq!(meta(Some(&finished(0))), "Day 2 next · 3 days");
        assert_eq!(meta(Some(&finished(2))), "Done · 3 days");
        assert_eq!(trip_meta(&t, None, Language::En, 180), "Day 1 next", "the count drops whole");
    }

    #[test]
    fn every_language_keeps_the_day_count_on_a_panel_wide_row() {
        let budget = 240 - 2 * ROW_X - library::TEXT_DX - 2;
        let t = three_days(&[]);
        for lang in Language::ALL {
            for p in [None, Some(&finished(2))] {
                let meta = trip_meta(&t, p, lang, budget);
                assert!(meta.ends_with(tr(Msg::RouteMenuDays, lang)), "{lang:?}: {meta}");
            }
        }
    }

    #[test]
    fn a_trip_without_a_day_route_has_no_days() {
        let trip = |stage_ids| {
            TripSummary::resolve(&TripInput { id: 9, key: 1, name: "Alps", start_date: 0, stage_ids }, &[], &[])
        };
        assert_eq!(trip_meta(&trip(&[]), None, Language::En, 200), "No days", "not \"Done · 0 days\"");
        // No day route is in the catalog.
        let dangling = trip(&[0, 1, 2]);
        assert_eq!(trip_meta(&dangling, None, Language::En, 200), "No days");
        let mut rows = heapless::Vec::new();
        RouteMenuScreen::trip(&dangling, None).build_rows(std::slice::from_ref(&dangling), 0, 0, &mut rows);
        assert!(rows.is_empty(), "the day list has nothing to pick");
    }

    #[test]
    fn the_day_list_opens_on_the_next_day() {
        let routes = [summary("A"), summary("B"), summary("C")];
        let t = three_days(&routes);
        assert_eq!(RouteMenuScreen::trip(&t, None).selected, 0);
        assert_eq!(RouteMenuScreen::trip(&t, Some(&finished(1))).selected, 2);
        assert_eq!(RouteMenuScreen::trip(&t, Some(&finished(2))).selected, 0, "a done trip opens on Day 1");
    }

    #[test]
    fn a_day_route_name_gives_its_place() {
        assert_eq!(day_place("Day 3 Brig", 3), Some("Brig"));
        assert_eq!(day_place("Tag 2 Ulrichen ob Brig", 2), Some("Ulrichen ob Brig"));
        assert_eq!(day_place("Day 3 Brig", 2), None, "another day's number");
        assert_eq!(day_place("Grimsel climb", 1), None);
        assert_eq!(day_place("Day 3", 3), None);
    }

    #[test]
    fn weekdays_count_from_a_thursday_epoch() {
        assert!(matches!(weekday(0), Msg::WeekdayThu));
        assert!(matches!(weekday(MON), Msg::WeekdayMon));
        assert!(matches!(weekday(MON + 6), Msg::WeekdaySun));
    }
}
