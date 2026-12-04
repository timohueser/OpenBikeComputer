//! The detail page of one recorded ride, the recorded twin of the route detail. Up and Down turn
//! its pages, and the title bar counts them beside two page arrows. Page 1 is the date line and
//! the ridden track on the device map over the distance and average speed, beside the moving time.
//! Page 2 is the high point over the elevation profile in page 1's map band, over the climb beside
//! the descent. Page 3 shows only for a ride with sensor data: the average heart rate and power,
//! each over its graph of the whole ride, then the average cadence and the energy. Every page ends
//! with the guarded Delete-ride button, selected, which is hidden while a ride records.
//!
//! The track, the profile, the descent and the sensor series come from the host: entry sets
//! `Activity::viewed_ride`, the host fills the resident ride-track buffers, and Back or delete
//! clears the key, so the buffers invalidate on exit.

use core::fmt::Write;

use embedded_graphics::{draw_target::DrawTarget, prelude::Point, primitives::Rectangle};
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Canvas, Surface,
};
use obc_route::RideTrackFacts;

use super::vocab::band::{draw_profile, ElevationBand};
use super::vocab::chrome::{at_cap, empty_state, fit_font, name_chrome, name_frame, stroke2, title_frame};
use super::vocab::fmt::{duration_hms, write_date_weekday};
use super::vocab::library::{climb_arrow, ARROW_W};
use super::vocab::marquee::fit;
use super::vocab::rows::{draw_guarded_rows, Guard, GuardedRowsGeometry, MenuItem};
use super::vocab::tiles::graph_bars;
use super::vocab::track_map::{draw_track_map, Track};
use crate::effort::Metric;
use crate::input::Gesture;
use crate::ride::RideSummary;
use crate::settings::DateTime;
use crate::Msg;

use super::{palette, Ctx, RenderFrame, Transition};

/// Page 1's date line under the title bar, and the map band under it. Page 2's profile takes the
/// same band.
const DATE_CAP: i32 = 45;
const MAP_X: i32 = 5;
const MAP_TOP: i32 = 62;
const MAP_BOT: i32 = 212;
/// The two readings under the band: their figures' and their captions' cap tops, the text's inset
/// from the frame, and the rule between them.
const FIGURE_CAP: i32 = 220;
const CAPTION_CAP: i32 = 249;
const TEXT_X: i32 = 16;
const RULE_TOP: i32 = 218;
const RULE_H: i32 = 47;
/// Where the rule stands on page 1, where the distance takes the wider part, and on page 2.
const TOTALS_RULE_X: i32 = 150;
const ELEVATION_RULE_X: i32 = 116;

/// Page 3: two columns of readings, each a caption with a zone mark over a value, and the graphs
/// under the upper pair. The columns' left edges and width, the rule between them, and the cap tops
/// and boxes of each part.
const COLUMN_X: [i32; 2] = [14, 128];
const COLUMN_W: i32 = 96;
const COLUMN_RULE_X: i32 = 120;
const COLUMN_RULE: (i32, i32) = (44, 121);
const MARK_W: i32 = 4;
const MARK_TOP: i32 = 51;
const MARK_H: i32 = 14;
const SENSOR_CAPTION_DX: i32 = 10;
const SENSOR_CAPTION_CAP: i32 = 50;
const SENSOR_VALUE_CAP: i32 = 77;
const BARS_TOP: i32 = 108;
const BARS_BASE: i32 = 160;
const SENSOR_RULE: i32 = 183;
const LOWER_CAPTION_CAP: i32 = 200;
const LOWER_VALUE_CAP: i32 = 224;
/// The space between a value and its unit.
const UNIT_GAP: i32 = 4;

/// The page arrows left of the title bar's counter: their half width, and their gap to the counter.
const PAGER_HALF: i32 = 4;
const PAGER_GAP: i32 = 6;

/// The Delete-ride row sits where the route detail's Delete-route row sits.
const DELETE_ROW_H: i32 = 38;

#[derive(Debug, Default)]
pub struct RideDetailScreen {
    ride: usize,
    /// The shown page, from 0. A remap to a ride with fewer pages can leave it past the end, so
    /// every read clamps it.
    page: usize,
}

impl RideDetailScreen {
    /// The caller must also set `Activity::viewed_ride`, which keys the host's track fill.
    pub fn new(ride: usize) -> Self {
        RideDetailScreen { ride, page: 0 }
    }

    /// Re-point the shown ride after a catalog rescan. A ride that vanished becomes an
    /// out-of-range index, which `draw` and `handle` show as the empty state.
    pub(crate) fn remap_rides(&mut self, remap: &dyn Fn(usize) -> Option<usize>) {
        self.ride = remap(self.ride).unwrap_or(usize::MAX);
    }

    /// The row is live only when the ride exists and no session records.
    fn delete_enabled(&self, recording: bool, len: usize) -> bool {
        len > 0 && self.ride < len && !recording
    }

    /// True while the delete row fills for a hold, which makes the app repaint the charging hold.
    pub(crate) fn selection_is_guarded(&self, recording: bool, rides_len: usize) -> bool {
        self.delete_enabled(recording, rides_len)
    }

    /// The Delete row, the one rectangle a hold step repaints. It lies under the map band, so a
    /// clipped repaint of it renders no map.
    pub(crate) fn hold_fill_region(w: i32, h: i32) -> Rectangle {
        delete_row(w, h).row(0)
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Step(n) => {
                if let Some(entry) = cx.rides.get(self.ride) {
                    let pages = page_count(&entry.summary) as i32;
                    self.page = (self.page(&entry.summary) as i32 + n).rem_euclid(pages) as usize;
                }
                Transition::None
            }
            // The completed hold is the confirmation. The host resolves the index to the
            // catalog object and removes it; the list refreshes on its rescan.
            Gesture::Hold if self.delete_enabled(cx.recorder.recording(), cx.rides.len()) => {
                cx.activity.request_ride_delete(self.ride.min(cx.rides.len() - 1));
                cx.activity.viewed_ride = None;
                Transition::Pop
            }
            Gesture::Back => {
                cx.activity.viewed_ride = None;
                Transition::Pop
            }
            _ => Transition::None,
        }
    }

    fn page(&self, ride: &RideSummary) -> usize {
        self.page.min(page_count(ride) - 1)
    }

    /// The title bar's page counter, such as `1/3`.
    fn counter(&self, ride: &RideSummary) -> heapless::String<8> {
        let mut s = heapless::String::new();
        let _ = write!(s, "{}/{}", self.page(ride) + 1, page_count(ride));
        s
    }

    pub fn draw<D, F>(&self, cv: &mut Canvas<D, F>, rx: &mut RenderFrame<'_, '_>)
    where
        D: DrawTarget,
        F: Fn(u16) -> D::Color,
    {
        let (w, h) = (rx.w, rx.h);
        let Some(ride) = rx.rides.get(self.ride).map(|entry| &entry.summary) else {
            title_frame(cv, w, h, rx.t(Msg::RideStartTitle), "");
            empty_state(cv, w, h, rx.t(Msg::RidesNoRides), rx.t(Msg::RidesNoRidesSub));
            return;
        };
        // The title does not scroll: a scroll step on a map base would render the map again.
        let counter = self.counter(ride);
        let counter_w = text_width(&counter, Font::Label) as i32;
        let name = fit(&ride.name, w - 28 - counter_w - 2 * PAGER_GAP - 2 * PAGER_HALF, Font::Body);
        match self.page(ride) {
            0 => {
                totals_page(cv, rx, ride);
                name_chrome(cv, w, h, &name, &counter);
            }
            1 => {
                name_frame(cv, w, h, &name, &counter);
                elevation_page(cv, rx, ride);
            }
            _ => {
                name_frame(cv, w, h, &name, &counter);
                sensor_page(cv, rx, ride);
            }
        }
        pager_arrows(cv, w - 14 - counter_w - PAGER_GAP - PAGER_HALF);

        if self.delete_enabled(rx.recording, rx.rides.len()) {
            let items = [MenuItem { label: rx.t(Msg::RideDetailDeleteRide), guard: Guard::HoldLoses }];
            draw_guarded_rows(cv, &items, 0, rx.hold_progress, delete_row(w, h));
        }
    }
}

/// Two pages, and a third for a ride with any sensor data. Energy alone counts: power with no
/// moving time, as on a trainer, has no average.
fn page_count(ride: &RideSummary) -> usize {
    if ride.avg_hr.is_some() || ride.avg_cadence.is_some() || ride.avg_power.is_some() || ride.energy_kj.is_some() {
        3
    } else {
        2
    }
}

/// The date, the map with the track, then the distance over the average speed beside the moving
/// time.
fn totals_page<D, F>(cv: &mut Canvas<D, F>, rx: &mut RenderFrame<'_, '_>, ride: &RideSummary)
where
    D: DrawTarget,
    F: Fn(u16) -> D::Color,
{
    use palette::*;
    let w = rx.w;
    let units = rx.settings.units;
    let track = Track { points: rx.ride_preview, color: TRAIL, end_dot: false };
    draw_track_map(cv, rx, rect(MAP_X, MAP_TOP, w - 2 * MAP_X, MAP_BOT - MAP_TOP), track, None);
    cv.hline(MAP_X, MAP_BOT, w - 2 * MAP_X, RULE);
    let mut when: heapless::String<24> = heapless::String::new();
    let d = DateTime::from_unix(ride.start_time);
    write_date_weekday(&mut when, &d, rx.settings.language);
    let _ = write!(when, " · {:02}:{:02}", d.hour, d.minute);
    // The date may run to 5 px from the frame's outline.
    let font = fit_font(&when, w - 24, &[Font::Label, Font::Caption]);
    at_cap(cv, &when, 14, DATE_CAP, font, TextAlign::Left, SUBTEXT);

    let (dist_unit, speed_unit) = if units.is_imperial() { ("mi", "mph") } else { ("km", "km/h") };
    let mut dist = heapless::String::<16>::new();
    let _ = write!(dist, "{:.1} {dist_unit}", units.dist(ride.distance_m as f32 / 1000.0));
    // The stored distance over the stored moving time, and `--` before any moving time.
    let mut speed = heapless::String::<16>::new();
    if ride.moving_time_s > 0 {
        let kmh = ride.distance_m as f32 / 1000.0 / (ride.moving_time_s as f32 / 3600.0);
        let _ = write!(speed, "{:.1} {speed_unit}", units.speed(kmh));
    } else {
        let _ = write!(speed, "-- {speed_unit}");
    }
    let left_room = TOTALS_RULE_X - 4 - TEXT_X;
    let mut avg = heapless::String::<24>::new();
    let _ = write!(avg, "{} {speed}", rx.t(Msg::RideDetailAvg));
    // A long word for the average drops, and the speed stays.
    let avg = if text_width(&avg, Font::Caption) as i32 <= left_room { avg.as_str() } else { speed.as_str() };
    reading(cv, (TEXT_X, TextAlign::Left), &dist, avg, left_room);
    // The time may run to 2 px from the rule; ten hours and more drop the unit to stay clear of it.
    let right_room = w - TEXT_X - TOTALS_RULE_X - 2;
    let mut time = duration_hms(ride.moving_time_s as f32);
    if text_width(&time, Font::Label) as i32 + 2 * Font::Label.char_width() as i32 <= right_room {
        let _ = time.push_str(" h");
    }
    reading(cv, (w - TEXT_X, TextAlign::Right), &time, rx.t(Msg::TileRide), right_room);
    cv.vline(TOTALS_RULE_X, RULE_TOP, RULE_H, 1, RULE);
}

/// The high point over the profile in page 1's map band, then the climb beside the descent. The
/// descent comes from the opened ride, so it shows `--` until the fill lands.
fn elevation_page(cv: &mut impl Surface, rx: &RenderFrame<'_, '_>, ride: &RideSummary) {
    use palette::*;
    let w = rx.w;
    let units = rx.settings.units;
    let Some(profile) = rx.ride_profile else {
        draw_profile(cv, None, map_band(w), units, rx.t(Msg::RouteOverviewLoadingProfile));
        return;
    };
    // The high point is named over the band, so the band draws without its peak label.
    let band = ElevationBand::whole_route(profile, map_band(w));
    band.fill(cv, PARCHMENT_SHADE);
    band.stroke(cv, AMBER);
    let elevation = |m: Option<u16>, space: &str| {
        let mut s = heapless::String::<12>::new();
        let _ = match m {
            Some(m) => write!(s, "{}{space}{}", (units.elev(m as f32) + 0.5) as u32, units.elev_label()),
            None => write!(s, "--{space}{}", units.elev_label()),
        };
        s
    };
    let mut high = heapless::String::<32>::new();
    let _ =
        write!(high, "{} {}", rx.t(Msg::RideDetailHighPoint), elevation(u16::try_from(profile.peak_ele_m()).ok(), " "));
    let font = fit_font(&high, w - 28, &[Font::Label, Font::Caption]);
    at_cap(cv, &high, 14, DATE_CAP, font, TextAlign::Left, SUBTEXT);
    let room = ELEVATION_RULE_X - 6 - TEXT_X - ARROW_W - 4;
    // A five-digit figure closes up to its unit to stay in its column.
    let column = |m: Option<u16>| {
        let spaced = elevation(m, " ");
        if text_width(&spaced, Font::Label) as i32 <= room {
            spaced
        } else {
            elevation(m, "")
        }
    };
    let up = column(Some(ride.climb_m));
    let down = column(rx.ride_facts.map(|f| f.descent_m));
    for (x, up, value, caption) in [
        (TEXT_X - 1, true, &up, rx.t(Msg::StatfieldClimbed)),
        (ELEVATION_RULE_X + 13, false, &down, rx.t(Msg::RideDetailDescended)),
    ] {
        let font = fit_font(value, room, &[Font::Body, Font::Label, Font::Caption]);
        let cap = FIGURE_CAP + (Font::Body.cap_height() - font.cap_height()) as i32;
        climb_arrow(cv, x, cap - Font::Label.cap_top() as i32 + 1, up, INK);
        at_cap(cv, value, x + ARROW_W + 4, cap, font, TextAlign::Left, INK);
        at_cap(
            cv,
            &fit(caption, room + ARROW_W, Font::Caption),
            x + 1,
            CAPTION_CAP,
            Font::Caption,
            TextAlign::Left,
            SUBTEXT,
        );
    }
    cv.vline(ELEVATION_RULE_X, RULE_TOP, RULE_H, 1, RULE);
}

/// One reading under the band: the figure in the largest font that fits `room`, over its caption,
/// both aligned at `x`.
fn reading(cv: &mut impl Surface, (x, align): (i32, TextAlign), figure: &str, caption: &str, room: i32) {
    use palette::*;
    let font = fit_font(figure, room, &[Font::Body, Font::Label, Font::Caption]);
    let cap = FIGURE_CAP + (Font::Body.cap_height() - font.cap_height()) as i32;
    at_cap(cv, figure, x, cap, font, align, INK);
    at_cap(cv, &fit(caption, room, Font::Caption), x, CAPTION_CAP, Font::Caption, align, SUBTEXT);
}

/// The profile's band: page 1's map band, inset like the route detail's profile.
fn map_band(w: i32) -> Rectangle {
    rect(12, MAP_TOP, w - 24, MAP_BOT - MAP_TOP)
}

/// The average heart rate and power, each with its zone mark and its graph over the whole ride,
/// then the average cadence and the energy. Each shows only when the ride recorded it, and takes
/// the next free column.
fn sensor_page(cv: &mut impl Surface, rx: &RenderFrame<'_, '_>, ride: &RideSummary) {
    use palette::*;
    let w = rx.w;
    let limits = ride.limits;
    let facts = rx.ride_facts.unwrap_or(&RideTrackFacts::EMPTY);
    let mut column = 0;
    if let Some(hr) = ride.avg_hr {
        let series = facts.hr().iter().map(|&v| u16::from(v));
        sensor_column(cv, COLUMN_X[column], (rx.t(Msg::RideDetailAvgHr), hr.into(), "bpm"), series, Metric::Hr, limits);
        column += 1;
    }
    if let Some(power) = ride.avg_power {
        let reading = (rx.t(Msg::RideDetailAvgPower), power, "W");
        sensor_column(cv, COLUMN_X[column], reading, facts.power(), Metric::Power, limits);
        column += 1;
    }
    if column > 1 {
        cv.vline(COLUMN_RULE_X, COLUMN_RULE.0, COLUMN_RULE.1, 1, RULE);
    }
    let lower = [
        ride.avg_cadence.map(|v| (rx.t(Msg::RideDetailAvgRpm), number(v), "")),
        ride.energy_kj.map(|v| (rx.t(Msg::StatfieldKj), number(v), "kJ")),
    ];
    if lower.iter().any(Option::is_some) {
        cv.hline(COLUMN_X[0], SENSOR_RULE, w - 2 * COLUMN_X[0], RULE);
    }
    for ((caption, value, unit), x) in lower.into_iter().flatten().zip(COLUMN_X) {
        at_cap(
            cv,
            &fit(caption, COLUMN_W, Font::Caption),
            x,
            LOWER_CAPTION_CAP,
            Font::Caption,
            TextAlign::Left,
            SUBTEXT,
        );
        value_with_unit(cv, x, LOWER_VALUE_CAP, &value, unit);
    }
}

/// One column of the sensor page at `x`: the caption, the value and its unit, and the graph of
/// the whole ride. The mark and the bars take the zones of the ride's own limits.
fn sensor_column(
    cv: &mut impl Surface,
    x: i32,
    (caption, avg, unit): (&str, u16, &str),
    series: impl ExactSizeIterator<Item = u16> + Clone,
    m: Metric,
    limits: obc_formats::ride::EffortLimits,
) {
    use palette::*;
    let limit = m.limit(limits);
    let mark = limit.map_or(SUBTEXT, |l| ZONE[m.zone_of(avg.into(), l) as usize]);
    cv.fill(rect(x, MARK_TOP, MARK_W, MARK_H), mark);
    // The caption may run past the bars, as far as the column rule.
    let caption = fit(caption, COLUMN_W - SENSOR_CAPTION_DX + 6, Font::Caption);
    at_cap(cv, &caption, x + SENSOR_CAPTION_DX, SENSOR_CAPTION_CAP, Font::Caption, TextAlign::Left, INK);
    value_with_unit(cv, x, SENSOR_VALUE_CAP, &number(avg), unit);
    graph_bars(cv, rect(x, BARS_TOP, COLUMN_W, BARS_BASE - BARS_TOP), series, m, limit);
    cv.hline(x, BARS_BASE, COLUMN_W, RULE);
}

/// A value in Display at `(x, cap)`, and its unit in Caption on the same baseline.
fn value_with_unit(cv: &mut impl Surface, x: i32, cap: i32, value: &str, unit: &str) {
    use palette::*;
    at_cap(cv, value, x, cap, Font::Display, TextAlign::Left, INK);
    let unit_cap = cap + Font::Display.cap_height() as i32 - Font::Caption.cap_height() as i32;
    let ux = x + text_width(value, Font::Display) as i32 + UNIT_GAP;
    at_cap(cv, unit, ux, unit_cap, Font::Caption, TextAlign::Left, SUBTEXT);
}

/// The page arrows in the title bar, centred on `cx`: Up and Down turn the pages.
fn pager_arrows(cv: &mut impl Surface, cx: i32) {
    let (k, cy) = (PAGER_HALF, 21);
    for dy in [-1, 1] {
        let tip = Point::new(cx, cy + dy * (k + 3));
        stroke2(cv, Point::new(cx - k, cy + dy * 3), tip, palette::BAR_TEXT);
        stroke2(cv, tip, Point::new(cx + k, cy + dy * 3), palette::BAR_TEXT);
    }
}

fn delete_row(w: i32, h: i32) -> GuardedRowsGeometry {
    GuardedRowsGeometry::panel(w, h - 10 - DELETE_ROW_H, DELETE_ROW_H, 0)
}

fn number(v: impl core::fmt::Display) -> heapless::String<8> {
    let mut s = heapless::String::new();
    let _ = write!(s, "{v}");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::Activity;
    use crate::activity::Mode;
    use crate::ride::{RideEntry, RideSummary};
    use crate::screen::test_ctx;
    use crate::{AppState, Settings};

    fn summary(name: &str) -> RideEntry {
        RideEntry {
            id: 1,
            summary: RideSummary {
                name: heapless::String::try_from(name).unwrap(),
                start_time: 1_720_000_000,
                distance_m: 42_500,
                moving_time_s: 2 * 3600 + 31 * 60,
                climb_m: 640,
                ..Default::default()
            },
        }
    }

    fn run(
        scr: &mut RideDetailScreen,
        act: &mut Activity,
        rec: &mut crate::RecorderMachine,
        rides: &[RideEntry],
        g: Gesture,
    ) -> Transition {
        let mut st = AppState::new(0, 0, 1.0);
        let mut settings = Settings::default();
        let mut cx = Ctx { rides, recorder: rec, ..test_ctx(&mut st, act, &mut settings) };
        scr.handle(g, &mut cx)
    }

    #[test]
    fn hold_deletes_and_returns_to_the_list() {
        let mut rec = crate::RecorderMachine::new();
        let rides = [summary("A"), summary("B")];
        let mut act = Activity::new(Mode::Idle);
        act.viewed_ride = Some(1);
        let mut scr = RideDetailScreen::new(1);
        let t = run(&mut scr, &mut act, &mut rec, &rides, Gesture::Hold);
        assert!(matches!(t, Transition::Pop), "the delete returns to the list");
        assert_eq!(act.take_ride_delete(), Some(1), "the shown ride's index is requested");
        assert_eq!(act.viewed_ride, None, "leaving the page invalidates the profile buffer");
    }

    #[test]
    fn hold_is_a_no_op_while_recording() {
        let mut rec = crate::RecorderMachine::new();
        let rides = [summary("A")];
        let mut act = Activity::new(Mode::Riding);
        rec.test_open();
        act.viewed_ride = Some(0);
        let mut scr = RideDetailScreen::new(0);
        assert!(!scr.selection_is_guarded(rec.recording(), rides.len()), "the row is hidden while recording");
        let t = run(&mut scr, &mut act, &mut rec, &rides, Gesture::Hold);
        assert!(matches!(t, Transition::None), "a hold while recording stays on the page");
        assert_eq!(act.take_ride_delete(), None, "and records nothing");
        assert_eq!(act.viewed_ride, Some(0), "the profile stays keyed to the open page");

        rec.test_close();
        assert!(scr.selection_is_guarded(rec.recording(), rides.len()), "ending the ride re-arms the row");
    }

    #[test]
    fn back_pops_and_invalidates_the_profile_key() {
        let mut rec = crate::RecorderMachine::new();
        let rides = [summary("A")];
        let mut act = Activity::new(Mode::Idle);
        act.viewed_ride = Some(0);
        let mut scr = RideDetailScreen::new(0);
        let t = run(&mut scr, &mut act, &mut rec, &rides, Gesture::Back);
        assert!(matches!(t, Transition::Pop));
        assert_eq!(act.viewed_ride, None);
    }

    #[test]
    fn up_and_down_turn_the_pages_and_the_title_counts_them() {
        let mut rec = crate::RecorderMachine::new();
        let mut act = Activity::new(Mode::Idle);
        let plain = [summary("A")];
        let mut hr = summary("B");
        hr.summary.avg_hr = Some(128);
        let hr = [hr];
        let mut cadence = summary("C");
        cadence.summary.avg_cadence = Some(85);

        let mut scr = RideDetailScreen::new(0);
        let mut turn = |rides: &[RideEntry], n| {
            let t = run(&mut scr, &mut act, &mut rec, rides, Gesture::Step(n));
            assert!(matches!(t, Transition::None), "a page turn stays on the screen");
            scr.counter(&rides[0].summary)
        };
        assert_eq!(turn(&plain, 0), "1/2", "a ride without sensor data has two pages");
        assert_eq!(turn(&plain, 1), "2/2");
        assert_eq!(turn(&plain, 1), "1/2", "Down past the last page comes back to the first");
        assert_eq!(turn(&plain, -1), "2/2", "and Up before the first goes to the last");
        assert_eq!(turn(&hr, 1), "3/3", "any sensor adds the third page");
        assert_eq!(turn(&hr, -2), "1/3");
        assert_eq!(page_count(&cadence.summary), 3, "cadence alone also counts");
        let mut trainer = summary("D");
        trainer.summary.energy_kj = Some(420);
        assert_eq!(page_count(&trainer.summary), 3, "energy without averages also counts");

        let mut scr = RideDetailScreen { ride: 0, page: 2 };
        assert_eq!(scr.counter(&plain[0].summary), "2/2", "a page past a remapped ride's end clamps");
        run(&mut scr, &mut act, &mut rec, &plain, Gesture::Step(1));
        assert_eq!(scr.counter(&plain[0].summary), "1/2", "and turns on from the clamped page");
    }

    #[test]
    fn vanished_ride_has_no_delete() {
        let mut rec = crate::RecorderMachine::new();
        let mut act = Activity::new(Mode::Idle);
        let mut scr = RideDetailScreen::new(0);
        scr.remap_rides(&|_| None);
        assert!(!scr.selection_is_guarded(rec.recording(), 1), "an out-of-range subject arms nothing");
        let t = run(&mut scr, &mut act, &mut rec, &[summary("A")], Gesture::Hold);
        assert!(matches!(t, Transition::None));
        assert_eq!(act.take_ride_delete(), None);
    }

    /// The sensor page colours its zones with the ride's own limits: a later settings change does
    /// not recolour it, and a ride recorded without limits draws no zones.
    #[test]
    fn the_sensor_page_zones_come_from_the_ride_not_the_settings() {
        use crate::harness::support::{build_min_obcm, Buf};
        use crate::screen::{apply, Screen};
        use embedded_graphics::pixelcolor::Rgb888;
        use obc_formats::ride::EffortLimits;
        use obc_reader::{MapCache, MapTables, Reader, SliceSource};

        let bytes = build_min_obcm(0);
        let (cache, src) = (MapCache::new(), SliceSource(&bytes));
        let tables = MapTables::parse(&src).unwrap();
        let reader = Reader::new(&src, &tables, &cache);
        let sensor_page = |ride: EffortLimits, settings: EffortLimits| {
            let mut app = crate::App::new_idle(AppState::new(0, 0, 1.0));
            app.set_settings(Settings { max_hr: settings.max_hr, ftp_w: settings.ftp_w, ..Settings::default() });
            let mut entry = summary("Sensor Ride");
            (entry.summary.avg_hr, entry.summary.avg_power, entry.summary.limits) = (Some(150), Some(200), ride);
            app.set_rides(&[entry], &[]);
            apply(&mut app.ui.stack, Transition::Push(Screen::RideDetail(RideDetailScreen::new(0))));
            app.apply_gesture(Gesture::Step(2));
            let mut buf = Buf::new(240, 320);
            let mut scratch = Box::new(obc_render::RenderScratch::new());
            app.render_frame(Some(&mut scratch), &mut buf, &reader, None, 240.0, 320.0, |c| {
                let (r, g, b) = obc_reader::rgb565_to_rgb888(c);
                Rgb888::new(r, g, b)
            });
            buf.px
        };

        let recorded = EffortLimits { max_hr: 185, ftp_w: 250 };
        let later = EffortLimits { max_hr: 150, ftp_w: 300 };
        let none = EffortLimits::default();
        let zoned = sensor_page(recorded, recorded);
        assert!(sensor_page(recorded, later) == zoned, "a settings change does not recolour the ride");
        assert!(sensor_page(none, recorded) != zoned, "the ride's own limits draw its zones");
        assert!(sensor_page(none, recorded) == sensor_page(none, none), "a ride without limits has no zones");
    }
}
