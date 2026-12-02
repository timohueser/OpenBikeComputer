//! The drawings of first-use setup: the device of the button lesson, the bike computer, the phone,
//! the three sensors and the parked bike. Each is plotted from primitives, so a drawing costs code
//! and no bitmap. A sensor drawing takes a scale, so one drawing serves a row and the scan page.

use embedded_graphics::prelude::Point;
use obc_render::{
    rect,
    text::{Font, TextAlign},
    Surface,
};

use crate::screen::palette::{self, rgb565};
use crate::screen::settings::bike_icons;
use crate::screen::vocab::chrome::{card_check, stroke2};
use crate::settings::BikeType;

/// The light metal of the sensors. It is the grey that the theme mapping swaps with
/// [`palette::CONTOUR`], so the two greys stay apart in Dark.
const STEEL: u16 = rgb565(170, 170, 170);

/// The top-left of `text` in `font` whose capitals start at `y`.
fn cap_at(font: Font, y: i32) -> i32 {
    y - font.cap_top() as i32
}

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
        cv.text(name, Point::new(tx, cap_at(Font::Caption, by + 1)), Font::Caption, align, INK);
    }
    let cx = x + 38;
    cv.text(count, Point::new(cx, cap_at(Font::Display, y + 41)), Font::Display, TextAlign::Center, INK);
    cv.text(tried, Point::new(cx, cap_at(Font::Caption, y + 72)), Font::Caption, TextAlign::Center, SUBTEXT);
}

/// The width and the height of [`bike_computer`].
pub(super) const OBC_ICON: (i32, i32) = (26, 38);

/// This bike computer, its body's top-left at `(x, y)`: a wood case with two buttons a flank, and
/// a route with the rider's arrow on its screen. Its colours are ones no theme changes.
pub(super) fn bike_computer(cv: &mut impl Surface, x: i32, y: i32) {
    use palette::*;
    let (w, h) = OBC_ICON;
    cv.round(rect(x, y, w, h), 5, ON_ACCENT);
    cv.round(rect(x + 1, y + 1, w - 2, h - 2), 4, WOOD);
    for dy in [9, 17] {
        cv.fill(rect(x - 2, y + dy, 3, 4), CONTOUR);
        cv.fill(rect(x + w - 1, y + dy, 3, 4), CONTOUR);
    }
    cv.round(rect(x + 3, y + 4, 20, 28), 3, ON_ACCENT);
    cv.round(rect(x + 4, y + 5, 18, 26), 2, ART_WHITE);
    cv.fill(rect(x + 9, y + 34, 8, 1), ON_ACCENT);
    let p = |u: i32, v: i32| Point::new(x + u, y + v);
    stroke2(cv, p(6, 26), p(10, 22), SUBTEXT);
    stroke2(cv, p(12, 15), p(15, 13), SUBTEXT);
    stroke2(cv, p(15, 13), p(19, 13), SUBTEXT);
    cv.triangle(p(10, 15), p(7, 21), p(13, 20), ON_ACCENT);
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

/// The rider's bike parked by a flag on a patch of grass, the patch's top-left at `(x, y)`: the
/// end of setup. The bike is the rider's own sprite from the ride-start card.
pub(super) fn parked_bike(cv: &mut impl Surface, x: i32, y: i32, bike: BikeType) {
    use palette::*;
    cv.round(rect(x, y, 77, 7), 3, PARCHMENT_SHADE);
    bike_icons::draw(cv, bike_icons::sprite(bike), x + 28, y - 25, 1, bike_icons::color(bike));
    for tx in [x - 1, x + 66] {
        for (a, b) in [((0, 6), (-2, 1)), ((1, 6), (1, 0)), ((2, 6), (4, 2))] {
            cv.line(Point::new(tx + a.0, y + a.1 - 5), Point::new(tx + b.0, y + b.1 - 5), SUBTEXT);
        }
    }
    let (px, py) = (x + 53, y - 40);
    cv.fill(rect(px, py, 4, 43), WOOD);
    cv.fill(rect(px, py, 3, 2), SUBTEXT);
    let p = |u: i32, v: i32| Point::new(px + 4 + u, py + v);
    cv.fill(rect(px + 4, py + 2, 11, 6), AMBER);
    cv.triangle(p(10, 2), p(20, 4), p(10, 8), AMBER);
    stroke2(cv, p(0, 1), p(10, 1), WOOD);
}

/// A sensor drawing's box in units: [`sensor`] scales it by `k`.
pub(super) const SENSOR_UNITS: (f32, f32) = (45.0, 22.0);

/// The drawing of the sensor of `slot`: a chest strap, a power pedal or a crank with its cadence
/// pod. It fills [`SENSOR_UNITS`] scaled by `k`, from `(x, y)`. `bg` is the colour behind it, which
/// shows through its gaps. The drawings are data for one small plotter, which costs far less flash
/// than code that calls the primitives one by one.
pub(super) fn sensor(cv: &mut impl Surface, slot: usize, x: i32, y: i32, k: f32, bg: u16) {
    let pen = Pen { x, y, k };
    let drawing = [STRAP, PEDAL, CRANK][slot.min(2)];
    for &(shape, paint) in drawing {
        let color = match paint {
            Paint::Steel => STEEL,
            Paint::Contour => palette::CONTOUR,
            Paint::Bg => bg,
            Paint::White => palette::ART_WHITE,
            Paint::Wood => palette::WOOD,
            Paint::Subtext => palette::SUBTEXT,
        };
        pen.shape(cv, shape, color);
    }
}

/// A part of a sensor drawing, in tenths of a unit. Parts with an edge get a 1 px dark rim.
#[derive(Clone, Copy)]
enum Shape {
    /// A rounded box with its edge: x, y, width, height, then the radius.
    Boxed([i16; 4], i16),
    /// A disc with its edge: the centre, then the radius.
    Ring([i16; 2], i16),
    /// A disc without an edge.
    Dot([i16; 2], i16),
    /// A bar with round ends and its edge: from, to, then the half-width.
    Bar([i16; 4], i16),
    Line([i16; 4]),
    /// A line drawn only at 2x or more, where the detail has room.
    Fine([i16; 4]),
    Triangle([i16; 6]),
    Fill([i16; 4]),
    /// A rounded 1 px outline.
    Outline([i16; 4]),
}

#[derive(Clone, Copy)]
enum Paint {
    Steel,
    Contour,
    /// The colour behind the drawing.
    Bg,
    White,
    Wood,
    Subtext,
}

use Paint::*;
use Shape::*;

/// A chest strap, seen from the front: the band round the chest and the pod with its heart.
const STRAP: &[(Shape, Paint)] = &[
    (Boxed([0, 30, 450, 150], 75), Contour),
    (Boxed([30, 60, 390, 80], 40), Bg),
    (Outline([50, 110, 30, 40]), Subtext),
    (Boxed([140, 100, 180, 90], 40), Contour),
    (Dot([220, 140], 10), White),
    (Dot([240, 140], 10), White),
    (Triangle([208, 143, 252, 143, 230, 170]), White),
];

/// A flat pedal with the power meter in its spindle: the threaded spindle, the cage with its two
/// slots, and the meter's strip on the cage's lower edge.
const PEDAL: &[(Shape, Paint)] = &[
    (Boxed([0, 85, 130, 40], 10), Steel),
    (Fine([20, 91, 30, 119]), Contour),
    (Fine([45, 91, 55, 119]), Contour),
    (Fine([70, 91, 80, 119]), Contour),
    (Fine([95, 91, 105, 119]), Contour),
    (Boxed([130, 45, 320, 160], 30), Contour),
    (Boxed([120, 15, 320, 160], 30), Steel),
    (Boxed([160, 40, 240, 40], 17), Bg),
    (Boxed([160, 115, 240, 40], 17), Bg),
    (Bar([90, 100, 410, 100], 13), Contour),
    (Fill([180, 188, 220, 6]), Wood),
];

/// A crank on its chainring, with the cadence pod on the crank arm. The teeth sit every 30°, 9.6
/// units out; the five spokes start at 0.3 rad, 7 units long.
const CRANK: &[(Shape, Paint)] = &[
    (Ring([196, 100], 13), Steel),
    (Ring([183, 148], 13), Steel),
    (Ring([148, 183], 13), Steel),
    (Ring([100, 196], 13), Steel),
    (Ring([52, 183], 13), Steel),
    (Ring([17, 148], 13), Steel),
    (Ring([4, 100], 13), Steel),
    (Ring([17, 52], 13), Steel),
    (Ring([52, 17], 13), Steel),
    (Ring([100, 4], 13), Steel),
    (Ring([148, 17], 13), Steel),
    (Ring([183, 52], 13), Steel),
    (Ring([100, 100], 90), Steel),
    (Dot([196, 100], 13), Steel),
    (Dot([183, 148], 13), Steel),
    (Dot([148, 183], 13), Steel),
    (Dot([100, 196], 13), Steel),
    (Dot([52, 183], 13), Steel),
    (Dot([17, 148], 13), Steel),
    (Dot([4, 100], 13), Steel),
    (Dot([17, 52], 13), Steel),
    (Dot([52, 17], 13), Steel),
    (Dot([100, 4], 13), Steel),
    (Dot([148, 17], 13), Steel),
    (Dot([183, 52], 13), Steel),
    (Dot([100, 100], 65), Bg),
    (Line([100, 100, 167, 121]), Contour),
    (Line([100, 100, 101, 170]), Contour),
    (Line([100, 100, 34, 123]), Contour),
    (Line([100, 100, 58, 44]), Contour),
    (Line([100, 100, 140, 43]), Contour),
    (Bar([100, 100, 400, 175], 26), Steel),
    (Ring([400, 175], 12), Bg),
    (Ring([100, 100], 24), Contour),
    (Bar([210, 125, 300, 146], 28), Contour),
    (Line([260, 132, 280, 136]), White),
];

/// Plots a drawing in units of `k` pixels from `(x, y)`.
#[derive(Clone, Copy)]
struct Pen {
    x: i32,
    y: i32,
    k: f32,
}

impl Pen {
    /// A length of `t` tenths of a unit, in pixels.
    fn len(&self, t: i16) -> i32 {
        libm::roundf(t as f32 * self.k / 10.0) as i32
    }

    fn p(&self, u: i16, v: i16) -> Point {
        Point::new(self.x + self.len(u), self.y + self.len(v))
    }

    fn shape(&self, cv: &mut impl Surface, shape: Shape, color: u16) {
        let edge = palette::ON_ACCENT;
        match shape {
            Boxed([u, v, w, h], radius) => {
                let (x0, y0, x1, y1) = (self.len(u), self.len(v), self.len(u + w), self.len(v + h));
                let area = rect(self.x + x0, self.y + y0, (x1 - x0).max(2), (y1 - y0).max(2));
                let r = self.len(radius).max(1) as u32;
                cv.round(area, r, edge);
                let (w, h) = (area.size.width as i32 - 2, area.size.height as i32 - 2);
                let inner = rect(area.top_left.x + 1, area.top_left.y + 1, w, h);
                cv.round(inner, r.saturating_sub(1), color);
            }
            Ring([u, v], radius) => {
                let r = self.len(radius).max(1) as u32;
                cv.disc(self.p(u, v), r + 1, edge);
                cv.disc(self.p(u, v), r, color);
            }
            Dot([u, v], radius) => cv.disc(self.p(u, v), self.len(radius) as u32, color),
            Bar([u0, v0, u1, v1], half) => {
                let half = half as f32 * self.k / 10.0;
                let (a, b) = (self.p(u0, v0), self.p(u1, v1));
                self.slab(cv, a, b, half + 1.0, edge);
                self.slab(cv, a, b, half, color);
            }
            Line([u0, v0, u1, v1]) => cv.line(self.p(u0, v0), self.p(u1, v1), color),
            Fine([u0, v0, u1, v1]) if self.k >= 2.0 => cv.line(self.p(u0, v0), self.p(u1, v1), color),
            Fine(_) => {}
            Triangle([u0, v0, u1, v1, u2, v2]) => cv.triangle(self.p(u0, v0), self.p(u1, v1), self.p(u2, v2), color),
            Fill([u, v, w, h]) => {
                let (x0, y0) = (self.len(u), self.len(v));
                let (w, h) = ((self.len(u + w) - x0).max(1), (self.len(v + h) - y0).max(1));
                cv.fill(rect(self.x + x0, self.y + y0, w, h), color);
            }
            Outline([u, v, w, h]) => {
                let (x0, y0) = (self.len(u), self.len(v));
                let (w, h) = ((self.len(u + w) - x0).max(1), (self.len(v + h) - y0).max(1));
                cv.round_outline(rect(self.x + x0, self.y + y0, w, h), 1, color);
            }
        }
    }

    /// A bar of half-width `half` px from `a` to `b`, with round ends.
    fn slab(&self, cv: &mut impl Surface, a: Point, b: Point, half: f32, color: u16) {
        let (dx, dy) = ((b.x - a.x) as f32, (b.y - a.y) as f32);
        let len = libm::sqrtf(dx * dx + dy * dy).max(1.0);
        let n = Point::new(libm::roundf(-dy / len * half) as i32, libm::roundf(dx / len * half) as i32);
        cv.triangle(a + n, b + n, b - n, color);
        cv.triangle(a + n, b - n, a - n, color);
        cv.disc(a, half as u32, color);
        cv.disc(b, half as u32, color);
    }
}
