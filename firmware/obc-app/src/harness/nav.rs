//! Route planner screens, cancellation, failure, and clipped redraw contracts.

use embedded_graphics::pixelcolor::Rgb888;
use obc_app::navigator::{NavigatorError, NavigatorOutcome, PlannerWork};
use obc_app::screen::{needle_region, Screen};
use obc_app::{App, AppState, CatalogObjectId, Chord, Gesture, IdleReturn, Mode, NavRequest, RouteSummary, Settings};
use obc_map_scene::BBox;
use obc_ports::{Fix, InputClock};
use obc_reader::{rgb565_to_rgb888, MapCache, MapTables, Reader, SliceSource};
use obc_route::NavError;
use obcm_testkit::{build_poi_map, PoiSpec};

use super::support as common;
use common::{Buf, Planner};

/// The fixture map bbox `(min_lon, min_lat, max_lon, max_lat)` and query point.
const BBOX: (i32, i32, i32, i32) = (7_000_000, 43_000_000, 8_000_000, 44_000_000);
const POS: (i32, i32) = (7_500_000, 43_500_000);
/// The nearest Water POI's coordinate (lon, lat µdeg) — what the confirm's request targets.
const POI: (i32, i32) = (7_500_000, 43_500_500);

/// A map with one named Water POI due north of [`POS`] and one unnamed Campsite (subtype 5 → the
/// "Campsite" fallback label), for the name-fallback path.
fn fixture() -> Vec<u8> {
    let water = vec![PoiSpec { lat: POI.1, lon: POI.0, subtype: 1, name: "Fountain North".into(), payload: 0xFFFF }];
    let campsite = vec![PoiSpec { lat: 43_501_000, lon: 7_500_000, subtype: 5, name: String::new(), payload: 0xFFFF }];
    build_poi_map(BBOX, 512, &[(1, water), (2, campsite)])
}

/// Render one frame against the fixture into `buf` (fills the lazy POI snapshot, like the sim's
/// draw).
fn render_into(app: &mut App, bytes: &[u8], buf: &mut Buf) {
    let cache = MapCache::new();
    let src = SliceSource(bytes);
    let tables = MapTables::parse(&src).expect("valid fixture");
    let reader = Reader::new(&src, &tables, &cache);
    let mut scratch = Box::new(obc_render::RenderScratch::new());
    app.render_frame(Some(&mut scratch), buf, &reader, None, 240.0, 320.0, |c| {
        let (r, g, b) = rgb565_to_rgb888(c);
        Rgb888::new(r, g, b)
    });
}

/// [`render_into`] a throwaway frame, for the tests that only need the render's side effects.
fn render(app: &mut App, bytes: &[u8]) {
    let mut buf = Buf::new(240, 320);
    render_into(app, bytes, &mut buf);
}

/// Set up the category screen, then load the nearest Water detail.
fn open_detail(app: &mut App, bytes: &[u8]) {
    app.state.user_fix = Some(Fix::at(POS.1, POS.0));
    let _ = app.ui.stack.push(Screen::PoiList(crate::screen::PoiListScreen::new(obc_reader::PoiCategory::Water))); // → POI list
    render(app, bytes); // lazy snapshot fills
    app.apply_gesture(Gesture::Press); // → detail
    assert!(matches!(app.top_screen(), Screen::PoiDetail(_)));
    render(app, bytes); // load the schedule before accepting an action
}

/// Admit the ordinary PlanRoute intent from a selected place. The public Visit flow has its own tests.
fn request_route(app: &mut App, host: &mut Planner) -> NavRequest {
    let Screen::PoiDetail(detail) = app.top_screen() else { panic!("detail required") };
    let poi = detail.poi().clone();
    let name = if poi.name.is_empty() {
        obc_formats::obcm::poi_label_of(poi.subtype).unwrap_or("Place")
    } else {
        poi.name.as_str()
    };
    let fix = app.state.user_fix.unwrap();
    assert!(app.debug_start_nav((fix.lon, fix.lat), (poi.lon, poi.lat), name));
    plan_req(app, host).expect("PlanRoute records the one-shot request")
}

/// The route search the pass handed the executor, if it handed one out.
fn plan_req(app: &mut App, host: &mut Planner) -> Option<NavRequest> {
    match host.take_work(app) {
        Some(PlannerWork::Route(req)) => Some(req),
        Some(other) => panic!("this flow plans routes — {other:?}"),
        None => None,
    }
}

/// The executor's terminal answer to the running search.
fn answer(app: &mut App, host: &mut Planner, result: Result<CatalogObjectId, obc_route::NavError>) {
    host.answer(app, |token| match result {
        Ok(route) => NavigatorOutcome::PlanFinished { token, route },
        Err(error) => NavigatorOutcome::Failed { token, error: NavigatorError::Plan(error) },
    });
}

/// Whether DeviceCore asked for the planner workspace back — the rider's cancel, which is what
/// makes the executor abort the search and discard the partial file.
fn took_cancel(app: &mut App, host: &mut Planner) -> bool {
    host.took_release(app)
}

/// A one-route catalog standing in for the rescan after the host wrote `_nav.obcr` — the summary
/// the emitted OBCR would scan to, under durable id 7.
fn nav_catalog(app: &mut App) {
    let mut name = heapless::String::<48>::new();
    let _ = name.push_str("Fountain North");
    let sum = RouteSummary {
        name,
        distance_km: 0,
        climb_m: 0,
        bbox: BBox { min_lon: POS.0, min_lat: POS.1, max_lon: POI.0, max_lat: POI.1 },
        start_lon: POS.0,
        start_lat: POS.1,
    };
    app.set_routes_with_ids(&[sum], &[7]);
}

#[test]
fn confirm_create_records_the_request() {
    let bytes = fixture();
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    let mut host = Planner::default();
    open_detail(&mut app, &bytes);
    let req = request_route(&mut app, &mut host);
    assert_eq!(req.from, POS, "the route starts at the rider's fix");
    assert_eq!(req.to, POI, "…and ends at the POI");
    assert_eq!(req.name(), "Fountain North", "named POIs title the route with their stored name");
    assert!(plan_req(&mut app, &mut host).is_none(), "the request is a one-shot");
}

#[test]
fn unnamed_poi_falls_back_to_the_subtype_label() {
    let bytes = fixture();
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    let mut host = Planner::default();
    app.state.user_fix = Some(Fix::at(POS.1, POS.0));
    let _ = app.ui.stack.push(Screen::PoiList(crate::screen::PoiListScreen::new(obc_reader::PoiCategory::Campsite)));
    render(&mut app, &bytes);
    app.apply_gesture(Gesture::Press); // → detail (the unnamed campsite)
    render(&mut app, &bytes);
    let req = request_route(&mut app, &mut host);
    assert_eq!(req.name(), "Campsite", "an unnamed POI titles the route with its subtype label");
}

#[test]
fn success_activates_and_opens_the_computed_overview() {
    let bytes = fixture();
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    let mut host = Planner::default();
    open_detail(&mut app, &bytes);
    let _req = request_route(&mut app, &mut host);

    // The host's success path: catalog rescanned (the committed nav route under id 7), then the
    // answer — resolved by durable id, exactly like an upload notification.
    nav_catalog(&mut app);
    let _ = app.take_dirty();
    let _ = host.take_render();
    answer(&mut app, &mut host, Ok(7));
    assert!(matches!(app.top_screen(), Screen::RouteOverview(_)), "success swaps the confirm for the overview");
    assert_eq!(app.active_route_index(), Some(0), "the computed route activates for the preview");
    assert!(host.take_render().map, "the swap repaints");

    // Accept from Idle = the normal route start.
    app.apply_gesture(Gesture::Press);
    assert!(matches!(app.top_screen(), Screen::Map(_)), "accept starts the ride");
    assert_eq!(app.mode(), Mode::Riding);
    assert!(app.recording(), "starting from Idle begins a session");
}

#[test]
fn overview_back_restores_the_previous_route_and_returns_to_the_detail() {
    let bytes = fixture();
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    let mut host = Planner::default();
    open_detail(&mut app, &bytes);
    let _req = request_route(&mut app, &mut host);
    nav_catalog(&mut app);
    answer(&mut app, &mut host, Ok(7));
    assert_eq!(app.active_route_index(), Some(0));

    app.apply_gesture(Gesture::Back); // cancel the overview
    assert!(
        matches!(app.top_screen(), Screen::PoiDetail(_)),
        "the overview replaced the confirm, so Back lands on the detail"
    );
    assert_eq!(app.active_route_index(), None, "cancel restores what was loaded before (nothing)");
}

#[test]
fn mid_ride_accept_opens_the_save_swap_prompt() {
    let bytes = fixture();
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    let mut host = Planner::default();
    // Ride first: a tracking session over the (single-entry) catalog.
    nav_catalog(&mut app);
    app.state.user_fix = Some(Fix::at(POS.1, POS.0));
    app.apply_gesture(Gesture::Press); // Home → Menu (Routes selected)
    app.apply_gesture(Gesture::Press); // press Routes → Route menu
    app.apply_gesture(Gesture::Press); // → overview
    app.apply_gesture(Gesture::Press); // → START RIDE
    assert!(app.recording());
    let session = app.ride_session();

    // Mid-ride: the main menu → POIs → detail → confirm → create → (host answers).
    let _ = app.ui.stack.push(Screen::PoiList(crate::screen::PoiListScreen::new(obc_reader::PoiCategory::Water)));
    render(&mut app, &bytes);
    app.apply_gesture(Gesture::Press); // → detail
    render(&mut app, &bytes);
    let _req = request_route(&mut app, &mut host);
    answer(&mut app, &mut host, Ok(7));
    assert!(matches!(app.top_screen(), Screen::RouteOverview(_)));

    // Accept while tracking → the existing save/swap prompt, session untouched.
    app.apply_gesture(Gesture::Press);
    assert!(matches!(app.top_screen(), Screen::RouteSwap(_)), "mid-ride accept opens the save/swap prompt");
    assert_eq!(app.ride_session(), session, "the recording session is untouched until the prompt decides");

    // "Swap route" keeps the session and drops onto the riding Map.
    app.apply_gesture(Gesture::Press);
    assert!(matches!(app.top_screen(), Screen::Map(_)));
    assert_eq!(app.ride_session(), session, "swap keeps the session");
}

#[test]
fn failure_tiers_swap_the_confirm_for_the_right_card() {
    let bytes = fixture();
    // With no distance cap, exhaustion is the range tier: running out of the router's fixed table
    // is the device's honest "too far", so it and only it shows "Too far to route here". A failed
    // map read names the card.
    for err in [NavError::Exhausted, NavError::NoPath, NavError::Read] {
        let tier = format!("{err:?}");
        let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
        common::mount_store(&mut app);
        let mut host = Planner::default();
        open_detail(&mut app, &bytes);
        let _req = request_route(&mut app, &mut host);
        answer(&mut app, &mut host, Err(err));
        match app.top_screen() {
            Screen::NavFail(card) => assert_eq!(card.error(), err),
            _ => panic!("{tier}: failure swaps in the card"),
        }
        assert_eq!(app.active_route_index(), None, "{tier}: nothing activates on failure");
        app.apply_gesture(Gesture::Press);
        assert!(matches!(app.top_screen(), Screen::PoiDetail(_)), "{tier}: any press dismisses to the detail");
    }
}

#[test]
fn unresolvable_id_degrades_to_the_generic_tier() {
    let bytes = fixture();
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    let mut host = Planner::default();
    open_detail(&mut app, &bytes);
    let _req = request_route(&mut app, &mut host);
    // The host claims success under an id the (empty) catalog doesn't hold — a failed rescan.
    answer(&mut app, &mut host, Ok(42));
    assert!(matches!(app.top_screen(), Screen::NavFail(_)), "an unresolvable id is a failure, not a wrong route");
}

#[test]
fn back_on_planning_cancels_cleanly() {
    let bytes = fixture();
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    let mut host = Planner::default();
    open_detail(&mut app, &bytes);
    let _req = request_route(&mut app, &mut host);
    assert!(!took_cancel(&mut app, &mut host), "no cancel recorded yet");

    // Back mid-plan: straight back to the POI detail — no failure card — and the host's
    // cancel one-shot rings so it aborts the plan + discards the partial file.
    app.apply_gesture(Gesture::Back);
    assert!(matches!(app.top_screen(), Screen::PoiDetail(_)), "cancel returns to the detail");
    assert!(took_cancel(&mut app, &mut host), "the cancel one-shot rings for the host");
    assert!(!took_cancel(&mut app, &mut host), "…exactly once");

    // A late answer (defensive: the executor should not answer after an abort) carries the
    // abandoned operation's token, which Navigator no longer holds, so it is dropped.
    nav_catalog(&mut app);
    host.answer_late(&mut app, |token| NavigatorOutcome::PlanFinished { token, route: 7 });
    assert!(matches!(app.top_screen(), Screen::PoiDetail(_)), "a post-cancel answer is dropped");
    assert_eq!(app.active_route_index(), None, "nothing activates after a cancel");
}

/// The spinner's Back is the only way to drop a route search, so a chord that takes the spinner
/// off the stack has to release the search itself. Left running it holds the planner arena and
/// finishes into a computed route the rider never asked to keep.
#[test]
fn the_assistant_chord_cancels_a_search_it_leaves_behind() {
    let bytes = fixture();
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    let mut host = Planner::default();
    open_detail(&mut app, &bytes);
    let _req = request_route(&mut app, &mut host);
    assert!(matches!(app.top_screen(), Screen::NavPlanning(_)), "the search is running under its spinner");

    assert!(app.apply_chord(Chord::Assistant), "the hold opens the Assistant over the search");
    assert!(matches!(app.top_screen(), Screen::Assistant(_)), "…and the spinner is gone");
    assert!(took_cancel(&mut app, &mut host), "the cancel one-shot rings, as it does for Back");

    // The abandoned executor still answers. Navigator no longer holds that token, so nothing
    // activates and no computed route is left behind.
    nav_catalog(&mut app);
    host.answer_late(&mut app, |token| NavigatorOutcome::PlanFinished { token, route: 7 });
    assert_eq!(app.active_route_index(), None, "the late answer activates nothing");
    assert!(matches!(app.top_screen(), Screen::Assistant(_)), "…and lands on no screen");
}

#[test]
fn planning_spinner_throttles_repaints_to_its_cadence() {
    use obc_app::screen::NavPlanningScreen;
    // During a plan the ride loop ticks the screen once per pass, and each claimed repaint costs a
    // render and a push. The spinner must claim `changed` at most once per its 166 ms working
    // cadence, or the repaints starve the plan they decorate. The needle advances by real elapsed
    // time, so a throttled frame shows a larger sweep.
    let mut s = NavPlanningScreen::new("Fountain North");
    let first = s.tick_timers(1_000, 240, 320); // anchors the clocks; nothing elapsed yet
    assert!(!first.changed, "no time elapsed, nothing to repaint");
    assert_eq!(first.next_wake_ms, Some(166), "the spinner keeps its frame cadence armed");
    assert_eq!(first.region, Some(needle_region(240, 320)), "the spinner reports its needle-disc region");

    // 100 ride-loop passes at 8 ms: one claim per ceil(166/8)·8 = 168 ms window, not 100.
    let claims = (1..=100).filter(|i| s.tick_timers(1_000 + i * 8, 240, 320).changed).count();
    assert_eq!(claims, 4, "800 ms / 168 ms");
}

#[test]
fn menu_sweep_repaints_only_the_needle_between_steps() {
    use embedded_graphics::prelude::Point;
    let bytes = fixture();
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    app.apply_gesture(Gesture::Press);
    let mut prev = Buf::new(240, 320);
    render_into(&mut app, &bytes, &mut prev);
    app.take_dirty();
    for i in 0..32 {
        let step = matches!(i, 0 | 4);
        if step {
            app.apply_gesture(Gesture::Step(if i == 0 { 1 } else { -2 }));
        }
        app.advance_animations(InputClock(i * 19));
        let dirty = app.take_dirty();
        let mut frame = Buf::new(240, 320);
        render_into(&mut app, &bytes, &mut frame);
        if step {
            assert!(dirty.map && dirty.region.is_none(), "a step changes the caption and keys");
        } else if dirty.map {
            let region = dirty.region.expect("only the needle moves");
            let mut clipped = Buf::new(240, 320);
            app.set_render_clip(Some(region));
            render_into(&mut app, &bytes, &mut clipped);
            for y in 0..320 {
                for x in 0..240 {
                    let source = if region.contains(Point::new(x, y)) { &clipped } else { &prev };
                    assert_eq!(frame.get(x, y), source.get(x, y), "tick {i} at ({x},{y})");
                }
            }
        } else {
            assert!(frame.px == prev.px, "skipped tick {i} changed pixels");
        }
        prev = frame;
    }
}

#[test]
fn needle_region_covers_the_spin() {
    // The region-scoped repaint's contract: while a plan runs, successive full-repaint frames
    // differ only inside the reported `needle_region`. The on-device repaint clips to that region
    // and discards every write outside it, so a changing pixel out there would go stale on glass.
    use embedded_graphics::prelude::Point;
    let bytes = fixture();
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    let mut host = Planner::default();
    open_detail(&mut app, &bytes);
    let _ = request_route(&mut app, &mut host);
    let region = needle_region(240, 320);

    let mut prev = Buf::new(240, 320);
    app.advance_animations(InputClock(40)); // anchors the spinner clocks (dt = 0: no sweep yet)
    render_into(&mut app, &bytes, &mut prev);
    // Step the spinner through more than a full revolution in odd, cadence-beating increments
    // (81 ms · 20 ≈ 1.6 s ≈ 1.1 revolutions at 240°/s), diffing each frame against the last.
    for i in 1..=20u32 {
        app.advance_animations(InputClock(40 + i * 81));
        let mut cur = Buf::new(240, 320);
        render_into(&mut app, &bytes, &mut cur);
        let mut diffs = 0;
        for y in 0..320 {
            for x in 0..240 {
                if cur.get(x, y) != prev.get(x, y) {
                    assert!(
                        region.contains(Point::new(x, y)),
                        "pixel ({x},{y}) changed outside needle_region at step {i}"
                    );
                    diffs += 1;
                }
            }
        }
        assert!(diffs > 0, "step {i}: the needle must actually have swept (vacuous diff)");
        prev = cur;
    }
}

#[test]
fn clipped_replay_matches_the_full_render_inside_the_region() {
    // The Canvas-level primitive rejection (`App::set_render_clip`): a clipped repaint replayed
    // over the previous frame must be byte-identical to a full render inside the region; outside
    // it the device framebuffer discards writes. Rejection is conservative, only fully-disjoint
    // primitives skip, and a wrongly-rejected straddler would leave stale needle pixels.
    use embedded_graphics::prelude::Point;
    let bytes = fixture();
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    let mut host = Planner::default();
    open_detail(&mut app, &bytes);
    let _ = request_route(&mut app, &mut host);
    let region = needle_region(240, 320);

    app.advance_animations(InputClock(40)); // anchor the spinner clocks
    let mut prev = Buf::new(240, 320);
    render_into(&mut app, &bytes, &mut prev);
    for i in 1..=6u32 {
        app.advance_animations(InputClock(40 + i * 81));
        // The reference: a full render of the current state.
        let mut full = Buf::new(240, 320);
        render_into(&mut app, &bytes, &mut full);
        // The clipped replay over the previous frame (what the device does each spinner tick).
        let mut clipped = Buf::new(240, 320);
        clipped.px.copy_from_slice(&prev.px);
        app.set_render_clip(Some(region));
        render_into(&mut app, &bytes, &mut clipped);
        for y in 0..320 {
            for x in 0..240 {
                if region.contains(Point::new(x, y)) {
                    assert_eq!(
                        clipped.get(x, y),
                        full.get(x, y),
                        "step {i}: clipped replay diverges from the full render at ({x},{y})"
                    );
                }
            }
        }
        prev = full;
    }
}

#[test]
fn a_route_overview_hold_step_repaints_the_delete_row_and_not_the_map() {
    // The board's hold repaint on a static map base: the hold fill names its region, the region
    // lies under the map band, and a render clipped to it leaves every band pixel as the full frame
    // drew it, visits no map chunk, and still moves the fill.
    use embedded_graphics::prelude::Point;
    let bytes = fixture();
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    let mut name = heapless::String::<48>::new();
    let _ = name.push_str("Loop");
    let bbox = BBox { min_lon: 7_490_000, min_lat: 43_490_000, max_lon: 7_510_000, max_lat: 43_510_000 };
    let summary = RouteSummary { name, distance_km: 3, climb_m: 50, bbox, start_lon: 7_490_000, start_lat: 43_490_000 };
    app.set_routes_with_ids(&[summary], &[10]);
    for _ in 0..3 {
        app.apply_gesture(Gesture::Press); // Home → Menu → Routes → the overview
    }
    assert!(matches!(app.top_screen(), Screen::RouteOverview(_)));
    app.set_nav_preview(&[(7_490_000, 43_490_000), (7_500_000, 43_505_000), (7_510_000, 43_500_000)]);
    app.apply_gesture(Gesture::Step(1)); // → the Delete row
    let color = |c| {
        let (r, g, b) = rgb565_to_rgb888(c);
        Rgb888::new(r, g, b)
    };
    let cache = MapCache::new();
    let src = SliceSource(&bytes);
    let tables = MapTables::parse(&src).expect("valid fixture");
    let reader = Reader::new(&src, &tables, &cache);
    let mut scratch = Box::new(obc_render::RenderScratch::new());

    let mut full = Buf::new(240, 320);
    app.render_frame(Some(&mut scratch), &mut full, &reader, None, 240.0, 320.0, color);
    let in_band = |x: i32, y: i32| (5..235).contains(&x) && (38..113).contains(&y);
    let parchment = color(crate::screen::palette::PARCHMENT);
    assert_ne!(full.get(6, 39), parchment, "the full frame draws the map in the band");

    assert!(app.base_draws_map(), "the overview is a map base");
    app.set_hold_progress(0.5, 0.0);
    let region = app.hold_fill_region().expect("a static map base names its hold region");
    assert!(region.top_left.y >= 113, "the Delete row lies under the map band");

    let mut clipped = Buf::new(240, 320);
    clipped.px.copy_from_slice(&full.px);
    app.set_render_clip(Some(region));
    let stats = app.render_frame(Some(&mut scratch), &mut clipped, &reader, None, 240.0, 320.0, color);
    assert_eq!(stats.chunks_visited, 0, "the clipped repaint renders no map");
    let mut filled = 0;
    for y in 0..320 {
        for x in 0..240 {
            if in_band(x, y) {
                assert_eq!(clipped.get(x, y), full.get(x, y), "band pixel ({x},{y}) changed");
            } else if region.contains(Point::new(x, y)) && clipped.get(x, y) != full.get(x, y) {
                filled += 1;
            }
        }
    }
    assert!(filled > 0, "the fill moved inside the Delete row");
}

#[test]
fn planning_region_scopes_take_dirty() {
    // The seam the board's clipped repaint hangs off: a spinner tick's dirt drains as `map: true`
    // with the needle region; any full-frame demand in the same window folds the region away; and
    // before a first frame states the panel size, the spinner abstains.
    let bytes = fixture();
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    // The passes that hand the search out run on this suite's own clock, so the spinner's anchor
    // and the ticks below share one timeline.
    let mut host = Planner::at(1_000);
    open_detail(&mut app, &bytes);
    let _ = request_route(&mut app, &mut host);
    let _ = app.take_dirty(); // drain the navigation's own dirt
    app.advance_animations(InputClock(1_000)); // the spinner's clocks are anchored — nothing fired yet
    assert_eq!(app.take_dirty(), obc_app::Dirty::CLEAN, "the anchoring tick claims nothing");

    app.advance_animations(InputClock(1_166)); // one spinner cadence later: the repaint claim
    let d = app.take_dirty();
    assert!(d.map, "the spinner's claim dirties the map plane");
    assert_eq!(d.region, Some(needle_region(240, 320)), "…scoped to the needle disc");

    // A stack-changing gesture (Back = cancel → pop) in the same window is full-frame dirt: it
    // overrides the region even though a spinner tick also fired.
    app.advance_animations(InputClock(1_340));
    app.apply_gesture(Gesture::Back);
    let d = app.take_dirty();
    assert!(d.map);
    assert_eq!(d.region, None, "full-frame demand folds a tick's region away");

    // No frame rendered yet → panel size unknown → the spinner abstains (full repaint).
    let mut fresh = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    fresh.debug_start_nav(POS, POI, "Bench");
    let _ = fresh.take_dirty();
    fresh.advance_animations(InputClock(100));
    fresh.advance_animations(InputClock(300));
    let d = fresh.take_dirty();
    assert!(d.map, "the spinner still claims its repaint");
    assert_eq!(d.region, None, "…but abstains from a region before the first frame");
}

#[test]
fn overview_after_debug_plan_goes_quiet() {
    // The bench flow: planning pushed over Home (debug_start_nav), answered with a resolvable id
    // → overview. The app must then go quiet: no repaint claims, no short wake.
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    let mut host = Planner::default();
    // Isolate the "spinner leaves no repaint / wake behind" claim from the idle-return wake (which
    // the non-ride overview would otherwise legitimately arm).
    app.set_settings(Settings { idle_return: IdleReturn::Never, ..Settings::default() });
    nav_catalog(&mut app);
    app.debug_start_nav(POS, POI, "Bench");
    assert!(matches!(app.top_screen(), Screen::NavPlanning(_)));
    let _ = plan_req(&mut app, &mut host);
    let _ = app.take_dirty();
    answer(&mut app, &mut host, Ok(7));
    assert!(matches!(app.top_screen(), Screen::RouteOverview(_)), "answer swaps to the overview");
    let _ = app.take_dirty();
    for i in 1..=20u32 {
        app.advance_animations(InputClock(1_000 + i * 107));
        let wake = app.ms_until_next_wake(1_000 + i * 107);
        assert!(
            !app.take_dirty().map && wake.is_none(),
            "pass {i}: overview must be quiet (dirty or wake {wake:?} claimed)"
        );
    }
}

#[test]
fn repeated_debug_requests_stack_one_planning_screen() {
    // The bench host repeats the `N` line against the flaky VCOM; only one planning screen may
    // result, or the host's answer strands the extras spinning forever.
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    let mut host = Planner::default();
    app.set_settings(Settings { idle_return: IdleReturn::Never, ..Settings::default() });
    nav_catalog(&mut app);
    assert!(app.debug_start_nav(POS, POI, "First"));
    let request = plan_req(&mut app, &mut host).expect("the first debug request drains into the active host plan");
    assert_eq!(request.name(), "First");
    assert_eq!(request.from, POS);
    assert_eq!(request.to, POI);
    assert!(!app.debug_start_nav((1, 2), (3, 4), "Replacement"));
    let planning = |app: &App| {
        // Count via the public seam: answering removes exactly the planning screens it finds.
        matches!(app.top_screen(), Screen::NavPlanning(_))
    };
    assert!(planning(&app));
    assert!(plan_req(&mut app, &mut host).is_none(), "the rejected repeat queues no second plan");
    answer(&mut app, &mut host, Ok(7));
    assert!(matches!(app.top_screen(), Screen::RouteOverview(_)), "the answer lands on the one screen");
    let _ = app.take_dirty();
    app.advance_animations(InputClock(2_000));
    assert!(!app.take_dirty().map, "no stranded spinner keeps repainting");
    assert!(app.ms_until_next_wake(2_000).is_none(), "…or holds a short wake armed");
}

/// The shape-preview seam: a successful answer opens the computed overview preview-missing — the
/// host's cue to decimate and hand the ≤ 64-point copy in — and `set_nav_preview` satisfies it. The
/// cue never fires without a computed overview on the stack, and leaving the overview retires it.
#[test]
fn nav_preview_seam_fires_once_per_plan() {
    let bytes = fixture();
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    let mut host = Planner::default();
    assert!(!app.nav_preview_missing(), "no computed overview, no cue");
    open_detail(&mut app, &bytes);
    let _req = request_route(&mut app, &mut host);
    nav_catalog(&mut app);
    answer(&mut app, &mut host, Ok(7));
    assert!(app.nav_preview_missing(), "the fresh overview wants its preview");

    let _ = app.take_dirty();
    app.set_nav_preview(&[(0, 0), (100, 100), (200, 150)]);
    assert!(!app.nav_preview_missing(), "fed once — the cue retires");
    assert!(app.take_dirty().map, "the handed-in preview repaints the overview");

    // Back off the overview: no computed overview up ⇒ no cue, even though the preview is stale.
    app.apply_gesture(Gesture::Back);
    assert!(!app.nav_preview_missing());
}

/// A re-plan clears the previous route's preview: the new overview starts preview-missing again,
/// so a stale shape can never draw under fresh bytes (the same id/index can carry a re-route).
#[test]
fn a_new_plan_starts_preview_less() {
    let bytes = fixture();
    let mut app = App::new_idle(AppState::new(POS.0, POS.1, 0.05));
    common::mount_store(&mut app);
    let mut host = Planner::default();
    open_detail(&mut app, &bytes);
    let _req = request_route(&mut app, &mut host);
    nav_catalog(&mut app);
    answer(&mut app, &mut host, Ok(7));
    app.set_nav_preview(&[(0, 0), (1, 1)]);
    assert!(!app.nav_preview_missing());

    // Back to the detail, plan again (the reserved file is rewritten under the same id).
    app.apply_gesture(Gesture::Back);
    let _req = request_route(&mut app, &mut host);
    answer(&mut app, &mut host, Ok(7));
    assert!(app.nav_preview_missing(), "the re-plan's overview wants a fresh preview");
}
