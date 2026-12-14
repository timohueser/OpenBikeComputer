//! Selection, input, and drawing mechanics for action rows on full-screen cards.

use obc_render::Surface;

use crate::input::Gesture;

use super::list;
use super::rows::{draw_guarded_rows, Guard, GuardedRowsGeometry, MenuItem};

/// The screen-level result of one action-row gesture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CardEvent {
    None,
    Dismiss,
    Activate(usize),
}

/// The selected row and the interaction mechanics for a card's action list.
#[derive(Debug, Default)]
pub(crate) struct ActionRows {
    selected: usize,
}

impl ActionRows {
    pub(crate) const fn new(initial_selected: usize) -> Self {
        ActionRows { selected: initial_selected }
    }

    /// Apply one gesture. `guards` tells which rows need a hold instead of a press.
    pub(crate) fn handle(&mut self, gesture: Gesture, guards: &[Guard]) -> CardEvent {
        if guards.is_empty() {
            return if matches!(gesture, Gesture::Back) { CardEvent::Dismiss } else { CardEvent::None };
        }

        match gesture {
            Gesture::Step(n) => {
                self.selected = list::step_selection(self.selected, n, guards.len());
                CardEvent::None
            }
            Gesture::Back => CardEvent::Dismiss,
            Gesture::Press if !self.selection_is_guarded(guards) => CardEvent::Activate(self.selected),
            Gesture::Hold if self.selection_is_guarded(guards) => CardEvent::Activate(self.selected),
            _ => CardEvent::None,
        }
    }

    pub(crate) fn selected(&self) -> usize {
        self.selected
    }

    /// Whether the selected row requires a hold.
    pub(crate) fn selection_is_guarded(&self, guards: &[Guard]) -> bool {
        guards.get(self.selected).is_some_and(|g| g.needs_hold())
    }

    pub(crate) fn draw(
        &self,
        cv: &mut impl Surface,
        items: &[MenuItem],
        hold_progress: f32,
        geometry: GuardedRowsGeometry,
    ) {
        draw_guarded_rows(cv, items, self.selected, hold_progress, geometry);
    }
}
