//! The arrival view: the rider reached the end of the loaded route during a ride.
//!
//! Finish ride saves the ride on the same hold as Finish on the Paused page. Ride on loads the next
//! trip day and keeps recording; the ride keeps the day it started on. Keep riding, and Back, close
//! the view and leave the route loaded. Only the card scheduler opens it.

use core::fmt::Write;

use embedded_graphics::prelude::Point;
use obc_render::{
    rect,
    text::{Font, TextAlign},
    Surface,
};

use super::route_menu::day_place;
use super::vocab::card::{ActionRows, CardEvent};
use super::vocab::chrome::{at_cap, fit_font, title_frame};
use super::vocab::marquee::fit;
use super::vocab::rows::{option_row, row_rect, Guard, ROW_X};
use super::{palette, Ctx, Render, Transition};
use crate::card_scheduler::CardPermit;
use crate::input::Gesture;
use crate::{Msg, RecorderIntent};

/// What the view offers, fixed when it opens. The card scheduler holds one, so it stays small.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ArrivalView {
    /// The durable id of the route the view is named for: the loaded route, or its trip day's
    /// own route when the loaded one is derived.
    pub(crate) route: crate::CatalogObjectId,
    /// The loaded route's trip day, from 0.
    pub(crate) day: Option<u16>,
    /// The next trip day's durable route id, when it starts where this day ends. The rider stands at
    /// the end of the day, so it loads as it is.
    pub(crate) next: Option<crate::CatalogObjectId>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Finish,
    RideOn,
    KeepRiding,
}

#[derive(Debug)]
pub struct ArrivalScreen {
    view: ArrivalView,
    rows: ActionRows,
}

impl ArrivalScreen {
    pub(crate) fn new(_permit: CardPermit, view: ArrivalView) -> Self {
        ArrivalScreen { view, rows: ActionRows::new(0) }
    }

    #[cfg(test)]
    pub(crate) fn view(&self) -> ArrivalView {
        self.view
    }

    fn rows(&self, route_ids: &[crate::CatalogObjectId]) -> heapless::Vec<Row, 3> {
        let mut rows = heapless::Vec::new();
        let _ = rows.push(Row::Finish);
        if self.view.next.is_some_and(|id| route_ids.contains(&id)) {
            let _ = rows.push(Row::RideOn);
        }
        let _ = rows.push(Row::KeepRiding);
        rows
    }

    /// Finish ride needs a hold. It saves the ride, so nothing is lost.
    fn guards(rows: &[Row]) -> heapless::Vec<Guard, 3> {
        rows.iter().map(|&row| if row == Row::Finish { Guard::Hold } else { Guard::Press }).collect()
    }

    /// True when the highlighted row fills for a hold, which makes the app repaint that fill.
    pub fn selection_is_guarded(&self, route_ids: &[crate::CatalogObjectId]) -> bool {
        self.rows.selection_is_guarded(&Self::guards(&self.rows(route_ids)))
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        let rows = self.rows(cx.route_ids);
        match self.rows.handle(g, &Self::guards(&rows)) {
            CardEvent::Activate(i) => match rows.get(i) {
                Some(Row::Finish) => super::ride_control::end_ride(cx, RecorderIntent::Save),
                Some(Row::RideOn) => {
                    if let Some(next) = self.view.next.filter(|&id| cx.route_available(id)) {
                        cx.navigator.load_route(next);
                    }
                    Transition::Pop
                }
                _ => Transition::Pop,
            },
            CardEvent::Dismiss => Transition::Pop,
            CardEvent::None => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        let (w, h) = (rx.w, rx.h);
        title_frame(cv, w, h, rx.t(Msg::ArrivalTitle), "");
        let name = |i| rx.route(i).map_or("", |r| obc_route::original_name(&r.name));
        let day_word = rx.t(Msg::RouteMenuDay);

        // A trip day shows its leaf and the day's place; any other route shows its name.
        let here = name(self.view.route);
        let mut name_x = ROW_X + 2;
        let mut place = here;
        if let Some(day) = self.view.day {
            let number = day + 1;
            day_leaf(cv, ROW_X, HEAD_TOP, day_word, number);
            name_x = ROW_X + LEAF_W + 15;
            place = day_place(here, number).unwrap_or(here);
        }
        let room = w - ROW_X - name_x;
        let font = fit_font(place, room, &[Font::Display, Font::Body, Font::Label]);
        at_cap(cv, &fit(place, room, font), name_x, HEAD_TOP + 21, font, TextAlign::Left, palette::INK);

        let mut ride_on: heapless::String<32> = heapless::String::new();
        let mut ride_on_hint: heapless::String<80> = heapless::String::new();
        if let (Some(day), Some(next)) = (self.view.day, self.view.next.and_then(|i| rx.route(i))) {
            let number = day + 2;
            let _ = write!(ride_on, "{}{day_word} {number}", rx.t(Msg::ArrivalRideOn));
            let units = rx.settings.units;
            let unit = if units.is_imperial() { "mi" } else { "km" };
            let to = day_place(&next.name, number).unwrap_or(&next.name);
            let figure = (units.dist(next.distance_km as f32) + 0.5) as u32;
            let _ = write!(ride_on_hint, "{figure} {unit}{}{to}", rx.t(Msg::ArrivalTo));
        }

        let rows = self.rows(rx.route_ids);
        for (i, row) in rows.iter().enumerate() {
            let (label, hint, guard) = match row {
                Row::Finish => (rx.t(Msg::ArrivalFinish), rx.t(Msg::ArrivalFinishHint), Guard::Hold),
                Row::RideOn => (ride_on.as_str(), ride_on_hint.as_str(), Guard::Press),
                Row::KeepRiding => (rx.t(Msg::ArrivalKeepRiding), rx.t(Msg::ArrivalKeepRidingHint), Guard::Press),
            };
            let area = row_rect(ROWS_TOP + i as i32 * ROW_PITCH, w, ROW_H);
            option_row(cv, area, label, Some(hint), 10, i == self.rows.selected(), guard, rx.hold_progress);
        }
    }
}

/// The header: the day's leaf at its top-left and the place beside it.
const HEAD_TOP: i32 = 43;
/// The answers under the header.
const ROWS_TOP: i32 = 112;
const ROW_H: i32 = 57;
const ROW_PITCH: i32 = 67;

/// The calendar leaf: its width, and the height of its wood head.
const LEAF_W: i32 = 54;
const LEAF_HEAD: i32 = 21;

/// A calendar leaf for day `number`, its rings' top-left at `(x, y)`: the day word on the wood
/// head, the number on the page, and the page's corner turned up.
fn day_leaf(cv: &mut impl Surface, x: i32, y: i32, day_word: &str, number: u16) {
    use palette::*;
    let top = y + 6;
    cv.round(rect(x, top, LEAF_W, 55), 6, WOOD);
    cv.fill(rect(x + 1, top + LEAF_HEAD, LEAF_W - 2, 33), PARCHMENT);
    let (fx, fy, k) = (x + 41, top + 43, 11);
    cv.triangle(
        Point::new(fx, fy + k + 1),
        Point::new(x + LEAF_W, fy + k + 1),
        Point::new(x + LEAF_W, fy - 1),
        PARCHMENT,
    );
    cv.triangle(Point::new(fx, fy), Point::new(fx + k, fy), Point::new(fx, fy + k), PARCHMENT_SHADE);
    cv.vline(fx, fy, k + 1, 1, WOOD);
    cv.hline(fx, fy, k + 1, WOOD);
    cv.line(Point::new(fx + k, fy), Point::new(fx, fy + k), WOOD);
    for ring in [x + 7, x + 44] {
        cv.round(rect(ring, y, 5, 13), 2, SUBTEXT);
    }
    let mut word: heapless::String<16> = heapless::String::new();
    for c in day_word.chars().flat_map(char::to_uppercase) {
        let _ = word.push(c);
    }
    let cx = x + LEAF_W / 2;
    at_cap(cv, &word, cx, y + 10, Font::Caption, TextAlign::Center, BAR_TEXT);
    let mut figure: heapless::String<6> = heapless::String::new();
    let _ = write!(figure, "{number}");
    at_cap(cv, &figure, cx, y + 34, Font::Display, TextAlign::Center, INK);
}
