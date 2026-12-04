//! The drawings that only first-use setup shows: the device of the button lesson and the paired
//! phone. Each is plotted from primitives, so a drawing costs code and no bitmap.

use embedded_graphics::prelude::Point;
use obc_render::{
    rect,
    text::{Font, TextAlign},
    Surface,
};

use crate::screen::palette;
use crate::screen::vocab::art::bike_computer;
use crate::screen::vocab::chrome::card_check;

use super::cap_at;

/// The bike computer of the button lesson, its body's top-left at `(x, y)`: the four buttons on
/// its flanks, each named beside it and filled amber once pressed, and on its screen `count` over
/// `tried`. `names` and `pressed` go down the left flank, then down the right.
pub(super) fn lesson_device(
    cv: &mut impl Surface,
    (x, y): (i32, i32),
    names: [&str; 4],
    pressed: [bool; 4],
    count: &str,
    tried: &str,
) {
    use palette::*;
    // The body is olive round a tan face, its lower edge thick, as if the device stood on a ledge.
    cv.round(rect(x, y, 76, 131), 9, SUBTEXT);
    cv.round(rect(x + 2, y + 1, 72, 126), 8, PARCHMENT_SHADE);
    cv.round(rect(x + 6, y + 9, 64, 105), 6, SUBTEXT);
    cv.round(rect(x + 7, y + 10, 62, 103), 5, PARCHMENT);
    for (i, (name, on)) in names.into_iter().zip(pressed).enumerate() {
        let right = i >= 2;
        let by = y + if i % 2 == 0 { 24 } else { 88 };
        let bx = if right { x + 73 } else { x - 7 };
        cv.round(rect(bx, by, 10, 21), 3, SUBTEXT);
        cv.round(rect(bx + 1, by + 1, 8, 19), 2, if on { AMBER } else { PARCHMENT });
        let (tx, align) = if right { (x + 85, TextAlign::Left) } else { (x - 13, TextAlign::Right) };
        cv.text(name, cap_at(tx, by + 1, Font::Caption), Font::Caption, align, INK);
    }
    let cx = x + 38;
    cv.text(count, cap_at(cx, y + 41, Font::Display), Font::Display, TextAlign::Center, INK);
    cv.text(tried, cap_at(cx, y + 72, Font::Caption), Font::Caption, TextAlign::Center, SUBTEXT);
}

/// A phone with the check of a done step on its screen, its top-left at `(x, y)`, and this bike
/// computer at its lower left: the two are paired.
pub(super) fn paired_phone(cv: &mut impl Surface, x: i32, y: i32) {
    use palette::*;
    cv.round(rect(x, y, 75, 102), 8, ON_ACCENT);
    cv.round(rect(x + 1, y + 1, 73, 100), 7, WOOD);
    cv.round(rect(x + 4, y + 10, 67, 78), 4, ON_ACCENT);
    cv.round(rect(x + 5, y + 11, 65, 76), 3, ART_WHITE);
    cv.fill(rect(x + 31, y + 5, 13, 1), ART_WHITE);
    cv.fill(rect(x + 31, y + 94, 11, 1), ART_WHITE);
    card_check(cv, Point::new(x + 37, y + 46), 25);
    bike_computer(cv, x - 21, y + 69);
}
