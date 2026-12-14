//! Active-route state and route-following policy owned by [`NavigatorMachine`](super::NavigatorMachine).

use obc_route::{Climbs, RouteReader, Waypoints};

use super::arrival::Arrival;
use super::NavigatorMachine;
use crate::CatalogObjectId;

/// Where the rider stood on the loaded route when the ride ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RideEnd {
    /// The route's durable object id.
    pub(crate) route: CatalogObjectId,
    pub(crate) progress_m: u32,
    /// The rider had arrived at the route's end.
    pub(crate) arrived: bool,
    /// The rider rode on past the route's end after arriving.
    pub(crate) rode_on: bool,
}

/// A seam re-anchor waiting for the next tick with matching route geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SeamRequest {
    route: CatalogObjectId,
    anchor_m: u32,
}

/// The active route and every visible fact derived from following it. Screens borrow this value
/// from Navigator; they do not read a copied mirror from [`crate::Activity`].
#[derive(Debug, Clone, Copy, Default)]
pub struct RouteState {
    pub(crate) active_route: Option<CatalogObjectId>,
    pub(crate) route_total_m: u32,
    pub(crate) progress_m: u32,
    pub(crate) off_route: bool,
    pub(crate) dist_to_route_m: u32,
    pub(crate) active_climb: Option<usize>,
    pub(crate) next_waypoint: Option<usize>,
    pub(crate) waypoint_count: usize,
    pub(crate) arrival: Arrival,
    seam_request: Option<SeamRequest>,
}

impl RouteState {
    pub(crate) const fn new() -> Self {
        RouteState {
            active_route: None,
            route_total_m: 0,
            progress_m: 0,
            off_route: false,
            dist_to_route_m: 0,
            active_climb: None,
            next_waypoint: None,
            waypoint_count: 0,
            arrival: Arrival::Riding,
            seam_request: None,
        }
    }

    pub(super) fn apply_match(&mut self, result: obc_route::Match) {
        self.progress_m = result.progress_m;
        self.off_route = result.off_route;
        self.dist_to_route_m = result.dist_m;
    }

    fn request_seam(&mut self, route: CatalogObjectId, anchor_m: u32) {
        self.seam_request = Some(SeamRequest { route, anchor_m });
    }

    #[cfg(test)]
    pub(super) fn assert_boot_state(&self) {
        assert!(self.active_route.is_none() && self.active_climb.is_none(), "no active route or climb");
        assert!(self.next_waypoint.is_none() && self.seam_request.is_none(), "no waypoint or seam request");
        assert_eq!(
            (self.route_total_m, self.progress_m, self.dist_to_route_m, self.waypoint_count),
            (0, 0, 0, 0),
            "all route counters start at zero"
        );
        assert!(!self.off_route, "an unloaded route is not off-route");
        assert_eq!(self.arrival, Arrival::Riding, "nothing has arrived");
    }
}

/// Metres before a climb's base the "on climb" state arms. The matched `progress_m` jitters a few
/// metres each fix, so a raw interval lookup would toggle the Climb screen at the base or the
/// summit. Both margins are well under [`obc_route::MIN_LEN`], so two kept climbs' bands cannot
/// overlap.
const CLIMB_ENTER_MARGIN_M: u32 = 50;
/// Metres past a climb's summit the "on climb" state is held before it disarms.
const CLIMB_EXIT_MARGIN_M: u32 = 30;

/// The active-climb hysteresis, as a pure function of the climbs list, the matched progress and the
/// previous active index. While on climb `prev`, hold it until `progress` passes its summit plus
/// [`CLIMB_EXIT_MARGIN_M`]; otherwise arm the first climb whose entry band contains `progress`.
fn resolve_active_climb(climbs: &Climbs, progress: u32, prev: Option<usize>) -> Option<usize> {
    if let Some(i) = prev {
        if let Some(seg) = climbs.as_slice().get(i) {
            if progress >= seg.start_m.saturating_sub(CLIMB_ENTER_MARGIN_M + CLIMB_EXIT_MARGIN_M)
                && progress <= seg.end_m.saturating_add(CLIMB_EXIT_MARGIN_M)
            {
                return Some(i);
            }
        }
    }
    climbs
        .as_slice()
        .iter()
        .position(|c| progress >= c.start_m.saturating_sub(CLIMB_ENTER_MARGIN_M) && progress <= c.end_m)
}

/// Metres a passed waypoint lingers as "next" before the index advances. GPS jitter around a
/// waypoint's position stays inside this band, so the resolved index cannot flap there.
pub(crate) const WAYPOINT_LINGER_M: u32 = 100;

/// The next-waypoint index, as a pure function of the resident table, the matched progress and the
/// previously-resolved index. The next waypoint is the first entry whose linger band is still open.
/// Hold passed waypoints through GPS jitter, but restore them when the rider backtracks.
fn resolve_next_waypoint(wpts: &Waypoints, progress_m: u32, prev: Option<usize>) -> Option<usize> {
    let ahead = wpts.as_slice().iter().position(|w| progress_m < w.dist_along_m.saturating_add(WAYPOINT_LINGER_M));
    match ahead {
        // Past every waypoint's linger — the chip / fields go empty even if one was held.
        None => None,
        // The entry and exit bands differ, so a small progress dip cannot flap the chip.
        Some(a) => match prev {
            Some(p)
                if p > a
                    && p < wpts.len()
                    && progress_m >= wpts.as_slice()[a].dist_along_m.saturating_sub(WAYPOINT_LINGER_M) =>
            {
                Some(p)
            }
            _ => Some(a),
        },
    }
}

impl NavigatorMachine {
    pub(crate) fn route_state(&self) -> &RouteState {
        &self.following
    }

    #[cfg(test)]
    pub(crate) fn route_state_mut(&mut self) -> &mut RouteState {
        &mut self.following
    }

    #[cfg(test)]
    pub(crate) fn pending_seam(&self) -> bool {
        self.following.seam_request.is_some()
    }

    #[cfg(test)]
    pub(crate) fn climb_fill_count(&self) -> u32 {
        self.climb_fill_count
    }

    #[cfg(test)]
    pub(crate) fn cache_keys(&self) -> (Option<CatalogObjectId>, Option<CatalogObjectId>) {
        (self.climbs_route, self.waypoints_route)
    }

    /// Select or clear the active catalog route. Route-keyed caches reconcile on the next tick.
    pub(crate) fn set_active_route(&mut self, route: Option<CatalogObjectId>) {
        if self.select_after_checkpoint(route) {
            self.select_now(route);
        }
    }

    /// Recording recovery suspends guidance without cancelling a saved Assistant journey.
    pub(crate) fn suspend_for_recording_recovery(&mut self) {
        self.following.active_route = None;
    }

    pub(crate) fn replace_active_route(&mut self, route: CatalogObjectId) -> Option<CatalogObjectId> {
        let previous = self.following.active_route;
        self.set_active_route(Some(route));
        previous
    }

    pub(crate) fn request_seam(&mut self, route: CatalogObjectId, anchor_m: u32) {
        self.following.request_seam(route, anchor_m);
    }

    pub(crate) fn profile(&self) -> Option<&obc_route::Profile> {
        self.profile_route.map(|_| &self.profile)
    }

    pub(crate) fn climbs(&self) -> &Climbs {
        &self.climbs
    }

    #[cfg(test)]
    pub(crate) fn climbs_mut(&mut self) -> &mut Climbs {
        &mut self.climbs
    }

    pub(crate) fn climb_profile(&self) -> &obc_route::ClimbProfile {
        &self.climb_profile
    }

    pub(crate) fn waypoints(&self) -> &Waypoints {
        &self.waypoints
    }

    /// Start a fresh route-following pass for a new ride session while keeping the selected route.
    pub(crate) fn reset_ride(&mut self) {
        self.route_match.reset();
        self.ride_end = None;
        self.following.seam_request = None;
        self.following.progress_m = 0;
        self.following.off_route = false;
        self.following.dist_to_route_m = 0;
        self.following.active_climb = None;
        self.following.next_waypoint = None;
        self.following.arrival = Arrival::Riding;
    }

    /// Keep where the rider stands on the loaded route, just before the ride ends and unloads it.
    pub(crate) fn note_ride_end(&mut self) {
        self.ride_end = self.following.active_route.map(|route| RideEnd {
            route,
            progress_m: self.following.progress_m,
            arrived: self.following.arrival.arrived(),
            rode_on: self.following.arrival == Arrival::RodeOn,
        });
    }

    /// Where the rider stood when the ride ended, once.
    pub(crate) fn take_ride_end(&mut self) -> Option<RideEnd> {
        self.ride_end.take()
    }

    /// Discard the matcher's forward-only floor when a ride session opens or closes.
    pub(crate) fn relock_matcher(&mut self) {
        self.route_match.reset();
    }

    /// The once-per-load route sync, run at the top of every tick. Returns whether the map must
    /// repaint. The climbs and waypoints caches build once per load, on the same rule as the
    /// profile: a cache is loaded only when the active route and a reader are both there, and the
    /// build key follows the load. A missing reader therefore shows nothing and retries next tick;
    /// the previous route's climbs and waypoints must not remain visible.
    ///
    /// The matcher follows the navigated route, so a load or a swap re-locks it. The accumulators,
    /// the trail and the pace window follow the ride session, which is Recorder's.
    pub(crate) fn sync_route_state(&mut self, route: Option<&RouteReader>) -> bool {
        let mut dirty = false;
        if self.following.active_route != self.matched_route {
            // Deliberately do NOT clear a pending seam re-anchor here: a detour commit queues it
            // for the *just-adopted* spliced route, so this route-change edge is exactly the tick
            // it must survive into. Stale seams die on the request's own route-key check.
            self.route_match.reset();
            self.matched_route = self.following.active_route;
            self.following.arrival = Arrival::Riding;
            dirty = true; // route load / swap repaints the route line + recenters
        }
        let route_total_before = self.following.route_total_m;
        self.following.route_total_m = route.map_or(0, |r| r.total_distance_m);
        if self.following.route_total_m != route_total_before {
            dirty = true;
        }

        self.refresh_route_profile(route);

        // The route's named waypoints load from the route start; a truncated table is slid forward
        // in `update_next_waypoint`.
        if self.following.active_route != self.waypoints_route {
            let loaded = self.following.active_route.zip(route);
            self.waypoints = loaded.map_or_else(Waypoints::new, |(_, r)| r.load_waypoints(0));
            self.waypoints_route = loaded.map(|(id, _)| id);
            self.waypoints_from_m = 0;
            self.following.next_waypoint = None; // a fresh table — re-derive the next waypoint on the next match
        }
        self.following.waypoint_count = self.waypoints.len();
        if let Some(route) = route {
            dirty |= self.reconcile_visit(route);
        }
        dirty
    }

    /// Snap a fresh fix onto the active route: run the matcher and store the result on
    /// [`RouteState`]. Called once per fresh fix, never on a dropout, so progress is not re-derived
    /// from a stale position. After [`Arrival`] the matcher stands still and progress holds at the
    /// route end. An Assistant visit has its own arrival at its stop, so the route end does not
    /// arrive while one is under way.
    pub(crate) fn match_fix(&mut self, fix: obc_ports::Fix, route: &RouteReader) {
        let at = (fix.lon, fix.lat);
        if self.following.arrival.arrived() {
            self.following.arrival = self.following.arrival.on_fix(at, route, &self.following);
            return;
        }
        let m = self.route_match.update_to(fix.lon, fix.lat, route, self.visit_ceiling().unwrap_or(u32::MAX));
        self.following.apply_match(m);
        self.advance_visit(at, route);
        if self.active_visit() {
            return;
        }
        self.following.arrival = self.following.arrival.on_fix(at, route, &self.following);
        if self.following.arrival.arrived() {
            let end = obc_route::Match { progress_m: route.total_distance_m, off_route: false, dist_m: 0 };
            self.following.apply_match(end);
        }
    }

    /// A fresh fix went unmatched. The Recalculating freeze holds the matcher for the length of a
    /// route search, which is seconds rather than one fix, so arm a one-shot wide re-lock: the tight
    /// on-route window is sized for one fix's travel, and a rider who rode past it would otherwise
    /// come out of the freeze with a false off-route chip and frozen progress.
    pub(crate) fn note_unmatched_fix(&mut self) {
        self.route_match.relock_wide();
    }

    /// Apply a queued seam re-anchor once matching route geometry is available: install matcher
    /// progress and the forward-only floor at the splice seam. A transient `None` reader leaves the
    /// request queued; a route-key mismatch drops it rather than applying the distance to different
    /// geometry.
    pub(crate) fn apply_pending_seam(&mut self, route: Option<&RouteReader>) -> bool {
        let Some(req) = self.following.seam_request else { return false };
        if self.following.active_route != Some(req.route) {
            self.following.seam_request = None;
            return false;
        }
        let Some(route) = route else { return false };
        if let Some(pos) = self.route_match.set_progress_floor(route, req.anchor_m) {
            self.following.seam_request = None;
            self.following.apply_match(obc_route::Match { progress_m: pos.progress_m, off_route: false, dist_m: 0 });
            self.following.active_climb = None;
            self.following.next_waypoint = None;
            true
        } else {
            // A transient decode failure is retryable. Keep both the request and the old visible
            // progress; clearing one without moving the matcher would split the two anchors.
            false
        }
    }

    /// Recompute the active climb from the freshly-matched progress, and refill the resident
    /// [`climb_profile`](NavigatorMachine::climb_profile) only on a new climb entry, never per frame,
    /// because the fill streams the climb's chunks. Returns the `(prev, next)` transition when the
    /// active climb changed.
    ///
    /// Off-route, the matcher freezes `progress_m`, so leaving the route mid-climb keeps the current
    /// climb rather than snapping it away on a frozen cursor.
    pub(crate) fn update_active_climb(&mut self, route: &RouteReader) -> Option<(Option<usize>, Option<usize>)> {
        // Off-route freezes the cursor, so keep whatever climb we were on.
        if self.following.off_route {
            return None;
        }
        let prev = self.following.active_climb;
        let next = resolve_active_climb(&self.climbs, self.following.progress_m, prev);
        if next == prev {
            return None; // unchanged — no refill, no SD read.
        }
        self.following.active_climb = next;
        if let Some(seg) = next.and_then(|i| self.climbs.as_slice().get(i)) {
            self.climb_profile.fill(route, seg);
            #[cfg(test)]
            {
                self.climb_fill_count += 1;
            }
        }
        Some((prev, next))
    }

    /// Recompute the next waypoint and refill a resident window when progress leaves its span.
    /// Off-route fixes freeze both progress and the window.
    pub(crate) fn update_next_waypoint(&mut self, route: &RouteReader) -> bool {
        if self.following.off_route {
            return false;
        }
        let progress = self.following.progress_m;
        let before = progress < self.waypoints_from_m;
        let after = self.waypoints.truncated
            && self
                .waypoints
                .as_slice()
                .last()
                .is_some_and(|w| progress >= w.dist_along_m.saturating_add(WAYPOINT_LINGER_M));
        if before || after {
            // Keep room behind the rider so backward travel does not reload the table every fix.
            self.waypoints_from_m = if before { progress.saturating_sub(1_000) } else { progress };
            self.waypoints = route.load_waypoints(self.waypoints_from_m);
            self.following.next_waypoint = None;
        }
        self.following.waypoint_count = self.waypoints.len();
        let prev = self.following.next_waypoint;
        let next = resolve_next_waypoint(&self.waypoints, self.following.progress_m, prev);
        if next != prev {
            self.following.next_waypoint = next;
            return true;
        }
        false
    }

    /// Load catalog route `route`: activate it, and owe the settings its bike type. Only a rider's
    /// start or swap, and a phone replace of the active route, are loads. A browse preview, a
    /// detour, a visit and a resume change the active route without changing the rider's type.
    pub(crate) fn load_route(&mut self, route: CatalogObjectId) {
        self.set_active_route(Some(route));
        self.bike_type_owed = Some(route);
    }

    /// The active route's bytes were replaced, which is a load of the new bytes.
    pub(crate) fn owe_bike_type(&mut self) {
        self.bike_type_owed = self.following.active_route;
    }

    /// The loaded route's bike type, once per load, as soon as it is active and its reader open.
    /// The index is kept, because a selection can wait behind an Assistant checkpoint.
    pub(crate) fn take_loaded_bike_type(&mut self, route: Option<&RouteReader>) -> Option<crate::settings::BikeType> {
        let route =
            route.filter(|_| self.bike_type_owed.is_some() && self.bike_type_owed == self.following.active_route)?;
        self.bike_type_owed = None;
        Some(route.bike_type())
    }

    /// Build profile and climbs together once per active route. A missing reader clears the keys
    /// and leaves the work pending. Both the tick and draw paths can supply the first reader.
    pub(crate) fn refresh_route_profile(&mut self, route: Option<&RouteReader>) {
        if self.following.active_route != self.profile_route || self.following.active_route != self.climbs_route {
            let loaded = self.following.active_route.zip(route);
            self.climbs =
                loaded.map_or_else(Climbs::new, |(_, r)| r.elevation_profile_and_climbs_into(&mut self.profile));
            self.profile_route = loaded.map(|(id, _)| id);
            self.climbs_route = self.profile_route;
            self.following.active_climb = None;
        }
    }

    /// Drop everything derived from the active route's geometry — matcher lock, elevation profile,
    /// climbs, waypoints and the match-derived readouts in [`RouteState`] — so the next tick and
    /// render re-derive it. A replacement can keep its durable id, so identity alone does not detect
    /// new geometry. The recording session is untouched.
    pub(crate) fn drop_route_derived_state(&mut self) {
        // `reset` also clears any wide re-lock armed by a freeze: an unstarted matcher scans the
        // whole route on its next fix, which is wider still.
        self.route_match.reset();
        self.matched_route = None;
        self.profile_route = None;
        self.climbs = Climbs::new();
        self.climbs_route = None;
        self.following.active_climb = None;
        self.waypoints = Waypoints::new();
        self.waypoints_route = None;
        self.waypoints_from_m = 0;
        self.following.next_waypoint = None;
        self.following.waypoint_count = 0;
        self.following.progress_m = 0;
        self.following.off_route = false;
        self.following.dist_to_route_m = 0;
        self.following.arrival = Arrival::Riding;
        self.following.seam_request = None;
    }

    /// Remove subjects absent from the complete catalog. Surviving identities keep their caches.
    pub(crate) fn retain_routes(&mut self, ids: &[CatalogObjectId]) {
        let retained = |id: &CatalogObjectId| ids.contains(id);
        let old_active = self.following.active_route;
        self.following.active_route = old_active.filter(retained);
        self.ride_end = self.ride_end.filter(|end| retained(&end.route));
        self.following.seam_request = self.following.seam_request.filter(|request| retained(&request.route));
        self.detour_request = self.detour_request.filter(|request| retained(&request.route));
        self.review.preview_route = self.review.preview_route.filter(retained);
        if let super::review::AfterCheckpoint::Select(route) = &mut self.review.after {
            *route = route.filter(retained);
        }
        if old_active.is_some() && self.following.active_route.is_none() {
            self.drop_route_derived_state();
        }
        self.matched_route = self.matched_route.filter(retained);
        self.bike_type_owed = self.bike_type_owed.filter(retained);
        self.profile_route = self.profile_route.filter(retained);
        if self.climbs_route.is_some_and(|id| !retained(&id)) {
            self.climbs = Climbs::new();
            self.following.active_climb = None;
        }
        self.climbs_route = self.climbs_route.filter(retained);
        if self.waypoints_route.is_some_and(|id| !retained(&id)) {
            self.waypoints = Waypoints::new();
            self.waypoints_from_m = 0;
            self.following.next_waypoint = None;
            self.following.waypoint_count = 0;
        }
        self.waypoints_route = self.waypoints_route.filter(retained);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::support::wpts;

    #[test]
    fn route_profile_retries_missing_readers_without_repeating_completed_reads() {
        use core::cell::Cell;
        use obc_formats::io::{ByteSource, Error, SliceSource};

        struct Counted<'a> {
            bytes: &'a [u8],
            reads: Cell<usize>,
        }
        impl ByteSource for Counted<'_> {
            fn read_at(&self, offset: u64, out: &mut [u8]) -> Result<(), Error> {
                self.reads.set(self.reads.get() + 1);
                SliceSource(self.bytes).read_at(offset, out)
            }
            fn len(&self) -> u64 {
                self.bytes.len() as u64
            }
        }
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/sources/sim-grimsel/routes/grimsel-climb.obcr"
        ));
        let source = Counted { bytes, reads: Cell::new(0) };
        let index = obc_route::RouteIndex::read(&source).unwrap();
        let route = RouteReader::new(&index, &source);
        source.reads.set(0);
        let mut navigator = NavigatorMachine::new();

        navigator.set_active_route(Some(0));
        navigator.refresh_route_profile(None);
        assert!(navigator.profile().is_none());
        navigator.refresh_route_profile(Some(&route));
        assert!(navigator.profile().is_some());
        let one_build = source.reads.get();
        assert!(one_build > 0, "the available reader supplies actual geometry");
        navigator.refresh_route_profile(None);
        navigator.refresh_route_profile(Some(&route));
        assert_eq!(source.reads.get(), one_build, "a completed profile is cached");

        navigator.set_active_route(Some(1));
        navigator.refresh_route_profile(None);
        assert!(navigator.profile().is_none(), "the previous route's profile must not remain visible");
        navigator.refresh_route_profile(Some(&route));
        assert!(navigator.profile().is_some());
        assert_eq!(source.reads.get(), 2 * one_build);

        navigator.drop_route_derived_state();
        navigator.refresh_route_profile(None);
        assert!(navigator.profile().is_none());
        navigator.refresh_route_profile(Some(&route));
        assert!(navigator.profile().is_some());
        assert_eq!(source.reads.get(), 3 * one_build, "same-ID replacement still rebuilds");

        navigator.set_active_route(None);
        navigator.refresh_route_profile(Some(&route));
        assert!(navigator.profile().is_none(), "unloading clears the profile even if a reader remains");
        assert_eq!(source.reads.get(), 3 * one_build);
    }

    /// A route change the reader cannot serve must leave no climb and no waypoint from the route
    /// the rider just left, on the frame `App::run_pass` draws.
    #[test]
    fn route_change_without_a_reader_drops_the_previous_climbs_and_waypoints() {
        use obc_formats::io::SliceSource;

        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/sources/sim-grimsel/routes/grimsel-climb.obcr"
        ));
        let source = SliceSource(bytes);
        let index = obc_route::RouteIndex::read(&source).unwrap();
        let route = RouteReader::new(&index, &source);
        let mut navigator = NavigatorMachine::new();

        navigator.set_active_route(Some(0));
        navigator.sync_route_state(Some(&route));
        assert!(!navigator.climbs().is_empty());
        assert_eq!(navigator.cache_keys(), (Some(0), Some(0)));
        navigator.route_state_mut().active_climb = Some(0);
        navigator.route_state_mut().next_waypoint = Some(0);

        navigator.set_active_route(Some(1));
        navigator.sync_route_state(None);
        assert!(navigator.climbs().is_empty(), "the previous route's climbs must not remain visible");
        assert!(navigator.waypoints().is_empty(), "the previous route's waypoints must not remain visible");
        assert_eq!(navigator.cache_keys(), (None, None));
        assert_eq!(navigator.route_state().active_climb, None);
        assert_eq!(navigator.route_state().next_waypoint, None);

        navigator.sync_route_state(Some(&route));
        assert_eq!(navigator.cache_keys(), (Some(1), Some(1)), "the build retries once a reader arrives");
        assert!(!navigator.climbs().is_empty());
    }

    use obc_route::ClimbSeg;

    /// A `ClimbSeg` over `[start_m, end_m]` — the other fields don't affect the interval hysteresis.
    fn seg(start_m: u32, end_m: u32) -> ClimbSeg {
        ClimbSeg {
            start_m,
            end_m,
            base_ele_m: 0,
            top_ele_m: (end_m - start_m) as i16,
            gain_m: (end_m - start_m) as u16,
            avg_grade_pct: 5,
        }
    }

    fn climbs(spans: &[(u32, u32)]) -> Climbs {
        let mut c = Climbs::new();
        for &(s, e) in spans {
            c.0.push(seg(s, e)).unwrap();
        }
        c
    }

    /// Every metre at which `resolve` changes its answer while progress goes from `from` to `to`
    /// one metre at a time, starting from `first`.
    fn transitions(
        from: u32,
        to: u32,
        first: Option<usize>,
        resolve: impl Fn(u32, Option<usize>) -> Option<usize>,
    ) -> Vec<(u32, Option<usize>)> {
        let mut at = first;
        let mut out = Vec::new();
        let mut progress = from;
        loop {
            let next = resolve(progress, at);
            if next != at {
                out.push((progress, next));
                at = next;
            }
            if progress == to {
                return out;
            }
            progress = if from < to { progress + 1 } else { progress - 1 };
        }
    }

    /// A climb arms 50 m before its base and holds to 30 m past its summit, where an adjacent
    /// climb takes over at once. Riding back, it arms at the summit and holds to 80 m before the
    /// base. The distance between the two directions is what keeps jitter from flapping the screen.
    #[test]
    fn the_active_climb_changes_only_at_its_bands_in_both_directions() {
        let cs = climbs(&[(1000, 3000), (3000, 5000), (6000, 8000)]);
        let resolve = |progress, prev| resolve_active_climb(&cs, progress, prev);
        assert_eq!(
            transitions(0, 9000, None, resolve),
            [(950, Some(0)), (3031, Some(1)), (5031, None), (5950, Some(2)), (8031, None)]
        );
        assert_eq!(
            transitions(9000, 0, None, resolve),
            [(8000, Some(2)), (5919, None), (5000, Some(1)), (2919, Some(0)), (919, None)]
        );
        // An index the list no longer has is dropped like any other climb the rider is not on.
        assert_eq!(transitions(0, 949, Some(5), resolve), [(0, None)]);
    }

    /// The next waypoint advances 100 m past each waypoint. Riding back, a passed waypoint returns
    /// only 100 m before the one behind it.
    #[test]
    fn the_next_waypoint_changes_only_at_its_linger_in_both_directions() {
        let w = wpts(&[(1_000, "A"), (2_000, "B"), (3_000, "C")]);
        let resolve = |progress, prev| resolve_next_waypoint(&w, progress, prev);
        assert_eq!(
            transitions(0, 4_000, None, resolve),
            [(0, Some(0)), (1_100, Some(1)), (2_100, Some(2)), (3_100, None)]
        );
        assert_eq!(transitions(4_000, 0, None, resolve), [(3_099, Some(2)), (1_899, Some(1)), (899, Some(0))]);
        // A ride that starts between two waypoints takes the one ahead, and an index past the table
        // is not held.
        assert_eq!(resolve(1_500, None), Some(1));
        assert_eq!(resolve(1_050, Some(3)), Some(0));
        assert_eq!(resolve_next_waypoint(&Waypoints::new(), 0, None), None);
    }

    /// 40 named waypoints 278 m apart on a straight line north. Only a route from the planner
    /// holds this many: the device's own GPX import keeps the first table.
    fn long_route() -> Vec<u8> {
        use crate::harness::support::VecSink;
        use obc_route::{RoutePoint, Waypoint};
        let lat = |k: i32| k * 2_500;
        let points: Vec<_> = (0..=41)
            .map(|k| RoutePoint { lon: 0, lat: lat(k), ele: 0, surface: 0, elevation_incomplete: false })
            .collect();
        let waypoints: Vec<_> = (1..=40)
            .map(|k| {
                let mut name = heapless::String::new();
                name.push_str(&format!("W{k}")).unwrap();
                let at = Waypoint {
                    dist_along_m: 0,
                    lon: 0,
                    lat: lat(k),
                    ele: obc_formats::obcr::WAYPOINT_ELE_NONE,
                    category_id: 0,
                    lateral_offset_m: 0,
                    name,
                    provenance: None,
                };
                (at, obc_map_scene::ground_dist_m((0, 0), (0, lat(k))) as f64)
            })
            .collect();
        let mut sink = VecSink::default();
        obc_route::convert::points_to_obcr(&points, &waypoints, "Long", Default::default(), &mut sink).unwrap();
        sink.0
    }

    /// A route with more named waypoints than the table holds. The table moves on only when the
    /// rider is 100 m past its last entry, and then holds the waypoints from there.
    #[test]
    fn a_full_waypoint_table_moves_on_past_its_last_entry() {
        use obc_formats::io::SliceSource;
        let bytes = long_route();
        let source = SliceSource(&bytes);
        let index = obc_route::RouteIndex::read(&source).unwrap();
        let route = RouteReader::new(&index, &source);
        let mut nav = NavigatorMachine::new();
        nav.set_active_route(Some(0));
        nav.sync_route_state(Some(&route));
        let last = nav.waypoints.as_slice().last().unwrap().clone();
        assert_eq!((nav.waypoints.len(), last.name.as_str()), (obc_route::MAX_WAYPOINTS, "W32"));

        nav.following.progress_m = last.dist_along_m + WAYPOINT_LINGER_M - 1;
        nav.update_next_waypoint(&route);
        let next =
            |nav: &NavigatorMachine| nav.following.next_waypoint.map(|i| nav.waypoints.as_slice()[i].name.clone());
        assert_eq!(next(&nav).as_deref(), Some("W32"), "the last entry lingers like any other");
        assert_eq!(nav.waypoints_from_m, 0);

        nav.following.progress_m += 1;
        assert!(nav.update_next_waypoint(&route));
        assert_eq!(next(&nav).as_deref(), Some("W33"));
        assert_eq!((nav.waypoints.len(), nav.following.waypoint_count), (8, 8));
        assert!(!nav.update_next_waypoint(&route), "the last table does not load again");
    }

    /// A catalog change that keeps the followed route keeps what was built from it. One that
    /// removes the route leaves nothing of it.
    #[test]
    fn a_catalog_change_keeps_the_caches_of_a_route_that_stays() {
        use obc_formats::io::SliceSource;
        let grimsel = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/sources/sim-grimsel/routes/grimsel-climb.obcr"
        ));
        let long = long_route();
        for bytes in [&grimsel[..], &long[..]] {
            let source = SliceSource(bytes);
            let index = obc_route::RouteIndex::read(&source).unwrap();
            let route = RouteReader::new(&index, &source);
            let mut nav = NavigatorMachine::new();
            nav.set_active_route(Some(7));
            nav.sync_route_state(Some(&route));
            let built = (nav.climbs().len(), nav.waypoints().len());
            assert_ne!(built, (0, 0));

            nav.retain_routes(&[3, 7]);
            assert_eq!((nav.climbs().len(), nav.waypoints().len()), built);
            assert_eq!((nav.cache_keys(), nav.profile().is_some()), ((Some(7), Some(7)), true));

            nav.retain_routes(&[3]);
            assert_eq!((nav.climbs().len(), nav.waypoints().len()), (0, 0));
            assert_eq!((nav.route_state().active_route, nav.cache_keys()), (None, (None, None)));
            assert!(nav.profile().is_none());
        }
    }

    #[test]
    fn backtracking_restores_waypoints_from_an_earlier_window() {
        use obc_formats::io::SliceSource;
        let bytes = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../specs/vectors/route-waypoints.obcr"));
        let source = SliceSource(bytes);
        let index = obc_route::RouteIndex::read(&source).unwrap();
        let route = RouteReader::new(&index, &source);
        let mut nav = NavigatorMachine::new();
        nav.waypoints_from_m = route.total_distance_m;
        nav.waypoints = route.load_waypoints(nav.waypoints_from_m);
        nav.following.progress_m = 0;
        nav.update_next_waypoint(&route);
        assert_eq!(nav.waypoints_from_m, 0);
        assert_eq!(nav.waypoints.len(), route.load_waypoints(0).len());
        assert!(!nav.waypoints.is_empty());
        assert_eq!(nav.following.next_waypoint, Some(0));
        assert!(!nav.update_next_waypoint(&route));
    }
}
