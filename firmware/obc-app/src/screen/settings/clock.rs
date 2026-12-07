//! The Date & time page's clock: the local time large above its ISO date, and the GPS status.

use core::fmt::Write as _;

use embedded_graphics::prelude::Point;
use obc_render::{
    text::{Font, TextAlign},
    Surface,
};

use crate::screen::vocab::rows::ROW_X;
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
