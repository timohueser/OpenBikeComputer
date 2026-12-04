//! The small drawings of the screens: this bike computer, the parked bike, the three sensors at
//! any scale, the signs of the route cards, the line icons of the settings rows and the credit
//! pages, the icons of the main menu's stations, the compass dial of the update waits and the
//! memory card. Each is plotted from primitives, so a drawing costs code and no bitmap; most are
//! shape data for one plotter.

use embedded_graphics::prelude::Point;
use obc_render::{rect, Surface};

use super::chrome::stroke2;
use crate::screen::palette::{self, rgb565};
use crate::screen::settings::bike_icons;
use crate::settings::BikeType;

/// The light metal of the sensors and of a needle's lit side. It is the grey that the theme
/// mapping swaps with [`palette::CONTOUR`], so the two greys stay apart in Dark.
pub(crate) const STEEL: u16 = rgb565(170, 170, 170);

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

/// Where the bike of [`parked_bike`] starts, right of the patch's left edge. Left of it, only grass
/// stands above the patch.
pub(crate) const PARKED_BIKE_DX: i32 = 28;

/// The rider's bike parked by a flag on a patch of grass, the patch's top-left at `(x, y)`: the
/// end of setup. The bike is the rider's own sprite from the ride-start card.
pub(crate) fn parked_bike(cv: &mut impl Surface, x: i32, y: i32, bike: BikeType) {
    use palette::*;
    cv.round(rect(x, y, 77, 7), 3, PARCHMENT_SHADE);
    let sprite = bike_icons::sprite(bike);
    bike_icons::draw(cv, sprite, x + PARKED_BIKE_DX, y - 25, 1, bike_icons::color(bike));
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
pub(crate) const SENSOR_UNITS: (f32, f32) = (45.0, 22.0);

/// The drawing of the sensor of `slot`: a chest strap, a power pedal or a crank with its cadence
/// pod. It fills [`SENSOR_UNITS`] scaled by `k`, from `(x, y)`. `bg` is the colour behind it, which
/// shows through its gaps.
pub(crate) fn sensor(cv: &mut impl Surface, slot: usize, x: i32, y: i32, k: f32, bg: u16) {
    plot(cv, [STRAP, PEDAL, CRANK][slot.min(2)], Pen { x, y, k }, &[bg]);
}

/// The fine dial the needle of an update wait sweeps over, centred at `c`: a ring of 50 px with a
/// tick at each cardinal point. It lies outside the needle's reach.
pub(crate) fn compass_dial(cv: &mut impl Surface, c: Point) {
    plot(cv, DIAL, Pen { x: c.x, y: c.y, k: 1.0 }, &[]);
}

/// The width and the height of [`memory_card`].
pub(crate) const CARD_ICON: (i32, i32) = (23, 21);

/// The memory card, its top-left at `(x, y)`: an olive card with the corner cut and five contacts.
pub(crate) fn memory_card(cv: &mut impl Surface, x: i32, y: i32) {
    plot(cv, CARD, Pen { x, y, k: 1.0 }, &[]);
}

/// A sign of the route cards, at 1:1.
#[derive(Clone, Copy)]
pub(crate) enum Sign {
    /// The start flag of Ride to start, in the sign slot of a row whose top-left is the origin.
    /// Its pole takes the first given colour, its cloth the second.
    StartFlag,
    /// The merge sign of Join at, in the same slot: a lane, the second colour, joining the route's
    /// arrow, the first.
    Merge,
    /// The stop marker of an arrival, centred on the origin: a pin with its point at the foot.
    VisitPin,
    /// A day's marker on a trip's itinerary line, centred on the origin: a ring filled with the
    /// given colour, and a stub to its row.
    DayMarker,
    /// A calendar leaf, its rings' top-left at the origin: a wood head and a page with its corner
    /// turned up. The caller writes the day word on the head and the number on the page.
    DayLeaf,
    /// A route sheet with its corner folded, its top-left at the origin, [`ROUTE_DOC_SIZE`] in size.
    RouteDoc,
    /// A folder seen from the front, its top-left at the origin, 19 × 14 px, in the given colour.
    Folder,
    /// The mark of a row whose value turns to the next on Select, centred on the origin: an arrow
    /// round a circle, in the second given colour over the first.
    Turn,
}

/// The calendar leaf's width, and the cap tops of its day word and its number.
pub(crate) const LEAF_W: i32 = 54;
pub(crate) const LEAF_WORD_CAP: i32 = 10;
pub(crate) const LEAF_NUMBER_CAP: i32 = 34;

/// Draw `sign` with its origin at `(x, y)`, in the `given` colours it names.
pub(crate) fn sign(cv: &mut impl Surface, sign: Sign, x: i32, y: i32, given: &[u16]) {
    let drawing = match sign {
        Sign::StartFlag => START_FLAG,
        Sign::Merge => MERGE_SIGN,
        Sign::VisitPin => VISIT_PIN,
        Sign::DayMarker => DAY_MARKER,
        Sign::DayLeaf => DAY_LEAF,
        Sign::RouteDoc => ROUTE_DOC,
        Sign::Folder => FOLDER,
        Sign::Turn => TURN,
    };
    // Ten units of tenths make one pixel, so the signs' data is in pixels.
    plot(cv, drawing, Pen { x, y, k: 10.0 }, given);
}

/// Plot `drawing` with `pen`, in the `given` colours that its [`Paint::Given`] parts name. The
/// drawings are data for one small plotter, which costs far less flash than code that calls the
/// primitives one by one.
fn plot(cv: &mut impl Surface, drawing: &[(Shape, Paint)], pen: Pen, given: &[u16]) {
    for &(shape, paint) in drawing {
        let color = match paint {
            Paint::Steel => STEEL,
            Paint::Contour => palette::CONTOUR,
            Paint::Given(i) => given.get(usize::from(i)).copied().unwrap_or(palette::INK),
            Paint::White => palette::ART_WHITE,
            Paint::Wood => palette::WOOD,
            Paint::Subtext => palette::SUBTEXT,
            Paint::Ink => palette::INK,
            Paint::Paper => palette::PARCHMENT,
            Paint::Shade => palette::PARCHMENT_SHADE,
            Paint::Rule => palette::RULE,
            Paint::Edge => palette::ON_ACCENT,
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
    plot(cv, drawing, Pen { x: c.x - 12, y: c.y - 10, k: 1.0 }, &[bg, ink]);
}

/// An entry of the main menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Station {
    Routes,
    Rides,
    Map,
    Peaks,
    Settings,
}

/// Draw the icon of `station` centred on `c`, 36 × 32 px, in `ink` over the colour `bg`.
pub(crate) fn station(cv: &mut impl Surface, station: Station, c: Point, ink: u16, bg: u16) {
    let drawing = match station {
        Station::Routes => ROUTES,
        Station::Rides => RIDES,
        Station::Map => MAP_PIN,
        Station::Peaks => PEAKS,
        Station::Settings => COG,
    };
    plot(cv, drawing, Pen { x: c.x - 18, y: c.y - 16, k: 1.0 }, &[bg, ink]);
}

/// A part of a drawing, in tenths of a unit. Parts with an edge get a 1 px dark rim.
#[derive(Clone, Copy)]
enum Shape {
    /// A rounded box with its edge: x, y, width, height, then the radius.
    Boxed([i16; 4], i16),
    /// A rounded box without an edge.
    Round([i16; 4], i16),
    /// A disc with its edge: the centre, then the radius.
    Ring([i16; 2], i16),
    /// A disc without an edge.
    Dot([i16; 2], i16),
    /// A 1 px circle: the centre, then the radius.
    Circle([i16; 2], i16),
    /// A bar with round ends and its edge: from, to, then the half-width.
    Bar([i16; 4], i16),
    /// A bar with round ends and no edge: from, to, then the half-width.
    Thick([i16; 4], i16),
    Line([i16; 4]),
    /// A line drawn only at 2x or more, where the detail has room.
    Fine([i16; 4]),
    Triangle([i16; 6]),
    Fill([i16; 4]),
    /// A rounded 1 px outline.
    Outline([i16; 4]),
    /// A 2 px line.
    Stroke([i16; 4]),
    /// A rounded 2 px outline.
    Frame([i16; 4]),
}

#[derive(Clone, Copy)]
enum Paint {
    Steel,
    Contour,
    /// A colour the caller gives, by its index.
    Given(u8),
    White,
    Wood,
    Subtext,
    Ink,
    Paper,
    Shade,
    Rule,
    /// The dark rim of the parts with an edge.
    Edge,
}

/// The colour behind a sensor drawing or a line icon, which shows through its gaps.
const BG: Paint = Paint::Given(0);
/// The ink of a line icon.
const FG: Paint = Paint::Given(1);

use Paint::*;
use Shape::*;

/// A chest strap, seen from the front: the band round the chest and the pod with its heart.
const STRAP: &[(Shape, Paint)] = &[
    (Boxed([0, 30, 450, 150], 75), Contour),
    (Boxed([30, 60, 390, 80], 40), BG),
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
    (Boxed([160, 40, 240, 40], 17), BG),
    (Boxed([160, 115, 240, 40], 17), BG),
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
    (Dot([100, 100], 65), BG),
    (Line([100, 100, 167, 121]), Contour),
    (Line([100, 100, 101, 170]), Contour),
    (Line([100, 100, 34, 123]), Contour),
    (Line([100, 100, 58, 44]), Contour),
    (Line([100, 100, 140, 43]), Contour),
    (Bar([100, 100, 400, 175], 26), Steel),
    (Ring([400, 175], 12), BG),
    (Ring([100, 100], 24), Contour),
    (Bar([210, 125, 300, 146], 28), Contour),
    (Line([260, 132, 280, 136]), White),
];

const START_FLAG: &[(Shape, Paint)] = &[
    (Fill([10, 9, 3, 25]), Given(0)),
    (Fill([13, 10, 8, 2]), Given(1)),
    (Fill([13, 12, 17, 8]), Given(1)),
    (Fill([20, 20, 9, 2]), Given(1)),
];

const MERGE_SIGN: &[(Shape, Paint)] = &[
    (Line([10, 32, 20, 18]), Given(1)),
    (Line([11, 32, 21, 18]), Given(1)),
    (Line([12, 32, 22, 18]), Given(1)),
    (Triangle([23, 9, 17, 16, 29, 16]), Given(0)),
    (Fill([22, 16, 3, 17]), Given(0)),
];

const VISIT_PIN: &[(Shape, Paint)] = &[
    (Triangle([-9, 6, 9, 6, 0, 22]), Ink),
    (Dot([0, 0], 13), Ink),
    (Dot([0, 0], 10), Shade),
    (Dot([0, 0], 5), Ink),
    (Dot([0, 0], 3), Paper),
];

const DAY_MARKER: &[(Shape, Paint)] =
    &[(Fill([8, 0, 6, 1]), Subtext), (Dot([0, 0], 8), Subtext), (Dot([0, 0], 6), Given(0))];

/// The page's turned-up corner is 11 px, its fold at (41, 49).
const DAY_LEAF: &[(Shape, Paint)] = &[
    (Round([0, 6, 54, 55], 6), Wood),
    (Fill([1, 27, 52, 33]), Paper),
    (Triangle([41, 61, 54, 61, 54, 48]), Paper),
    (Triangle([41, 49, 52, 49, 41, 60]), Shade),
    (Fill([41, 49, 1, 12]), Wood),
    (Fill([41, 49, 12, 1]), Wood),
    (Line([52, 49, 41, 60]), Wood),
    (Round([7, 0, 5, 13], 2), Subtext),
    (Round([44, 0, 5, 13], 2), Subtext),
];

// The icons, in tenths of a pixel in a 24 × 20 px box.

const BIKE: &[(Shape, Paint)] = &[
    (Circle([50, 140], 50), FG),
    (Circle([50, 140], 40), FG),
    (Circle([190, 140], 50), FG),
    (Circle([190, 140], 40), FG),
    (Stroke([50, 140, 100, 70]), FG),
    (Stroke([100, 70, 170, 70]), FG),
    (Stroke([170, 70, 190, 140]), FG),
    (Stroke([50, 140, 120, 140]), FG),
    (Stroke([120, 140, 170, 70]), FG),
    (Stroke([90, 30, 100, 70]), FG),
    (Stroke([160, 30, 190, 30]), FG),
];

const SCREEN: &[(Shape, Paint)] =
    &[(Frame([50, 0, 140, 200]), FG), (Outline([80, 30, 80, 100]), FG), (Fill([110, 160, 20, 20]), FG)];

const SPEAKER: &[(Shape, Paint)] = &[
    (Frame([20, 70, 50, 60]), FG),
    (Stroke([70, 70, 120, 30]), FG),
    (Stroke([120, 30, 120, 170]), FG),
    (Stroke([70, 130, 120, 170]), FG),
    (Stroke([150, 70, 160, 100]), FG),
    (Stroke([160, 100, 150, 130]), FG),
    (Stroke([180, 40, 200, 100]), FG),
    (Stroke([200, 100, 180, 160]), FG),
];

const BOLT: &[(Shape, Paint)] =
    &[(Triangle([160, 0, 60, 120, 140, 110]), FG), (Triangle([90, 90, 180, 80, 80, 200]), FG)];

const WRENCH: &[(Shape, Paint)] = &[
    (Stroke([40, 180, 140, 80]), FG),
    (Stroke([50, 190, 150, 90]), FG),
    (Dot([160, 60], 60), FG),
    (Dot([190, 30], 35), BG),
];

const RULER: &[(Shape, Paint)] = &[
    (Frame([10, 50, 220, 100]), FG),
    (Line([60, 60, 60, 90]), FG),
    (Line([100, 60, 100, 110]), FG),
    (Line([140, 60, 140, 90]), FG),
    (Line([180, 60, 180, 110]), FG),
];

const CLOCK: &[(Shape, Paint)] = &[
    (Circle([120, 100], 95), FG),
    (Circle([120, 100], 85), FG),
    (Stroke([120, 100, 120, 40]), FG),
    (Stroke([120, 100, 160, 130]), FG),
];

const CHIP: &[(Shape, Paint)] = &[
    (Frame([60, 40, 120, 120]), FG),
    (Stroke([95, 10, 95, 40]), FG),
    (Stroke([140, 10, 140, 40]), FG),
    (Stroke([95, 160, 95, 190]), FG),
    (Stroke([140, 160, 140, 190]), FG),
    (Stroke([30, 75, 60, 75]), FG),
    (Stroke([30, 120, 60, 120]), FG),
    (Stroke([180, 75, 210, 75]), FG),
    (Stroke([180, 120, 210, 120]), FG),
];

const INFO: &[(Shape, Paint)] = &[
    (Circle([120, 100], 95), FG),
    (Circle([120, 100], 85), FG),
    (Fill([110, 40, 20, 20]), FG),
    (Fill([110, 80, 20, 70]), FG),
];

const RESET: &[(Shape, Paint)] = &[
    (Circle([120, 100], 85), FG),
    (Circle([120, 100], 75), FG),
    (Fill([20, 0, 90, 70]), BG),
    (Triangle([20, 30, 100, 30, 40, 100]), FG),
];

const MAP: &[(Shape, Paint)] = &[
    (Frame([10, 10, 220, 180]), FG),
    (Fill([80, 10, 80, 180]), Subtext),
    (Stroke([80, 10, 80, 190]), FG),
    (Stroke([160, 10, 160, 190]), FG),
];

const PEAK: &[(Shape, Paint)] = &[
    (Stroke([10, 180, 120, 20]), FG),
    (Stroke([120, 20, 230, 180]), FG),
    (Stroke([10, 180, 230, 180]), FG),
    (Stroke([80, 80, 120, 110]), Wood),
    (Stroke([120, 110, 160, 80]), Wood),
];

const CODE: &[(Shape, Paint)] = &[
    (Stroke([70, 40, 20, 100]), FG),
    (Stroke([20, 100, 70, 160]), FG),
    (Stroke([170, 40, 220, 100]), FG),
    (Stroke([220, 100, 170, 160]), FG),
    (Stroke([140, 20, 100, 180]), FG),
];

/// A switchback road from a start dot up to a destination pin.
const ROUTES: &[(Shape, Paint)] = &[
    (Dot([50, 270], 40), FG),
    (Thick([50, 270, 240, 270], 10), FG),
    (Thick([240, 270, 275, 235], 10), FG),
    (Thick([275, 235, 240, 200], 10), FG),
    (Thick([240, 200, 120, 200], 10), FG),
    (Thick([120, 200, 85, 165], 10), FG),
    (Thick([85, 165, 120, 130], 10), FG),
    (Thick([120, 130, 255, 130], 10), FG),
    (Dot([270, 60], 60), FG),
    (Triangle([215, 85, 325, 85, 270, 150]), FG),
    (Dot([270, 58], 22), BG),
];

/// A bicycle, side on.
const RIDES: &[(Shape, Paint)] = &[
    (Dot([80, 210], 80), FG),
    (Dot([80, 210], 50), BG),
    (Dot([280, 210], 80), FG),
    (Dot([280, 210], 50), BG),
    (Thick([80, 210, 135, 105], 10), FG),
    (Thick([135, 105, 240, 105], 10), FG),
    (Thick([240, 105, 175, 210], 10), FG),
    (Thick([135, 105, 175, 210], 10), FG),
    (Thick([240, 105, 280, 210], 10), FG),
    (Thick([228, 62, 240, 105], 10), FG),
    (Thick([228, 62, 268, 62], 10), FG),
    (Thick([105, 70, 160, 70], 10), FG),
    (Thick([135, 105, 130, 75], 10), FG),
    (Dot([175, 210], 20), FG),
];

/// A three-fold map with a place pin standing on it. The pin's halo is cut from the map first.
const MAP_PIN: &[(Shape, Paint)] = &[
    (Triangle([10, 130, 115, 95, 115, 275]), FG),
    (Triangle([10, 130, 115, 275, 10, 310]), FG),
    (Triangle([115, 95, 225, 130, 225, 310]), FG),
    (Triangle([115, 95, 225, 310, 115, 275]), FG),
    (Triangle([225, 130, 335, 95, 335, 275]), FG),
    (Triangle([225, 130, 335, 275, 225, 310]), FG),
    (Stroke([110, 100, 110, 272]), BG),
    (Stroke([220, 135, 220, 305]), BG),
    (Dot([250, 85], 95), BG),
    (Triangle([165, 120, 335, 120, 250, 250]), BG),
    (Dot([250, 85], 70), FG),
    (Triangle([190, 115, 310, 115, 250, 215]), FG),
    (Dot([250, 82], 25), BG),
];

/// Two summits, the near one with a snow line. The near summit's rim is cut from the far one.
const PEAKS: &[(Shape, Paint)] = &[
    (Triangle([185, 300, 265, 140, 350, 300]), FG),
    (Triangle([0, 300, 135, 12, 270, 300]), BG),
    (Triangle([10, 300, 135, 30, 260, 300]), FG),
    (Stroke([70, 190, 100, 160]), BG),
    (Stroke([100, 160, 135, 195]), BG),
    (Stroke([135, 195, 170, 160]), BG),
    (Stroke([170, 160, 200, 190]), BG),
    (Stroke([70, 200, 100, 170]), BG),
    (Stroke([100, 170, 135, 205]), BG),
    (Stroke([135, 205, 170, 170]), BG),
    (Stroke([170, 170, 200, 200]), BG),
];

/// A cog: eight teeth around a punched hub.
const COG: &[(Shape, Paint)] = &[
    (Thick([180, 30, 180, 290], 25), FG),
    (Thick([50, 160, 310, 160], 25), FG),
    (Thick([88, 68, 272, 252], 25), FG),
    (Thick([272, 68, 88, 252], 25), FG),
    (Dot([180, 160], 105), FG),
    (Dot([180, 160], 45), BG),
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
    (Triangle([0, 0, 50, 0, 0, 100]), Paper),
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
            Round([u, v, w, h], radius) => {
                let (x0, y0) = (self.len(u), self.len(v));
                let area = rect(self.x + x0, self.y + y0, self.len(u + w) - x0, self.len(v + h) - y0);
                cv.round(area, self.len(radius) as u32, color);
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
                slab(cv, a, b, half + 1.0, edge);
                slab(cv, a, b, half, color);
            }
            Thick([u0, v0, u1, v1], half) => {
                slab(cv, self.p(u0, v0), self.p(u1, v1), half as f32 * self.k / 10.0, color);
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
            Frame([u, v, w, h]) => {
                let (x0, y0) = (self.len(u), self.len(v));
                let (w, h) = (self.len(u + w) - x0, self.len(v + h) - y0);
                cv.round_outline(rect(self.x + x0, self.y + y0, w, h), 2, color);
                cv.round_outline(rect(self.x + x0 + 1, self.y + y0 + 1, w - 2, h - 2), 1, color);
            }
        }
    }
}

/// A bar of half-width `half` px from `a` to `b`, with round ends.
pub(crate) fn slab(cv: &mut impl Surface, a: Point, b: Point, half: f32, color: u16) {
    let (dx, dy) = ((b.x - a.x) as f32, (b.y - a.y) as f32);
    let len = libm::sqrtf(dx * dx + dy * dy).max(1.0);
    let n = Point::new(libm::roundf(-dy / len * half) as i32, libm::roundf(dx / len * half) as i32);
    cv.triangle(a + n, b + n, b - n, color);
    cv.triangle(a + n, b - n, a - n, color);
    cv.disc(a, half as u32, color);
    cv.disc(b, half as u32, color);
}

/// The route sheet's width and height.
pub(crate) const ROUTE_DOC_SIZE: (i32, i32) = (29, 37);

/// The sheet's fold is 11 px, and two lines of text stand at its top-left.
const ROUTE_DOC: &[(Shape, Paint)] = &[
    (Outline([0, 0, 29, 37]), Subtext),
    (Triangle([18, 0, 29, 0, 29, 11]), Paper),
    (Triangle([18, 0, 18, 11, 29, 11]), Rule),
    (Line([18, 0, 28, 10]), Subtext),
    (Line([18, 0, 18, 10]), Subtext),
    (Line([18, 10, 28, 10]), Subtext),
    (Fill([5, 6, 8, 1]), Rule),
    (Fill([5, 10, 8, 1]), Rule),
];

/// A folder seen from the front: its tab at the top-left, and the back's edge across it.
const FOLDER: &[(Shape, Paint)] = &[
    (Fill([0, 0, 7, 1]), Given(0)),
    (Line([7, 1, 8, 2]), Given(0)),
    (Fill([9, 3, 10, 1]), Given(0)),
    (Fill([0, 5, 19, 1]), Given(0)),
    (Fill([0, 0, 1, 14]), Given(0)),
    (Fill([18, 3, 1, 11]), Given(0)),
    (Fill([0, 13, 19, 1]), Given(0)),
];

/// The circle opens at its right, where the arrow's head stands on its upper end.
const TURN: &[(Shape, Paint)] = &[
    (Circle([0, 0], 7), Given(1)),
    (Circle([0, 0], 6), Given(1)),
    (Fill([2, -3, 6, 4]), Given(0)),
    (Triangle([3, -9, 2, -4, 8, -4]), Given(1)),
];
