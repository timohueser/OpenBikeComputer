//! The drawings of the screens: this bike computer, the three sensors at any scale, the compass dial
//! of the update waits and the memory card. Each is plotted from primitives, so a drawing costs
//! code and no bitmap.

use embedded_graphics::prelude::Point;
use obc_render::{rect, Surface};

use super::chrome::stroke2;
use crate::screen::palette::{self, rgb565};

/// The light metal of the sensors. It is the grey that the theme mapping swaps with
/// [`palette::CONTOUR`], so the two greys stay apart in Dark.
const STEEL: u16 = rgb565(170, 170, 170);

/// The width and the height of [`bike_computer`].
pub(crate) const OBC_ICON: (i32, i32) = (26, 38);

/// This bike computer, its body's top-left at `(x, y)`: a wood case with two buttons a flank, and
/// a route with the rider's arrow on its screen. Its colours are ones no theme changes.
pub(crate) fn bike_computer(cv: &mut impl Surface, x: i32, y: i32) {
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

/// A sensor drawing's box in units: [`sensor`] scales it by `k`.
pub(crate) const SENSOR_UNITS: (f32, f32) = (45.0, 22.0);

/// The drawing of the sensor of `slot`: a chest strap, a power pedal or a crank with its cadence
/// pod. It fills [`SENSOR_UNITS`] scaled by `k`, from `(x, y)`. `bg` is the colour behind it, which
/// shows through its gaps.
pub(crate) fn sensor(cv: &mut impl Surface, slot: usize, x: i32, y: i32, k: f32, bg: u16) {
    plot(cv, [STRAP, PEDAL, CRANK][slot.min(2)], Pen { x, y, k }, bg);
}

/// The fine dial the needle of an update wait sweeps over, centred at `c`: a ring of 50 px with a
/// tick at each cardinal point. It lies outside the needle's reach.
pub(crate) fn compass_dial(cv: &mut impl Surface, c: Point) {
    plot(cv, DIAL, Pen { x: c.x, y: c.y, k: 1.0 }, palette::PARCHMENT);
}

/// The width and the height of [`memory_card`].
pub(crate) const CARD_ICON: (i32, i32) = (23, 21);

/// The memory card, its top-left at `(x, y)`: an olive card with the corner cut and five contacts.
pub(crate) fn memory_card(cv: &mut impl Surface, x: i32, y: i32) {
    plot(cv, CARD, Pen { x, y, k: 1.0 }, palette::PARCHMENT);
}

/// Plot `drawing` with `pen`. `bg` is the colour behind it, which shows through its gaps. The
/// drawings are data for one small plotter, which costs far less flash than code that calls the
/// primitives one by one.
fn plot(cv: &mut impl Surface, drawing: &[(Shape, Paint)], pen: Pen, bg: u16) {
    for &(shape, paint) in drawing {
        let color = match paint {
            Paint::Steel => STEEL,
            Paint::Contour => palette::CONTOUR,
            Paint::Bg => bg,
            Paint::White => palette::ART_WHITE,
            Paint::Wood => palette::WOOD,
            Paint::Subtext => palette::SUBTEXT,
            Paint::Rule => palette::RULE,
            Paint::Edge => palette::ON_ACCENT,
        };
        pen.shape(cv, shape, color);
    }
}

/// A part of a drawing, in tenths of a unit. Parts with an edge get a 1 px dark rim.
#[derive(Clone, Copy)]
enum Shape {
    /// A rounded box with its edge: x, y, width, height, then the radius.
    Boxed([i16; 4], i16),
    /// A disc with its edge: the centre, then the radius.
    Ring([i16; 2], i16),
    /// A disc without an edge.
    Dot([i16; 2], i16),
    /// A 1 px circle: the centre, then the radius.
    Circle([i16; 2], i16),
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
    Rule,
    /// The dark rim of the parts with an edge.
    Edge,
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

/// The update waits' dial, about its centre in pixels.
const DIAL: &[(Shape, Paint)] = &[
    (Circle([0, 0], 500), Rule),
    (Fill([-500, 0, 40, 10]), Subtext),
    (Fill([470, 0, 40, 10]), Subtext),
    (Fill([0, -500, 10, 40]), Subtext),
    (Fill([0, 470, 10, 40]), Subtext),
];

/// The memory card in pixels: the dark rim, the olive card, the cut corner and the contacts.
const CARD: &[(Shape, Paint)] = &[
    (Fill([0, 0, 230, 210]), Edge),
    (Fill([10, 10, 210, 190]), Subtext),
    (Triangle([0, 0, 50, 0, 0, 100]), Bg),
    (Line([50, 0, 0, 100]), Edge),
    (Fill([70, 20, 20, 60]), Rule),
    (Fill([100, 20, 20, 60]), Rule),
    (Fill([130, 20, 20, 60]), Rule),
    (Fill([160, 20, 20, 60]), Rule),
    (Fill([190, 20, 20, 60]), Rule),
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
            Circle([u, v], radius) => {
                let (c, r) = (self.p(u, v), self.len(radius));
                cv.round_outline(rect(c.x - r, c.y - r, 2 * r + 1, 2 * r + 1), r as u32, color);
            }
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
