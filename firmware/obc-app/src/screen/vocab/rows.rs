//! The shared row vocabulary: the settings grammar's rows (a door, a value, a switch, an action,
//! an info line), the stat-ledger row, the raised buttons with their hold dial, and the answers
//! to a prompt.
//!
//! One grammar for the settings pages and both drawers. A row is one line, or a label with a line
//! under it. Every text starts at the same x, and every chevron is one size in one column, so a
//! list of mixed rows still reads as one grid. A button acts now, so its label is centred; a row
//! opens something or holds a value, so its label starts at the left.

use embedded_graphics::{prelude::Point, primitives::Rectangle};
use obc_reader::PoiCategory;
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Surface,
};

use crate::screen::palette;

/// Left inset of every settings row (clears the framed outline).
pub(crate) const ROW_X: i32 = 14;
/// A one-line row: a door, a switch, or an action.
pub(crate) const ROW_ONE: i32 = 40;
/// A two-line row: a label with a value or a hint under it.
pub(crate) const ROW_TWO: i32 = 52;
/// The gap between rows.
pub(crate) const ROW_GAP: i32 = 4;
/// Where a row's text starts, relative to the row's left edge.
pub(crate) const TEXT_DX: i32 = 10;
/// The column a chevron takes at the right of a row.
const CHEVRON_W: i32 = 28;
/// The column a switch takes at the right of a row.
const SWITCH_W: i32 = 58;
/// The two-line block: the Body label's cell top, then the Label line's cell top, so the block
/// sits centred in a [`ROW_TWO`] row.
const LINE1_DY: i32 = 2;
const LINE2_DY: i32 = 26;

pub(crate) fn row_rect(y: i32, w: i32, h: i32) -> Rectangle {
    rect(ROW_X, y, w - 2 * ROW_X, h)
}

/// Draw a row's background and return the ink of its label. A row that can act sits on the
/// raised face. A row that cannot act now is not a control: it has no face, only the cursor.
fn row_face(cv: &mut impl Surface, area: Rectangle, selected: bool, live: bool) -> u16 {
    if live {
        raised(cv, area, selected, Guard::Press, 0.0)
    } else {
        if selected {
            cv.round(area, FACE_R, palette::AMBER);
        }
        palette::CONTOUR
    }
}

/// A glyph a row's second line can carry before its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowIcon {
    Poi(PoiCategory),
}

/// A row's second line: a value or a hint, in the muted colour, with an optional glyph.
#[derive(Clone, Copy)]
pub(crate) struct Line2<'a> {
    pub icon: Option<RowIcon>,
    pub text: &'a str,
}

impl<'a> Line2<'a> {
    pub(crate) fn text(text: &'a str) -> Self {
        Line2 { icon: None, text }
    }
}

/// The row height a body needs.
pub(crate) fn row_height(two_lines: bool) -> i32 {
    if two_lines {
        ROW_TWO
    } else {
        ROW_ONE
    }
}

/// The right-hand chevron: the mark of a row that opens something, a page or an editor.
pub(crate) fn chevron(cv: &mut impl Surface, area: Rectangle, color: u16) {
    let cx0 = area.top_left.x + area.size.width as i32 - 18;
    let cy = area.top_left.y + area.size.height as i32 / 2;
    cv.triangle(Point::new(cx0, cy - 8), Point::new(cx0, cy + 8), Point::new(cx0 + 9, cy), color);
}

/// The font a label fits in: Body, or the Label cut when Body would run into the right-hand
/// column. The drawers' rule, so a long translation shrinks rather than collides.
pub(crate) fn label_font(label: &str, room: i32) -> Font {
    if text_width(label, Font::Body) as i32 > room {
        Font::Label
    } else {
        Font::Body
    }
}

/// How a label fits one row in `room` pixels: whole in the largest of Body, Label and Caption, else
/// over two Caption lines, broken at the last space that fits.
pub(crate) fn label_lines(label: &str, room: i32) -> (Font, &str, Option<&str>) {
    let fits = |text: &str, font| text_width(text, font) as i32 <= room;
    let font = [Font::Body, Font::Label, Font::Caption].into_iter().find(|&font| fits(label, font));
    let split = || label.rmatch_indices(' ').find(|(at, _)| fits(&label[..*at], Font::Caption));
    match font.map_or_else(split, |_| None) {
        Some((at, _)) => (Font::Caption, &label[..at], Some(&label[at + 1..])),
        None => (font.unwrap_or(Font::Caption), label, None),
    }
}

/// Draw the lines of [`label_lines`] centred in the row `(top, height)`.
pub(crate) fn row_label(cv: &mut impl Surface, label: &str, x: i32, (top, h): (i32, i32), room: i32, ink: u16) {
    let (font, first, second) = label_lines(label, room);
    let Some(second) = second else {
        cv.text_vcentered(first, x, (top, h), font, TextAlign::Left, ink);
        return;
    };
    for (line, at) in [(first, top + 1), (second, top + h / 2 - 1)] {
        cv.text_vcentered(line, x, (at, h / 2), font, TextAlign::Left, ink);
    }
}

/// The muted ink of a second line under a label lettered in `ink`.
pub(crate) fn sub_ink(ink: u16) -> u16 {
    match ink {
        palette::CONTOUR => palette::CONTOUR,
        palette::ON_ACCENT => palette::SUBTEXT_ON_ACCENT,
        palette::ON_GUARD => palette::SUBTEXT_ON_GUARD,
        _ => palette::SUBTEXT,
    }
}

/// The label and the optional second line of a row. `right_w` is the column the label must clear.
fn row_text(cv: &mut impl Surface, area: Rectangle, label: &str, line2: Option<Line2>, right_w: i32, ink: u16) {
    let x = area.top_left.x + TEXT_DX;
    let room = area.size.width as i32 - TEXT_DX - right_w;
    // A label the catalog breaks over two lines takes both lines of a two-line row, in the Label
    // cut, and states nothing under itself.
    if let Some((first, second)) = label.split_once('\n') {
        let y = area.top_left.y;
        cv.text(first, Point::new(x, y + LINE1_DY), Font::Label, TextAlign::Left, ink);
        cv.text(second, Point::new(x, y + LINE2_DY), Font::Label, TextAlign::Left, ink);
        return;
    }
    let font = label_font(label, room);
    match line2 {
        Some(line) => {
            let y = area.top_left.y;
            cv.text(label, Point::new(x, y + LINE1_DY), font, TextAlign::Left, ink);
            let sub_ink = sub_ink(ink);
            let mut tx = x;
            if let Some(icon) = line.icon {
                let cy = y + LINE2_DY + Font::Label.cap_mid() as i32;
                match icon {
                    RowIcon::Poi(cat) => crate::screen::poi_menu::draw_category_icon(
                        cv,
                        cat,
                        Point::new(tx + 9, cy),
                        ink,
                        palette::PARCHMENT,
                    ),
                }
                tx += 28;
            }
            // The line is cut to the column, so a long status never runs under the chevron.
            let budget = area.top_left.x + area.size.width as i32 - right_w - tx;
            let text = super::marquee::fit(line.text, budget, Font::Label);
            cv.text(&text, Point::new(tx, y + LINE2_DY), Font::Label, TextAlign::Left, sub_ink);
        }
        None => {
            let (top, h) = (area.top_left.y, area.size.height as i32);
            row_label(cv, label, x, (top, h), room, ink);
        }
    }
}

/// Where the label of a row with an icon starts, and the room it leaves the label: up to the
/// chevron, which thirteen Label cells fill.
const ICON_TEXT_DX: i32 = 36;
pub(crate) const ICON_LABEL_ROOM: i32 = 13 * 12;

/// A live [`nav_row`] with an icon before its label, in the smaller Label and Caption cuts, so
/// that a list of six fits the panel. The icon is olive at rest and takes the label's ink under
/// the cursor.
pub(crate) fn icon_nav_row(
    cv: &mut impl Surface,
    area: Rectangle,
    icon: super::art::Icon,
    label: &str,
    line2: Option<&str>,
    selected: bool,
) {
    let ink = row_face(cv, area, selected, true);
    let (icon_ink, bg) = if selected { (ink, palette::AMBER) } else { (palette::SUBTEXT, palette::PARCHMENT) };
    let (x, y, w, h) = (area.top_left.x, area.top_left.y, area.size.width as i32, area.size.height as i32);
    super::art::icon(cv, icon, Point::new(x + 17, area.center().y), icon_ink, bg);
    let (tx, room) = (x + ICON_TEXT_DX, ICON_LABEL_ROOM.min(w - ICON_TEXT_DX - 20));
    let label = super::marquee::fit(label, room, Font::Label);
    match line2 {
        Some(line) => {
            // The Label cell and the Caption cell, 44 px together, centred in the row.
            let top = y + (h - 44) / 2;
            cv.text(&label, Point::new(tx, top), Font::Label, TextAlign::Left, ink);
            let line = super::marquee::fit(line, room, Font::Caption);
            cv.text(&line, Point::new(tx, top + 21), Font::Caption, TextAlign::Left, sub_ink(ink));
        }
        None => {
            cv.text_vcentered(&label, tx, (y, h), Font::Label, TextAlign::Left, ink);
        }
    }
    chevron(cv, area, ink);
}

/// A row that opens something: a page (a door) or an editor (a value). `line2` is the value or
/// the hint under the label; `chevron` is drawn on a live row. An inert row is recessed.
pub(crate) fn nav_row(
    cv: &mut impl Surface,
    area: Rectangle,
    label: &str,
    line2: Option<Line2>,
    selected: bool,
    live: bool,
    with_chevron: bool,
) {
    let ink = row_face(cv, area, selected, live);
    row_text(cv, area, label, line2, if with_chevron { CHEVRON_W } else { 0 }, ink);
    if with_chevron && live {
        chevron(cv, area, ink);
    }
}

/// One choice of a pick list: a glyph in the flag slot, then the name. `glyph` draws at the
/// slot's top-left. The tick marks the committed choice, which the cursor does not move.
pub(crate) fn choice_row<S: Surface>(
    cv: &mut S,
    area: Rectangle,
    name: &str,
    selected: bool,
    committed: bool,
    glyph: impl FnOnce(&mut S, i32, i32),
) {
    let ink = row_face(cv, area, selected, true);
    let (x, y, h) = (area.top_left.x + TEXT_DX, area.top_left.y, area.size.height as i32);
    glyph(cv, x + 1, y + (h - super::flags::FLAG_H) / 2);
    choice_name(cv, area, 30, name, selected, committed, ink);
}

/// A [`choice_row`] with no glyph: the name alone, and the tick on the committed choice.
pub(crate) fn pick_row(cv: &mut impl Surface, area: Rectangle, name: &str, selected: bool, committed: bool) {
    let ink = row_face(cv, area, selected, true);
    choice_name(cv, area, 0, name, selected, committed, ink);
}

fn choice_name(cv: &mut impl Surface, area: Rectangle, dx: i32, name: &str, selected: bool, committed: bool, ink: u16) {
    let (y, h) = (area.top_left.y, area.size.height as i32);
    cv.text_vcentered(name, area.top_left.x + TEXT_DX + dx, (y, h), Font::Body, TextAlign::Left, ink);
    if committed {
        row_tick(cv, area, selected);
    }
}

/// The tick of the saved choice, at row scale, at the right of a raised row, in its label's ink.
pub(crate) fn row_tick(cv: &mut impl Surface, area: Rectangle, selected: bool) {
    let ink = if selected { palette::ON_ACCENT } else { palette::INK };
    let tx = area.top_left.x + area.size.width as i32 - 22;
    let cy = area.top_left.y + area.size.height as i32 / 2;
    for k in 0..3 {
        super::sheet::committed_tick(cv, tx + k, cy, ink);
    }
}

/// A row that flips a bool in place: the label, `state` under it when the row states it, and the
/// slider.
pub(crate) fn switch_row(
    cv: &mut impl Surface,
    area: Rectangle,
    label: &str,
    state: Option<&str>,
    on: bool,
    selected: bool,
) {
    let ink = row_face(cv, area, selected, true);
    row_text(cv, area, label, state.map(Line2::text), SWITCH_W, ink);
    toggle_slider(cv, area, on);
}

/// A row that does something: a [`button`]. One that loses data is lettered in warning red until
/// the cursor lands on it. A row that cannot act right now has no face, only the cursor, and `hint`
/// under its label says why.
#[allow(clippy::too_many_arguments)] // the row's whole state, spelled out
pub(crate) fn action_row(
    cv: &mut impl Surface,
    area: Rectangle,
    label: &str,
    hint: Option<&str>,
    selected: bool,
    live: bool,
    guard: Guard,
    hold: f32,
) {
    if !live {
        let ink = row_face(cv, area, selected, false);
        row_text(cv, area, label, hint.map(Line2::text), 0, ink);
        return;
    }
    let rest_ink = if guard == Guard::HoldLoses { palette::WARNING } else { palette::INK };
    button(cv, area, label, selected, guard, hold, rest_ink);
}

/// A read-only row: a label with its value under it. The cursor never lands on it.
pub(crate) fn info_row(cv: &mut impl Surface, area: Rectangle, label: &str, line2: Line2) {
    row_text(cv, area, label, Some(line2), 0, palette::INK);
}

/// Fit as many rows above the cursor as possible, then fill the space below it.
/// Only the visible rows and their immediate neighbours need measuring.
pub(crate) fn window_by_height(
    len: usize,
    selected: usize,
    mut avail: i32,
    gap: i32,
    height: impl Fn(usize) -> i32,
) -> (usize, usize) {
    if selected >= len {
        return (len, len);
    }
    avail -= height(selected);
    if avail < 0 {
        return (selected, selected);
    }
    let mut fits = |i| {
        let pitch = height(i) + gap;
        if pitch > avail {
            return false;
        }
        avail -= pitch;
        true
    };
    let mut first = selected;
    while first > 0 && fits(first - 1) {
        first -= 1;
    }
    let mut end = selected + 1;
    while end < len && fits(end) {
        end += 1;
    }
    (first, end)
}

/// Draw a slider toggle at the right of `area`: a white knob sliding left (off) or right (on), on
/// a track that is dark for off and green for on.
fn toggle_slider(cv: &mut impl Surface, area: Rectangle, on: bool) {
    let (tw, th) = (50, 28);
    let tx = area.top_left.x + area.size.width as i32 - tw - 4;
    let ty = area.top_left.y + (area.size.height as i32 - th) / 2;
    cv.round(rect(tx, ty, tw, th), 6, if on { palette::ON } else { palette::INK });
    let m = 4;
    let k = th - 2 * m;
    let kx = if on { tx + tw - m - k } else { tx + m };
    cv.round(rect(kx, ty + m, k, k), 4, palette::PARCHMENT);
}

/// One stat-ledger row: caption on the left, the value right-aligned with a small unit suffix, and
/// an optional climb/descent triangle left of the value (`Some(true)` = up). The text sits on the
/// parchment with no pane, because that look is reserved for the riding grid's live tiles.
pub(crate) fn ledger_row(
    cv: &mut impl Surface,
    w: i32,
    y: i32,
    caption: &str,
    value: &str,
    unit: &str,
    arrow: Option<bool>,
) {
    use palette::*;
    // The Display and Label caps both bottom out at `y + 32`, so the baselines agree.
    cv.text(caption, Point::new(16, y + 14), Font::Label, TextAlign::Left, SUBTEXT);
    cv.text(unit, Point::new(w - 16, y + 14), Font::Label, TextAlign::Right, SUBTEXT);
    cv.text(value, Point::new(value_right(w, unit), y + 6), Font::Display, TextAlign::Right, INK);
    if let Some(up) = arrow {
        let ax = value_right(w, unit) - value.chars().count() as i32 * Font::Display.char_width() as i32 - 18;
        let (flat, tip) = if up { (y + 30, y + 12) } else { (y + 12, y + 30) };
        cv.triangle(Point::new(ax, flat), Point::new(ax + 13, flat), Point::new(ax + 6, tip), INK);
    }
}

fn value_right(w: i32, unit: &str) -> i32 {
    w - 16 - unit.chars().count() as i32 * Font::Label.char_width() as i32 - 6
}

/// What Select does on a control. A hold acts only when it completes. The screen says whether the
/// action loses data, and the kit picks the hold's colour from that, so no screen picks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Guard {
    /// A press acts.
    Press,
    /// A hold acts, and nothing is lost: the hold fills amber.
    Hold,
    /// A hold acts, and data is lost: the hold fills warning red.
    HoldLoses,
}

impl Guard {
    pub(crate) const fn needs_hold(self) -> bool {
        !matches!(self, Guard::Press)
    }

    const fn fill(self) -> u16 {
        match self {
            Guard::HoldLoses => palette::WARNING,
            _ => palette::AMBER,
        }
    }
}

/// The corner radius of every raised control.
const FACE_R: u32 = 6;
/// The column the hold dial takes at the right of a control, and its centre's inset from the
/// right edge.
pub(crate) const DIAL_W: i32 = 30;
pub(crate) const DIAL_DX: i32 = 20;

/// Draw one raised control and return the ink of its label. Plain is white with a tan edge,
/// focused is amber with a wood edge, and focused with a hold is tan with a dark edge, filling
/// from the left as the rider holds. Each sits on a 1 px olive lip.
pub(crate) fn raised(cv: &mut impl Surface, area: Rectangle, selected: bool, guard: Guard, hold: f32) -> u16 {
    use palette::*;
    let (face, edge, ink) = match (selected, guard.needs_hold()) {
        (false, _) => (PARCHMENT, RULE, INK),
        (true, false) => (AMBER, WOOD, ON_ACCENT),
        (true, true) => (GUARD_BASE, ON_GUARD, ON_GUARD),
    };
    let (x, y, w, h) = (area.top_left.x, area.top_left.y, area.size.width as i32, area.size.height as i32);
    // The face covers all of the lip's outline but its bottom edge and lower corners.
    cv.round_outline(rect(x, y + 1, w, h), FACE_R, SUBTEXT);
    cv.round(area, FACE_R, face);
    if selected && guard.needs_hold() {
        hold_fill(cv, area, hold, guard);
    }
    cv.round_outline(area, FACE_R, edge);
    ink
}

/// The wood edge of a focused control, for a screen that draws a hold fill over the face itself.
pub(crate) fn focus_edge(cv: &mut impl Surface, area: Rectangle) {
    cv.round_outline(area, FACE_R, palette::WOOD);
}

/// The hold's fill over a focused control: from the left edge to `hold` of the width, rounded at
/// the left and cut straight at the right.
pub(crate) fn hold_fill(cv: &mut impl Surface, area: Rectangle, hold: f32, guard: Guard) {
    let (x, y, full, h) = (area.top_left.x, area.top_left.y, area.size.width as i32, area.size.height as i32);
    let r = FACE_R as i32;
    let w = (full as f32 * hold.clamp(0.0, 1.0)) as i32;
    if w <= 0 {
        return;
    }
    if w >= full - r {
        cv.round(area, FACE_R, guard.fill());
        return;
    }
    cv.round(rect(x, y, w.min(2 * r), h), (w / 2).min(r) as u32, guard.fill());
    if w > r {
        cv.fill(rect(x + r, y, w - r, h), guard.fill());
    }
}

/// The hold dial centred at `c`: a ring, and in it a wedge that shows the hold. At rest the wedge
/// is a quarter, so the dial reads as a dial before the rider holds.
pub(crate) fn hold_dial(cv: &mut impl Surface, c: Point, hold: f32, ink: u16) {
    use core::f32::consts::TAU;
    cv.round_outline(rect(c.x - 7, c.y - 7, 15, 15), 7, ink);
    cv.round_outline(rect(c.x - 6, c.y - 6, 13, 13), 6, ink);
    let turn = hold.clamp(0.25, 1.0) * TAU;
    let at = |a: f32| {
        Point::new(c.x + libm::roundf(5.5 * libm::sinf(a)) as i32, c.y - libm::roundf(5.5 * libm::cosf(a)) as i32)
    };
    // A fan of triangles from the centre, one per twelfth of a turn.
    let (mut a, mut from) = (0.0, at(0.0));
    while a < turn {
        a = (a + TAU / 12.0).min(turn);
        let to = at(a);
        cv.triangle(c, from, to, ink);
        from = to;
    }
}

/// A button's label, centred. It takes the largest font that fits, and moves into the room left
/// of the dial when a label centred on the button would run into it.
fn button_label(cv: &mut impl Surface, area: Rectangle, label: &str, dial: bool, ink: u16) {
    let (x, w) = (area.top_left.x, area.size.width as i32);
    let span = (area.top_left.y, area.size.height as i32);
    let side = if dial { DIAL_W } else { 0 };
    let room_cx = x + 5 + (w - 10 - side) / 2;
    for font in [Font::Body, Font::Label, Font::Caption] {
        let tw = text_width(label, font) as i32;
        if tw <= w - 16 - 2 * side {
            cv.text_vcentered(label, x + w / 2, span, font, TextAlign::Center, ink);
            return;
        }
        if tw <= w - 10 - side {
            cv.text_vcentered(label, room_cx, span, font, TextAlign::Center, ink);
            return;
        }
    }
    let label = super::marquee::fit(label, w - 10 - side, Font::Caption);
    cv.text_vcentered(&label, room_cx, span, Font::Caption, TextAlign::Center, ink);
}

/// One button: the raised face, the centred label, and the hold dial when it is guarded.
/// `rest_ink` letters the label while the cursor is elsewhere.
fn button(cv: &mut impl Surface, area: Rectangle, label: &str, selected: bool, guard: Guard, hold: f32, rest_ink: u16) {
    let ink = raised(cv, area, selected, guard, hold);
    let ink = if selected { ink } else { rest_ink };
    button_label(cv, area, label, guard.needs_hold(), ink);
    if guard.needs_hold() {
        let c = Point::new(area.top_left.x + area.size.width as i32 - DIAL_DX, area.center().y);
        hold_dial(cv, c, if selected { hold } else { 0.0 }, ink);
    }
}

/// One option in a guarded-action menu.
pub(crate) struct MenuItem {
    pub label: &'static str,
    pub guard: Guard,
}

/// The per-screen geometry [`draw_guarded_rows`] lays [`MenuItem`]s out with. Every button keeps
/// the shared 14 px inset.
pub(crate) struct GuardedRowsGeometry {
    pub w: i32,
    /// Top of the first row.
    pub top: i32,
    pub row_h: i32,
    pub gap: i32,
}

impl GuardedRowsGeometry {
    /// The rows of a full-bleed confirm card. Only `top` differs between the cards.
    pub(crate) fn card(w: i32, top: i32) -> Self {
        GuardedRowsGeometry { w, top, row_h: 46, gap: 8 }
    }

    /// The action rows inside a framed panel. The row height and the gap stay the caller's,
    /// because each panel sizes its block to the space it has.
    pub(crate) fn panel(w: i32, top: i32, row_h: i32, gap: i32) -> Self {
        GuardedRowsGeometry { w, top, row_h, gap }
    }

    /// Row `i`'s rectangle.
    pub(crate) fn row(&self, i: usize) -> Rectangle {
        rect(ROW_X, self.top + i as i32 * (self.row_h + self.gap), self.w - 2 * ROW_X, self.row_h)
    }
}

/// Draw a guarded-action menu's buttons, the cursor on `selected`. The caller draws the chrome
/// around them.
pub(crate) fn draw_guarded_rows(
    cv: &mut impl Surface,
    items: &[MenuItem],
    selected: usize,
    hold_progress: f32,
    geo: GuardedRowsGeometry,
) {
    for (i, item) in items.iter().enumerate() {
        button(cv, geo.row(i), item.label, i == selected, item.guard, hold_progress, palette::INK);
    }
}

/// The two lines of a [`option_row`]: the hint's cap top under the label's, and the block they
/// take with the hint's descenders.
const OPTION_HINT_DY: i32 = 27;
const OPTION_BLOCK: i32 = 44;

/// One font for the labels of a prompt's answers: the largest in which each `(label, dx)` fits a
/// [`option_row`] `w` wide.
pub(crate) fn option_font(w: i32, labels: &[(&str, i32)]) -> Font {
    let fonts = [Font::Body, Font::Label, Font::Caption];
    let fit = |&(label, dx): &(&str, i32)| super::chrome::fit_font(label, option_room(w, dx), &fonts);
    labels.iter().map(fit).min_by_key(|f| f.char_width()).unwrap_or(Font::Body)
}

fn option_room(w: i32, dx: i32) -> i32 {
    w - 6 - dx
}

/// One answer to a prompt: a raised row with the label in `font` and, under it, the hint that says
/// what the answer does. Answers are rows, so their labels start at the left, `dx` in from the
/// row's edge, clear of a glyph the caller draws. A guarded answer has its dial beside the hint.
/// Returns the ink of the label.
#[allow(clippy::too_many_arguments)] // the row's whole state, spelled out
pub(crate) fn option_row(
    cv: &mut impl Surface,
    area: Rectangle,
    (label, font): (&str, Font),
    hint: Option<&str>,
    dx: i32,
    selected: bool,
    guard: Guard,
    hold: f32,
) -> u16 {
    let ink = raised(cv, area, selected, guard, hold);
    let (x, top, w, h) = (area.top_left.x, area.top_left.y, area.size.width as i32, area.size.height as i32);
    let tx = x + dx;
    let room = option_room(w, dx);
    let label = super::marquee::fit(label, room, font);
    let Some(hint) = hint else {
        cv.text_vcentered(&label, tx, (top, h), font, TextAlign::Left, ink);
        return ink;
    };
    let cap = top + (h - OPTION_BLOCK) / 2;
    super::chrome::at_cap(cv, &label, tx, cap, font, TextAlign::Left, ink);
    let dial = if guard.needs_hold() { DIAL_W } else { 0 };
    let hint = super::marquee::fit(hint, room - dial, Font::Caption);
    let hint_cap = cap + OPTION_HINT_DY;
    super::chrome::at_cap(cv, &hint, tx, hint_cap, Font::Caption, TextAlign::Left, sub_ink(ink));
    if guard.needs_hold() {
        let c = Point::new(x + w - DIAL_DX, hint_cap + Font::Caption.cap_height() as i32 / 2);
        hold_dial(cv, c, if selected { hold } else { 0.0 }, ink);
    }
    ink
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_keeps_the_earliest_start_and_fills_the_remaining_space() {
        let heights = [52, 40, 40, 40];
        let window = |selected, avail| window_by_height(heights.len(), selected, avail, ROW_GAP, |i| heights[i]);
        assert_eq!(window(1, 96), (0, 2));
        assert_eq!(window(1, 95), (1, 3));
        assert_eq!(window(3, 128), (1, 4));
    }
}
