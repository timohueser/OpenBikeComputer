//! The popup cards for a route or a trip that arrives over BLE: the idle "ROUTE RECEIVED" prompt,
//! the "TRIP RECEIVED" twin, and the notice on the map for a replaced active route. All are advisory —
//! the object is committed before the prompt — and all auto-close after
//! [`UPLOAD_POPUP_TIMEOUT_MS`](super::UPLOAD_POPUP_TIMEOUT_MS). An object that a rescan removed
//! turns its action row into a self-dismiss, so a card never opens a stranger.

use core::fmt::Write as _;

use embedded_graphics::{draw_target::DrawTarget, prelude::Point};
use obc_render::{
    rect,
    text::{text_width, Font, TextAlign},
    Canvas, Surface,
};

use crate::card_scheduler::CardPermit;
use crate::input::Gesture;
use crate::Msg;

use super::vocab::art::{self, Sign, ROUTE_DOC_SIZE};
use super::vocab::band::TopStroke;
use super::vocab::card::{ActionRows, CardEvent};
use super::vocab::chrome::{
    at_cap, cap_cell, card_check, first_line_and_rest, fit_font, lines_at_caps, title_frame, TITLE_BAR_H,
};
use super::vocab::library::{folded_sheet, folder_sheet, SHEET_TAB_H};
use super::vocab::rows::{draw_guarded_rows, Guard, GuardedRowsGeometry, MenuItem, TEXT_DX};
use super::{
    palette, Ctx, MapScreen, Render, RenderFrame, RouteMenuScreen, RouteOverviewScreen, Screen, ScreenTick, Transition,
    UPLOAD_POPUP_TIMEOUT_MS,
};

/// Whether a popup opened at `opened_ms` has outlived its auto-close window. Wrap-safe.
pub(crate) fn popup_expired(opened_ms: u32, now_ms: u32) -> bool {
    now_ms.wrapping_sub(opened_ms) >= UPLOAD_POPUP_TIMEOUT_MS
}

/// The millis until a popup's auto-close is due, so the host arms a timer instead of polling and
/// the timeout fires from warm sleep. Once due, a short retry keeps the host awake for the removal
/// sweep, which a hold can defer a tick.
pub(crate) fn popup_tick(opened_ms: u32, now_ms: u32) -> ScreenTick {
    let elapsed = now_ms.wrapping_sub(opened_ms);
    let next = if elapsed >= UPLOAD_POPUP_TIMEOUT_MS { POPUP_RETRY_MS } else { UPLOAD_POPUP_TIMEOUT_MS - elapsed };
    ScreenTick { changed: false, next_wake_ms: Some(next), region: None }
}

/// Re-poll cadence once a popup is due but not yet removed (a hold deferred the sweep a tick).
const POPUP_RETRY_MS: u32 = 50;

/// The one-line route stats every card in the family shows under the name (`2 km, +76 m`).
pub(crate) fn route_stats(route: &crate::route::RouteSummary) -> heapless::String<24> {
    let mut s = heapless::String::new();
    let _ = write!(s, "{} km, +{} m", route.distance_km, route.climb_m);
    s
}

/// The two option rows (View route / Close); neither is guarded. The primary row opens the Route
/// overview, from where START RIDE is one press away.
const ACTION_GUARDS: [Guard; 2] = [Guard::Press; 2];

const VIEW: usize = 0;

/// The sheet of a received route or trip: its left edge and its top. A route's sheet with its
/// elevation band is [`ROUTE_SHEET_H`] tall, and the band's footprint sits under the stats line.
const SHEET_X: i32 = 13;
const SHEET_TOP: i32 = TITLE_BAR_H + 14;
const ROUTE_SHEET_H: i32 = 167;
const SPARK_DX: i32 = 16;
const SPARK_TOP: i32 = 64;
const SPARK_W: i32 = 180;
const SPARK_H: i32 = 52;
/// A route without a band, and a trip.
const SHORT_SHEET_H: i32 = 112;
const TRIP_SHEET_H: i32 = 154;
/// The cap tops of the lines on a sheet, from the paper's top.
const NAME_CAP: i32 = 10;
const STATS_CAP: i32 = 41;
const TRIP_NAME_CAP: i32 = 21;
/// The room a route sheet's folded corner takes from the text.
const FOLD_ROOM: i32 = 26;
/// The Close button under a sheet: the gap above it and its height.
const CLOSE_GAP: i32 = 12;
const CLOSE_H: i32 = 44;

/// Close under a sheet whose paper ends at `bottom`, focused when the rider's cursor is on row 1.
fn draw_close(cv: &mut impl Surface, rx: &Render, bottom: i32, selected: usize) {
    let geo = GuardedRowsGeometry::panel(rx.w, bottom + CLOSE_GAP, CLOSE_H, 0);
    let items = [MenuItem { label: rx.t(Msg::ExitClose), guard: ACTION_GUARDS[1] }];
    draw_guarded_rows(cv, &items, selected.wrapping_sub(1), rx.hold_progress, geo);
}

/// The idle "ROUTE RECEIVED" prompt. The route identity survives catalog changes.
#[derive(Debug)]
pub struct RouteReceivedScreen {
    route: crate::CatalogObjectId,
    actions: ActionRows,
    /// Map-plane millis when the popup opened: the auto-close anchor.
    opened_ms: u32,
    /// The route's min-max-normalized elevation band, built host-side. `None` for a route with no
    /// elevation; the card then omits the band, rather than draw a flat line.
    elevation: Option<[u8; obc_route::SPARKLINE_BUCKETS]>,
}

impl RouteReceivedScreen {
    /// A prompt for catalog route `route`, opened at `now_ms`.
    pub(crate) fn new(
        _permit: CardPermit,
        route: crate::CatalogObjectId,
        now_ms: u32,
        elevation: Option<[u8; obc_route::SPARKLINE_BUCKETS]>,
    ) -> Self {
        RouteReceivedScreen { route, actions: ActionRows::new(0), opened_ms: now_ms, elevation }
    }

    pub(crate) fn expired(&self, now_ms: u32) -> bool {
        popup_expired(self.opened_ms, now_ms)
    }

    pub(crate) fn tick_timers(&mut self, now_ms: u32) -> ScreenTick {
        popup_tick(self.opened_ms, now_ms)
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match self.actions.handle(g, &ACTION_GUARDS) {
            // A route deleted while the popup was up dismisses, instead of opening a stranger. The
            // advisory popup gives way to the overview, so Back returns to what the card covered.
            CardEvent::Activate(VIEW) if cx.route_available(self.route) => {
                let prev = cx.navigator.replace_active_route(self.route);
                Transition::Replace(Screen::RouteOverview(RouteOverviewScreen::new(self.route, prev)))
            }
            CardEvent::Activate(_) | CardEvent::Dismiss => Transition::Pop,
            CardEvent::None => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);

        title_frame(cv, w, h, rx.t(Msg::RouteReceivedTitle), "");
        let route = rx.route(self.route);
        let band = route.and(self.elevation.as_ref());
        let sheet_h = if band.is_some() { ROUTE_SHEET_H } else { SHORT_SHEET_H };
        let sheet = rect(SHEET_X, SHEET_TOP, w - 2 * SHEET_X, sheet_h);
        let selected = self.actions.selected();
        folded_sheet(cv, sheet, rx.t(Msg::RouteReceivedViewRoute), selected == VIEW);
        let (x, room) = (SHEET_X + TEXT_DX, w - 2 * SHEET_X - TEXT_DX - FOLD_ROOM);
        match route {
            Some(route) => {
                let row = cap_cell(x, SHEET_TOP + NAME_CAP, room, Font::Body);
                let name = rx.marquee.fit(&route.name, room, Font::Body, Some(row));
                at_cap(cv, &name, x, SHEET_TOP + NAME_CAP, Font::Body, TextAlign::Left, INK);
                let stats = route_stats(route);
                at_cap(cv, &stats, x, SHEET_TOP + STATS_CAP, Font::Label, TextAlign::Left, SUBTEXT);
                if let Some(elev) = band {
                    draw_sparkline(cv, SHEET_X + SPARK_DX, SHEET_TOP + SPARK_TOP, SPARK_W, SPARK_H, elev);
                }
            }
            None => {
                let text = rx.t(Msg::RouteReceivedRouteRemoved);
                lines_at_caps(cv, text, x, &[SHEET_TOP + NAME_CAP, SHEET_TOP + STATS_CAP], room, Font::Label, SUBTEXT);
            }
        }
        draw_close(cv, rx, SHEET_TOP + sheet_h, selected);
    }
}

/// Draw the mini elevation sparkline: an olive fill under an amber top stroke, no labels or axis.
/// Each pixel column interpolates between buckets, so the coarse band draws as a smooth line. The
/// card has no `Profile` for [`ElevationBand`](super::vocab::band::ElevationBand), so it draws its
/// own columns, but the top line is the shared [`TopStroke`].
fn draw_sparkline(cv: &mut impl Surface, x0: i32, y_top: i32, w_band: i32, h_band: i32, elev: &[u8]) {
    use palette::*;
    let last = elev.len().saturating_sub(1);
    let y_bot = y_top + h_band;
    let span_px = (w_band - 1).max(1) as f32;
    let mut stroke = TopStroke::default();
    for px in 0..w_band {
        let fb = (px as f32 / span_px) * last as f32;
        let i = fb as usize;
        let frac = fb - i as f32;
        let a = elev[i] as f32;
        let b = elev[(i + 1).min(last)] as f32;
        let v = a + (b - a) * frac; // 0..=255
        let top_y = y_bot - (v / 255.0 * h_band as f32) as i32;
        let x = x0 + px;
        cv.vline(x, top_y, y_bot - top_y + 1, 1, PARCHMENT_SHADE);
        stroke.column(cv, x, top_y, AMBER);
    }
}

/// The "TRIP RECEIVED" prompt, the trip twin of [`RouteReceivedScreen`]. A trip always arrives
/// after its member routes, so the replace-not-stack rule leaves the rider this one card instead of
/// a per-route parade. It carries the trip's durable id, because the trip catalog re-resolves in
/// place on a rescan.
#[derive(Debug)]
pub struct TripReceivedScreen {
    trip_id: crate::CatalogObjectId,
    actions: ActionRows,
    /// Map-plane millis when the popup opened: the auto-close anchor.
    opened_ms: u32,
}

impl TripReceivedScreen {
    /// A prompt for the trip with durable id `trip_id`, opened at `now_ms`.
    pub(crate) fn new(_permit: CardPermit, trip_id: crate::CatalogObjectId, now_ms: u32) -> Self {
        TripReceivedScreen { trip_id, actions: ActionRows::new(0), opened_ms: now_ms }
    }

    pub(crate) fn expired(&self, now_ms: u32) -> bool {
        popup_expired(self.opened_ms, now_ms)
    }

    pub(crate) fn tick_timers(&mut self, now_ms: u32) -> ScreenTick {
        popup_tick(self.opened_ms, now_ms)
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        match self.actions.handle(g, &ACTION_GUARDS) {
            // A trip deleted while the popup was up dismisses, instead of opening an empty
            // stranger. The card gives way to the folder, so Back returns to what it covered.
            CardEvent::Activate(VIEW) => match cx.trips.iter().find(|t| t.id == self.trip_id) {
                Some(t) => {
                    Transition::Replace(Screen::RouteMenu(RouteMenuScreen::trip(t, t.progress_in(cx.trip_progress))))
                }
                None => Transition::Pop,
            },
            CardEvent::Activate(_) | CardEvent::Dismiss => Transition::Pop,
            CardEvent::None => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);

        title_frame(cv, w, h, rx.t(Msg::TripReceivedTitle), "");
        let top = SHEET_TOP + SHEET_TAB_H;
        let sheet = rect(SHEET_X, top, w - 2 * SHEET_X, TRIP_SHEET_H);
        let selected = self.actions.selected();
        folder_sheet(cv, sheet, rx.t(Msg::TripReceivedViewTrip), selected == VIEW);
        let (x, room) = (SHEET_X + TEXT_DX, w - 2 * SHEET_X - TEXT_DX - 2);
        let caps = [top + TRIP_NAME_CAP, top + TRIP_NAME_CAP + 33, top + TRIP_NAME_CAP + 66];
        match rx.trips.iter().find(|t| t.id == self.trip_id) {
            Some(trip) => {
                let row = cap_cell(x, caps[0], room, Font::Body);
                let name = rx.marquee.fit(&trip.name, room, Font::Body, Some(row));
                at_cap(cv, &name, x, caps[0], Font::Body, TextAlign::Left, INK);
                let mut stats: heapless::String<24> = heapless::String::new();
                let _ = write!(stats, "{} km, +{} m", trip.distance_km, trip.climb_m);
                let font = fit_font(&stats, room, &[Font::Label, Font::Caption]);
                at_cap(cv, &stats, x, caps[1], font, TextAlign::Left, SUBTEXT);
                let n = trip.stage_indices.len();
                let word = if n == 1 { rx.t(Msg::TripReceivedRouteOne) } else { rx.t(Msg::TripReceivedRoutes) };
                let mut count: heapless::String<24> = heapless::String::new();
                let _ = write!(count, "{n} {word}");
                at_cap(cv, &count, x, caps[2], Font::Label, TextAlign::Left, INK);
            }
            None => {
                lines_at_caps(cv, rx.t(Msg::TripReceivedTripRemoved), x, &caps[..2], room, Font::Label, SUBTEXT);
            }
        }
        draw_close(cv, rx, top + TRIP_SHEET_H, selected);
    }
}

/// The active-route-replaced notice on the map. It has no options: the new version is already
/// adopted.
#[derive(Debug)]
pub struct RouteUpdatedScreen {
    route: crate::CatalogObjectId,
    /// Map-plane millis the auto-close window starts from: the landing, or the last frozen pass.
    opened_ms: u32,
}

impl RouteUpdatedScreen {
    /// A card for the still-navigated catalog route `route`, opened at `now_ms`.
    pub(crate) fn new(_permit: CardPermit, route: crate::CatalogObjectId, now_ms: u32) -> Self {
        RouteUpdatedScreen { route, opened_ms: now_ms }
    }

    /// Start the auto-close window again at `now_ms`, while the map cannot draw the notice.
    pub(crate) fn restart(&mut self, now_ms: u32) {
        self.opened_ms = now_ms;
    }

    pub(crate) fn expired(&self, now_ms: u32) -> bool {
        popup_expired(self.opened_ms, now_ms)
    }

    pub(crate) fn tick_timers(&mut self, now_ms: u32) -> ScreenTick {
        popup_tick(self.opened_ms, now_ms)
    }

    /// Info-only: any press or Back dismisses the card, and steps are ignored.
    pub fn handle(&mut self, g: Gesture, _cx: &mut Ctx) -> Transition {
        match g {
            Gesture::Press | Gesture::Back => Transition::Pop,
            _ => Transition::None,
        }
    }

    /// The route's name, or the fallback when the route is gone, and the fonts that may set it on
    /// one line. The fallback stays on one line, in Caption when it must.
    fn name<'a>(&self, rx: &'a RenderFrame<'_, '_>) -> (&'a str, &'static [Font]) {
        match rx.route(self.route) {
            Some(route) => (route.name.as_str(), &[Font::Body, Font::Label]),
            None => (rx.t(Msg::RouteReceivedActiveRoute), &[Font::Body, Font::Label, Font::Caption]),
        }
    }

    /// The riding map, and over its foot the notice: the route sheet with the check, the notice,
    /// and the route's name. A name that one line cannot hold takes two Label lines, and the
    /// second scrolls.
    pub fn draw<D, F>(&self, cv: &mut Canvas<D, F>, rx: &mut RenderFrame<'_, '_>)
    where
        D: DrawTarget,
        F: Fn(u16) -> D::Color,
    {
        use palette::*;
        let room = rx.w - 20 - NOTICE_TEXT_DX - 8;
        let (one_line, font) = {
            let (name, fonts) = self.name(rx);
            let font = fit_font(name, room, fonts);
            (text_width(name, font) as i32 <= room, font)
        };
        let h = if one_line { NOTICE_H } else { NOTICE_H + NOTICE_PITCH };
        let card = MapScreen::new().draw_with_notice(cv, rx, h);
        let (x, y) = (card.top_left.x, card.top_left.y);
        cv.round(card, 6, PARCHMENT);
        cv.round_outline(card, 6, INK);
        let (dw, dh) = ROUTE_DOC_SIZE;
        let doc_y = y + (h - dh) / 2;
        art::sign(cv, Sign::RouteDoc, x + 10, doc_y, &[]);
        card_check(cv, Point::new(x + 10 + dw / 2, doc_y + dh * 3 / 5), 9);
        let tx = x + NOTICE_TEXT_DX;
        at_cap(cv, rx.t(Msg::RouteReceivedUpdatedTitle), tx, y + 12, Font::Caption, TextAlign::Left, SUBTEXT);
        let (name, _) = self.name(rx);
        if one_line {
            return at_cap(cv, name, tx, y + NOTICE_NAME_CAP, font, TextAlign::Left, INK);
        }
        let (first, rest) = first_line_and_rest(name, room, Font::Label);
        at_cap(cv, &first, tx, y + NOTICE_NAME_CAP, Font::Label, TextAlign::Left, INK);
        let cap = y + NOTICE_NAME_CAP + NOTICE_PITCH;
        let rest = rx.marquee.fit(rest, room, Font::Label, Some(cap_cell(tx, cap, room, Font::Label)));
        at_cap(cv, &rest, tx, cap, Font::Label, TextAlign::Left, INK);
    }
}

/// The route-updated notice: its height for a one-line name, where its text starts right of the
/// sheet, the name's cap top, and the pitch of a second name line, which the card grows by.
const NOTICE_H: i32 = 65;
const NOTICE_TEXT_DX: i32 = 50;
const NOTICE_NAME_CAP: i32 = 33;
const NOTICE_PITCH: i32 = 19;
