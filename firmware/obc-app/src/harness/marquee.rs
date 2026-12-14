//! The marquee at the runtime seam: a frame's draw names the one long text to scroll, the render
//! adopts it and arms its first step, the pass steps it on the clock inside the text row's region,
//! and a frame that stops asking stops it.

use embedded_graphics::prelude::Point;

use obc_render::text::Font;

use crate::harness::support::{build_min_obcm, render, Frames};
use crate::screen::vocab::chrome::TITLE_BAR_H;
use crate::screen::vocab::marquee::{Marquee, HEAD_REST_MS, STEP_MS};
use crate::screen::{Screen, TripDeleteScreen};
use crate::{App, AppState};

#[test]
fn a_long_name_scrolls_inside_its_row_and_stops_when_the_screen_leaves() {
    let bytes = build_min_obcm(1);
    let mut app = App::new_idle(AppState::new(0, 0, 1.0));
    let mut frames = Frames::new();
    // 29 characters: the confirm card's second name line scrolls the 17 after "Fontaine du".
    let _ = app.ui.stack.push(Screen::TripDelete(TripDeleteScreen::new(7, "Fontaine du Mont Ventoux Loop")));
    frames.idle(&mut app, 0);
    let planned = app.ui.next_wake_ms;

    let head = render(&mut app, &bytes, 240, 320);
    assert_eq!(
        app.ui.next_wake_ms,
        Some(planned.map_or(HEAD_REST_MS, |w| w.min(HEAD_REST_MS))),
        "the render that names the scroll arms its first step"
    );

    let dirty = frames.idle(&mut app, HEAD_REST_MS);
    let cap = TITLE_BAR_H + 36;
    let name_row =
        obc_render::rect(45, cap - Font::Label.cap_top() as i32, 240 - 14 - 45, Font::Label.line_height() as i32);
    assert!(dirty.map, "the first step is a repaint");
    assert_eq!(dirty.region, Some(name_row), "clipped to the name's text row");
    assert_eq!(app.ui.next_wake_ms, Some(STEP_MS), "the next step is armed");

    let stepped = render(&mut app, &bytes, 240, 320);
    let mut moved = 0;
    for y in 0..320 {
        for x in 0..240 {
            if head.get(x, y) != stepped.get(x, y) {
                assert!(name_row.contains(Point::new(x, y)), "a pixel changed outside the promised row at ({x}, {y})");
                moved += 1;
            }
        }
    }
    assert!(moved > 0, "the name moved by one character");

    let _ = app.ui.stack.pop();
    frames.idle(&mut app, HEAD_REST_MS + STEP_MS);
    render(&mut app, &bytes, 240, 320);
    assert_eq!(app.ui.marquee, Marquee::default(), "a frame that asks for nothing stops the marquee");
    frames.idle(&mut app, HEAD_REST_MS + 2 * STEP_MS);
    assert_ne!(app.ui.next_wake_ms, Some(STEP_MS), "and nothing wakes for it");
}
