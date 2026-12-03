//! The confirm dialog for a trip delete, reached by a long press on a trip folder row. The delete
//! cascades: it removes the trip and every route in it, so the dialog lists those routes.
//!
//! The screen holds only the durable object id of the trip, so a catalog rescan that races the
//! confirm cannot retarget it. A completed hold on the Delete row records the request, the host
//! deletes the trip file and its member routes, and the menu regroups on the next scan.

use core::fmt::Write as _;

use obc_render::{
    rect,
    text::{Font, TextAlign},
    Surface,
};

use obc_formats::obcr::NAME_CAP;

use crate::input::Gesture;
use crate::Msg;

use super::vocab::art::{self, Sign};
use super::vocab::card::{ActionRows, CardEvent};
use super::vocab::chrome::{at_cap, first_line_and_rest, title_frame, TITLE_BAR_H};
use super::vocab::marquee;
use super::vocab::rows::{Guard, GuardedRowsGeometry, MenuItem, ROW_X};
use super::{palette, Ctx, Render, Transition};

/// Per-row guard flags: only *Delete trip & routes* is destructive.
const GUARDS: [Guard; 2] = [Guard::HoldLoses, Guard::Press];

const DELETE: usize = 0;
const CANCEL: usize = 1;

#[derive(Debug)]
pub struct TripDeleteScreen {
    /// The durable object id of the trip, which the host drains verbatim.
    trip_id: crate::CatalogObjectId,
    name: heapless::String<NAME_CAP>,
    actions: ActionRows,
}

impl TripDeleteScreen {
    /// A confirm for the trip with durable id `trip_id`. The cursor starts on Cancel, so a second
    /// hold on the way in cannot delete.
    pub fn new(trip_id: crate::CatalogObjectId, name: &str) -> Self {
        let mut n = heapless::String::new();
        let _ = n.push_str(fit_to_cap(name));
        TripDeleteScreen { trip_id, name: n, actions: ActionRows::new(CANCEL) }
    }

    /// True when the highlighted row fills for a hold, which makes the app repaint that fill.
    pub fn selection_is_guarded(&self) -> bool {
        self.actions.selection_is_guarded(&GUARDS)
    }

    pub fn handle(&mut self, g: Gesture, cx: &mut Ctx) -> Transition {
        // Cancel answers a hold as well as a press. Keep this screen-specific rule before the
        // shared controller; unguarded holds are otherwise inert.
        if matches!(g, Gesture::Hold) && !self.actions.selection_is_guarded(&GUARDS) {
            return Transition::Pop;
        }

        match self.actions.handle(g, &GUARDS) {
            CardEvent::Activate(DELETE) => {
                cx.activity.request_trip_delete(self.trip_id);
                Transition::Pop
            }
            CardEvent::Activate(CANCEL) | CardEvent::Dismiss => Transition::Pop,
            CardEvent::Activate(_) | CardEvent::None => Transition::None,
        }
    }

    pub fn draw(&self, cv: &mut impl Surface, rx: &mut Render) {
        use palette::*;
        let (w, h) = (rx.w, rx.h);

        title_frame(cv, w, h, rx.t(Msg::TripDeleteTitle), "");
        art::sign(cv, Sign::Folder, ROW_X + 1, HEAD_CAP + 7, &[INK]);
        let room = w - ROW_X - NAME_X;
        let (first, rest) = first_line_and_rest(&self.name, room, Font::Label);
        at_cap(cv, &first, NAME_X, HEAD_CAP, Font::Label, TextAlign::Left, INK);
        let mut cap = HEAD_CAP;
        if !rest.is_empty() {
            cap += NAME_PITCH;
            let row = rect(NAME_X, cap - Font::Label.cap_top() as i32, room, Font::Label.line_height() as i32);
            let rest = rx.marquee.fit(rest, room, Font::Label, Some(row));
            at_cap(cv, &rest, NAME_X, cap, Font::Label, TextAlign::Left, INK);
        }

        // The routes the delete removes: each local route of the trip once, though stages share one.
        let stages = rx.trips.iter().find(|t| t.id == self.trip_id).map_or(&[][..], |t| &t.stage_indices[..]);
        let mut routes = stages.iter().enumerate().filter(|&(k, i)| !stages[..k].contains(i)).map(|(_, &i)| i);
        let n = routes.clone().count();
        let mut s: heapless::String<40> = heapless::String::new();
        let word = if n == 1 { rx.t(Msg::TripDeleteRoutesOne) } else { rx.t(Msg::TripDeleteRoutes) };
        let _ = write!(s, "{n} {word}");
        cap += COUNT_DY;
        at_cap(cv, &s, ROW_X + 4, cap, Font::Caption, TextAlign::Left, SUBTEXT);
        let tree_top = cap + 19;
        let mut last = cap;
        for _ in 0..LISTED {
            let Some(name) = routes.next().and_then(|i| rx.routes.get(usize::from(i))) else { break };
            last = if last == cap { cap + LIST_DY } else { last + LIST_PITCH };
            cv.hline(TREE_X + 1, last + 7, 7, RULE);
            let name = marquee::fit(&name.name, w - ROW_X - LIST_X, Font::Label);
            at_cap(cv, &name, LIST_X, last, Font::Label, TextAlign::Left, INK);
        }
        let more = n.saturating_sub(LISTED);
        if more > 0 {
            last += LIST_PITCH - 1;
            s.clear();
            let _ = write!(s, "+ {more} {}", rx.t(Msg::TripDeleteMore));
            cv.hline(TREE_X + 1, last + 6, 7, RULE);
            at_cap(cv, &s, LIST_X, last, Font::Caption, TextAlign::Left, SUBTEXT);
        }
        if last > cap {
            cv.vline(TREE_X, tree_top, last + 8 - tree_top, 1, RULE);
        }

        let geo = GuardedRowsGeometry::card(w, h - BUTTONS_UP);
        let items = [
            MenuItem { label: rx.t(Msg::TripDeleteConfirm), guard: GUARDS[0] },
            MenuItem { label: rx.t(Msg::ExitCancel), guard: GUARDS[1] },
        ];
        self.actions.draw(cv, &items, rx.hold_progress, geo);
    }
}

/// The folder's name right of its sign, in up to two lines.
const NAME_X: i32 = 45;
const HEAD_CAP: i32 = TITLE_BAR_H + 14;
const NAME_PITCH: i32 = 22;
/// The count of local routes under the name, then the first routes on a tree under the count.
const COUNT_DY: i32 = 30;
const LISTED: usize = 2;
const LIST_DY: i32 = 27;
const LIST_PITCH: i32 = 24;
const LIST_X: i32 = 38;
const TREE_X: i32 = 20;
/// The two buttons sit at the foot, this far up from the panel's bottom.
const BUTTONS_UP: i32 = 116;

/// The longest prefix of `s` that fits [`NAME_CAP`] bytes and splits no multi-byte character.
fn fit_to_cap(s: &str) -> &str {
    let mut end = s.len().min(NAME_CAP);
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::{Activity, Mode};
    use crate::screen::test_ctx;
    use crate::{AppState, Settings};

    fn run(scr: &mut TripDeleteScreen, act: &mut Activity, g: Gesture) -> Transition {
        let mut st = AppState::new(0, 0, 1.0);
        let mut settings = Settings::default();
        let mut cx = test_ctx(&mut st, act, &mut settings);
        scr.handle(g, &mut cx)
    }

    #[test]
    fn entry_is_not_armed_on_delete() {
        let mut scr = TripDeleteScreen::new(7, "Alpen Traverse");
        assert!(!scr.selection_is_guarded(), "entry selects Cancel — nothing armed");
        let mut act = Activity::new(Mode::Idle);
        let t = run(&mut scr, &mut act, Gesture::Hold);
        assert!(matches!(t, Transition::Pop), "a hold on Cancel cancels (pops)");
        assert_eq!(act.take_trip_delete(), None);
    }

    #[test]
    fn hold_on_delete_records_the_trip_id_and_pops() {
        let mut scr = TripDeleteScreen::new(7, "Alpen Traverse");
        run(&mut scr, &mut Activity::new(Mode::Idle), Gesture::Step(1)); // Cancel → Delete
        assert!(scr.selection_is_guarded(), "the hold fill is live on the Delete row");
        let mut act = Activity::new(Mode::Idle);
        let t = run(&mut scr, &mut act, Gesture::Hold);
        assert!(matches!(t, Transition::Pop), "the delete pops back to the top level");
        assert_eq!(act.take_trip_delete(), Some(7), "records the trip's durable id verbatim");
    }

    #[test]
    fn cancel_pops_without_deleting() {
        let mut scr = TripDeleteScreen::new(7, "Alpen Traverse");
        let mut act = Activity::new(Mode::Idle);
        let t = run(&mut scr, &mut act, Gesture::Press);
        assert!(matches!(t, Transition::Pop));
        assert_eq!(act.take_trip_delete(), None, "Cancel never records a delete");
    }
}
