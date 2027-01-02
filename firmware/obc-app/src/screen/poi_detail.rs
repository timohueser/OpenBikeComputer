//! Place detail with a cached schedule and live, trusted local-time status.
//! Prepare resolves the schedule into the App-owned scratch. Activation checks the current
//! source validity again before route planning.

use core::fmt::Write;

use embedded_graphics::prelude::Point;
use obc_formats::obcm::poi_label_of;
use obc_reader::{hours::OpeningStatus, Interval, Poi, PoiCategory, WeeklySchedule};
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Surface,
};

use crate::input::Gesture;
use crate::Msg;

use super::poi_display::{draw_side_arrow, ARROW_W};
use super::poi_list::{draw_bearing_arrow, ARROW_R};
use super::vocab::chrome::{at_cap, first_line_and_rest, title_frame};
use super::vocab::fmt::write_distance_split;
use super::vocab::rows;
use super::{palette, Ctx, Render, Transition};

/// The selected place; its schedule lives in App scratch to keep the screen union small.
#[derive(Debug)]
pub struct PoiDetailScreen {
    poi: Poi,
    /// The signed lateral offset from the route line (m; positive is right of the direction of
    /// travel), when the detail was opened from the [Up-ahead timeline](super::WhatsNextScreen).
    /// `None` from the nearby-POI browser, which has no route.
    off_route_m: Option<i16>,
    /// The first schedule read has completed, including missing data or an error.
    schedule_ready: bool,
    landmark_category: u8,
    pub(crate) visit_error: Option<crate::navigator::VisitUnavailable>,
}

impl PoiDetailScreen {
    /// Open the detail for `poi`. The schedule resolves on the first [`prepare`](Self::prepare)
    /// pass that has a `Reader`.
    pub fn new(poi: Poi) -> Self {
        PoiDetailScreen { poi, off_route_m: None, schedule_ready: false, visit_error: None, landmark_category: 0 }
    }

    pub(crate) fn is_landmark(&self) -> bool {
        self.landmark_category != 0
    }

    pub(crate) fn landmark(mut self, category: u8) -> Self {
        self.landmark_category = category;
        self
    }

    /// Carry the POI's signed lateral offset from the route (m) onto the detail.
    pub(crate) fn off_route(mut self, offset_m: i32) -> Self {
        self.off_route_m = Some(offset_m.clamp(i16::MIN as i32, i16::MAX as i32) as i16);
        self
    }

    /// Whether the schedule cache still needs a `Reader`. It drives
    /// [`base_needs_reader`](crate::App::base_needs_reader), so the host keeps the reader built
    /// until the hours read lands in `prepare`.
    pub(crate) fn hours_pending(&self, scratch: &super::PoiScratch) -> bool {
        self.visit_error != Some(crate::navigator::VisitUnavailable::SourceChanged)
            && (!self.schedule_ready || scratch.detail_source != self.poi.metadata.source.0)
    }

    pub(crate) fn invalidate_source(&mut self) {
        self.schedule_ready = true;
        self.visit_error = Some(crate::navigator::VisitUnavailable::SourceChanged);
    }

    pub(crate) fn poi(&self) -> &Poi {
        &self.poi
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Press => {
                cx.action = super::Action::Visit;
                Transition::None
            }
            Gesture::Back => Transition::Pop,
            _ => Transition::None,
        }
    }

    /// Resolve the POI's schedule into the App scratch, on the first prepare pass that has a
    /// `Reader`. This is the one place the side-effectful hours read runs; [`draw`](Self::draw)
    /// then only reads the cache.
    pub(crate) fn prepare(&mut self, px: &mut super::Prepare) {
        if !self.hours_pending(px.poi_scratch) {
            return;
        }
        let Some(reader) = px.reader else { return };
        let schedule = reader.try_poi_hours(self.poi.hours_ref);
        px.poi_scratch.detail_source = self.poi.metadata.source.0;
        px.poi_scratch.detail_valid = schedule.is_ok();
        px.poi_scratch.detail_schedule = schedule.ok().flatten();
        self.schedule_ready = true;
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;

        let (w, h) = (rx.w, rx.h);
        let category = obc_formats::obcm::poi_category_of(self.poi.subtype);
        let title = if self.landmark_category > 0 {
            Msg::AssistantLandmark
        } else {
            category.map_or(Msg::PoiDetailTitle, super::poi_menu::category_msg)
        };
        title_frame(cv, w, h, rx.t(title), "");

        // The subtype label is the subtitle, and the whole name line when the POI is unnamed.
        let label = if self.landmark_category > 0 {
            rx.t(super::landmarks::kind(self.landmark_category))
        } else {
            poi_label_of(self.poi.subtype).unwrap_or("POI")
        };
        let named = !self.poi.name.is_empty();
        let name = if named { self.poi.name.as_str() } else { label };

        // The category icon at the left inset, the name beside it. The name is never ellipsized: it
        // wraps to a second line, which runs under the icon's column.
        let name_top = NAME_CAP - Font::Body.cap_top() as i32;
        let mut name_x = X;
        if let Some(cat) = category {
            let icon_c = Point::new(X + 11, NAME_CAP + Font::Body.cap_height() as i32 / 2);
            super::poi_menu::draw_category_icon(cv, cat, icon_c, INK, PARCHMENT);
            name_x = X + 22 + 8;
        }
        let room = w - name_x - X;
        let wrapped = text_width(name, Font::Body) as i32 > room;
        if wrapped {
            let (first, rest) = first_line_and_rest(name, room, Font::Body);
            cv.text(&first, Point::new(name_x, name_top), Font::Body, TextAlign::Left, INK);
            let rest = super::vocab::marquee::fit(rest, room, Font::Body);
            cv.text(&rest, Point::new(name_x, name_top + NAME_PITCH), Font::Body, TextAlign::Left, INK);
        } else {
            cv.text(name, Point::new(name_x, name_top), Font::Body, TextAlign::Left, INK);
        }
        // A two-line name, or a place on the route, leaves less room for the sign above the hours.
        let tight = wrapped || self.off_route_m.is_some();

        // The facts line: the subtitle on the left and the way to the place on the right. From the
        // Up-ahead timeline the distance runs along the route and the offset has its own line.
        let units = rx.settings.units;
        let mut cap = NAME_CAP + if wrapped { NAME_PITCH + 27 } else { 34 };
        let right = w - X;
        match self.off_route_m {
            Some(off) => {
                fact_line(cv, rx.t(Msg::PoiDetailAhead), right, cap, self.poi.distance_m, units, 0);
                cap += FACT_PITCH;
                let side = MARK_GAP + ARROW_W;
                let off_m = off.unsigned_abs() as u32;
                let left = fact_line(cv, rx.t(Msg::PoiDetailOffRoute), right, cap, off_m, units, side);
                let mid = cap + Font::Label.cap_height() as i32 / 2;
                draw_side_arrow(cv, Point::new(left - MARK_GAP - ARROW_W, mid), off > 0, INK);
            }
            None => {
                let subtitle = if named && !wrapped { label } else { "" };
                let left = fact_line(cv, subtitle, right, cap, self.poi.distance_m, units, MARK_GAP + 2 * ARROW_R);
                if let (Some(fix), Some(heading)) = (rx.state.user_fix, rx.state.effective_heading_deg()) {
                    draw_bearing_arrow(
                        cv,
                        Point::new(left - MARK_GAP - ARROW_R, cap + Font::Label.cap_height() as i32 / 2),
                        (fix.lon, fix.lat),
                        (self.poi.lon, self.poi.lat),
                        heading,
                        WOOD_INK,
                    );
                }
            }
        }

        let schedule = rx.poi_scratch.detail_schedule.filter(|s| {
            self.visit_error != Some(crate::navigator::VisitUnavailable::SourceChanged)
                && rx.poi_scratch.detail_source == self.poi.metadata.source.0
                && s.flags() == 0
        });
        let (heading, intervals) = hours_view(schedule.as_ref(), rx.place_local);
        let status = schedule.map_or(OpeningStatus::Unknown, |s| s.status(rx.place_local));

        // The sign hangs above the hours, only when the place has a schedule.
        let mut head_cap = cap + 36;
        if status != OpeningStatus::Unknown {
            let open = status == OpeningStatus::Open;
            // The nail sits clear of the facts line; on a tight page the strings get shorter.
            let mut above = if tight { 15 } else { 32 };
            let mut string_h = 17;
            let mut compact = intervals.len() > 2;
            let bottom = |drop: i32, compact: bool| {
                let head = cap + drop + SIGN_H + 15;
                let (font, step) = range_face(compact);
                head + HOURS_GAP + intervals.len().saturating_sub(1) as i32 * step + font.cap_height() as i32
            };
            if bottom(above + string_h, compact) > BUTTON_TOP - 6 {
                compact = true;
            }
            if bottom(above + string_h, compact) > BUTTON_TOP - 6 {
                // No room for the strings: the board sits under the facts line.
                (above, string_h) = (8, 0);
            }
            let sign_top = cap + above + string_h;
            let text = rx.t(if open { Msg::PoiDetailOpen } else { Msg::PoiDetailClosed });
            let (time_msg, time) = if open {
                (Msg::PoiDetailClosesAt, schedule.and_then(|s| closing_time(&s, rx.place_local)))
            } else {
                (Msg::PoiDetailOpensAt, schedule.and_then(|s| opening_time(&s, rx.place_local)))
            };
            let caption = rx.t(time_msg);
            let mut clock: heapless::String<8> = heapless::String::new();
            if let Some(q) = time {
                write_quarter(&mut clock, q);
            }
            // The board and the time beside it step down in font together until both fit the line.
            let fits = |(sign_font, time_font): (Font, Font)| {
                let room = right - X - sign_width(text, sign_font) - TIME_GAP;
                clock.is_empty()
                    || (text_width(caption, Font::Caption) as i32 <= room
                        && text_width(&clock, time_font) as i32 <= room)
            };
            let (sign_font, time_font) = [(Font::Display, Font::Display), (Font::Body, Font::Display)]
                .into_iter()
                .find(|&fonts| fits(fonts))
                .unwrap_or((Font::Body, Font::Body));
            let sign_right = sign(cv, X, sign_top, string_h, text, sign_font, if open { ON } else { WARNING });
            if !clock.is_empty() {
                let x = sign_right + TIME_GAP;
                let font =
                    if text_width(caption, Font::Label) as i32 <= right - x { Font::Label } else { Font::Caption };
                let caption = super::vocab::marquee::fit(caption, right - x, font);
                at_cap(cv, &caption, x, sign_top - 2, font, TextAlign::Left, SUBTEXT);
                at_cap(cv, &clock, x, sign_top + 20, time_font, TextAlign::Left, INK);
            }
            head_cap = sign_top + SIGN_H + 15;
            draw_hours(cv, rx, heading, &intervals, head_cap, compact, category);
        } else {
            draw_hours(cv, rx, heading, &intervals, head_cap, intervals.len() > 2, category);
        }

        // A press anywhere already opens the create-route confirm.
        let label = if self.visit_error == Some(crate::navigator::VisitUnavailable::SourceChanged) {
            rx.t(Msg::AssistantMapChanged)
        } else if self.hours_pending(rx.poi_scratch) || !rx.poi_scratch.detail_valid {
            rx.t(Msg::AssistantVisitUnavailable)
        } else if rx.no_fix {
            rx.t(Msg::AssistantNoFix)
        } else if self
            .poi
            .metadata
            .approach
            .map_or(self.is_landmark(), |a| a.profile_mask & (1 << rx.settings.bike_type as u8) == 0)
        {
            rx.t(Msg::AssistantNoRoad)
        } else {
            use crate::navigator::VisitUnavailable::*;
            match self.visit_error {
                Some(NoFix) => rx.t(Msg::AssistantNoFix),
                Some(NoMappedAccess) => rx.t(Msg::AssistantNoRoad),
                Some(Profile) => rx.t(Msg::AssistantProfileBlocked),
                Some(SourceChanged) => rx.t(Msg::AssistantMapChanged),
                Some(Busy) => rx.t(Msg::AssistantBusy),
                Some(Avoidance) => rx.t(Msg::AssistantBlockedRoute),
                Some(Unmatched) => rx.t(Msg::AssistantUnmatched),
                None => rx.t(Msg::AssistantReviewVisit),
            }
        };
        let button = rows::row_rect(BUTTON_TOP, w, h - 11 - BUTTON_TOP);
        rows::action_row(cv, button, label, None, true, true, rows::Guard::Press, 0.0);
    }
}

/// The left inset of the page's text.
const X: i32 = 16;
/// The cap top of the name's first line, and the pitch of its two lines.
const NAME_CAP: i32 = 49;
const NAME_PITCH: i32 = 28;
/// The pitch of two facts lines.
const FACT_PITCH: i32 = 22;
/// The sign's height.
const SIGN_H: i32 = 42;
/// The gap from the hours caption's cap top to the first range's cap top.
const HOURS_GAP: i32 = 27;
/// The gap between the sign and the time beside it.
const TIME_GAP: i32 = 12;
/// The top of the route button.
const BUTTON_TOP: i32 = 275;
/// The gap between a figure and the mark left of it.
const MARK_GAP: i32 = 6;

/// One facts line: `caption` on the left, the distance right-aligned at `right`, and `mark_w` px
/// left of it for the mark the caller draws there. Returns the distance's left edge.
fn fact_line(
    cv: &mut impl Surface,
    caption: &str,
    right: i32,
    cap: i32,
    d_m: u32,
    units: crate::settings::Units,
    mark_w: i32,
) -> i32 {
    let mut value = heapless::String::<8>::new();
    let unit = write_distance_split(&mut value, d_m, units);
    let mut figure = heapless::String::<12>::new();
    let _ = write!(figure, "{value} {unit}");
    let left = right - text_width(&figure, Font::Label) as i32;
    let room = left - mark_w - 8 - X;
    let font = if text_width(caption, Font::Label) as i32 <= room { Font::Label } else { Font::Caption };
    let caption = super::vocab::marquee::fit(caption, room, font);
    at_cap(cv, &caption, X, cap, font, TextAlign::Left, palette::SUBTEXT);
    at_cap(cv, &figure, right, cap, Font::Label, TextAlign::Right, palette::SUBTEXT);
    left
}

/// The hanging sign that says whether the place is open: a nail, two strings and the board.
/// Returns the board's right edge.
fn sign(cv: &mut impl Surface, x: i32, top: i32, string_h: i32, text: &str, font: Font, color: u16) -> i32 {
    use palette::*;
    let w = sign_width(text, font);
    if string_h > 6 {
        let nail = Point::new(x + w / 2, top - string_h);
        super::vocab::chrome::stroke2(cv, nail, Point::new(x + 10, top), WOOD_INK);
        super::vocab::chrome::stroke2(cv, nail, Point::new(x + w - 10, top), WOOD_INK);
        cv.disc(nail, 3, WOOD_INK);
    }
    let board = rect(x, top, w, SIGN_H);
    cv.round(board, 6, color);
    cv.round_outline(rect(x + 3, top + 3, w - 6, SIGN_H - 6), 4, PARCHMENT);
    cv.text_vcentered(text, x + w / 2, (top, SIGN_H), font, TextAlign::Center, PARCHMENT);
    x + w
}

/// The width of the sign's board around `text` in `font`.
fn sign_width(text: &str, font: Font) -> i32 {
    (text_width(text, font) as i32 + 24).max(90)
}

/// Today's hours: the caption, then each open interval on its own row. An overnight spillover can
/// add a third range, which the compact rows fit.
fn draw_hours(
    cv: &mut impl Surface,
    rx: &Render,
    heading: Msg,
    intervals: &[Interval],
    head_cap: i32,
    compact: bool,
    category: Option<PoiCategory>,
) {
    // These places have no opening hours, so "not listed" there would read as missing data.
    let always_open = matches!(
        category,
        Some(
            PoiCategory::Water
                | PoiCategory::Peak
                | PoiCategory::Pass
                | PoiCategory::Shelter
                | PoiCategory::Rest
                | PoiCategory::Viewpoint
        )
    );
    if !(matches!(heading, Msg::PoiDetailHoursNotListed) && always_open) {
        at_cap(cv, rx.t(heading), X, head_cap, Font::Label, TextAlign::Left, palette::SUBTEXT);
    }
    let (font, step) = range_face(compact);
    let mut cap = head_cap + HOURS_GAP;
    for iv in intervals {
        let mut range: heapless::String<16> = heapless::String::new();
        write_interval(&mut range, iv);
        at_cap(cv, &range, X, cap, font, TextAlign::Left, palette::INK);
        cap += step;
    }
}

/// The interval rows' face and pitch: Body rows, or the compact Label rows.
fn range_face(compact: bool) -> (Font, i32) {
    if compact {
        (Font::Label, Font::Label.cap_height() as i32 + 5)
    } else {
        (Font::Body, Font::Body.cap_height() as i32 + 6)
    }
}

/// The quarter-hour at which the open interval that holds `local` closes.
fn closing_time(schedule: &WeeklySchedule, local: Option<(u8, u16)>) -> Option<u8> {
    let (day, minute) = local?;
    let intervals = schedule.intervals_on_day(day);
    let open =
        intervals.iter().find(|iv| u16::from(iv.open_q) * 15 <= minute && minute < u16::from(iv.close_q) * 15)?;
    Some(open.close_q)
}

/// The quarter-hour of the next opening later today.
fn opening_time(schedule: &WeeklySchedule, local: Option<(u8, u16)>) -> Option<u8> {
    let (day, minute) = local?;
    schedule.intervals_on_day(day).iter().map(|iv| iv.open_q).find(|q| u16::from(*q) * 15 > minute)
}

/// Format quarter-hours from midnight (`0..=96`, `96` = 24:00) as `HH:MM` into `s`.
fn write_quarter<const N: usize>(s: &mut heapless::String<N>, q: u8) {
    let minutes = q as u16 * 15;
    let _ = write!(s, "{:02}:{:02}", minutes / 60, minutes % 60);
}

/// Write one interval as `HH:MM-HH:MM` into `s`. The dash is an ASCII hyphen, because the bitmap
/// font has no en-dash glyph.
fn write_interval<const N: usize>(s: &mut heapless::String<N>, iv: &Interval) {
    write_quarter(s, iv.open_q);
    let _ = s.push('-');
    write_quarter(s, iv.close_q);
}

fn hours_view(schedule: Option<&WeeklySchedule>, local: Option<(u8, u16)>) -> (Msg, heapless::Vec<Interval, 3>) {
    let Some(schedule) = schedule.filter(|s| s.status(local) != obc_reader::hours::OpeningStatus::Unknown) else {
        return (Msg::PoiDetailHoursNotListed, heapless::Vec::new());
    };
    let intervals = schedule.intervals_on_day(local.expect("known local time").0);
    let heading = if intervals.is_empty() { Msg::PoiDetailClosedToday } else { Msg::PoiDetailToday };
    (heading, intervals)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::DateTime;
    use obc_formats::obcm::POI_HOURS_BLOB_LEN;
    use obc_reader::weekday_from_ymd;
    use obc_reader::WeeklySchedule;

    /// A pool blob from `flags` and per-day `(open_q, close_q)` slot pairs, Mon..Sun.
    fn blob(flags: u8, days: [[(u8, u8); 2]; 7]) -> [u8; POI_HOURS_BLOB_LEN] {
        let mut b = [0u8; POI_HOURS_BLOB_LEN];
        b[0] = flags;
        let mut i = 1;
        for day in &days {
            for &(o, c) in day {
                b[i] = o;
                b[i + 1] = c;
                i += 2;
            }
        }
        b
    }

    fn sched(days: [[(u8, u8); 2]; 7]) -> WeeklySchedule {
        WeeklySchedule::decode(&blob(0, days)).unwrap()
    }

    /// A DateTime on a known weekday: Mon 2025-01-06, Sun 2025-01-05.
    fn dt(year: u16, month: u8, day: u8, hour: u8, minute: u8) -> DateTime {
        DateTime { year, month, day, hour, minute }
    }

    /// The heading and range strings the draw renders for `sched` on the weekday of `now`. It uses
    /// the production hours view, so the format is asserted without a framebuffer.
    fn render_hours(
        schedule: Option<&WeeklySchedule>,
        now: DateTime,
    ) -> (&'static str, heapless::Vec<heapless::String<16>, 3>) {
        let weekday = weekday_from_ymd(now.year, now.month, now.day);
        let (heading, intervals) =
            hours_view(schedule, Some((weekday, u16::from(now.hour) * 60 + u16::from(now.minute))));
        let head = match heading {
            Msg::PoiDetailHoursNotListed => "Hours not listed",
            Msg::PoiDetailClosedToday => "Closed today",
            _ => "Today",
        };
        let mut rows: heapless::Vec<heapless::String<16>, 3> = heapless::Vec::new();
        for iv in &intervals {
            let mut r: heapless::String<16> = heapless::String::new();
            write_interval(&mut r, iv);
            let _ = rows.push(r);
        }
        (head, rows)
    }

    fn rows_of(rows: &heapless::Vec<heapless::String<16>, 3>) -> heapless::Vec<&str, 3> {
        rows.iter().map(|r| r.as_str()).collect()
    }

    #[test]
    fn trusted_day_display_includes_overnight_spillover() {
        let mut days = [[(0, 0); 2]; 7];
        days[6][0] = (88, 8);
        let schedule = sched(days);
        let (heading, ranges) = hours_view(Some(&schedule), None);
        assert!(matches!(heading, Msg::PoiDetailHoursNotListed));
        assert!(ranges.is_empty(), "an unknown local day cannot claim closed today");
        for minute in [60, 300] {
            let (heading, ranges) = hours_view(Some(&schedule), Some((0, minute)));
            assert!(matches!(heading, Msg::PoiDetailToday));
            assert_eq!(ranges.as_slice(), &[Interval { open_q: 0, close_q: 8 }]);
        }
        assert_eq!(schedule.status(Some((0, 60))), obc_reader::hours::OpeningStatus::Open);
        days[0] = [(32, 48), (56, 72)];
        let (_, ranges) = hours_view(Some(&sched(days)), Some((0, 60)));
        assert_eq!(
            ranges.as_slice(),
            &[
                Interval { open_q: 0, close_q: 8 },
                Interval { open_q: 32, close_q: 48 },
                Interval { open_q: 56, close_q: 72 }
            ]
        );
    }

    #[test]
    fn today_hours_single_interval() {
        // Mon 08:00-18:00 (32,72); render on Monday 2025-01-06.
        let mut days = [[(0u8, 0u8); 2]; 7];
        days[0][0] = (32, 72);
        let (head, rows) = render_hours(Some(&sched(days)), dt(2025, 1, 6, 12, 0));
        assert_eq!(head, "Today");
        assert_eq!(rows_of(&rows).as_slice(), &["08:00-18:00"]);
    }

    #[test]
    fn today_hours_two_intervals_split_lunch() {
        // Mon 08:00-12:00, 14:00-18:00 → two stacked range rows.
        let mut days = [[(0u8, 0u8); 2]; 7];
        days[0] = [(32, 48), (56, 72)];
        let (head, rows) = render_hours(Some(&sched(days)), dt(2025, 1, 6, 10, 0)); // Monday
        assert_eq!(head, "Today");
        assert_eq!(rows_of(&rows).as_slice(), &["08:00-12:00", "14:00-18:00"]);
    }

    #[test]
    fn today_hours_closed_today() {
        // Open Mon only; render on Sunday 2025-01-05 → closed today, no range rows.
        let mut days = [[(0u8, 0u8); 2]; 7];
        days[0][0] = (32, 72);
        let (head, rows) = render_hours(Some(&sched(days)), dt(2025, 1, 5, 12, 0)); // Sunday
        assert_eq!(head, "Closed today");
        assert!(rows.is_empty());
    }

    #[test]
    fn no_hours_shows_hours_not_listed() {
        let (head, rows) = render_hours(None, dt(2025, 1, 6, 12, 0));
        assert_eq!(head, "Hours not listed");
        assert!(rows.is_empty());
    }

    #[test]
    fn twenty_four_hour_day_formats_to_2400() {
        // A 24h day (0,96) shows 00:00–24:00.
        let mut days = [[(0u8, 0u8); 2]; 7];
        days[0][0] = (0, 96);
        let (head, rows) = render_hours(Some(&sched(days)), dt(2025, 1, 6, 3, 0)); // Monday
        assert_eq!(head, "Today");
        assert_eq!(rows_of(&rows).as_slice(), &["00:00-24:00"]);
    }

    #[test]
    fn open_now_badge_state_from_clock() {
        // Mon 08:00-18:00.
        let mut days = [[(0u8, 0u8); 2]; 7];
        days[0][0] = (32, 72);
        let s = sched(days);
        let mon_noon = dt(2025, 1, 6, 12, 0);
        let mon_wd = weekday_from_ymd(mon_noon.year, mon_noon.month, mon_noon.day);
        assert_eq!(mon_wd, 0, "2025-01-06 is Monday");
        assert!(s.is_open(mon_wd, mon_noon.hour as u16 * 60 + mon_noon.minute as u16), "open at Mon noon");

        let mon_night = dt(2025, 1, 6, 23, 30);
        assert!(
            !s.is_open(mon_wd, mon_night.hour as u16 * 60 + mon_night.minute as u16),
            "closed at Mon 23:30 (after hours)"
        );

        let sun_noon = dt(2025, 1, 5, 12, 0);
        let sun_wd = weekday_from_ymd(sun_noon.year, sun_noon.month, sun_noon.day);
        assert_eq!(sun_wd, 6, "2025-01-05 is Sunday");
        assert!(!s.is_open(sun_wd, sun_noon.hour as u16 * 60 + sun_noon.minute as u16), "closed on Sunday");
    }

    /// Each facts caption clears the widest figure its line can show, and the mark left of it.
    #[test]
    fn fact_captions_clear_the_figure_and_its_mark_in_every_language() {
        // "5279 ft" is as wide as any figure the 10 km Ahead range or the 50 km nearby radius can
        // reach. An off-route place is inside the 300 m corridor, so its widest figure is "984 ft".
        let lines = [(Msg::PoiDetailAhead, "5279 ft", 0), (Msg::PoiDetailOffRoute, "984 ft", MARK_GAP + ARROW_W)];
        for language in crate::settings::Language::ALL {
            for (msg, figure, mark_w) in lines {
                let caption = crate::i18n::t(msg, language);
                let caption_right = X + text_width(caption, Font::Label) as i32;
                let mark_left = 240 - X - text_width(figure, Font::Label) as i32 - mark_w;
                assert!(caption_right + MARK_GAP <= mark_left, "{language:?}: {caption}");
            }
        }
    }

    #[test]
    fn quarter_hour_formatting_boundaries() {
        let mut s: heapless::String<8> = heapless::String::new();
        write_quarter(&mut s, 0);
        assert_eq!(s.as_str(), "00:00");
        s.clear();
        write_quarter(&mut s, 34); // 34*15 = 510 min = 08:30
        assert_eq!(s.as_str(), "08:30");
        s.clear();
        write_quarter(&mut s, 96); // 24:00
        assert_eq!(s.as_str(), "24:00");
    }
}
