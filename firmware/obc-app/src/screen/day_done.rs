//! The card after Finish on a trip day. DAY N DONE shows today's ledger and tomorrow's day, and
//! flips to TOMORROW: tomorrow's profile over its distance and time estimate. TRIP DONE shows the
//! trip's totals beside the parked bike, then today's ledger, and has no page 2. OK returns Home.
//!
//! [`App::land_day_done`](crate::App) opens it when the store confirms the save of a ride on a trip
//! day, so every Finish that names [`Save`](crate::RecorderIntent::Save) leads here. Tomorrow's
//! profile is a derived read into the ride profile's buffer: the rest of the day before and the day,
//! joined, without building the route that joins them.

use core::fmt::Write;

use embedded_graphics::prelude::Point;
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Surface,
};

use super::vocab::art::{parked_bike, PARKED_BIKE_DX};
use super::vocab::band::ElevationBand;
use super::vocab::chrome::{at_cap, title_frame, LIST_TOP};
use super::vocab::fmt::{distance_figure, duration_hms};
use super::vocab::library::{climb_arrow, climb_group, climb_group_w, ARROW_W};
use super::vocab::marquee::fit;
use super::vocab::pager::ContentPager;
use super::vocab::rows::{draw_guarded_rows, ledger_row, Guard, GuardedRowsGeometry, MenuItem};
use super::{palette, Ctx, Render, ScreenTick, Transition};
use crate::input::Gesture;
use crate::route::RouteSummary;
use crate::settings::Units;
use crate::trip::{DayLoad, TripSummary};
use crate::{CatalogObjectId, Msg};

/// Today's ledger: three rows, each over a rule, under its caption on DAY N DONE and under the
/// trip on TRIP DONE.
const DAY_LEDGER_TOP: i32 = 53;
const TRIP_LEDGER_TOP: i32 = 149;
const ROW_PITCH: i32 = 36;
const ROW_RULE: i32 = 40;

/// The left edge of the text.
const TEXT_X: i32 = 16;

/// Page 2: the name, the profile band, and the two ledger rows under it.
const NAME_TOP: i32 = LIST_TOP + 2;
const PROFILE_X: i32 = 12;
const PROFILE_TOP: i32 = 72;
const PROFILE_H: i32 = 111;
const PAGE2_ROWS_TOP: i32 = 186;

/// The OK row, at the bottom of the frame.
const OK_ROW_H: i32 = 38;

/// A finished ride's numbers, as the Paused page showed them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RideTotals {
    pub distance_m: u32,
    pub moving_s: u32,
    pub climb_m: u32,
}

#[derive(Debug)]
pub struct DayDoneScreen {
    today: RideTotals,
    /// The saved ride. The trip totals add today's numbers in its place, so they do not wait for
    /// the catalog read that lists it.
    ride: CatalogObjectId,
    trip: u64,
    /// The finished day, from 0.
    day: u16,
    /// Tomorrow, from 0. `None` when the finished day was the last one: TRIP DONE.
    next: Option<u16>,
    pager: ContentPager,
}

impl DayDoneScreen {
    pub(crate) fn new(today: RideTotals, ride: CatalogObjectId, trip: u64, day: u16, next: Option<u16>) -> Self {
        DayDoneScreen { today, ride, trip, day, next, pager: ContentPager::default() }
    }

    /// Tomorrow: the trip's key and the day. `None` on TRIP DONE.
    pub(crate) fn tomorrow(&self) -> Option<(u64, u16)> {
        Some((self.trip, self.next?))
    }

    #[cfg(test)]
    pub(crate) fn trip_done(&self) -> bool {
        self.next.is_none()
    }

    /// Only DAY N DONE has a page 2.
    pub fn tick_timers(&mut self, now_ms: u32) -> ScreenTick {
        if self.next.is_none() {
            return ScreenTick::idle();
        }
        self.pager.tick(now_ms)
    }

    pub fn handle(&mut self, g: Gesture, _cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Press | Gesture::Back => Transition::Home,
            _ => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        let trip = rx.trips.iter().find(|t| t.key == self.trip);
        let tomorrow = self.next.zip(trip).and_then(|(day, trip)| Tomorrow::of(trip, day, rx));
        match tomorrow {
            Some(tomorrow) if self.pager.on_second_page() => self.draw_tomorrow(cv, rx, &tomorrow),
            _ => self.draw_today(cv, rx, trip, tomorrow.as_ref()),
        }
        let geo = GuardedRowsGeometry::panel(rx.w, rx.h - 10 - OK_ROW_H, OK_ROW_H, 0);
        draw_guarded_rows(cv, &[MenuItem { label: rx.t(Msg::ExitOk), guard: Guard::Press }], 0, 0.0, geo);
    }

    fn draw_today(&self, cv: &mut impl Surface, rx: &Render, trip: Option<&TripSummary>, tomorrow: Option<&Tomorrow>) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        let units = rx.settings.units;
        let mut title: heapless::String<32> = heapless::String::new();
        if self.next.is_some() {
            let _ = write!(title, "{} {} {}", rx.t(Msg::DayDoneDay), self.day + 1, rx.t(Msg::DayDoneDone));
        } else {
            let _ = title.push_str(rx.t(Msg::DayDoneTripDone));
        }
        title_frame(cv, w, h, &title, "");

        // DAY N DONE leads with today and ends with tomorrow. TRIP DONE leads with the whole trip
        // and ends with today.
        let ledger_top = match (self.next, trip) {
            (Some(_), _) => {
                at_cap(cv, rx.t(Msg::DayDoneToday), TEXT_X, 43, Font::Caption, TextAlign::Left, SUBTEXT);
                if let Some(t) = tomorrow {
                    draw_tomorrow_block(cv, rx, t);
                }
                DAY_LEDGER_TOP
            }
            (None, Some(trip)) => {
                self.draw_trip_block(cv, rx, trip);
                cv.hline(TEXT_X, 128, w - 2 * TEXT_X, RULE);
                at_cap(cv, rx.t(Msg::DayDoneToday), TEXT_X, 137, Font::Label, TextAlign::Left, INK);
                TRIP_LEDGER_TOP
            }
            (None, None) => TRIP_LEDGER_TOP,
        };

        let dist = distance_figure(units.dist(self.today.distance_m as f32 / 1000.0));
        let time = duration_hms(self.today.moving_s as f32);
        let climb = whole(units.elev(self.today.climb_m as f32));
        let rows: [(&str, &str, &str, Option<bool>); 3] = [
            (rx.t(Msg::RideControlDistance), &dist, dist_unit(units), None),
            (rx.t(Msg::RideControlRideTime), &time, "h", None),
            (rx.t(Msg::TileClimbed), &climb, units.elev_label(), Some(true)),
        ];
        for (i, (caption, value, unit, arrow)) in rows.into_iter().enumerate() {
            let y = ledger_top + i as i32 * ROW_PITCH;
            ledger_row(cv, w, y, caption, value, unit, arrow);
            cv.hline(16, y + ROW_RULE, w - 32, RULE);
        }
    }

    /// The whole trip, beside the parked bike: its name, its days and its totals.
    fn draw_trip_block(&self, cv: &mut impl Surface, rx: &Render, trip: &TripSummary) {
        use palette::*;
        let w = rx.w;
        let name = fit(&trip.name, w - 2 * TEXT_X, Font::Body);
        at_cap(cv, &name, TEXT_X, 45, Font::Body, TextAlign::Left, INK);
        let days = trip.stage_ids.len();
        let mut count: heapless::String<16> = heapless::String::new();
        let word = if days == 1 { Msg::RouteMenuDayOne } else { Msg::RouteMenuDays };
        let _ = write!(count, "{days} {}", rx.t(word));
        at_cap(cv, &count, TEXT_X, 77, Font::Label, TextAlign::Left, INK);
        let (distance_m, climb_m) = self.trip_totals(rx);
        let at = Point::new(TEXT_X, 102 - Font::Caption.cap_top() as i32);
        let end = stats_line(cv, at, rx.settings.units, distance_m, Some(climb_m));
        // The bike's grass rests on the rule under the block. The totals win over the bike: a line
        // that reaches the bike leaves it out.
        let bike_x = w - 92;
        if end + 4 <= bike_x + PARKED_BIKE_DX {
            parked_bike(cv, bike_x, 121, rx.settings.bike_type);
        }
    }

    fn draw_tomorrow(&self, cv: &mut impl Surface, rx: &Render, t: &Tomorrow) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);
        title_frame(cv, w, h, rx.t(Msg::DayDoneTomorrow), "");
        let region = rect(TEXT_X, NAME_TOP, w - 2 * TEXT_X, Font::Label.line_height() as i32);
        let name = rx.marquee.fit(&t.route.name, w - 2 * TEXT_X, Font::Label, Some(region));
        cv.text(&name, Point::new(TEXT_X, NAME_TOP), Font::Label, TextAlign::Left, INK);

        match rx.day_profile {
            Some(profile) => {
                let band =
                    ElevationBand::whole_route(profile, rect(PROFILE_X, PROFILE_TOP, w - 2 * PROFILE_X, PROFILE_H));
                band.fill(cv, PARCHMENT_SHADE);
                band.stroke(cv, AMBER);
            }
            None => {
                let at = Point::new(w / 2, PROFILE_TOP + PROFILE_H / 2 - 9);
                cv.text(rx.t(Msg::RouteOverviewLoadingProfile), at, Font::Label, TextAlign::Center, SUBTEXT);
            }
        }

        let units = rx.settings.units;
        let dist = whole(units.dist(t.distance_m as f32 / 1000.0));
        let est = t.est(rx).unwrap_or_else(|| heapless::String::try_from("--").unwrap_or_default());
        let rows: [(&str, &str, &str); 2] =
            [(rx.t(Msg::RouteOverviewDistance), &dist, dist_unit(units)), (rx.t(Msg::RouteOverviewEstTime), &est, "h")];
        for (i, (caption, value, unit)) in rows.into_iter().enumerate() {
            let y = PAGE2_ROWS_TOP + i as i32 * ROW_PITCH;
            ledger_row(cv, w, y, caption, value, unit, None);
            cv.hline(16, y + ROW_RULE, w - 32, RULE);
        }
    }

    /// The trip's rides that the device still lists, with today's ride in place of its own row.
    fn trip_totals(&self, rx: &Render) -> (u32, u32) {
        rx.rides
            .iter()
            .filter(|r| r.id != self.ride && r.summary.trip.is_some_and(|t| t.key() == self.trip))
            .fold((self.today.distance_m, self.today.climb_m), |(d, c), r| {
                (d.saturating_add(r.summary.distance_m), c.saturating_add(u32::from(r.summary.climb_m)))
            })
    }
}

/// Tomorrow under today's ledger: its name, its distance and climb, and the time estimate.
fn draw_tomorrow_block(cv: &mut impl Surface, rx: &Render, t: &Tomorrow) {
    use palette::*;
    let w = rx.w;
    let units = rx.settings.units;
    at_cap(cv, rx.t(Msg::DayDoneTomorrow), TEXT_X, 174, Font::Caption, TextAlign::Left, SUBTEXT);
    let top = 195 - Font::Body.cap_top() as i32;
    let region = rect(TEXT_X, top, w - 2 * TEXT_X, Font::Body.line_height() as i32);
    let name = rx.marquee.fit(&t.route.name, w - 2 * TEXT_X, Font::Body, Some(region));
    cv.text(&name, Point::new(TEXT_X, top), Font::Body, TextAlign::Left, INK);
    let y = 225 - Font::Label.cap_top() as i32;
    let mut dist: heapless::String<16> = heapless::String::new();
    let _ = write!(dist, "{} {}", whole(units.dist(t.distance_m as f32 / 1000.0)), dist_unit(units));
    cv.text(&dist, Point::new(TEXT_X, y), Font::Label, TextAlign::Left, INK);
    if let Some(climb_m) = t.climb_m {
        let x = w * 45 / 100;
        let mut climb: heapless::String<16> = heapless::String::new();
        let _ = write!(climb, "{} {}", whole(units.elev(climb_m as f32)), units.elev_label());
        climb_arrow(cv, x, y, true, SUBTEXT);
        cv.text(&climb, Point::new(x + ARROW_W + 4, y), Font::Label, TextAlign::Left, INK);
    }
    if let Some(time) = t.est(rx) {
        let mut est: heapless::String<24> = heapless::String::new();
        let _ = write!(est, "{} {time} h", rx.t(Msg::DayDoneEst));
        at_cap(cv, &est, TEXT_X, 248, Font::Caption, TextAlign::Left, SUBTEXT);
    }
}

/// Tomorrow's day as [`load_day`](TripSummary::load_day) loads it, with the start card's length.
/// Its climb is the route header's for the day as it is. After the rest of the day before, it is
/// the host-filled day profile's, so it is `None` until that arrives.
struct Tomorrow<'a> {
    route: &'a RouteSummary,
    distance_m: u32,
    climb_m: Option<u32>,
}

impl<'a> Tomorrow<'a> {
    fn of(trip: &TripSummary, day: u16, rx: &Render<'a>) -> Option<Self> {
        let (_, index) = trip.days().find(|&(d, _)| d == day)?;
        let route = rx.routes.get(usize::from(index))?;
        let load = trip.load_day(day, trip.progress_in(rx.trip_progress), rx.day_join.as_ref());
        let climb_m = match load {
            DayLoad::AsIs => Some(route.climb_m),
            DayLoad::Rest { .. } => rx.day_profile.map(|p| p.ascent_to(1.0)),
        };
        Some(Tomorrow { route, distance_m: load.distance_km(route.distance_km) * 1000, climb_m })
    }

    /// The time estimate, `H:MM`, for the current bike type.
    fn est(&self, rx: &Render) -> Option<heapless::String<8>> {
        let climb_m = self.climb_m?;
        Some(duration_hms(rx.settings.bike_type.ride_time_s(self.distance_m, climb_m) as f32))
    }
}

/// The olive stats line: the distance, then the climb group once the climb is known. Returns the
/// line's right end.
fn stats_line(cv: &mut impl Surface, at: Point, units: Units, distance_m: u32, climb_m: Option<u32>) -> i32 {
    let mut dist: heapless::String<16> = heapless::String::new();
    let _ = write!(dist, "{} {}", whole(units.dist(distance_m as f32 / 1000.0)), dist_unit(units));
    cv.text(&dist, at, Font::Caption, TextAlign::Left, palette::SUBTEXT);
    let x = at.x + text_width(&dist, Font::Caption) as i32;
    let Some(climb_m) = climb_m else { return x };
    let mut climb: heapless::String<16> = heapless::String::new();
    let _ = write!(climb, "{} {}", whole(units.elev(climb_m as f32)), units.elev_label());
    climb_group(cv, x + 8, at.y, &climb, palette::SUBTEXT);
    x + 8 + climb_group_w(&climb)
}

fn whole(value: f32) -> heapless::String<8> {
    let mut s = heapless::String::new();
    let _ = write!(s, "{}", (value + 0.5) as u32);
    s
}

fn dist_unit(units: Units) -> &'static str {
    if units.is_imperial() {
        "mi"
    } else {
        "km"
    }
}
