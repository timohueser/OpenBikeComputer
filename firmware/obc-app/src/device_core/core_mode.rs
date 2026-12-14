//! `CoreMode`: the one owner of what heavy work may run now, and what the rider is looking at.
//!
//! Three levels and nothing else. Two say a planner run holds the scratch arena's nav arm (one per
//! [`PlanFamily`]), and one says a bulk transfer holds the store. Everything that asks "is a search
//! live?" reads these levels: the freeze, the two arena proof tokens, and the pass's admission
//! stage.
//!
//! A route search and a map render want the same RAM (the arena's `render ⊥ nav` rule), so while the
//! device recalculates, the map stops. The host skips map redraws and leaves the last frame on
//! glass, [`App::tick`](crate::App::tick) stops advancing route-match progress so the guidance
//! cannot drift away from that frame, and a banner says why. Fixes still record: a freeze pauses the
//! map, never the ride.
//!
//! The freeze is engaged only when the base screen would draw a map. Planning from the menus is an
//! opaque chrome screen that already says the same thing in its own words. The window that needs the
//! freeze is a detour planned over a map base, where Back pops the planning screen while the search
//! still owns the arena.
//!
//! The nav arm is one block, so it stays out until every family that took it is done. A single
//! family tag would have to pick a winner, and every terminal edge fires unconditionally on whatever
//! is live, so a detour's edge would release a freeze a route search is still holding the arm
//! behind.
//!
//! `CoreMode` is plain data inside [`App`](crate::App), taken by `&mut` because the ride loop is the
//! sole switcher. Every level is recomputed from what is true now and never latched.

use crate::arena_gate::{MapQuiesced, TransferReady};
use crate::navigator::PlanFamily;

/// What the device is busy with, as the rider would name it. The ranking decides only what the
/// rider is told; admission reads the levels, because a search and a transfer exclude different
/// things.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModeState {
    Free,
    /// A planner run holds the nav arm.
    Searching,
    /// A bulk transfer holds the store.
    Transferring,
}

/// The three levels: two searches and one transfer.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CoreMode {
    route_search: bool,
    detour_search: bool,
    /// A bulk transfer is streaming into the store: the latest level reported, never a count.
    transferring: bool,
}

impl CoreMode {
    pub(crate) const fn new() -> CoreMode {
        CoreMode { route_search: false, detour_search: false, transferring: false }
    }

    fn slot(&mut self, family: PlanFamily) -> &mut bool {
        match family {
            PlanFamily::Route => &mut self.route_search,
            PlanFamily::Detour => &mut self.detour_search,
        }
    }

    /// An executor took `family`'s planner operation: the search holds the nav arm from now on.
    /// Returns whether this changed whether any search is live at all. Written only from
    /// [`NavigatorMachine::next_plan_effect`](crate::navigator::NavigatorMachine).
    pub(crate) fn search_started(&mut self, family: PlanFamily) -> bool {
        let was = self.searching();
        *self.slot(family) = true;
        !was
    }

    /// A `family` planner run is over — answered, failed, or its cancellation reached the executor.
    /// Returns whether that ended the last live search. Idempotent, because several of those edges
    /// legitimately land for one run, and it never touches the other family.
    pub(crate) fn search_ended(&mut self, family: PlanFamily) -> bool {
        let was = self.searching();
        *self.slot(family) = false;
        was && !self.searching()
    }

    /// Whether a planner run holds the nav arm at all, including a menu plan where no freeze is
    /// engaged. Deliberately the union of the two families.
    pub(crate) fn searching(&self) -> bool {
        self.route_search || self.detour_search
    }

    /// A bulk transfer started or ended. Written only from
    /// [`App::set_map_transfer`](crate::App::set_map_transfer) and from the pass's fact stage: two
    /// reports of the same fact, and the newest one is the truth.
    pub(crate) fn note_transfer(&mut self, streaming: bool) {
        self.transferring = streaming;
    }

    /// What the rider is looking at. A search outranks a transfer: it is the shorter, more
    /// urgent-looking wait, and it is the one with a banner.
    pub(crate) fn state(&self) -> ModeState {
        if self.searching() {
            ModeState::Searching
        } else if self.transferring {
            ModeState::Transferring
        } else {
            ModeState::Free
        }
    }

    /// Whether a new heavy operation may start. Reads the levels, not [`state`](CoreMode::state): a
    /// search and a transfer each exclude heavy work on their own, so the ranking must not be able
    /// to hide one behind the other.
    pub(crate) fn admits_heavy(&self) -> bool {
        !self.searching() && !self.transferring
    }

    /// Whether the freeze is engaged: a live search and a base screen that would draw a map.
    pub(crate) fn frozen(&self, base_draws_map: bool) -> bool {
        self.searching() && base_draws_map
    }

    /// Mint the proof that the map plane will not draw this pass, or `None` when it still would.
    /// Two ways to be quiesced: menu planning happens on a chrome base, with no map underneath to
    /// freeze, and a mid-ride detour plan happens over a map base, where the freeze makes the second
    /// case as safe as the first.
    pub(crate) fn nav_precondition(&self, base_draws_map: bool) -> Option<MapQuiesced> {
        (self.frozen(base_draws_map) || !base_draws_map).then(MapQuiesced::mint)
    }

    /// Mint the proof that a cable upload may take the arena — its transfer screen is up (`render ⊥
    /// usb`) and no search holds the nav arm (`nav ⊥ usb`), or `None`.
    pub(crate) fn usb_precondition(&self, transfer_card_up: bool) -> Option<TransferReady> {
        (transfer_card_up && !self.searching()).then(TransferReady::mint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every terminal edge fires unconditionally on whatever is live, so one shared level would let
    /// a detour's edge release a freeze a route search is still holding the nav arm behind.
    #[test]
    fn a_search_is_released_only_by_its_own_familys_terminal_edge() {
        let mut m = CoreMode::new();
        m.search_started(PlanFamily::Route);
        assert!(!m.search_ended(PlanFamily::Detour), "a detour terminal edge is not this run's");
        assert!(m.searching(), "the route search still holds the arm");
        assert!(m.frozen(true), "…so the map stays frozen");
        assert!(m.search_ended(PlanFamily::Route), "only its own answer releases it");
        assert!(!m.searching());

        // And the mirror image.
        m.search_started(PlanFamily::Detour);
        assert!(!m.search_ended(PlanFamily::Route));
        assert!(m.frozen(true));
        assert!(m.search_ended(PlanFamily::Detour));
        assert!(!m.frozen(true));
    }

    /// Two runs live at once is reachable, and the arm is one block, so the freeze must hold until
    /// the last of them is done rather than the first.
    #[test]
    fn the_freeze_outlives_the_first_of_two_live_runs() {
        let mut m = CoreMode::new();
        assert!(m.search_started(PlanFamily::Route));
        assert!(!m.search_started(PlanFamily::Detour), "already live: not a fresh engaging edge");
        assert!(!m.search_ended(PlanFamily::Route), "one down, one to go — not the releasing edge");
        assert!(m.searching());
        assert!(m.search_ended(PlanFamily::Detour), "the last one out releases the freeze");
        assert!(!m.searching());
    }

    /// The two levels are independent: a transfer teardown never releases a search, and an answer
    /// never ends a transfer.
    #[test]
    fn a_streaming_transfer_withdraws_heavy_work_and_the_two_levels_are_independent() {
        let mut m = CoreMode::new();
        m.note_transfer(true);
        assert!(!m.admits_heavy(), "no reroute while docked-transferring");
        assert!(!m.frozen(true), "…but a transfer is not a freeze: the map plane is the card's");

        m.search_started(PlanFamily::Route);
        m.note_transfer(false); // the transfer concludes mid-search
        assert!(m.searching(), "the search is untouched by a transfer ending");
        assert!(!m.admits_heavy());

        m.note_transfer(true);
        assert!(m.search_ended(PlanFamily::Route), "and the answer releases only the search");
        assert!(!m.admits_heavy(), "the transfer still holds the store");
        m.note_transfer(false);
        assert!(m.admits_heavy());
    }

    /// The proof tokens are the gate, and `CoreMode` is their only mint. Pin which levels mint one.
    #[test]
    fn the_arena_proofs_can_only_be_minted_from_the_levels() {
        let mut m = CoreMode::new();
        assert!(m.nav_precondition(false).is_some(), "menu planning: chrome base, no map to freeze");
        assert!(
            m.nav_precondition(true).is_none(),
            "a map base with no search is the regression: the search would eat the scratch the next frame renders from"
        );
        assert!(m.usb_precondition(true).is_some(), "a visible transfer, nothing searching");
        assert!(m.usb_precondition(false).is_none(), "no transfer screen up: the map plane still owns the glass");

        m.search_started(PlanFamily::Detour);
        assert!(m.nav_precondition(true).is_some(), "mid-ride detour: map base, freeze engaged");
        assert!(m.usb_precondition(true).is_none(), "and the cable waits for the search — `nav ⊥ usb`");
    }
}
