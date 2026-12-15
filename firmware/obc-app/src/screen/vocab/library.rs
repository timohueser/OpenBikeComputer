//! Shared selection, layout and drawing for the route and ride libraries.

use embedded_graphics::{prelude::Point, primitives::Rectangle};
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Surface,
};

use super::chrome::{self, at_cap, fit_font, stroke2, Title};
use super::list;
use super::rows::{raised, sub_ink, window_by_height, Guard, ROW_X, TEXT_DX};
use crate::input::Gesture;
use crate::screen::{palette, Render};

pub(crate) const TOP: i32 = 44;
pub(crate) const GAP: i32 = 6;

/// A library selection follows the same object across rescans. If it disappears,
/// keep the nearest available row.
#[derive(Debug)]
pub(crate) struct Cursor<Id> {
    pub(in crate::screen) index: usize,
    pinned: Option<Id>,
}

impl<Id: Copy + Eq> Cursor<Id> {
    pub(crate) fn new(index: usize) -> Self {
        Self { index, pinned: None }
    }

    pub(crate) fn selected(&self, len: usize) -> usize {
        self.index.min(len.saturating_sub(1))
    }

    pub(crate) fn refresh<R: Copy>(&mut self, rows: &[R], id: impl Fn(R) -> Option<Id>) {
        self.index = self
            .pinned
            .and_then(|key| rows.iter().position(|&r| id(r) == Some(key)))
            .unwrap_or_else(|| self.selected(rows.len()));
        self.pinned = rows.get(self.index).copied().and_then(id);
    }

    pub(crate) fn handle<R: Copy>(&mut self, g: Gesture, rows: &[R], id: impl Fn(R) -> Option<Id>) -> Option<R> {
        self.index = self.selected(rows.len());
        if let Gesture::Step(n) = g {
            self.index = list::step_selection(self.index, n, rows.len());
        }
        let row = rows.get(self.index).copied();
        self.pinned = row.and_then(id);
        row
    }
}

/// Draw the title, counter and scrollbar, returning the rows between them.
pub(crate) fn frame(
    cv: &mut impl Surface,
    rx: &Render,
    title: Title,
    top: i32,
    total: usize,
    selected: usize,
    height: impl Fn(usize) -> i32,
) -> core::ops::Range<usize> {
    let (w, h) = (rx.w, rx.h);
    let (first, end) = window_by_height(total, selected, h - top - 10, GAP, height);
    let counter = list::counter(selected + 1, total, end - first);
    chrome::frame(cv, w, h, title, &counter);
    list::scrollbar(cv, w - 8, top, h - top - 8, total, first, end - first);
    first..end
}

/// The room of a row's lines from `x`: to the face's right edge.
pub(crate) fn line_room(w: i32, x: i32) -> i32 {
    w - ROW_X - 1 - x
}

/// A row's name at `(x, cap)`, in Body or in Label when only that fits `room`. A longer name
/// scrolls inside `scroll`, or is cut.
pub(crate) fn row_name(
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

/// A folder, its tab included. The tab stands [`TAB_H`] above the face's top-left corner. Its
/// text starts [`TEXT_DX`] in, as a row's does.
pub(crate) const FOLDER_H: i32 = 72;
/// The narrowest tab. A longer kicker widens it.
const TAB_W: i32 = 48;
const TAB_H: i32 = 9;
/// The cap tops of a folder's lines, from the top of its tab: the kicker on the tab, the name, and
/// the line under the name.
pub(crate) const FOLDER_NAME_CAP: i32 = 26;
pub(crate) const FOLDER_LINE3_CAP: i32 = 52;
const FOLDER_KICKER_CAP: i32 = 7;

/// A row that leads with its distance tab.
pub(crate) const TAB_ROW_H: i32 = 58;
/// The cap tops of a tab row's two lines.
pub(crate) const TAB_LINE1_CAP: i32 = 8;
pub(crate) const TAB_LINE2_CAP: i32 = 35;

/// A trip folder in `area`: the raised face with a tab at its top-left, and `kicker` on the tab.
/// The caller writes the name and the line under it at [`FOLDER_NAME_CAP`] and
/// [`FOLDER_LINE3_CAP`]. Returns the ink of the text.
pub(crate) fn folder(cv: &mut impl Surface, area: Rectangle, kicker: &str, selected: bool) -> u16 {
    use palette::*;
    let (x, y, w, h) = (area.top_left.x, area.top_left.y, area.size.width as i32, area.size.height as i32);
    let (face, edge) = if selected { (AMBER, WOOD) } else { (PARCHMENT, RULE) };
    // A Caption cell ends in blank columns, so the kicker's ink stays inside the tab's edge.
    let tab_w = (TEXT_DX + text_width(kicker, Font::Caption) as i32).max(TAB_W);
    // The tab reaches deep into the face, so its lower corners hide under the face. The strip
    // under the tab then clears the face's top edge and its round corner, which joins the two.
    cv.round(rect(x, y, tab_w, 3 * TAB_H), 6, edge);
    cv.round(rect(x + 1, y + 1, tab_w - 2, 3 * TAB_H - 2), 5, face);
    let ink = raised(cv, rect(x, y + TAB_H, w, h - TAB_H), selected, Guard::Press, 0.0);
    cv.fill(rect(x + 1, y + TAB_H, tab_w - 2, 7), face);
    at_cap(cv, kicker, x + TEXT_DX, y + FOLDER_KICKER_CAP, Font::Caption, TextAlign::Left, ink);
    ink
}

/// A row in `area` that leads with a figure over its unit, in a tab `tab_w` wide that a rule
/// closes. A figure too long for the tab in Caption widens it. The caller writes from the returned
/// x, at [`TAB_LINE1_CAP`] and [`TAB_LINE2_CAP`]. Returns the ink of the text and that x.
pub(crate) fn tab_row(
    cv: &mut impl Surface,
    area: Rectangle,
    figure: &str,
    unit: &str,
    tab_w: i32,
    selected: bool,
) -> (u16, i32) {
    let ink = raised(cv, area, selected, Guard::Press, 0.0);
    let (x, y) = (area.top_left.x, area.top_left.y);
    let font = fit_font(figure, tab_w - TEXT_DX - 4, &[Font::Body, Font::Label, Font::Caption]);
    let tab_w = tab_w.max(TEXT_DX + text_width(figure, font) as i32 + 4);
    at_cap(cv, figure, x + TEXT_DX, y + TAB_LINE1_CAP, font, TextAlign::Left, ink);
    at_cap(cv, unit, x + TEXT_DX, y + TAB_LINE2_CAP, Font::Caption, TextAlign::Left, sub_ink(ink));
    let rule = if selected { palette::WOOD } else { palette::RULE };
    cv.vline(x + tab_w, y + 9, 26, 1, rule);
    (ink, x + tab_w + 7)
}

/// The folded corner of a [`folded_sheet`], and the strip along its foot.
const FOLD: i32 = 24;
const STRIP_H: i32 = 38;

/// A folded route sheet in `area`: white paper in an olive line, its top-right corner folded
/// down, and along its foot a strip that names what Select does, amber while `focused`. The
/// caller writes on the paper above the strip.
pub(crate) fn folded_sheet(cv: &mut impl Surface, area: Rectangle, action: &str, focused: bool) {
    use palette::*;
    let (x, y, w) = (area.top_left.x, area.top_left.y, area.size.width as i32);
    paper(cv, area);
    let (fx, r) = (x + w - FOLD, x + w - 1);
    cv.triangle(Point::new(fx, y), Point::new(r + 1, y), Point::new(r + 1, y + FOLD), PARCHMENT);
    cv.triangle(Point::new(fx, y), Point::new(fx, y + FOLD), Point::new(r, y + FOLD), PARCHMENT_SHADE);
    cv.vline(fx, y, FOLD, 1, SUBTEXT);
    cv.hline(fx, y + FOLD, FOLD, SUBTEXT);
    stroke2(cv, Point::new(fx, y), Point::new(r - 1, y + FOLD - 1), SUBTEXT);
    cv.vline(r, y + FOLD, 6, 1, SUBTEXT);
    sheet_strip(cv, area, action, focused);
}

/// The strip along the foot of a sheet's paper in `area`: what Select does, amber while `focused`.
fn sheet_strip(cv: &mut impl Surface, area: Rectangle, action: &str, focused: bool) {
    use palette::*;
    let (x, w) = (area.top_left.x, area.size.width as i32);
    let sy = area.top_left.y + area.size.height as i32 - 1 - STRIP_H;
    let (fill, line, ink) = if focused { (AMBER, WOOD, ON_ACCENT) } else { (PARCHMENT, RULE, INK) };
    cv.round(rect(x + 1, sy, w - 2, STRIP_H), 3, fill);
    cv.fill(rect(x + 1, sy, w - 2, 4), fill);
    cv.hline(x + 1, sy, w - 2, line);
    let font = fit_font(action, w - 16, &[Font::Body, Font::Label, Font::Caption]);
    cv.text_vcentered(action, x + w / 2, (sy, STRIP_H), font, TextAlign::Center, ink);
}

/// The climb and descent triangles' width, the size of one Label glyph's cap height.
pub(crate) const ARROW_W: i32 = 12;

/// A filled climb (`up`) or descent triangle at `x`, centred on the Label text line at `y`.
pub(crate) fn climb_arrow(cv: &mut impl Surface, x: i32, y: i32, up: bool, color: u16) {
    let (flat, tip) = if up { (y + 18, y + 6) } else { (y + 6, y + 18) };
    cv.triangle(Point::new(x, flat), Point::new(x + ARROW_W, flat), Point::new(x + ARROW_W / 2, tip), color);
}

/// The climb triangle's side in Caption, and the triangle plus its gap to the climb figure.
const CLIMB_TRI: i32 = 10;
const CLIMB_GLYPH_W: i32 = 14;

/// The climb in Caption at `x`, the text's top at `sy`: the triangle, then `climb`. The triangle is
/// drawn, because the panel font has no `↑` glyph.
pub(crate) fn climb_group(cv: &mut impl Surface, x: i32, sy: i32, climb: &str, color: u16) {
    // The base sits on the baseline, so the triangle reads as a capital.
    let base = sy + Font::Caption.cap_bottom() as i32 - 1;
    cv.triangle(
        Point::new(x, base),
        Point::new(x + CLIMB_TRI, base),
        Point::new(x + CLIMB_TRI / 2, base - CLIMB_TRI),
        color,
    );
    cv.text(climb, Point::new(x + CLIMB_GLYPH_W, sy), Font::Caption, TextAlign::Left, color);
}

/// The width of a [`climb_group`] for `climb`.
pub(crate) fn climb_group_w(climb: &str) -> i32 {
    CLIMB_GLYPH_W + text_width(climb, Font::Caption) as i32
}

/// The paper of a sheet in `area`: a 1 px olive line, and 2 px along the foot, where it rests.
fn paper(cv: &mut impl Surface, area: Rectangle) {
    let (x, y, w, h) = (area.top_left.x, area.top_left.y, area.size.width as i32, area.size.height as i32);
    cv.round(rect(x, y, w, h + 1), 4, palette::SUBTEXT);
    cv.round(rect(x + 1, y + 1, w - 2, h - 2), 3, palette::PARCHMENT);
}

/// The height and the top width of a [`folder_sheet`]'s tab, which widens by 1 px a row each side.
pub(crate) const SHEET_TAB_H: i32 = 5;
const SHEET_TAB_W: i32 = 62;

/// A trip as a sheet in `area`: the paper of a [`folded_sheet`] with its strip, and a folder's tab
/// standing [`SHEET_TAB_H`] above its top-left in place of the folded corner.
pub(crate) fn folder_sheet(cv: &mut impl Surface, area: Rectangle, action: &str, focused: bool) {
    use palette::*;
    let (x, y) = (area.top_left.x, area.top_left.y);
    for k in 0..SHEET_TAB_H {
        let (l, r) = (x + SHEET_TAB_H - 1 - k, x + SHEET_TAB_H + SHEET_TAB_W + k);
        let ty = y - SHEET_TAB_H + k;
        cv.hline(l, ty, r - l + 1, if k == 0 { SUBTEXT } else { PARCHMENT });
        cv.fill(rect(l, ty, 1, 1), SUBTEXT);
        cv.fill(rect(r, ty, 1, 1), SUBTEXT);
    }
    paper(cv, area);
    sheet_strip(cv, area, action, focused);
}
