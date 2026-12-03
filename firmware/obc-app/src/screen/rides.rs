//! The list of stored rides, reached from the Rides station of the main menu. The rides of one trip
//! group into a trip folder, placed at its newest ride; a folder press pushes the trip's rides, a
//! second list scoped to that trip. A ride press opens the ride detail, which also holds the delete.
//! A synced ride has a tick at the right of its name.
//!
//! The rides come from the app's ride catalog, newest first, which the host fills from the flat
//! catalog. Folders form from those rides only.

use core::fmt::Write;

use embedded_graphics::{prelude::Point, primitives::Rectangle};
use obc_render::{
    text::{text_width, Font, TextAlign},
    Surface,
};

use crate::input::Gesture;
use crate::ride::{RideEntry, RideTrip};
use crate::settings::{DateTime, Units};
use crate::trip::TripSummary;
use crate::{CatalogObjectId, Msg, UI_RIDES_CAP};

use super::vocab::chrome::{at_cap, empty_state, fit_font, name_frame, row_check, title_frame, ROW_CHECK_HALF};
use super::vocab::fmt::{distance_figure, write_date_short, write_date_weekday, write_distance_spaced};
use super::vocab::library::{
    climb_arrow, folder, tab_row, ARROW_W, FOLDER_H, FOLDER_LINE3_CAP, FOLDER_NAME_CAP, TAB_LINE1_CAP, TAB_LINE2_CAP,
    TAB_ROW_H,
};
use super::vocab::list;
use super::vocab::marquee::fit;
use super::vocab::rows::{raised, row_rect, sub_ink, window_by_height, Guard, ROW_GAP, ROW_X, TEXT_DX};
use super::{palette, Ctx, Render, RideDetailScreen, Screen, Transition};

/// The first row's top, and the space between rows, as on the route list.
const TOP: i32 = 44;
const GAP: i32 = 6;
/// The distance tab of a loose ride: wide enough for a tenth.
const TAB_W: i32 = 70;
/// The synced tick's clearance from the right edge of a row's face.
const MARK_RIGHT_GAP: i32 = 10;
/// The trip header: the caption's and the totals' cap tops, the hairline under them, and the
/// first row's top.
const HEADER_CAP: i32 = 45;
const TOTALS_CAP: i32 = 65;
const HEADER_RULE: i32 = 94;
const TRIP_TOP: i32 = 101;
/// A datebook row: the date column's width and the cap tops of its three lines, the day's cap tops
/// across from it, and the rule between them.
const DAY_H: i32 = 66;
const DATE_W: i32 = 52;
const DATE_CAPS: [i32; 3] = [4, 23, 49];
const DAY_CAPS: [i32; 3] = [5, 24, 50];
const DATE_RULE_DY: i32 = 8;

/// What this list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// Trip folders and loose rides.
    TopLevel,
    /// The rides of one trip.
    Trip { key: u64 },
}

/// One row: a trip folder by the catalog index of its newest ride, or a ride by catalog index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Row {
    Folder(usize),
    Ride(usize),
}

/// The identity of the highlighted row, so the highlight follows it across a catalog rescan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SelId {
    Trip(u64),
    Ride(CatalogObjectId),
}

type Rows = heapless::Vec<Row, UI_RIDES_CAP>;

#[derive(Debug)]
pub struct RidesScreen {
    selected: usize,
    sel_id: Option<SelId>,
    scope: Scope,
}

impl Default for RidesScreen {
    fn default() -> Self {
        Self::new()
    }
}

impl RidesScreen {
    pub fn new() -> Self {
        RidesScreen { selected: 0, sel_id: None, scope: Scope::TopLevel }
    }

    fn trip(key: u64) -> Self {
        RidesScreen { selected: 0, sel_id: None, scope: Scope::Trip { key } }
    }

    /// Re-point the highlight after a catalog rescan: find the pinned identity in the rebuilt list,
    /// or clamp near the old position when it vanished.
    pub(crate) fn remap_rides(&mut self, rides: &[RideEntry]) {
        let rows = rows(rides, self.scope);
        self.selected = self
            .sel_id
            .and_then(|id| rows.iter().position(|&r| identity(rides, r) == id))
            .unwrap_or_else(|| self.selected.min(rows.len().saturating_sub(1)));
        self.pin(rides, &rows);
    }

    /// Whether this is a trip's page whose trip has no ride left. The app removes it on a rescan,
    /// so a delete of the trip's last ride lands on the ride list.
    pub(crate) fn trip_is_gone(&self, rides: &[RideEntry]) -> bool {
        matches!(self.scope, Scope::Trip { key } if Folder::gone(rides, key))
    }

    fn pin(&mut self, rides: &[RideEntry], rows: &[Row]) {
        self.sel_id = rows.get(self.selected).map(|&r| identity(rides, r));
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        let rows = rows(cx.rides, self.scope);
        let len = rows.len();
        self.selected = self.selected.min(len.saturating_sub(1));
        let t = match g {
            Gesture::Step(n) => list::on_step(&mut self.selected, n, len),
            Gesture::Press if len > 0 => match rows[self.selected] {
                Row::Folder(i) => match cx.rides[i].summary.trip {
                    Some(trip) => Transition::Push(Screen::Rides(RidesScreen::trip(trip.key()))),
                    None => Transition::None,
                },
                // `viewed_ride` keys the host's track fill for the detail page.
                Row::Ride(i) => {
                    cx.activity.viewed_ride = Some(i);
                    Transition::Push(Screen::RideDetail(RideDetailScreen::new(i)))
                }
            },
            Gesture::Back => Transition::Pop,
            _ => Transition::None,
        };
        self.pin(cx.rides, &rows);
        t
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        let (w, h) = (rx.w, rx.h);
        let rides = rx.rides;
        let rows = rows(rides, self.scope);
        let total = rows.len();
        let units = rx.settings.units;
        let top = if matches!(self.scope, Scope::Trip { .. }) { TRIP_TOP } else { TOP };
        // The window helper spaces rows by the kit's gap; these rows stand further apart.
        let heights: heapless::Vec<i32, UI_RIDES_CAP> =
            rows.iter().map(|row| row.height(self.scope) + GAP - ROW_GAP).collect();
        let sel = self.selected.min(total.saturating_sub(1));
        let avail = h - top - 8;
        let (first, end) = window_by_height(&heights, sel, avail);
        let counter = list::counter(if total == 0 { 0 } else { sel + 1 }, total, end - first);
        match self.scope {
            Scope::TopLevel => title_frame(cv, w, h, rx.t(Msg::RidesTitle), &counter),
            Scope::Trip { key } => {
                let name = trip_name(rx.trips, rx.ride_trips, key).unwrap_or(rx.t(Msg::RidesTrip));
                // The title and the counter both keep 14 px from the bar's ends, and 8 px apart.
                let counter_w = if counter.is_empty() { 0 } else { text_width(&counter, Font::Label) as i32 + 8 };
                name_frame(cv, w, h, &fit(name, w - 28 - counter_w, Font::Body), &counter);
                if let Some(trip) = Folder::of(rides, key) {
                    draw_header(cv, w, rx.t(Msg::RidesTripTotal), &trip, units);
                }
            }
        }

        if total == 0 {
            empty_state(cv, w, h, rx.t(Msg::RidesNoRides), rx.t(Msg::RidesNoRidesSub));
            return;
        }

        let mut y = top;
        for (i, &row) in rows.iter().enumerate().take(end).skip(first) {
            let selected = i == sel;
            let area = row_rect(y, w, row.height(self.scope));
            match row {
                Row::Folder(i) => folder_row(cv, rx, area, i, selected),
                Row::Ride(i) if matches!(self.scope, Scope::Trip { .. }) => day_row(cv, rx, area, i, selected),
                Row::Ride(i) => ride_row(cv, rx, area, i, selected),
            }
            y += row.height(self.scope) + GAP;
        }
        list::scrollbar(cv, w - 8, top, avail, total, first, end - first);
    }
}

/// A trip folder: the trip's name over the days ridden and the distance.
fn folder_row(cv: &mut impl Surface, rx: &Render, area: Rectangle, i: usize, selected: bool) {
    let rides = rx.rides;
    let Some(key) = rides[i].summary.trip.map(|t| t.key()) else { return };
    let Some(trip) = Folder::of(rides, key) else { return };
    let ink = folder(cv, area, rx.t(Msg::RidesTrip), selected);
    let x = area.top_left.x + TEXT_DX;
    let room = line_room(area, x);
    let name = trip_name(rx.trips, rx.ride_trips, key).unwrap_or(rx.t(Msg::RidesTrip));
    let y = area.top_left.y;
    row_name(cv, rx, name, (x, y + FOLDER_NAME_CAP), room, selected.then_some(area), ink);
    let mut line: heapless::String<48> = heapless::String::new();
    let days = rx.t(if trip.day_count == 1 { Msg::RouteMenuDayOne } else { Msg::RidesDays });
    let _ = write!(line, "{} {} {} {days}", trip.days_ridden, rx.t(Msg::RidesOf), trip.day_count);
    push_item(&mut line, &whole_distance(trip.distance_m, rx.settings.units), room);
    at_cap(cv, &line, x, y + FOLDER_LINE3_CAP, Font::Caption, TextAlign::Left, sub_ink(ink));
}

impl Row {
    fn height(self, scope: Scope) -> i32 {
        match (self, scope) {
            (Row::Folder(_), _) => FOLDER_H,
            (Row::Ride(_), Scope::TopLevel) => TAB_ROW_H,
            (Row::Ride(_), Scope::Trip { .. }) => DAY_H,
        }
    }
}

/// A loose ride: its distance in the tab, then its name over its date, and the synced tick.
fn ride_row(cv: &mut impl Surface, rx: &Render, area: Rectangle, i: usize, selected: bool) {
    let ride = &rx.rides[i].summary;
    let units = rx.settings.units;
    let figure = distance_figure(units.dist(ride.distance_m as f32 / 1000.0));
    let (ink, x) = tab_row(cv, area, &figure, if units.is_imperial() { "mi" } else { "km" }, TAB_W, selected);
    let y = area.top_left.y;
    row_name(cv, rx, &ride.name, (x, y + TAB_LINE1_CAP), line_room(area, x), selected.then_some(area), ink);
    let mut date: heapless::String<16> = heapless::String::new();
    write_date_short(&mut date, ride.start_time, rx.settings.language);
    at_cap(cv, &date, x, y + TAB_LINE2_CAP, Font::Caption, TextAlign::Left, sub_ink(ink));
    synced_tick(cv, area, y + TAB_LINE2_CAP, ride.synced, ink);
}

/// A trip's ride as a datebook leaf: the date down the left column, and across from it the day,
/// the place and the distance.
fn day_row(cv: &mut impl Surface, rx: &Render, area: Rectangle, i: usize, selected: bool) {
    let ride = &rx.rides[i].summary;
    let lang = rx.settings.language;
    let ink = raised(cv, area, selected, Guard::Press, 0.0);
    let sub = sub_ink(ink);
    let (x, y) = (area.top_left.x, area.top_left.y);
    let mut date: heapless::String<24> = heapless::String::new();
    write_date_weekday(&mut date, &DateTime::from_unix(ride.start_time), lang);
    let cx = x + 6 + DATE_W / 2;
    for ((part, cap), font) in date.splitn(3, ' ').zip(DATE_CAPS).zip([Font::Caption, Font::Display, Font::Caption]) {
        let part_ink = if font == Font::Display { ink } else { sub };
        at_cap(cv, part, cx, y + cap, font, TextAlign::Center, part_ink);
    }
    let rule_x = x + 6 + DATE_W;
    cv.vline(
        rule_x,
        y + DATE_RULE_DY,
        DAY_H - 2 * DATE_RULE_DY,
        1,
        if selected { palette::WOOD } else { palette::RULE },
    );

    let tx = rule_x + 12;
    let room = line_room(area, tx);
    let number = ride.trip.map_or(1, |t| u16::from(t.day_index()) + 1);
    let mut day: heapless::String<16> = heapless::String::new();
    let _ = write!(day, "{} {number}", rx.t(Msg::RouteMenuDay));
    let n = day_ordinal(rx.rides, i);
    if n > 1 {
        let _ = write!(day, " ({n})");
    }
    at_cap(cv, &day, tx, y + DAY_CAPS[0], Font::Caption, TextAlign::Left, sub);
    let place = super::route_menu::day_place(&ride.name, number).unwrap_or(&ride.name);
    row_name(cv, rx, place, (tx, y + DAY_CAPS[1]), room, selected.then_some(area), ink);
    let mut dist: heapless::String<12> = heapless::String::new();
    write_distance_spaced(&mut dist, ride.distance_m, rx.settings.units);
    at_cap(cv, &dist, tx, y + DAY_CAPS[2], Font::Caption, TextAlign::Left, sub);
    synced_tick(cv, area, y + DAY_CAPS[2], ride.synced, ink);
}

/// A row's name at `(x, cap)`, in Body or in Label when only that fits `room`. A longer name
/// scrolls inside `scroll`, or is cut.
fn row_name(
    cv: &mut impl Surface,
    rx: &Render,
    name: &str,
    (x, cap): (i32, i32),
    room: i32,
    scroll: Option<Rectangle>,
    ink: u16,
) {
    let font = fit_font(name, room, &[Font::Body, Font::Label]);
    at_cap(cv, &rx.marquee.fit(name, room, font, scroll), x, cap, font, TextAlign::Left, ink);
}

/// The tick of a synced ride, at the right end of the line whose cap top is `cap`.
fn synced_tick(cv: &mut impl Surface, area: Rectangle, cap: i32, synced: bool, ink: u16) {
    if synced {
        let x = area.top_left.x + area.size.width as i32 - MARK_RIGHT_GAP - ROW_CHECK_HALF;
        row_check(cv, Point::new(x, cap + Font::Caption.cap_height() as i32 / 2), sub_ink(ink));
    }
}

/// The room of a row's lines from `x`: to the face's right edge.
fn line_room(area: Rectangle, x: i32) -> i32 {
    area.top_left.x + area.size.width as i32 - 1 - x
}

/// Build the rows of `scope` from the newest-first catalog.
fn rows(rides: &[RideEntry], scope: Scope) -> Rows {
    let mut out = Rows::new();
    for (i, ride) in rides.iter().enumerate() {
        let key = ride.summary.trip.map(|t| t.key());
        let row = match (scope, key) {
            (Scope::TopLevel, None) => Row::Ride(i),
            (Scope::TopLevel, Some(key)) if Folder::newest(rides, key) == Some(i) => Row::Folder(i),
            (Scope::Trip { key: scoped }, Some(key)) if key == scoped => Row::Ride(i),
            _ => continue,
        };
        let _ = out.push(row);
    }
    out
}

fn identity(rides: &[RideEntry], row: Row) -> SelId {
    match row {
        Row::Folder(i) => SelId::Trip(rides[i].summary.trip.map_or(0, |t| t.key())),
        Row::Ride(i) => SelId::Ride(rides[i].id),
    }
}

/// Which ride of its trip day the ride at `i` is, in the order of start: 1 for the first. Only the
/// rides of the same plan count, because a re-planned trip keeps its key.
fn day_ordinal(rides: &[RideEntry], i: usize) -> usize {
    let (ride, id) = (&rides[i].summary, rides[i].id);
    let Some(trip) = ride.trip else { return 1 };
    let earlier = rides
        .iter()
        .filter(|r| r.summary.trip == Some(trip))
        .filter(|r| (r.summary.start_time, r.id) < (ride.start_time, id))
        .count();
    earlier + 1
}

/// The name of trip `key`: the device's trip, then the ride footers' table. `None` when neither
/// has it; a day ride's own name is never the trip's.
fn trip_name<'a>(device: &'a [TripSummary], table: &'a [RideTrip], key: u64) -> Option<&'a str> {
    let stored = || table.iter().find(|t| t.key == key).map(|t| t.name.as_str());
    device.iter().find(|t| t.key == key).map(|t| t.name.as_str()).or_else(stored)
}

/// The facts of one trip folder, over the rides the catalog holds.
struct Folder {
    /// The distinct days ridden of the newest ride's plan.
    days_ridden: u32,
    /// The day count the newest ride stored. A re-planned trip keeps its key, so a ride of an
    /// older plan counts in the totals but not in the days.
    day_count: u8,
    distance_m: u32,
    climb_m: u32,
}

impl Folder {
    /// The catalog index of the newest ride of trip `key`.
    fn newest(rides: &[RideEntry], key: u64) -> Option<usize> {
        rides.iter().position(|r| r.summary.trip.is_some_and(|t| t.key() == key))
    }

    fn of(rides: &[RideEntry], key: u64) -> Option<Folder> {
        let newest = &rides[Self::newest(rides, key)?].summary;
        let day_count = newest.trip.map_or(0, |t| t.day_count());
        let mut folder = Folder { days_ridden: 0, day_count, distance_m: 0, climb_m: 0 };
        let mut days = [0u64; 4];
        for ride in rides.iter().map(|r| &r.summary) {
            let Some(trip) = ride.trip.filter(|t| t.key() == key) else { continue };
            if trip.day_count() == day_count {
                let day = usize::from(trip.day_index());
                days[day / 64] |= 1 << (day % 64);
            }
            folder.distance_m = folder.distance_m.saturating_add(ride.distance_m);
            folder.climb_m += u32::from(ride.climb_m);
        }
        folder.days_ridden = days.iter().map(|d| d.count_ones()).sum();
        Some(folder)
    }

    /// Whether the rides screen of trip `key` has lost its last ride.
    fn gone(rides: &[RideEntry], key: u64) -> bool {
        Self::newest(rides, key).is_none()
    }
}

/// Append ` · <item>` to a row's line 2 when the whole run fits `budget_px`. Otherwise the item
/// drops whole and the text before it stays.
fn push_item(s: &mut heapless::String<48>, item: &str, budget_px: i32) {
    let chars = s.chars().count() + 3 + item.chars().count();
    if chars as i32 * Font::Caption.char_width() as i32 <= budget_px {
        let _ = write!(s, " · {item}");
    }
}

/// A trip's distance in whole kilometres or miles, as the route rows show a route's.
fn whole_distance(m: u32, units: Units) -> heapless::String<12> {
    let mut s = heapless::String::new();
    let unit = if units.is_imperial() { "mi" } else { "km" };
    let _ = write!(s, "{} {unit}", (units.dist(m as f32 / 1000.0) + 0.5) as u32);
    s
}

/// The trip's totals under the title bar, then the hairline over the list.
fn draw_header(cv: &mut impl Surface, w: i32, caption: &str, trip: &Folder, units: Units) {
    use palette::*;
    at_cap(cv, caption, ROW_X, HEADER_CAP, Font::Caption, TextAlign::Left, SUBTEXT);
    let dist = whole_distance(trip.distance_m, units);
    let mut climb: heapless::String<12> = heapless::String::new();
    let _ = write!(climb, "{} {}", (units.elev(trip.climb_m as f32) + 0.5) as u32, units.elev_label());
    // One font for the whole line, so a long trip stays inside the frame.
    let line_w = |font| text_width(&dist, font) as i32 + 14 + ARROW_W + 3 + text_width(&climb, font) as i32;
    let font = if line_w(Font::Body) <= w - 2 * ROW_X { Font::Body } else { Font::Label };
    let cap = TOTALS_CAP + (Font::Body.cap_height() - font.cap_height()) as i32;
    at_cap(cv, &dist, ROW_X, cap, font, TextAlign::Left, INK);
    let arrow_x = ROW_X + text_width(&dist, font) as i32 + 14;
    // The arrow is drawn on a Label line.
    climb_arrow(cv, arrow_x, cap - Font::Label.cap_top() as i32 + 1, true, INK);
    at_cap(cv, &climb, arrow_x + ARROW_W + 3, cap, font, TextAlign::Left, INK);
    cv.hline(5, HEADER_RULE, w - 10, RULE);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::{Activity, Mode};
    use crate::ride::RideSummary;
    use crate::screen::test_ctx;
    use crate::{AppState, Settings};
    use obc_formats::ride::TripRef;

    const ALPS: u64 = 0xA1;

    fn ride(id: u64, name: &str, start_time: u32, trip: Option<TripRef>) -> RideEntry {
        RideEntry {
            id,
            summary: RideSummary {
                name: heapless::String::try_from(name).unwrap(),
                start_time,
                distance_m: 40_000,
                climb_m: 500,
                trip,
                ..Default::default()
            },
        }
    }

    /// Seven rides, newest first: a loose ride, the second ride of day 2 (index 1), a loose ride,
    /// the first ride of day 2, and day 1 of the three-day plan. Then two rides of the trip's
    /// earlier five-day plan, under the same key: day 2 and day 4.
    fn journal() -> [RideEntry; 7] {
        let day = |d| TripRef::new(ALPS, d, 3);
        let old = |d| TripRef::new(ALPS, d, 5);
        [
            ride(50, "Evening loop", 5_000, None),
            ride(40, "Day 2 Ulrichen", 4_000, day(1)),
            ride(30, "Commute", 3_000, None),
            ride(20, "Day 2 Ulrichen", 2_000, day(1)),
            ride(10, "Day 1 Andermatt", 1_000, day(0)),
            ride(8, "Day 2 Ulrichen", 800, old(1)),
            ride(6, "Day 4 Brig", 600, old(3)),
        ]
    }

    fn run(scr: &mut RidesScreen, act: &mut Activity, rides: &[RideEntry], g: Gesture) -> Transition {
        let mut st = AppState::new(0, 0, 1.0);
        let mut settings = Settings::default();
        let mut cx = Ctx { rides, ..test_ctx(&mut st, act, &mut settings) };
        scr.handle(g, &mut cx)
    }

    #[test]
    fn a_trip_groups_into_one_folder_at_its_newest_ride() {
        let rides = journal();
        assert_eq!(
            rows(&rides, Scope::TopLevel).as_slice(),
            [Row::Ride(0), Row::Folder(1), Row::Ride(2)],
            "the folder sorts by its newest ride among the loose rides"
        );
        let trip_rows = rows(&rides, Scope::Trip { key: ALPS });
        assert_eq!(trip_rows.as_slice(), [Row::Ride(1), Row::Ride(3), Row::Ride(4), Row::Ride(5), Row::Ride(6)]);

        let folder = Folder::of(&rides, ALPS).unwrap();
        assert_eq!((folder.days_ridden, folder.day_count), (2, 3), "2 of 3 days: the old plan's days do not count");
        assert_eq!((folder.distance_m, folder.climb_m), (200_000, 2_500), "the sums of all five rides");
    }

    #[test]
    fn a_folder_takes_the_device_trip_s_name_then_the_stored_one() {
        let name = |s: &str| heapless::String::try_from(s).unwrap();
        // The table is full with keys 1 to 8; the device holds trips 3 and 9.
        let table: heapless::Vec<RideTrip, 8> = (1..=8).map(|key| RideTrip { key, name: name("Stored") }).collect();
        let device = [(3, "Renamed"), (9, "Ninth")].map(|(key, trip)| {
            let input = crate::trip::TripInput { id: key, key, name: trip, start_date: 0, stage_ids: &[] };
            TripSummary::resolve(&input, &[], &[])
        });
        assert_eq!(trip_name(&device, &table, 3), Some("Renamed"), "the device's trip first");
        assert_eq!(trip_name(&device, &table, 5), Some("Stored"), "then the ride footers' name");
        assert_eq!(trip_name(&device, &table, 9), Some("Ninth"), "a trip past the table still has its name");
        assert_eq!(trip_name(&device, &table, 10), None, "never a day ride's name");
    }

    #[test]
    fn a_second_ride_of_a_day_takes_its_order_of_start() {
        let rides = journal();
        let ordinals: heapless::Vec<usize, 7> = (0..rides.len()).map(|i| day_ordinal(&rides, i)).collect();
        assert_eq!(ordinals.as_slice(), [1, 2, 1, 1, 1, 1, 1], "only the later ride of day 2 of one plan is \"(2)\"");
    }

    #[test]
    fn press_opens_a_folder_then_the_ride_detail() {
        let rides = journal();
        let mut act = Activity::new(Mode::Idle);
        let mut top = RidesScreen::new();
        run(&mut top, &mut act, &rides, Gesture::Step(1));
        let Transition::Push(Screen::Rides(mut trip)) = run(&mut top, &mut act, &rides, Gesture::Press) else {
            panic!("a folder press pushes the trip's rides");
        };
        assert_eq!(act.viewed_ride, None, "a folder opens no detail");
        run(&mut trip, &mut act, &rides, Gesture::Step(1));
        let t = run(&mut trip, &mut act, &rides, Gesture::Press);
        assert!(matches!(t, Transition::Push(Screen::RideDetail(_))));
        assert_eq!(act.viewed_ride, Some(3), "the second trip row is catalog ride 3");
    }

    #[test]
    fn press_on_an_empty_catalog_is_a_noop() {
        let mut act = Activity::new(Mode::Idle);
        let mut scr = RidesScreen::new();
        let t = run(&mut scr, &mut act, &[], Gesture::Press);
        assert!(matches!(t, Transition::None));
        assert_eq!(act.viewed_ride, None);
    }

    #[test]
    fn remap_follows_identity_and_clamps_on_vanish() {
        let rides = journal();
        let mut act = Activity::new(Mode::Idle);
        let mut scr = RidesScreen::new();
        run(&mut scr, &mut act, &rides, Gesture::Step(2)); // "Commute"
                                                           // The newest ride vanished: "Commute" moves up one row.
        scr.remap_rides(&rides[1..]);
        assert_eq!(scr.selected, 1);
        // "Commute" vanished too: the highlight clamps to the last row.
        scr.remap_rides(&rides[3..]);
        assert_eq!(scr.selected, 0, "a vanished highlight clamps to the last row");
    }

    #[test]
    fn the_folder_line_drops_the_distance_whole() {
        // A folder's room: the face less the text inset and the edge.
        let budget = 240 - 2 * ROW_X - TEXT_DX - 1;
        let line = |start: &str, item: &str| {
            let mut s: heapless::String<48> = heapless::String::try_from(start).unwrap();
            push_item(&mut s, item, budget);
            s
        };
        let folder = whole_distance(156_400, Units::Metric);
        assert_eq!(line("2 of 3 days", &folder).as_str(), "2 of 3 days · 156 km", "the folder line fits the row");
        assert_eq!(line("12 von 14 Tagen", "1564 km").as_str(), "12 von 14 Tagen", "the day count never yields");
    }
}
