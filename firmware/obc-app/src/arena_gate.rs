//! Who owns the scratch arena, and what each claimant must prove first.
//!
//! The board time-shares one RAM block between arms that are never live together: the per-frame
//! render scratch, the nav block, the USB staging buffer, the panorama cache and the photo decoder.
//! The union itself is device-only, in the board crate's `arena.rs`. Who may hold it, and when, is
//! plain bookkeeping, and it lives here because the board crate has no test harness in CI.
//!
//! Three product rules make the arms disjoint, and each is a gate on the claim that needs it: the
//! map does not redraw while a planner run is live ([`MapQuiesced`]); a map upload shows the
//! transfer screen and not the map; and no route search runs while the cable owns the upload
//! scratch (the last two are [`TransferReady`]). A gate that is merely documented is a gate that
//! gets skipped, so each precondition is a token
//! [`CoreMode`](crate::device_core::core_mode::CoreMode) mints: [`claim_nav`](ArenaGate::claim_nav)
//! cannot even be called without evidence that the map plane is quiesced.
//!
//! [`ArenaGate`] takes `&mut self` because the ride loop is the sole owner-switcher: the USB plane
//! never claims directly, it raises a request the loop grants between frames. Guards are `!Send`
//! and are never held across an `.await` where another claimant could run. A second switcher would
//! make this an `AtomicU8` compare-exchange, and the `&mut` is what makes skipping that a compile
//! error rather than a race to debug.
//!
//! Durable state lives outside the arena. The photo decoder may resume only when
//! `ArenaInit::Skippable` proves that no other arm used its bytes. Otherwise it restarts from the
//! selected source and clears the photo rectangle.

/// Which arm currently owns the arena.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ArenaOwner {
    /// Nobody holds a reference; any claimant may take the arena.
    #[default]
    None,
    /// The per-frame render scratch, held for the span of one map render.
    Render,
    /// The nav block, held for a whole search (many frames).
    Nav,
    /// The USB write-combining buffer, held for one map upload.
    Usb,
    /// Runtime panorama and terrain cache, held while Peak View is open.
    PeakView,
    /// Incremental photo decoder, borrowed for one bounded preparation step.
    Photo,
    /// Disposable POI search cache while the opaque Ahead screen is active.
    Places,
}

/// Why a claim (or a release) was refused. The board maps this to a debug `panic!` and a release
/// `Err` — loud, never silent: a wrong-owner access reads another arm's bytes as its own type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArenaError {
    /// Someone else holds the arena. Carries the holder, so the caller can log who: a render frame
    /// refused by a live search is expected, one refused by a transfer is a UI bug.
    Busy(ArenaOwner),
    /// A release naming an arm that does not hold the arena. Carries the actual owner. There is
    /// exactly one owner-switcher, so a mismatched release means the caller lost track of its own
    /// guard.
    NotHeld(ArenaOwner),
}

/// Proof that the map plane will not draw this pass: the precondition on
/// [`claim_nav`](ArenaGate::claim_nav), since the nav arm overwrites the render scratch's bytes.
///
/// It is a token rather than a bool because there are two ways to be quiesced: menu planning runs
/// over an opaque chrome base, and a mid-ride detour plan runs over a map base held by the
/// Recalculating freeze. Both are decided in one place,
/// [`CoreMode::nav_precondition`](crate::device_core::core_mode::CoreMode).
#[derive(Debug, Clone, Copy)]
pub struct MapQuiesced(());

impl MapQuiesced {
    /// The mint, crate-private so [`CoreMode`](crate::device_core::core_mode::CoreMode) is the
    /// only thing that decides when.
    pub(crate) const fn mint() -> MapQuiesced {
        MapQuiesced(())
    }
}

/// Proof that a cable upload may take the arena: its transfer screen is up (`render ⊥ usb`) and no
/// route search holds the nav arm (`nav ⊥ usb`).
#[derive(Debug, Clone, Copy)]
pub struct TransferReady(());

impl TransferReady {
    /// The mint, crate-private for the same reason [`MapQuiesced::mint`] is.
    pub(crate) const fn mint() -> TransferReady {
        TransferReady(())
    }

    /// The one named escape: the card-recovery USB boot path, where no ride loop, no renderer and
    /// no planner exist. The two facts the mint would check are true by the absence of the code
    /// that could falsify them.
    pub const fn recovery_boot() -> TransferReady {
        TransferReady(())
    }
}

/// Whether a successful claim must initialize the block in place before anything reads it.
///
/// Each claim writes the block's bytes into its own arm's valid state first, because the bytes it
/// inherits are the previous arm's, and a `heapless::Vec` whose `len` is a stale A\* node count
/// would read past its own contents. The exception is worth a type: when the previous claimant was
/// the same arm, the bytes are already that arm's valid state, and re-initializing is a ~117 KB
/// `memset` per map frame for nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArenaInit {
    /// The block is another arm's (or boot garbage, on the first-ever claim): initialize it.
    Required,
    /// The block already holds this arm's initialized state: the last claimant was this same arm
    /// and gave it back intact. Render scratch can be reused; photo work can resume.
    Skippable,
}

/// The arena's owner state machine: idle, or held by exactly one arm, plus which arm the block's
/// bytes were last initialized as. It holds no memory and hands out no references; the board pairs
/// it with the union and turns each successful claim into a guard whose `Drop` calls
/// [`release`](Self::release).
#[derive(Debug, Default)]
pub struct ArenaGate {
    owner: ArenaOwner,
    /// Which arm the block's bytes are currently set up as, not who holds it (`owner` is `None`
    /// between every two claims). This is what makes [`ArenaInit::Skippable`] decidable.
    initialized_as: ArenaOwner,
}

impl ArenaGate {
    pub const fn new() -> ArenaGate {
        ArenaGate { owner: ArenaOwner::None, initialized_as: ArenaOwner::None }
    }

    pub fn owner(&self) -> ArenaOwner {
        self.owner
    }

    /// Claim disposable search work; reuse only while no other arm overwrites it.
    pub fn claim_places(&mut self) -> Result<ArenaInit, ArenaError> {
        self.take(ArenaOwner::Places)
    }

    /// Claim one bounded photo step. Resume only if no other arm has used the bytes.
    pub fn claim_photo(&mut self) -> Result<ArenaInit, ArenaError> {
        self.take(ArenaOwner::Photo)
    }

    /// Claim the arena for a map render, for the span of that render only.
    ///
    /// The only precondition is that the arena is free, which is the whole exclusion: a live search
    /// or a live transfer is the holder. A search claims [`Nav`](ArenaOwner::Nav) for its whole
    /// duration, not per step, so a frame that would draw a map while either runs is refused here
    /// rather than silently reading a half-written A* table as span records. A refusal is not a
    /// crash: the host skips the map redraw for that pass and tries again next frame.
    ///
    /// Returns whether the scratch must be re-initialized ([`ArenaInit`]). This is the one arm that
    /// can skip it, because a render span leaves behind a fully valid `RenderScratch`. Frames
    /// follow frames, so on the dominant path the map pays no `memset` at all.
    pub fn claim_render(&mut self) -> Result<ArenaInit, ArenaError> {
        self.take(ArenaOwner::Render)
    }

    /// Claim the arena for a route search, for the whole search.
    ///
    /// Requires [`MapQuiesced`]: the map plane must already have stopped drawing before the nav arm
    /// overwrites the render scratch. The token is minted from state that is already true, never as
    /// a side effect of claiming.
    ///
    /// No [`ArenaInit`]: the nav arm re-initializes unconditionally. Two searches back to back
    /// would report `Skippable`, and it would be wrong, because the block would hold the previous
    /// search's A\* table and its finished planner.
    pub fn claim_nav(&mut self, _map_quiesced: MapQuiesced) -> Result<(), ArenaError> {
        self.take(ArenaOwner::Nav).map(|_| ())
    }

    /// Claim the write-combining arm for a whole USB map upload.
    pub fn claim_usb(&mut self, _ready: TransferReady) -> Result<(), ArenaError> {
        self.take(ArenaOwner::Usb).map(|_| ())
    }

    /// Claim the panorama arm while its opaque screen owns the display.
    pub fn claim_peak_view(&mut self) -> Result<(), ArenaError> {
        self.take(ArenaOwner::PeakView).map(|_| ())
    }

    /// Release the arena, only from the arm that holds it. Releasing anything else is an
    /// [`ArenaError::NotHeld`], because with one owner-switcher there is no benign reason for it.
    pub fn release(&mut self, owner: ArenaOwner) -> Result<(), ArenaError> {
        if owner == ArenaOwner::None || self.owner != owner {
            return Err(ArenaError::NotHeld(self.owner));
        }
        self.owner = ArenaOwner::None;
        Ok(())
    }

    /// The one transition: idle → `owner`, or `Busy(holder)`. A claimant re-claiming what it
    /// already holds is refused too: an arm may re-initialize in place on claim, so a double-claim
    /// would reset a buffer someone upstack is mid-way through.
    fn take(&mut self, owner: ArenaOwner) -> Result<ArenaInit, ArenaError> {
        if self.owner != ArenaOwner::None {
            return Err(ArenaError::Busy(self.owner));
        }
        self.owner = owner;
        let init = if core::mem::replace(&mut self.initialized_as, owner) == owner {
            ArenaInit::Skippable
        } else {
            ArenaInit::Required
        };
        Ok(init)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panorama_excludes_other_arms_and_invalidates_render_scratch() {
        let mut gate = ArenaGate::new();
        gate.claim_render().unwrap();
        assert_eq!(gate.claim_peak_view(), Err(ArenaError::Busy(ArenaOwner::Render)));
        gate.release(ArenaOwner::Render).unwrap();
        gate.claim_peak_view().unwrap();
        assert_eq!(gate.claim_render(), Err(ArenaError::Busy(ArenaOwner::PeakView)));
        assert_eq!(gate.claim_nav(MapQuiesced::mint()), Err(ArenaError::Busy(ArenaOwner::PeakView)));
        assert_eq!(gate.claim_usb(TransferReady::mint()), Err(ArenaError::Busy(ArenaOwner::PeakView)));
        gate.release(ArenaOwner::PeakView).unwrap();
        assert_eq!(gate.claim_render(), Ok(ArenaInit::Required));
    }

    #[test]
    fn a_fresh_gate_is_idle_and_a_render_may_take_it() {
        let mut gate = ArenaGate::new();
        assert!(gate.owner() == ArenaOwner::None);
        assert_eq!(gate.owner(), ArenaOwner::None);

        assert_eq!(gate.claim_render(), Ok(ArenaInit::Required));
        assert_eq!(gate.owner(), ArenaOwner::Render);
        assert!(gate.owner() != ArenaOwner::None);

        assert_eq!(gate.release(ArenaOwner::Render), Ok(()));
        assert!(gate.owner() == ArenaOwner::None, "the render span ends and the arena is dead again");
    }

    /// A search holds the nav arm across many frames, and the ride loop keeps producing frames.
    /// Without this refusal the next map frame would collect spans into the planner's live A* table.
    #[test]
    fn a_live_search_refuses_every_render_claim_until_it_finishes() {
        let mut gate = ArenaGate::new();
        let proof = MapQuiesced::mint();
        assert_eq!(gate.claim_nav(proof), Ok(()));

        for _ in 0..3 {
            assert_eq!(gate.claim_render(), Err(ArenaError::Busy(ArenaOwner::Nav)), "the frame skips its map redraw");
        }
        assert_eq!(gate.owner(), ArenaOwner::Nav, "and the refusal left the search untouched");

        assert_eq!(gate.release(ArenaOwner::Nav), Ok(()));
        assert_eq!(gate.claim_render(), Ok(ArenaInit::Required), "the frame after the answer renders normally");
    }

    #[test]
    fn usb_stage_requires_a_visible_transfer_and_excludes_render_and_nav() {
        let ready = TransferReady::mint();
        let mut gate = ArenaGate::new();
        assert_eq!(gate.claim_usb(ready), Ok(()));
        assert_eq!(gate.claim_render(), Err(ArenaError::Busy(ArenaOwner::Usb)));
        let quiet = MapQuiesced::mint();
        assert_eq!(gate.claim_nav(quiet), Err(ArenaError::Busy(ArenaOwner::Usb)));
        assert_eq!(gate.release(ArenaOwner::Usb), Ok(()));
    }

    /// A render span is short but it is still a span: a search that started inside one must wait
    /// for the frame to finish.
    #[test]
    fn a_render_in_progress_refuses_a_search_and_a_transfer() {
        let mut gate = ArenaGate::new();
        assert_eq!(gate.claim_render(), Ok(ArenaInit::Required));

        let quiesced = MapQuiesced::mint();
        assert_eq!(gate.claim_nav(quiesced), Err(ArenaError::Busy(ArenaOwner::Render)));
    }

    /// Every arm re-initializes its buffers in place on claim, so a second claim by the *same* arm
    /// would zero a table its own caller is still filling. Refuse it like any other double-claim.
    #[test]
    fn re_claiming_what_you_already_hold_is_refused_not_a_no_op() {
        let mut gate = ArenaGate::new();
        assert_eq!(gate.claim_render(), Ok(ArenaInit::Required));
        assert_eq!(gate.claim_render(), Err(ArenaError::Busy(ArenaOwner::Render)));
        assert_eq!(gate.owner(), ArenaOwner::Render, "and the first claim still holds");
    }

    /// A wrong release would hand the arena to nobody while the search still reads it. Loud rather
    /// than silent: there is one owner-switcher, so there is no benign mismatched release.
    #[test]
    fn releasing_an_arm_that_does_not_hold_the_arena_is_an_error() {
        let mut gate = ArenaGate::new();
        let proof = MapQuiesced::mint();
        assert_eq!(gate.claim_nav(proof), Ok(()));

        assert_eq!(gate.release(ArenaOwner::Render), Err(ArenaError::NotHeld(ArenaOwner::Nav)));
        assert_eq!(gate.owner(), ArenaOwner::Nav, "the search keeps the arena through both");
        assert_eq!(gate.release(ArenaOwner::Nav), Ok(()));
    }

    #[test]
    fn releasing_an_idle_gate_or_releasing_twice_is_an_error() {
        let mut gate = ArenaGate::new();
        assert_eq!(gate.release(ArenaOwner::Render), Err(ArenaError::NotHeld(ArenaOwner::None)));
        assert_eq!(gate.release(ArenaOwner::None), Err(ArenaError::NotHeld(ArenaOwner::None)), "None is not an arm");

        assert_eq!(gate.claim_render(), Ok(ArenaInit::Required));
        assert_eq!(gate.release(ArenaOwner::Render), Ok(()));
        assert_eq!(gate.release(ArenaOwner::Render), Err(ArenaError::NotHeld(ArenaOwner::None)));
        assert!(gate.owner() == ArenaOwner::None, "and the gate is usable afterwards");
        assert_eq!(gate.claim_render(), Ok(ArenaInit::Skippable), "…still holding the last render's scratch");
    }

    /// The ~117 KB `memset` per map frame this exists to avoid, and the two halves of when skipping
    /// it is safe. A render span hands the block back as a valid `RenderScratch`, so frame after
    /// frame skips the re-init; anything that hands it to another arm makes the next render pay
    /// again. The first-ever claim pays too, which keeps boot garbage from being read as a scratch.
    #[test]
    fn only_a_render_following_a_render_may_skip_the_re_init() {
        let mut gate = ArenaGate::new();
        assert_eq!(gate.claim_render(), Ok(ArenaInit::Required), "the first claim meets .uninit's boot garbage");
        assert_eq!(gate.release(ArenaOwner::Render), Ok(()));
        for _ in 0..5 {
            assert_eq!(gate.claim_render(), Ok(ArenaInit::Skippable), "frame after frame: no memset");
            assert_eq!(gate.release(ArenaOwner::Render), Ok(()));
        }

        assert_eq!(gate.claim_nav(MapQuiesced::mint()), Ok(()));
        assert_eq!(gate.release(ArenaOwner::Nav), Ok(()));
        assert_eq!(gate.claim_render(), Ok(ArenaInit::Required), "the nav arm left its own bytes behind");
        assert_eq!(gate.release(ArenaOwner::Render), Ok(()));
    }

    /// The full ride-loop cycle the on-glass soak walks: frames render, a reroute takes over, the
    /// answer lands, and frames render again.
    #[test]
    fn the_ride_loop_hands_the_arena_around_one_arm_at_a_time() {
        let mut gate = ArenaGate::new();
        for i in 0..2 {
            let init = if i == 0 { ArenaInit::Required } else { ArenaInit::Skippable };
            assert_eq!(gate.claim_render(), Ok(init));
            assert_eq!(gate.release(ArenaOwner::Render), Ok(()));
        }
        assert_eq!(gate.claim_nav(MapQuiesced::mint()), Ok(()));
        assert_eq!(gate.release(ArenaOwner::Nav), Ok(()));
        assert_eq!(gate.claim_render(), Ok(ArenaInit::Required), "the search left its A* table in the block");
        assert_eq!(gate.release(ArenaOwner::Render), Ok(()));
        assert!(gate.owner() == ArenaOwner::None, "every arm gave the arena back");
    }
}

#[cfg(test)]
mod photo_tests {
    use super::*;
    #[test]
    fn photo_resumes_only_after_the_same_arm_and_refuses_live_owners() {
        let mut gate = ArenaGate::new();
        assert_eq!(gate.claim_photo(), Ok(ArenaInit::Required));
        assert_eq!(gate.claim_render(), Err(ArenaError::Busy(ArenaOwner::Photo)));
        gate.release(ArenaOwner::Photo).unwrap();
        assert_eq!(gate.claim_photo(), Ok(ArenaInit::Skippable));
        gate.release(ArenaOwner::Photo).unwrap();
        assert_eq!(gate.claim_render(), Ok(ArenaInit::Required));
        assert_eq!(gate.claim_photo(), Err(ArenaError::Busy(ArenaOwner::Render)));
        gate.release(ArenaOwner::Render).unwrap();
        assert_eq!(gate.claim_photo(), Ok(ArenaInit::Required));
    }
}

#[cfg(test)]
mod places_tests {
    use super::*;
    #[test]
    fn place_work_is_disposable_and_excludes_live_arms() {
        let mut gate = ArenaGate::new();
        assert_eq!(gate.claim_places(), Ok(ArenaInit::Required));
        assert_eq!(gate.claim_render(), Err(ArenaError::Busy(ArenaOwner::Places)));
        gate.release(ArenaOwner::Places).unwrap();
        assert_eq!(gate.claim_places(), Ok(ArenaInit::Skippable));
        gate.release(ArenaOwner::Places).unwrap();
        gate.claim_photo().unwrap();
        assert_eq!(gate.claim_places(), Err(ArenaError::Busy(ArenaOwner::Photo)));
        gate.release(ArenaOwner::Photo).unwrap();
        assert_eq!(gate.claim_places(), Ok(ArenaInit::Required));
    }
}
