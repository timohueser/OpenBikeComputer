use embedded_graphics::prelude::Point;
use obc_render::{
    rect,
    text::{Font, TextAlign},
    Surface,
};

use crate::input::Gesture;
use crate::Msg;

use super::vocab::art::{self, Station};
use super::vocab::chrome::{at_cap, fit_font, title_frame_ble};
use super::vocab::list;
use super::vocab::rows::{chevron, raised, row_rect, Guard, ROW_ONE};
use super::{
    palette, Ctx, MapScreen, PeakViewScreen, Render, RidesScreen, RouteMenuScreen, Screen, ScreenTick, SettingsPage,
    Transition,
};

const ITEMS: [Station; 5] = [Station::Routes, Station::Rides, Station::Map, Station::Peaks, Station::Settings];

/// The name of a station, resolved each frame because the language is a runtime value.
fn label(rx: &Render, item: Station) -> &'static str {
    rx.t(match item {
        Station::Routes => Msg::MenuRoutes,
        Station::Rides => Msg::MenuRides,
        Station::Map => Msg::MenuMap,
        Station::Peaks => Msg::MenuPeaks,
        Station::Settings => Msg::MenuSettings,
    })
}

/// The point `r` px from `c` at bearing `deg`: 0° is up and clockwise is positive, so a Down step
/// walks the ring clockwise.
fn polar(c: Point, deg: f32, r: f32) -> Point {
    let a = deg.to_radians();
    Point::new(c.x + libm::roundf(libm::sinf(a) * r) as i32, c.y - libm::roundf(libm::cosf(a) * r) as i32)
}

/// Degrees the needle sweeps for one step around a ring of `len` entries.
fn step_deg(len: usize) -> f32 {
    360.0 / len.max(1) as f32
}

/// The needle is a damped spring on its target: it swings in, passes the station by a few degrees
/// once and rests. The stiffness is in 1/s² and the damping in 1/s.
const SPRING_K: f32 = 300.0;
const SPRING_C: f32 = 22.0;
/// The longest step the spring is integrated over, so a slow host cannot make it unstable.
const SPRING_STEP_S: f32 = 0.005;
/// The needle rests once it is this near the target and this slow.
const REST_DEG: f32 = 0.2;
const REST_DEG_S: f32 = 2.0;
/// The frame cadence the sweep asks the host for while in flight.
const SWEEP_FRAME_MS: u32 = 16;

#[derive(Debug, Default)]
pub struct MenuScreen {
    selected: usize,
    needle_deg: f32,
    target_deg: f32,
    /// The needle's speed in degrees per second.
    speed: f32,
    /// The clock of the previous sweep tick. `None` while the needle rests.
    last_anim_ms: Option<u32>,
}

impl MenuScreen {
    pub fn new() -> Self {
        MenuScreen::default()
    }

    fn step(&mut self, n: i32) -> Transition {
        self.target_deg += n as f32 * step_deg(ITEMS.len());
        list::on_step(&mut self.selected, n, ITEMS.len())
    }

    /// Advance the needle toward the target and ask for a wake while it is in flight. A resting
    /// menu is idle, so it costs no timed repaints.
    pub fn tick_timers(&mut self, now_ms: u32, w: i32, h: i32) -> ScreenTick {
        if self.target_deg == self.needle_deg && self.speed == 0.0 {
            self.last_anim_ms = None;
            return ScreenTick::idle();
        }
        // A step changes the keys and caption too, so input requests a full frame. Only
        // subsequent spring ticks can limit their damage to the needle's sweep.
        let r = NEEDLE_R as i32 + 1;
        let region = (w > 0 && h > 0).then(|| rect(w / 2 - r, DIAL_Y - r, 2 * r + 1, 2 * r + 1));
        let before = self.needle_deg;
        let last = self.last_anim_ms.replace(now_ms).unwrap_or(now_ms);
        // Cap dt so a stalled host (or the first tick after a long pause) steps, not teleports.
        let dt = (now_ms.wrapping_sub(last) as f32 / 1000.0).min(0.1);
        let steps = libm::ceilf(dt / SPRING_STEP_S).max(1.0);
        let h = dt / steps;
        for _ in 0..steps as u32 {
            self.speed += (SPRING_K * (self.target_deg - self.needle_deg) - SPRING_C * self.speed) * h;
            self.needle_deg += self.speed * h;
        }
        if dt > 0.0 && (self.target_deg - self.needle_deg).abs() < REST_DEG && self.speed.abs() < REST_DEG_S {
            // Fold both angles back into one revolution. `rem_euclid` on floats is std-only,
            // so the sign is fixed by hand.
            let mut landed = self.target_deg % 360.0;
            if landed < 0.0 {
                landed += 360.0;
            }
            self.needle_deg = landed;
            self.target_deg = landed;
            self.speed = 0.0;
            self.last_anim_ms = None;
            return ScreenTick { changed: true, next_wake_ms: None, region };
        }
        // The spring keeps integrating after the tip has settled to within a pixel.
        let shape = |deg| needle_points(Point::zero(), deg, NEEDLE_R, NEEDLE_HALF_W);
        let changed = before != self.needle_deg && shape(before) != shape(self.needle_deg);
        ScreenTick { changed, next_wake_ms: Some(SWEEP_FRAME_MS), region }
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Step(n) => self.step(n),
            Gesture::Press => match ITEMS.get(self.selected).copied().unwrap_or(Station::Settings) {
                Station::Routes => Transition::Push(Screen::RouteMenu(RouteMenuScreen::new())),
                Station::Rides => Transition::Push(Screen::Rides(RidesScreen::new())),
                Station::Map => open_map(cx),
                Station::Peaks => Transition::Push(Screen::PeakView(PeakViewScreen::default())),
                Station::Settings => Transition::Push(Screen::Settings(SettingsPage::hub())),
            },
            Gesture::Back => Transition::Pop,
            Gesture::Hold | Gesture::BackHold => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        let device = rx.state.device;
        let batt = super::vocab::fmt::percent(device.battery_pct as i32);
        title_frame_ble(cv, rx.w, rx.h, rx.t(Msg::MenuTitle), &batt, device.ble_connected());
        let selected = self.selected.min(ITEMS.len() - 1);
        draw_dial(cv, Point::new(rx.w / 2, DIAL_Y), selected, self.needle_deg);
        draw_nameplate(cv, rx.w, rx.h, label(rx, ITEMS[selected]));
    }
}

/// Open the Map station. While tracking, root the stack to `[Home, Map]`, so a second Map is
/// never stacked and stale overlays clear. Otherwise push a route-less browse map over the Menu.
fn open_map(cx: &mut Ctx) -> Transition {
    if cx.recorder.recording() {
        return Transition::Root(Screen::Map(MapScreen::new()));
    }
    // Seed the browse camera on the last fix if there is one.
    if let Some(fix) = cx.state.user_fix {
        cx.state.enter_riding_view(fix.lon, fix.lat);
    } else {
        cx.state.enter_riding_view(cx.state.cam_lon, cx.state.cam_lat);
    }
    Transition::Push(Screen::Map(MapScreen::new()))
}

/// The dial's centre row, between the title bar and the nameplate.
const DIAL_Y: i32 = 153;
/// The bezel's outer radius, and the radius of the face inside its bevel.
const BEZEL_R: u32 = 108;
const FACE_R: u32 = 100;
/// The graduation: a tick every 6°, out to this radius, and a long one at each station and each
/// midpoint between two.
const TICK_R: f32 = 98.0;
const TICKS: usize = 60;
const LONG_TICK_EVERY: usize = TICKS / (2 * ITEMS.len());
/// The keys' ring and size. A key ends short of the graduation, and the needle short of a key.
const KEY_RING: f32 = 61.0;
const KEY_R: u32 = 24;
const NEEDLE_R: f32 = 31.0;
const NEEDLE_HALF_W: f32 = 8.0;
/// The focused key is this much larger, which still clears the graduation and the needle.
const FOCUS_GROW: u32 = 3;

/// Walk the rim once, filling the dial's large discs with contiguous framebuffer spans.
/// Pixel centres inside radius r + 0.5 satisfy x² + y² <= r² + r.
fn dial_disc(cv: &mut impl Surface, c: Point, radius: u32, color: u16) {
    let r = radius as i32;
    let mut x = r;
    for y in 0..=r {
        while x * x + y * y > r * r + r {
            x -= 1;
        }
        cv.hline(c.x - x, c.y + y, 2 * x + 1, color);
        if y != 0 {
            cv.hline(c.x - x, c.y - y, 2 * x + 1, color);
        }
    }
}

/// The compass dial: the raised bezel, the graduated ring, the needle and a key for each station.
/// The needle points at `needle_deg`, which is between stations mid-sweep, but the focus goes to
/// the selection at once.
fn draw_dial(cv: &mut impl Surface, c: Point, selected: usize, needle_deg: f32) {
    use palette::*;
    // The bezel is a raised part like every control: wood on an olive lip, with a tan bevel.
    dial_disc(cv, Point::new(c.x, c.y + 2), BEZEL_R, SUBTEXT);
    dial_disc(cv, c, BEZEL_R, WOOD);
    dial_disc(cv, c, FACE_R + 1, RULE);
    dial_disc(cv, c, FACE_R, PARCHMENT);
    for k in 0..TICKS {
        let a = k as f32 * 360.0 / TICKS as f32;
        if k % LONG_TICK_EVERY == 0 {
            art::slab(cv, polar(c, a, TICK_R - 5.0), polar(c, a, TICK_R), 1.0, SUBTEXT);
        } else {
            cv.line(polar(c, a, TICK_R - 3.0), polar(c, a, TICK_R), RULE);
        }
    }

    draw_needle(cv, c, needle_deg, NEEDLE_R, NEEDLE_HALF_W);

    for (i, item) in ITEMS.iter().copied().enumerate() {
        let sc = polar(c, i as f32 * step_deg(ITEMS.len()), KEY_RING);
        // The kit's raised face as a disc: the lip, then the edge and the face. The lip of the
        // focused key has the colour of its edge: an olive one reads as a second rim.
        let (top, r, lip, edge, edge_w, face, ink) = if i == selected {
            (Point::new(sc.x, sc.y - 1), KEY_R + FOCUS_GROW, WOOD, WOOD, 1, AMBER, ON_ACCENT)
        } else {
            (sc, KEY_R, SUBTEXT, RULE, 2, PARCHMENT, INK)
        };
        dial_disc(cv, Point::new(top.x, top.y + 1), r, lip);
        dial_disc(cv, top, r, edge);
        dial_disc(cv, top, r - edge_w, face);
        art::station(cv, item, top, ink, face);
    }
}

/// The name of the selection on the kit's focused face. Select opens it, so it carries the arrow.
fn draw_nameplate(cv: &mut impl Surface, w: i32, h: i32, name: &str) {
    let area = row_rect(h - ROW_ONE - 10, w, ROW_ONE);
    let ink = raised(cv, area, true, Guard::Press, 0.0);
    // The name clears the arrow's column on both sides, so it stays centred under the dial.
    let room = area.size.width as i32 - 56;
    let font = fit_font(name, room, &[Font::Display, Font::Body, Font::Label]);
    let cap = area.top_left.y + (ROW_ONE - font.cap_height() as i32) / 2;
    at_cap(cv, name, w / 2, cap, font, TextAlign::Center, ink);
    chevron(cv, area, ink);
}

fn needle_points(c: Point, deg: f32, r: f32, half_w: f32) -> [Point; 4] {
    [polar(c, deg, r), polar(c, deg + 180.0, r), polar(c, deg - 90.0, half_w), polar(c, deg + 90.0, half_w)]
}

/// Draw the compass needle at `c`, pointing `deg` (0° = N, clockwise): an amber head of length
/// `r` with a base half-width of `half_w`, a steel counterweight, and an ink hub. Each arm has a
/// lit and a shaded side, so the needle reads as a solid. The menu dial, the nav spinner, and the
/// warning card glyph share it, so the needles cannot drift apart.
pub(super) fn draw_needle(cv: &mut impl Surface, c: Point, deg: f32, r: f32, half_w: f32) {
    use palette::*;
    let [tip, tail, lit, shade] = needle_points(c, deg, r, half_w);
    cv.triangle(tip, lit, c, AMBER);
    cv.triangle(tip, c, shade, WOOD);
    cv.triangle(tail, lit, c, STEEL);
    cv.triangle(tail, c, shade, CONTOUR);
    // The hub scales with the radius, so it does not swallow the mini needle of the warning card.
    let hub = (r / 7.0) as i32;
    cv.disc(c, hub.max(1) as u32, INK);
    if hub >= 3 {
        cv.disc(c, (hub / 3) as u32, PARCHMENT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::{Activity, Mode};
    use crate::screen::test_ctx;
    use crate::{AppState, Settings};

    static PEAK_PROFILE: crate::PeakViewProfile<'static> = crate::PeakViewProfile {
        observer_lat: 0,
        observer_lon: 0,
        observer_elevation_m: 0,
        default_heading_q4: 0,
        fov_q4: 15,
        vertical_centre_q4: 0,
        vertical_span_q4: 11,
        peaks: &[],
    };

    fn run(scr: &mut MenuScreen, act: &mut Activity, rec: &mut crate::RecorderMachine, g: Gesture) -> Transition {
        let mut st = AppState::new(0, 0, 1.0);
        let mut settings = Settings::default();
        let mut cx = Ctx { recorder: rec, ..test_ctx(&mut st, act, &mut settings) };
        scr.handle(g, &mut cx)
    }

    #[test]
    fn the_needle_passes_the_station_once_and_rests_on_it() {
        let mut dial = MenuScreen::default();
        dial.step(1);
        let (mut now, mut furthest, mut rested) = (0, 0.0_f32, false);
        while !rested && now < 2_000 {
            rested = dial.tick_timers(now, 240, 320).next_wake_ms.is_none();
            furthest = furthest.max(dial.needle_deg);
            now += SWEEP_FRAME_MS;
        }
        assert!(rested, "the sweep ends");
        assert_eq!(dial.needle_deg, 72.0, "the needle rests on the station");
        assert!(furthest > 72.0 && furthest < 80.0, "one small overshoot, {furthest}");
        assert!(dial.tick_timers(now, 240, 320).next_wake_ms.is_none(), "a resting menu asks for no wake");

        // A frame script settles the sweep with eight ticks of 100 ms.
        dial.step(2);
        let ticks = (0..=8).map(|i| dial.tick_timers(10_000 + i * 100, 240, 320)).last().unwrap();
        assert!(ticks.next_wake_ms.is_none() && dial.needle_deg == 216.0, "at rest inside the settle window");
    }

    #[test]
    fn map_station_idle_pushes_the_browse_map() {
        let mut rec = crate::RecorderMachine::new();
        let mut act = Activity::new(Mode::Idle);
        let mut scr = MenuScreen::new();
        scr.selected = 2; // the Map station
        let t = run(&mut scr, &mut act, &mut rec, Gesture::Press);
        assert!(matches!(t, Transition::Push(Screen::Map(_))), "idle → push the browse Map over the Menu");
    }

    #[test]
    fn map_station_while_tracking_roots_to_the_ride_base() {
        let mut rec = crate::RecorderMachine::new();
        let mut act = Activity::new(Mode::Riding);
        rec.test_open();
        let mut scr = MenuScreen::new();
        scr.selected = 2;
        let t = run(&mut scr, &mut act, &mut rec, Gesture::Press);
        assert!(
            matches!(t, Transition::Root(Screen::Map(_))),
            "tracking → root to [Home, Map] (the idle-return ride-base normalization), not a stacked Map"
        );
    }

    #[test]
    fn peak_station_stays_available_with_or_without_installed_terrain() {
        let mut state = AppState::new(0, 0, 1.0);

        let mut activity = Activity::new(Mode::Idle);
        let mut settings = Settings::default();
        let mut screen = MenuScreen::new();
        screen.selected = 3;
        let mut cx = test_ctx(&mut state, &mut activity, &mut settings);
        for has_fix in [false, true] {
            cx.state.peak_view_profile = has_fix.then_some(PEAK_PROFILE);
            cx.state.user_fix = has_fix.then_some(obc_ports::Fix { lat: 0, lon: 0, course: None, speed_mps: None });
            let Transition::Push(Screen::PeakView(mut peak)) = screen.handle(Gesture::Press, &mut cx) else {
                panic!("Peak View")
            };
            assert!(peak.tick_timers(0, 240, 320).next_wake_ms.is_some(), "App supplies freshness on entry");
        }
    }
}
