//! The paper of the route library, which the route and ride lists and the cards about a route
//! share: the trip folder with its tab, the row that leads with its distance tab, and the folded
//! route sheet.

use embedded_graphics::{prelude::Point, primitives::Rectangle};
use obc_render::{
    rect,
    text::{Font, TextAlign},
    Surface,
};

use super::chrome::{at_cap, fit_font, stroke2};
use super::rows::{raised, sub_ink, Guard};
use crate::screen::palette;

/// Where the text of a folder or a tab row starts, from the face's left edge.
pub(crate) const TEXT_DX: i32 = 10;

/// A folder, its tab included. The tab stands [`TAB_H`] above the face's top-left corner.
pub(crate) const FOLDER_H: i32 = 72;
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
    // The tab reaches deep into the face, so its lower corners hide under the face. The strip
    // under the tab then clears the face's top edge and its round corner, which joins the two.
    let tab = rect(x, y, TAB_W, 3 * TAB_H);
    cv.round(tab, 6, edge);
    cv.round(rect(x + 1, y + 1, TAB_W - 2, 3 * TAB_H - 2), 5, face);
    let ink = raised(cv, rect(x, y + TAB_H, w, h - TAB_H), selected, Guard::Press, 0.0);
    cv.fill(rect(x + 1, y + TAB_H, TAB_W - 2, 7), face);
    at_cap(cv, kicker, x + TEXT_DX, y + FOLDER_KICKER_CAP, Font::Caption, TextAlign::Left, ink);
    ink
}

/// A row in `area` that leads with a figure over its unit, in a tab `tab_w` wide that a rule
/// closes. The caller writes from [`tab_row_text_x`], at [`TAB_LINE1_CAP`] and [`TAB_LINE2_CAP`].
/// Returns the ink of the text.
pub(crate) fn tab_row(
    cv: &mut impl Surface,
    area: Rectangle,
    figure: &str,
    unit: &str,
    tab_w: i32,
    selected: bool,
) -> u16 {
    let ink = raised(cv, area, selected, Guard::Press, 0.0);
    let (x, y) = (area.top_left.x, area.top_left.y);
    let font = fit_font(figure, tab_w - TEXT_DX - 4, &[Font::Body, Font::Label, Font::Caption]);
    at_cap(cv, figure, x + TEXT_DX, y + TAB_LINE1_CAP, font, TextAlign::Left, ink);
    at_cap(cv, unit, x + TEXT_DX, y + TAB_LINE2_CAP, Font::Caption, TextAlign::Left, sub_ink(ink));
    let rule = if selected { palette::WOOD } else { palette::RULE };
    cv.vline(x + tab_w, y + 9, 26, 1, rule);
    ink
}

/// Where the text right of a [`tab_row`]'s tab starts.
pub(crate) fn tab_row_text_x(area: Rectangle, tab_w: i32) -> i32 {
    area.top_left.x + tab_w + 7
}

/// The folded corner of a [`folded_sheet`], and the strip along its foot.
const FOLD: i32 = 24;
const STRIP_H: i32 = 38;

/// A folded route sheet in `area`: white paper in an olive line, its top-right corner folded
/// down, and along its foot a strip that names what Select does, amber while `focused`. The
/// caller writes on the paper above [`sheet_strip_top`].
pub(crate) fn folded_sheet(cv: &mut impl Surface, area: Rectangle, action: &str, focused: bool) {
    use palette::*;
    let (x, y, w, h) = (area.top_left.x, area.top_left.y, area.size.width as i32, area.size.height as i32);
    // The paper's line is 1 px, and 2 px along the foot, where the sheet rests.
    cv.round(rect(x, y, w, h + 1), 4, SUBTEXT);
    cv.round(rect(x + 1, y + 1, w - 2, h - 2), 3, PARCHMENT);
    let (fx, r) = (x + w - FOLD, x + w - 1);
    cv.triangle(Point::new(fx, y), Point::new(r + 1, y), Point::new(r + 1, y + FOLD), PARCHMENT);
    cv.triangle(Point::new(fx, y), Point::new(fx, y + FOLD), Point::new(r, y + FOLD), PARCHMENT_SHADE);
    cv.vline(fx, y, FOLD, 1, SUBTEXT);
    cv.hline(fx, y + FOLD, FOLD, SUBTEXT);
    stroke2(cv, Point::new(fx, y), Point::new(r - 1, y + FOLD - 1), SUBTEXT);
    cv.vline(r, y + FOLD, 6, 1, SUBTEXT);

    let sy = sheet_strip_top(area);
    let (fill, line, ink) = if focused { (AMBER, WOOD, ON_ACCENT) } else { (PARCHMENT, RULE, INK) };
    cv.round(rect(x + 1, sy, w - 2, STRIP_H), 3, fill);
    cv.fill(rect(x + 1, sy, w - 2, 4), fill);
    cv.hline(x + 1, sy, w - 2, line);
    let font = fit_font(action, w - 16, &[Font::Body, Font::Label, Font::Caption]);
    cv.text_vcentered(action, x + w / 2, (sy, STRIP_H), font, TextAlign::Center, ink);
}

/// The top of a [`folded_sheet`]'s strip.
pub(crate) fn sheet_strip_top(area: Rectangle) -> i32 {
    area.top_left.y + area.size.height as i32 - 1 - STRIP_H
}
