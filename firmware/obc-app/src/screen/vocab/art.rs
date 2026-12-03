//! The drawings that more than one screen shows: this bike computer, the three sensors at any
//! scale, and the line icons of the settings rows and the credit pages. Each is plotted from
//! primitives, so a drawing costs code and no bitmap.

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
/// shows through its gaps. The drawings are data for one small plotter, which costs far less flash
/// than code that calls the primitives one by one.
pub(crate) fn sensor(cv: &mut impl Surface, slot: usize, x: i32, y: i32, k: f32, bg: u16) {
    plot(cv, [STRAP, PEDAL, CRANK][slot.min(2)], Pen { x, y, k }, palette::CONTOUR, bg);
}

fn plot(cv: &mut impl Surface, drawing: &[(Shape, Paint)], pen: Pen, ink: u16, bg: u16) {
    for &(shape, paint) in drawing {
        let color = match paint {
            Paint::Steel => STEEL,
            Paint::Contour => palette::CONTOUR,
            Paint::Bg => bg,
            Paint::White => palette::ART_WHITE,
            Paint::Wood => palette::WOOD,
            Paint::Subtext => palette::SUBTEXT,
            Paint::Ink => ink,
        };
        pen.shape(cv, shape, color);
    }
}

/// A line icon: a settings category or row, or a credit page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon {
    Bike,
    Screen,
    Speaker,
    Bluetooth,
    Bolt,
    Wrench,
    Ruler,
    Clock,
    Flag(crate::settings::Language),
    Chip,
    Info,
    Reset,
    Map,
    Peak,
    Code,
}

/// Draw `icon` centred on `c`, about 24 × 20 px, in `ink` over the colour `bg`.
pub(crate) fn icon(cv: &mut impl Surface, icon: Icon, c: Point, ink: u16, bg: u16) {
    let drawing = match icon {
        Icon::Bluetooth => return super::chrome::ble_glyph(cv, c.x - 5, c.y, ink),
        Icon::Flag(lang) => {
            use super::flags::{draw_flag, FLAG_H, FLAG_W};
            return draw_flag(cv, c.x - FLAG_W / 2, c.y - FLAG_H / 2, lang);
        }
        Icon::Bike => BIKE,
        Icon::Screen => SCREEN,
        Icon::Speaker => SPEAKER,
        Icon::Bolt => BOLT,
        Icon::Wrench => WRENCH,
        Icon::Ruler => RULER,
        Icon::Clock => CLOCK,
        Icon::Chip => CHIP,
        Icon::Info => INFO,
        Icon::Reset => RESET,
        Icon::Map => MAP,
        Icon::Peak => PEAK,
        Icon::Code => CODE,
    };
    plot(cv, drawing, Pen { x: c.x - 12, y: c.y - 10, k: 1.0 }, ink, bg);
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
    /// A 2 px line.
    Stroke([i16; 4]),
    /// A 2 px ring: the centre, then the radius.
    Circle([i16; 2], i16),
    /// A rounded 2 px outline.
    Frame([i16; 4]),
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
    /// The ink the caller gives.
    Ink,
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

// The icons, in tenths of a pixel in a 24 × 20 px box.

const BIKE: &[(Shape, Paint)] = &[
    (Circle([50, 140], 50), Ink),
    (Circle([190, 140], 50), Ink),
    (Stroke([50, 140, 100, 70]), Ink),
    (Stroke([100, 70, 170, 70]), Ink),
    (Stroke([170, 70, 190, 140]), Ink),
    (Stroke([50, 140, 120, 140]), Ink),
    (Stroke([120, 140, 170, 70]), Ink),
    (Stroke([90, 30, 100, 70]), Ink),
    (Stroke([160, 30, 190, 30]), Ink),
];

const SCREEN: &[(Shape, Paint)] =
    &[(Frame([50, 0, 140, 200]), Ink), (Outline([80, 30, 80, 100]), Ink), (Fill([110, 160, 20, 20]), Ink)];

const SPEAKER: &[(Shape, Paint)] = &[
    (Frame([20, 70, 50, 60]), Ink),
    (Stroke([70, 70, 120, 30]), Ink),
    (Stroke([120, 30, 120, 170]), Ink),
    (Stroke([70, 130, 120, 170]), Ink),
    (Stroke([150, 70, 160, 100]), Ink),
    (Stroke([160, 100, 150, 130]), Ink),
    (Stroke([180, 40, 200, 100]), Ink),
    (Stroke([200, 100, 180, 160]), Ink),
];

const BOLT: &[(Shape, Paint)] =
    &[(Triangle([160, 0, 60, 120, 140, 110]), Ink), (Triangle([90, 90, 180, 80, 80, 200]), Ink)];

const WRENCH: &[(Shape, Paint)] = &[
    (Stroke([40, 180, 140, 80]), Ink),
    (Stroke([50, 190, 150, 90]), Ink),
    (Dot([160, 60], 60), Ink),
    (Dot([190, 30], 35), Bg),
];

const RULER: &[(Shape, Paint)] = &[
    (Frame([10, 50, 220, 100]), Ink),
    (Line([60, 60, 60, 90]), Ink),
    (Line([100, 60, 100, 110]), Ink),
    (Line([140, 60, 140, 90]), Ink),
    (Line([180, 60, 180, 110]), Ink),
];

const CLOCK: &[(Shape, Paint)] =
    &[(Circle([120, 100], 95), Ink), (Stroke([120, 100, 120, 40]), Ink), (Stroke([120, 100, 160, 130]), Ink)];

const CHIP: &[(Shape, Paint)] = &[
    (Frame([60, 40, 120, 120]), Ink),
    (Stroke([95, 10, 95, 40]), Ink),
    (Stroke([140, 10, 140, 40]), Ink),
    (Stroke([95, 160, 95, 190]), Ink),
    (Stroke([140, 160, 140, 190]), Ink),
    (Stroke([30, 75, 60, 75]), Ink),
    (Stroke([30, 120, 60, 120]), Ink),
    (Stroke([180, 75, 210, 75]), Ink),
    (Stroke([180, 120, 210, 120]), Ink),
];

const INFO: &[(Shape, Paint)] =
    &[(Circle([120, 100], 95), Ink), (Fill([110, 40, 20, 20]), Ink), (Fill([110, 80, 20, 70]), Ink)];

const RESET: &[(Shape, Paint)] =
    &[(Circle([120, 100], 85), Ink), (Fill([20, 0, 90, 70]), Bg), (Triangle([20, 30, 100, 30, 40, 100]), Ink)];

const MAP: &[(Shape, Paint)] = &[
    (Frame([10, 10, 220, 180]), Ink),
    (Fill([80, 10, 80, 180]), Subtext),
    (Stroke([80, 10, 80, 190]), Ink),
    (Stroke([160, 10, 160, 190]), Ink),
];

const PEAK: &[(Shape, Paint)] = &[
    (Stroke([10, 180, 120, 20]), Ink),
    (Stroke([120, 20, 230, 180]), Ink),
    (Stroke([10, 180, 230, 180]), Ink),
    (Stroke([80, 80, 120, 110]), Wood),
    (Stroke([120, 110, 160, 80]), Wood),
];

const CODE: &[(Shape, Paint)] = &[
    (Stroke([70, 40, 20, 100]), Ink),
    (Stroke([20, 100, 70, 160]), Ink),
    (Stroke([170, 40, 220, 100]), Ink),
    (Stroke([220, 100, 170, 160]), Ink),
    (Stroke([140, 20, 100, 180]), Ink),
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
            Stroke([u0, v0, u1, v1]) => stroke2(cv, self.p(u0, v0), self.p(u1, v1), color),
            Circle([u, v], radius) => {
                let (c, r) = (self.p(u, v), self.len(radius));
                for r in [r, r - 1] {
                    cv.round_outline(rect(c.x - r, c.y - r, 2 * r + 1, 2 * r + 1), r as u32, color);
                }
            }
            Frame([u, v, w, h]) => {
                let (x0, y0) = (self.len(u), self.len(v));
                let (w, h) = (self.len(u + w) - x0, self.len(v + h) - y0);
                cv.round_outline(rect(self.x + x0, self.y + y0, w, h), 2, color);
                cv.round_outline(rect(self.x + x0 + 1, self.y + y0 + 1, w - 2, h - 2), 1, color);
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
