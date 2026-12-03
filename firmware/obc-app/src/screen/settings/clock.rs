//! The Date & time page's clock: the local time large above its ISO date, the GPS status, and the
//! UTC offset row that sets the local time.

use core::fmt::Write as _;

use embedded_graphics::{prelude::Point, primitives::Rectangle};
use obc_render::{
    text::{text_width, Font, TextAlign},
    Surface,
};

use crate::screen::vocab::chrome::fit_font;
use crate::screen::vocab::rows::{raised, Guard, ROW_X};
use crate::screen::{palette, Render};
use crate::Msg;

/// The top of the rows under the clock.
pub(super) const ROWS_TOP: i32 = 226;

/// The left edge of the clock's text.
const X: i32 = ROW_X + 8;

pub(super) fn draw(cv: &mut impl Surface, rx: &Render) {
    use palette::*;
    let s = rx.settings;
    let local = s.local_clock();
    let mut buf = heapless::String::<24>::new();
    cv.text(rx.t(Msg::DatetimeLocalTime), Point::new(X, 43), Font::Label, TextAlign::Left, SUBTEXT);
    let _ = write!(buf, "{:02}:{:02}", local.hour, local.minute);
    cv.text(&buf, Point::new(X, 63), Font::Huge, TextAlign::Left, INK);
    buf.clear();
    let _ = write!(buf, "{}-{:02}-{:02}", local.year, local.month, local.day);
    cv.text(&buf, Point::new(X, 129), Font::Label, TextAlign::Left, INK);
    cv.hline(X - 4, 160, rx.w - 2 * X + 8, RULE);

    cv.text(rx.t(Msg::DatetimeGpsFix), Point::new(X, 175), Font::Caption, TextAlign::Left, SUBTEXT);
    buf.clear();
    let status = if rx.state.user_fix.is_some() {
        let _ = write!(buf, "{}{:02}:{:02}", rx.t(Msg::DatetimeUtc), s.clock.hour, s.clock.minute);
        buf.as_str()
    } else {
        rx.t(Msg::DatetimeSearching)
    };
    cv.text(status, Point::new(X, 195), Font::Label, TextAlign::Left, INK);
}

/// The UTC offset row: the offset, a divider, then the row's name. Select opens its editor.
pub(super) fn offset_row(cv: &mut impl Surface, area: Rectangle, value: &str, label: &str, selected: bool) {
    let ink = raised(cv, area, selected, Guard::Press, 0.0);
    let (x, y, w, h) = (area.top_left.x, area.top_left.y, area.size.width as i32, area.size.height as i32);
    let vx = x + 8;
    cv.text_vcentered(value, vx, (y, h), Font::Label, TextAlign::Left, ink);
    let dx = vx + text_width(value, Font::Label) as i32 + 6;
    cv.vline(dx, y + 10, h - 20, 1, if selected { palette::WOOD } else { palette::RULE });
    let room = x + w - dx - 14;
    let font = fit_font(label, room, &[Font::Label, Font::Caption]);
    cv.text_vcentered(label, dx + 10, (y, h), font, TextAlign::Left, ink);
}
