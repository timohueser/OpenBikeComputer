//! The route as a service line, with distance on the left and places on the right.
use super::{
    palette::*,
    vocab::{
        chrome::{at_cap, first_line_and_rest, title_bar},
        fmt::spaced_unit,
        rows,
        spinner::Spinner,
    },
    Ctx, PoiDetailScreen, Render, Screen, ScreenTick, Transition,
};
use crate::{
    whats_next::{AheadState, Item, Page, Row, ROWS, SERVICES},
    Gesture, Msg,
};
use core::fmt::Write;
use embedded_graphics::{prelude::Point, primitives::Rectangle};
use obc_formats::obcm::SettlementClass;
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Surface,
};

const TOP: i32 = 42;
/// The route line's centre.
const LINE_X: i32 = 16;
/// The roadbook rows' left edge, right of the line.
const ROW_LEFT: i32 = 34;
const NAME_X: i32 = ROW_LEFT + 8;
/// The distance column's right edge, inside the row.
const DIST_RIGHT: i32 = 240 - rows::ROW_X - 6;
/// The pitch of a name's two lines, and the height of a one-line name block.
const NAME_PITCH: i32 = 21;
const ONE_LINE: i32 = 26;
/// The service icons' line under a settlement's name.
const SERVICES_H: i32 = 25;
/// The gap between two rows, under the lip.
const ROW_SPACE: i32 = 5;

#[derive(Debug, Default)]
pub struct WhatsNextScreen {
    spin: Spinner,
}
impl WhatsNextScreen {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn tick_timers(&mut self, now_ms: u32, w: i32, h: i32, pending: bool) -> ScreenTick {
        if pending {
            self.spin.tick_at_cadence(now_ms, w, h, 166)
        } else {
            self.spin = Spinner::default();
            ScreenTick::idle()
        }
    }
    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        let a = &mut cx.ahead;
        match (a.page, g) {
            (_, Gesture::Hold) => a.refresh(cx.navigator.route_state().progress_m),
            (Page::Timeline, Gesture::Back) => return Transition::Pop,
            (Page::Detail, Gesture::Back) => a.page = Page::Timeline,
            (Page::Timeline, Gesture::Step(n)) if !a.pending() && n != 0 => {
                if n > 0 && a.selected + 1 >= a.rows.len() {
                    if a.has_next() {
                        a.turn_page(false);
                    }
                } else if n < 0 && a.selected == 0 {
                    if a.has_previous() {
                        a.turn_page(true);
                    }
                } else {
                    a.selected = (a.selected as i32 + n).clamp(0, a.rows.len().saturating_sub(1) as i32) as usize;
                }
            }
            (Page::Timeline, Gesture::Press) if !a.pending() => {
                if let Some(row) = a.rows.get(a.selected) {
                    if let Item::Place(p) = &row.item {
                        let mut detail = p.poi.clone();
                        detail.distance_m = row.key.distance().saturating_sub(cx.navigator.route_state().progress_m);
                        return Transition::Push(Screen::PoiDetail(PoiDetailScreen::new(detail).off_route(p.offset_m)));
                    }
                    a.open_detail();
                }
            }
            (Page::Detail, Gesture::Step(n)) if !a.pending() && n != 0 => {
                if n > 0 && a.detail_selected + 1 >= a.detail_rows.len() {
                    if a.detail_more {
                        a.detail_page(false);
                    }
                } else if n < 0 && a.detail_selected == 0 {
                    if a.detail_previous {
                        a.detail_page(true);
                    }
                } else {
                    a.detail_selected =
                        (a.detail_selected as i32 + n).clamp(0, a.detail_rows.len().saturating_sub(1) as i32) as usize;
                }
            }
            (Page::Detail, Gesture::Press) if !a.pending() => {
                if let Some(p) = a.detail_rows.get(a.detail_selected) {
                    let mut poi = p.poi.clone();
                    poi.distance_m = p.dist_along_m.saturating_sub(cx.navigator.route_state().progress_m);
                    return Transition::Push(Screen::PoiDetail(PoiDetailScreen::new(poi).off_route(p.offset_m)));
                }
            }
            _ => {}
        }
        if !a.pending() && !a.rows.is_empty() {
            let fit = Fit {
                progress_m: cx.navigator.route_state().progress_m,
                units: cx.settings.units,
                lang: cx.settings.language,
            };
            a.scroll = scroll_for(a, &layout(a, fit));
        }
        Transition::None
    }
    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        cv.clear(PARCHMENT);
        let a = rx.ahead;
        if a.window.is_none() {
            message(cv, if a.stale { rx.t(Msg::AheadChanged) } else { rx.t(Msg::AheadNoRoute) });
        } else if a.pending() {
            self.spin.draw_needle(cv, rx.w, rx.h);
            super::vocab::chrome::wrapped(
                cv,
                rx.t(Msg::AheadLoading),
                rx.w / 2,
                rx.h * 72 / 100,
                rx.w - 24,
                Font::Label,
                INK,
            );
        } else if a.rows.is_empty() {
            message(cv, rx.t(Msg::AheadReadFailed));
        } else if a.page == Page::Timeline {
            timeline(cv, rx);
        } else {
            detail(cv, rx);
        }
        cv.fill(rect(0, 0, rx.w, TOP), PARCHMENT);
        if a.page == Page::Detail {
            cv.round(rect(4, 4, rx.w - 8, 34), 6, WOOD);
            let name = a.rows.get(a.selected).map_or(rx.t(Msg::AheadAhead), |r| row_name(r, rx.settings.language));
            fitted(cv, name, 12, 6, rx.w - 24, BAR_TEXT);
        } else {
            let title = rx.t(Msg::AheadAhead);
            let mut left = heapless::String::<40>::new();
            if let Some(window) = a.window {
                let dist = distance(window.end_m.saturating_sub(rx.navigation.progress_m), rx.settings.units);
                let _ = write!(left, "{dist} {}", rx.t(Msg::AheadLeft));
                // The title always shows whole: the readout drops its word first.
                let room = rx.w - 28 - 8 - text_width(title, Font::Body) as i32;
                if text_width(&left, Font::Label) as i32 > room {
                    left.clear();
                    let _ = left.push_str(&dist);
                }
            }
            title_bar(cv, rx.w, title, &left);
        }
    }
}
fn label(cv: &mut impl Surface, text: &str, x: i32, y: i32, font: Font, color: u16) {
    cv.text(text, Point::new(x, y), font, TextAlign::Left, color);
}
fn message(cv: &mut impl Surface, text: &str) {
    super::vocab::chrome::wrapped(cv, text, 120, 110, 212, Font::Body, INK);
}
pub(crate) fn distance(m: u32, units: crate::settings::Units) -> heapless::String<24> {
    let mut s = heapless::String::<24>::new();
    super::vocab::fmt::write_distance_coarse(&mut s, "", m, units);
    spaced_unit(&s)
}
fn font_for(name: &str, width: i32) -> Font {
    if text_width(name, Font::Body) as i32 <= width {
        Font::Body
    } else {
        Font::Label
    }
}
fn fitted(cv: &mut impl Surface, name: &str, x: i32, y: i32, width: i32, ink: u16) {
    let font = font_for(name, width);
    let name = super::vocab::marquee::fit(name, width, font);
    label(cv, &name, x, y + if font == Font::Label { 2 } else { 0 }, font, ink);
}
fn row_name(row: &Row, lang: crate::settings::Language) -> &str {
    match &row.item {
        Item::End => crate::t(Msg::AheadRouteEnd, lang),
        Item::Place(p) if p.poi.name.is_empty() => super::poi_display::poi_row_name(&p.poi),
        Item::Waypoint(w) if w.name.is_empty() => crate::t(Msg::AheadWaypoint, lang),
        _ => row.name(),
    }
}
/// What a row's layout depends on beyond the row: its distance figure and its translated name.
#[derive(Clone, Copy)]
struct Fit {
    progress_m: u32,
    units: crate::settings::Units,
    lang: crate::settings::Language,
}
/// The distance to a row, in the rider's unit with one decimal under one.
fn row_distance(row: &Row, fit: Fit) -> heapless::String<8> {
    let m = row.key.distance().saturating_sub(fit.progress_m);
    let amount = match fit.units {
        crate::settings::Units::Metric => m as f32 / 1000.0,
        crate::settings::Units::Imperial => m as f32 / 1609.344,
    };
    let mut text = heapless::String::new();
    if amount < 1.0 && amount > 0.0 {
        let _ = write!(text, "{amount:.1}");
    } else {
        let _ = write!(text, "{}", libm::roundf(amount) as u32);
    }
    text
}
/// How a row's name is set: one Body line, one Label line, or two Body lines.
#[derive(Clone, Copy, Default, PartialEq)]
enum Face {
    #[default]
    Body,
    Label,
    TwoLines,
}
/// One row as the timeline places it.
#[derive(Default)]
struct Laid {
    /// The row's top, below the first row's slot.
    y: i32,
    distance: heapless::String<8>,
    /// The name's width, left of the distance figure.
    room: i32,
    face: Face,
}
impl Laid {
    /// The height of the name block.
    fn block(&self) -> i32 {
        if self.face == Face::TwoLines {
            ONE_LINE + NAME_PITCH
        } else {
            ONE_LINE
        }
    }
    /// The row's height, without the lip and the gap under it.
    fn height(&self, row: &Row) -> i32 {
        self.block() + if shows_services(row) { SERVICES_H } else { 0 }
    }
    /// Where the row's mark sits on the line: beside the name.
    fn mark(&self) -> i32 {
        self.y + self.block() / 2
    }
}
fn shows_services(row: &Row) -> bool {
    !matches!(row.item, Item::Place(_)) && !row.services.is_empty()
}
/// Measure and place every row once. Returns the rows and the height of the whole timeline.
fn layout(a: &AheadState, fit: Fit) -> ([Laid; ROWS], i32) {
    let mut laid: [Laid; ROWS] = Default::default();
    let mut y = if a.has_previous() { 0 } else { 18 };
    let mut last_d = a.window.map_or(0, |w| w.start_m);
    for (i, (row, l)) in a.rows.iter().zip(laid.iter_mut()).enumerate() {
        if (i > 0 || !a.has_previous()) && row.key.distance().saturating_sub(last_d) >= 7_000 {
            y += 18;
        }
        l.distance = row_distance(row, fit);
        l.room = DIST_RIGHT - text_width(&l.distance, Font::Caption) as i32 - 6 - NAME_X;
        let name = row_name(row, fit.lang);
        l.face = if text_width(name, Font::Body) as i32 <= l.room {
            Face::Body
        } else if text_width(name, Font::Label) as i32 <= l.room {
            Face::Label
        } else {
            Face::TwoLines
        };
        l.y = y;
        y += l.height(row) + ROW_SPACE;
        last_d = row.key.distance();
    }
    (laid, y)
}
fn scroll_for(a: &AheadState, (laid, total): &([Laid; ROWS], i32)) -> i32 {
    let selected = a.selected.min(a.rows.len() - 1);
    let top = laid[selected].y;
    let bottom = top + laid[selected].height(&a.rows[selected]) + 1;
    let height = 320 - TOP;
    (if bottom - a.scroll > height {
        bottom - height
    } else if top < a.scroll {
        top
    } else {
        a.scroll
    })
    .clamp(0, (*total - height).max(0))
}
fn timeline(cv: &mut impl Surface, rx: &Render) {
    let a = rx.ahead;
    let fit = Fit { progress_m: rx.navigation.progress_m, units: rx.settings.units, lang: rx.settings.language };
    let placed = layout(a, fit);
    let laid = &placed.0;
    let selected = a.selected.min(a.rows.len() - 1);
    let scroll = scroll_for(a, &placed);
    let my = |i: usize| TOP + laid[i].mark() - scroll;
    let first = my(0);
    let end = my(a.rows.len() - 1);
    let start_y = if a.has_previous() { TOP } else { (first - 20).max(TOP) };
    let end_y = if a.has_next() { 320 } else { end };
    cv.vline(LINE_X - 4, start_y, end_y - start_y + 1, 9, INK);
    let mut colors = [RULE; 320];
    for y in start_y.max(TOP)..end_y.min(319) + 1 {
        let i = (0..a.rows.len()).find(|&i| my(i) >= y).unwrap_or(a.rows.len() - 1);
        let (d0, y0) =
            if i == 0 { (a.window.unwrap().start_m, start_y) } else { (a.rows[i - 1].key.distance(), my(i - 1)) };
        let d1 = a.rows[i].key.distance();
        let y1 = my(i);
        let d = d0 + ((u64::from(d1.saturating_sub(d0)) * (y - y0).max(0) as u64) / (y1 - y0).max(1) as u64) as u32;
        let km = d / 1_000 * 1_000 + 500;
        colors[y as usize] = rx
            .profile
            .and_then(|p| {
                let total = a.window.unwrap().end_m.max(1);
                let start = km - 500;
                let length = total.saturating_sub(start).clamp(1, 1_000);
                let mut sum = 0;
                for sample in 0..8 {
                    sum += p.grade_at((start + length * (2 * sample + 1) / 16) as f32 / total as f32)?;
                }
                Some(libm::roundf(sum as f32 / 8.0) as i32)
            })
            .map_or(RULE, super::climb::grade_color);
    }
    merge_short_runs(&mut colors[start_y.max(TOP) as usize..(end_y.min(319) + 1).max(start_y.max(TOP)) as usize]);
    for y in start_y.max(TOP)..end_y.min(319) + 1 {
        cv.hline(LINE_X - 3, y, 7, colors[y as usize]);
    }
    if !a.has_previous() && first - 20 >= TOP {
        cv.triangle(
            Point::new(LINE_X - 6, first - 22),
            Point::new(LINE_X + 6, first - 22),
            Point::new(LINE_X, first - 10),
            WARNING,
        );
        // The figures are in the rider's distance unit, named once over their column.
        let unit = if rx.settings.units.is_imperial() { "mi" } else { "km" };
        cv.text(unit, Point::new(DIST_RIGHT, TOP), Font::Caption, TextAlign::Right, SUBTEXT);
    }
    for (i, (row, l)) in a.rows.iter().zip(laid).enumerate() {
        let y = TOP + l.y - scroll;
        if y + l.height(row) <= TOP || y >= 320 {
            continue;
        }
        let chosen = i == selected;
        let area = rect(ROW_LEFT, y, rx.w - rows::ROW_X - ROW_LEFT, l.height(row));
        let ink = rows::raised(cv, area, chosen, rows::Guard::Press, 0.0);
        let bg = if chosen { AMBER } else { PARCHMENT };
        let block = l.block();
        cv.text_vcentered(&l.distance, DIST_RIGHT, (y, block), Font::Caption, TextAlign::Right, ink);
        marker(cv, row, Point::new(LINE_X, y + block / 2), INK, bg);
        name_lines(cv, row_name(row, rx.settings.language), l, y, ink, chosen.then_some((area, rx)));
        if shows_services(row) {
            let mut x = NAME_X + 10;
            for cat in SERVICES.into_iter().filter(|c| row.services.contains(*c)) {
                super::poi_menu::draw_category_icon(cv, cat, Point::new(x, y + block + SERVICES_H / 2 - 2), ink, bg);
                x += 24;
            }
        }
    }
}

/// A row's name in its face. The second of two lines is cut to the column; the focused row
/// scrolls it.
fn name_lines(cv: &mut impl Surface, name: &str, l: &Laid, top: i32, ink: u16, focus: Option<(Rectangle, &Render)>) {
    let font = match l.face {
        Face::Body => Font::Body,
        Face::Label => Font::Label,
        Face::TwoLines => {
            let cap = |line: i32| top + 4 + line * NAME_PITCH;
            let (first, rest) = first_line_and_rest(name, l.room, Font::Body);
            at_cap(cv, &first, NAME_X, cap(0), Font::Body, TextAlign::Left, ink);
            let rest = match focus {
                Some((area, rx)) => rx.marquee.fit(rest, l.room, Font::Body, Some(area)),
                None => super::vocab::marquee::fit(rest, l.room, Font::Body),
            };
            at_cap(cv, &rest, NAME_X, cap(1), Font::Body, TextAlign::Left, ink);
            return;
        }
    };
    cv.text_vcentered(name, NAME_X, (top, ONE_LINE), font, TextAlign::Left, ink);
}

fn merge_short_runs(colors: &mut [u16]) {
    let mut i = 0;
    while i < colors.len() {
        let mut end = i + 1;
        while end < colors.len() && colors[end] == colors[i] {
            end += 1;
        }
        if end - i < 5 && (i > 0 || end < colors.len()) {
            let color = if i > 0 { colors[i - 1] } else { colors[end] };
            colors[i..end].fill(color);
        }
        i = end;
    }
}
fn marker(cv: &mut impl Surface, row: &Row, p: Point, ink: u16, bg: u16) {
    match &row.item {
        Item::Settlement(_, SettlementClass::Hamlet) => cv.fill(rect(p.x - 8, p.y - 2, 17, 5), ink),
        Item::Settlement(_, class) => {
            let r = if matches!(class, SettlementClass::City | SettlementClass::Town) { 9 } else { 7 };
            cv.disc(p, r, ink);
            cv.disc(p, r - 2, bg);
        }
        Item::Waypoint(_) => {
            cv.triangle(Point::new(p.x, p.y - 9), Point::new(p.x - 9, p.y), Point::new(p.x + 9, p.y), ink);
            cv.triangle(Point::new(p.x, p.y + 9), Point::new(p.x - 9, p.y), Point::new(p.x + 9, p.y), ink);
            cv.triangle(Point::new(p.x, p.y - 5), Point::new(p.x - 5, p.y), Point::new(p.x + 5, p.y), bg);
            cv.triangle(Point::new(p.x, p.y + 5), Point::new(p.x - 5, p.y), Point::new(p.x + 5, p.y), bg);
        }
        Item::End => {
            cv.fill(rect(p.x - 9, p.y - 4, 19, 9), ink);
            cv.fill(rect(p.x - 7, p.y - 2, 15, 5), bg);
        }
        Item::Place(s) => {
            cv.disc(p, 12, bg);
            if let Some(cat) = obc_formats::obcm::poi_category_of(s.poi.subtype) {
                super::poi_menu::draw_category_icon(cv, cat, p, ink, bg);
            }
        }
    }
}
fn detail(cv: &mut impl Surface, rx: &Render) {
    let a = rx.ahead;
    let Some(row) = a.rows.get(a.selected) else {
        return;
    };
    let dist = distance(row.key.distance().saturating_sub(rx.navigation.progress_m), rx.settings.units);
    let facts = [
        (
            Msg::AheadClimb,
            row.facts.and_then(|f| f.ascent_m).map(|up| {
                let up = up.saturating_sub(rx.profile.map_or(0, |p| {
                    p.ascent_between_m(a.window.unwrap().start_m, rx.navigation.progress_m, a.window.unwrap().end_m)
                }));
                spaced_unit::<12>(&super::vocab::fmt::elevation_short(Some(up), rx.settings.units))
            }),
        ),
        (
            Msg::AheadElevation,
            row.facts.and_then(|f| f.elevation_m).map(|ele| {
                let mut text = heapless::String::<12>::new();
                let _ =
                    write!(text, "{} {}", rx.settings.units.elev(ele as f32) as i32, rx.settings.units.elev_label());
                text
            }),
        ),
    ];
    let shown = || facts.iter().filter_map(|(caption, value)| Some((rx.t(*caption), value.as_ref()?)));
    // The facts block is as wide as its widest caption and value, right-aligned to the row edge.
    let caption_w = shown().map(|(caption, _)| text_width(caption, Font::Caption) as i32).max();
    let value_w = shown().map(|(_, value)| text_width(value, Font::Label) as i32).max();
    let facts_x = rx.w - 14 - caption_w.zip(value_w).map_or(-14, |(c, v)| c + 8 + v);
    let font =
        if 14 + text_width(&dist, Font::Display) as i32 + 8 <= facts_x - 12 { Font::Display } else { Font::Body };
    at_cap(cv, rx.t(Msg::PoiDetailAhead), 14, 50, Font::Caption, TextAlign::Left, SUBTEXT);
    at_cap(cv, &dist, 14, 70, font, TextAlign::Left, INK);
    if facts_x < rx.w {
        cv.vline(facts_x - 12, 46, 50, 1, RULE);
    }
    for (i, (caption, value)) in shown().enumerate() {
        let cap = 50 + i as i32 * 28;
        at_cap(cv, caption, facts_x, cap, Font::Caption, TextAlign::Left, SUBTEXT);
        cv.text(value, Point::new(rx.w - 14, cap - Font::Label.cap_top() as i32), Font::Label, TextAlign::Right, INK);
    }
    let mut y = DETAIL_TOP;
    if a.detail_rows.is_empty() {
        let note = if matches!(row.item, Item::Waypoint(_)) {
            rx.t(Msg::AheadCustom)
        } else if matches!(row.item, Item::End) {
            &a.route_name
        } else {
            rx.t(Msg::AheadNoMatches)
        };
        label(cv, note, 14, y + 12, Font::Label, SUBTEXT);
        return;
    }
    let pitch = rows::ROW_TWO + rows::ROW_GAP + 2;
    let slots = ((310 - y) / pitch).max(1) as usize;
    if a.detail_previous || a.detail_selected >= slots {
        cv.triangle(Point::new(224, y - 9), Point::new(218, y - 3), Point::new(230, y - 3), INK);
    }
    if a.detail_more || a.detail_selected + 1 < a.detail_rows.len() {
        cv.triangle(Point::new(224, 318), Point::new(218, 312), Point::new(230, 312), INK);
    }
    let first = a.detail_selected.saturating_sub(slots - 1);
    for (i, p) in a.detail_rows.iter().enumerate().skip(first).take(slots) {
        let area = rows::row_rect(y, rx.w, rows::ROW_TWO);
        // Read by service first, then by shop name.
        let service = obc_formats::obcm::poi_label_of(p.poi.subtype).unwrap_or("");
        let name = super::poi_display::poi_row_name(&p.poi);
        let (label, line2) = if service.is_empty() || service == name { (name, None) } else { (service, Some(name)) };
        let icon = obc_formats::obcm::poi_category_of(p.poi.subtype).map(rows::RowIcon::Poi);
        let line2 = line2.map(|text| rows::Line2 { icon, text });
        rows::nav_row(cv, area, label, line2, i == a.detail_selected, true, true);
        y += pitch;
    }
}

/// The top of the settlement's first service row.
const DETAIL_TOP: i32 = 108;
