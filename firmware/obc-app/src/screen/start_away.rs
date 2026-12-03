//! Choose a connecting route to the start or the nearest point of the stored route.
//! Distances are straight-line estimates from the fix at Press. A failed plan leaves an explicit
//! option to start without connecting directions.

use core::fmt::Write;

use obc_route::RouteMatch;

use super::vocab::chrome::{at_cap, name_frame, wrapped_aligned, TITLE_BAR_H};
use super::vocab::fmt::write_distance_split;
use super::vocab::rows::{action_row, option_row, row_rect, sub_ink, Guard};
use super::{Ctx, NavPlanningScreen, Prepare, Render, Screen, Transition};
use crate::input::Gesture;
use crate::navigator::NavigatorIntent;
use crate::settings::Units;
use crate::{DetourRequest, Msg};
use embedded_graphics::prelude::Point;
use obc_render::{
    rect,
    text::{Font, TextAlign},
    Surface,
};

/// Straight-line metres from the route start past which START RIDE asks how to begin.
pub(crate) const START_AWAY_M: u32 = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    RideToStart,
    JoinNearest,
    StartWithout,
    Cancel,
}

/// The route point nearest the fix, which needs the route geometry and so waits for `prepare`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Nearest {
    Pending,
    Found { dist_m: u32, along_m: u32 },
    Missing,
}

#[derive(Debug)]
pub struct StartAwayScreen {
    route: crate::CatalogObjectId,
    /// The fix at the press, `(lon, lat)` µdeg.
    from: (i32, i32),
    start_m: u32,
    nearest: Nearest,
    failed_start: bool,
    failed_join: bool,
    selected: Row,
}

impl StartAwayScreen {
    /// The prompt for START RIDE on catalog route `route`, or `None` when the rider can start as
    /// usual: no fix, or within [`START_AWAY_M`] of the start.
    pub(crate) fn ask(cx: &Ctx, route: crate::CatalogObjectId) -> Option<Self> {
        let fix = cx.state.user_fix?;
        let summary = cx.route(route)?;
        let from = (fix.lon, fix.lat);
        let start_m = obc_map_scene::ground_dist_m(from, (summary.start_lon, summary.start_lat)) as u32;
        (start_m > START_AWAY_M).then_some(StartAwayScreen {
            route,
            from,
            start_m,
            nearest: Nearest::Pending,
            failed_start: false,
            failed_join: false,
            selected: Row::RideToStart,
        })
    }

    /// The prompt with the plan mock's figures, for the copy-fit gate.
    #[cfg(test)]
    pub(crate) fn sample(no_route: bool) -> Self {
        let nearest = Nearest::Found { dist_m: 4_100, along_m: 12_000 };
        StartAwayScreen {
            route: 0,
            from: (0, 0),
            start_m: 3_200,
            nearest,
            failed_start: no_route,
            failed_join: no_route,
            selected: Row::RideToStart,
        }
    }

    pub(crate) fn route(&self) -> crate::CatalogObjectId {
        self.route
    }

    /// The selected connection failed. Keep the other connection and offer an unguided start.
    pub(crate) fn set_no_route(&mut self) {
        match self.selected {
            Row::RideToStart => self.failed_start = true,
            Row::JoinNearest => self.failed_join = true,
            _ => {}
        }
        self.selected = Row::StartWithout;
    }

    fn join(&self) -> Option<(u32, u32)> {
        match self.nearest {
            Nearest::Found { dist_m, along_m } => Some((dist_m, along_m)),
            _ => None,
        }
    }

    fn rows(&self) -> heapless::Vec<Row, 3> {
        let mut rows = heapless::Vec::new();
        if !self.failed_start {
            let _ = rows.push(Row::RideToStart);
        }
        if !self.failed_join && self.join().is_some_and(|(_, along_m)| along_m >= START_AWAY_M) {
            let _ = rows.push(Row::JoinNearest);
        }
        if self.failed_start || self.failed_join {
            let _ = rows.push(Row::StartWithout);
        }
        let _ = rows.push(Row::Cancel);
        rows
    }

    /// The cursor's row index. A row that went away puts the cursor on the first.
    fn cursor(&self, rows: &[Row]) -> usize {
        rows.iter().position(|&r| r == self.selected).unwrap_or(0)
    }

    /// Project onto the whole route. The live matcher's GPS tolerance breaks ties toward the
    /// earliest occurrence of repeated geometry.
    pub(crate) fn prepare(&mut self, px: &mut Prepare) {
        if self.nearest != Nearest::Pending || px.active_route != Some(self.route) {
            return;
        }
        let Some(route) = px.route else { return };
        self.nearest = match RouteMatch::nearest(self.from.0, self.from.1, route, 8.0) {
            Some(m) => Nearest::Found { dist_m: m.dist_m, along_m: m.progress_m },
            None => Nearest::Missing,
        };
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        if !cx.route_available(self.route) {
            return Transition::Pop;
        }
        let rows = self.rows();
        let i = self.cursor(&rows);
        match g {
            Gesture::Step(n) => {
                self.selected = rows[super::vocab::list::step_selection(i, n, rows.len())];
                Transition::None
            }
            Gesture::Press => match rows[i] {
                Row::RideToStart | Row::JoinNearest => {
                    let target_m = if rows[i] == Row::JoinNearest {
                        let Some((dist_m, along_m)) = self.join() else { return Transition::None };
                        if dist_m < 15 {
                            return super::start_ride(cx, self.route);
                        }
                        along_m
                    } else {
                        0
                    };
                    if !cx.state.has_nav_graph {
                        self.failed_start = true;
                        self.failed_join = true;
                        self.set_no_route();
                        return Transition::None;
                    }
                    cx.navigator.admit_intent(NavigatorIntent::PlanDetour(DetourRequest::approach(
                        self.route, self.from, target_m,
                    )));
                    Transition::Push(Screen::NavPlanning(NavPlanningScreen::approach()))
                }
                Row::StartWithout => super::start_ride(cx, self.route),
                Row::Cancel => Transition::Pop,
            },
            Gesture::Back => Transition::Pop,
            _ => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use super::palette::*;
        let (w, h) = (rx.w, rx.h);
        let name = rx.route(self.route).map_or("", |r| r.name.as_str());
        let title = rx.marquee.fit(name, w - 28, Font::Body, Some(rect(0, 0, w, TITLE_BAR_H)));
        name_frame(cv, w, h, &title, "");

        // The question fits one line; the failure is a sentence, so it wraps in the small cut.
        let failed = self.failed_start || self.failed_join;
        if failed {
            wrapped_aligned(cv, rx.t(Msg::StartAwayNoRoute), 16, 42, w - 32, Font::Caption, TextAlign::Left, SUBTEXT);
        } else {
            at_cap(cv, rx.t(Msg::StartAwayWhere), 16, 56, Font::Body, TextAlign::Left, INK);
        }

        let units = rx.settings.units;
        let away = |m: u32| {
            let mut s: heapless::String<32> = heapless::String::new();
            push_distance(&mut s, m, units);
            let _ = s.push_str(rx.t(Msg::StartAwayAway));
            s
        };
        let to_start = away(self.start_m);
        let mut join_label: heapless::String<32> = heapless::String::new();
        let mut to_join: heapless::String<32> = heapless::String::new();
        if let Some((dist_m, along_m)) = self.join() {
            let unit = if units.is_imperial() { "mi" } else { "km" };
            let along = (units.dist(along_m as f32 / 1000.0) + 0.5) as u32;
            let _ = write!(join_label, "{}{unit} {along}", rx.t(Msg::StartAwayJoinAt));
            to_join = away(dist_m);
        }

        let rows = self.rows();
        let cursor = self.cursor(&rows);
        for (i, row) in rows.iter().enumerate() {
            let selected = i == cursor;
            if *row == Row::Cancel {
                let area = row_rect(CANCEL_TOP, w, CANCEL_H);
                action_row(cv, area, rx.t(Msg::ExitCancel), None, selected, true, Guard::Press, 0.0);
                continue;
            }
            let area = row_rect(ROWS_TOP + i as i32 * ROW_PITCH, w, ROW_H);
            let (label, hint, dx) = match row {
                Row::RideToStart => (rx.t(Msg::StartAwayRideToStart), Some(to_start.as_str()), ICON_DX),
                Row::JoinNearest => (join_label.as_str(), Some(to_join.as_str()), ICON_DX),
                _ => (rx.t(Msg::StartAwayStartWithout), None, 10),
            };
            let ink = option_row(cv, area, label, hint, dx, selected, Guard::Press, 0.0);
            let (x, y) = (area.top_left.x, area.top_left.y);
            match row {
                Row::RideToStart => start_flag(cv, x, y, ink),
                Row::JoinNearest => merge_sign(cv, x, y, ink),
                _ => {}
            }
        }
    }
}

/// The answers under the question, and Cancel at the foot.
const ROWS_TOP: i32 = 91;
const ROW_H: i32 = 66;
const ROW_PITCH: i32 = 78;
const CANCEL_TOP: i32 = 251;
const CANCEL_H: i32 = 43;
/// Where an answer's text starts, clear of its sign.
const ICON_DX: i32 = 40;

/// The start flag of Ride to start, in the sign slot of the row whose top-left is `(x, y)`.
fn start_flag(cv: &mut impl Surface, x: i32, y: i32, ink: u16) {
    let cloth = sub_ink(ink);
    cv.fill(rect(x + 10, y + 9, 3, 25), ink);
    cv.fill(rect(x + 13, y + 10, 8, 2), cloth);
    cv.fill(rect(x + 13, y + 12, 17, 8), cloth);
    cv.fill(rect(x + 20, y + 20, 9, 2), cloth);
}

/// The merge sign of Join at: a lane joining the route's arrow from the left.
fn merge_sign(cv: &mut impl Surface, x: i32, y: i32, ink: u16) {
    let lane = sub_ink(ink);
    for dx in 0..3 {
        cv.line(Point::new(x + 10 + dx, y + 32), Point::new(x + 20 + dx, y + 18), lane);
    }
    cv.triangle(Point::new(x + 23, y + 9), Point::new(x + 17, y + 16), Point::new(x + 29, y + 16), ink);
    cv.fill(rect(x + 22, y + 16, 3, 17), ink);
}

/// `3.2 km` or `400 m`: whole metres below a kilometre, one decimal above.
fn push_distance<const N: usize>(s: &mut heapless::String<N>, m: u32, units: Units) {
    let mut value: heapless::String<8> = heapless::String::new();
    let unit = write_distance_split(&mut value, m, units);
    let _ = write!(s, "{value} {unit}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::test_ctx;
    use crate::settings::Settings;
    use crate::{Activity, AppState};
    use obc_ports::Fix;

    fn route() -> obc_route::RouteSummary {
        obc_route::RouteSummary {
            name: heapless::String::try_from("Day 2").unwrap(),
            distance_km: 20,
            climb_m: 0,
            bbox: obc_map_scene::BBox { min_lon: 0, min_lat: 0, max_lon: 0, max_lat: 0 },
            start_lon: 0,
            start_lat: 0,
        }
    }

    /// The prompt asks only with a fix beyond the threshold; the rows follow what is known.
    #[test]
    fn the_prompt_asks_only_away_from_the_start_and_offers_what_it_knows() {
        let routes = [route()];
        let mut settings = Settings::default();
        let mut activity = Activity::new(crate::Mode::Idle);
        // 0.001° of latitude is about 111 m, so 0.002° is past the threshold and 0.001° is not.
        for (lat, asks) in [(1_000, false), (2_000, true)] {
            let mut state = AppState::new(0, 0, 1.0);
            state.user_fix = Some(Fix::at(lat, 0));
            let cx = Ctx { routes: &routes, ..test_ctx(&mut state, &mut activity, &mut settings) };
            assert_eq!(StartAwayScreen::ask(&cx, 0).is_some(), asks, "fix {lat} µdeg north of the start");
        }
        let mut state = AppState::new(0, 0, 1.0);
        let cx = Ctx { routes: &routes, ..test_ctx(&mut state, &mut activity, &mut settings) };
        assert!(StartAwayScreen::ask(&cx, 0).is_none(), "without a fix START RIDE starts as usual");

        let mut state = AppState::new(0, 0, 1.0);
        state.user_fix = Some(Fix::at(30_000, 0));
        let cx = Ctx { routes: &routes, ..test_ctx(&mut state, &mut activity, &mut settings) };
        let mut prompt = StartAwayScreen::ask(&cx, 0).unwrap();
        assert_eq!(prompt.rows().as_slice(), [Row::RideToStart, Row::Cancel], "no Join row before the projection");
        prompt.nearest = Nearest::Found { dist_m: 400, along_m: START_AWAY_M - 1 };
        assert_eq!(prompt.rows().as_slice(), [Row::RideToStart, Row::Cancel], "a join near the start is Ride to start");
        prompt.nearest = Nearest::Found { dist_m: 400, along_m: 12_000 };
        assert_eq!(prompt.rows().as_slice(), [Row::RideToStart, Row::JoinNearest, Row::Cancel]);
        prompt.set_no_route();
        assert_eq!(prompt.rows().as_slice(), [Row::JoinNearest, Row::StartWithout, Row::Cancel]);
        assert_eq!(prompt.selected, Row::StartWithout);
        // After a failure a row that starts the ride stays, wherever the join point is.
        for nearest in [Nearest::Found { dist_m: 300, along_m: 0 }, Nearest::Pending, Nearest::Missing] {
            prompt.nearest = nearest;
            assert_eq!(prompt.rows().as_slice(), [Row::StartWithout, Row::Cancel], "{nearest:?}");
        }
    }
}
