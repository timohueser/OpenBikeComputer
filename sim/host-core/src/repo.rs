//! The narrow repository interfaces the shared typed executor ([`crate::HostLoop`]) drives — one
//! trait per ride, track and trip store family, so the sequencing (delete, rescan, re-feed; the nav
//! commit order; the track lifecycle) lives once in [`crate::dispatch`] and every host store plugs
//! in behind the same shape. Routes have one store, [`crate::FlatRouteStore`], which the executor
//! takes directly. Storage internals stay in the concrete stores; these traits carry no
//! `std`-vs-`no_std` assumptions of their own.
//!
//! The board deliberately does not implement these because it owns its own async loop. Protocol
//! tests pin the command and event semantics that both implementations share.

use obc_app::catalog_state::CatalogError;
use obc_app::recorder::{CheckpointStatus, RecorderError, RideClose, RideContinuation};
use obc_app::{App, CatalogObjectId, RideEntry};
use obc_ports::TrackPoint;
use obc_route::{Profile, RideStats, RideTrackFacts};

/// Exact publication returned before the executor reports a committed route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RoutePublication {
    pub id: CatalogObjectId,
    pub revision: u64,
    pub store: Option<obc_app::device_core::StoreIdentity>,
}

/// The ride catalog (the Rides screen) plus the per-ride track reads its detail draws.
pub trait RideRepository {
    /// The ride catalog (paired entries, newest first), for [`App::set_rides`](obc_app::App::set_rides).
    fn catalog(&self) -> &[RideEntry];
    /// The names of the catalog's trips, one per trip key.
    fn trip_names(&self) -> &[obc_app::RideTrip] {
        &[]
    }
    /// Remove the ride: `Ok(true)` = removed, `Ok(false)` = already absent, `Err` = storage failure.
    fn delete_by_id(&mut self, id: CatalogObjectId) -> Result<bool, CatalogError>;
    /// Fill the keyed ride's profile and facts in place and return its preview from one track
    /// read. `None` = unknown/unreadable; the caller must not publish the profile on failure.
    fn fill_track(
        &self,
        id: CatalogObjectId,
        profile: &mut Profile,
        facts: &mut RideTrackFacts,
    ) -> Option<Vec<(i32, i32)>>;
    /// Complete catalog and durable policy refresh. A store without a card returns no scope.
    fn refresh_metadata(
        &mut self,
    ) -> Result<Option<obc_app::device_core::StoreRevision>, obc_app::metadata::MetadataError> {
        Ok(None)
    }
    fn store_scope(&self) -> Option<obc_app::device_core::StoreRevision> {
        None
    }
}

/// The physical batch result; no accepted prefix is hidden by a later refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppendStatus {
    Cancelled,
    Accepted(u16),
    NeedsCheckpoint,
}

/// The open ride object the app records into while riding — one method per
/// [`RecorderEffect`](obc_app::recorder::RecorderEffect), plus the session edge that opens the
/// object.
///
/// There is no `reconcile`: the recorder lifecycle is Recorder's, and a store that reconstructed it
/// from an action plus a session id would be deciding it a second time. There is no sink either:
/// the app stages its own samples and this writes the ones it is handed.
pub trait TrackRepository {
    /// Open a ride object for `session`, to be saved under `name`. Return true only when that
    /// object is attached. False leaves the open owed; an uncertain publication may still exist
    /// and its owner must refuse further writes until remount. Recovery attaches the same object.
    fn open(&mut self, session: u32, name: Option<&str>, now_ms: u32) -> bool;

    /// Close the open ride into a durable ride object.
    ///
    /// [`RideClose::Failed`] means the ride is **still there** and Recorder re-offers the same
    /// close, so a store must not throw the bytes away on the way out; [`RideClose::Nothing`] is
    /// how a store says there was no object to close, which is over rather than owed.
    fn finalize(&mut self, stats: RideStats) -> RideClose;

    /// Delete the open ride and its journal. Return success only after confirmed removal.
    /// A write error permits retry; ReadOnly tells Recorder that this boot cannot mutate the object.
    fn discard(&mut self) -> Result<(), RecorderError>;

    /// Checkpoint the accepted payload boundary. `continuation` is fresh only with no App-staged
    /// samples; otherwise retain the context accepted with the payload. A failed attempt must
    /// replay its frozen bytes and context before considering either argument again.
    fn checkpoint(
        &mut self,
        _stats: RideStats,
        _continuation: Option<RideContinuation>,
    ) -> Result<CheckpointStatus, RecorderError> {
        Ok(CheckpointStatus::Unsupported)
    }

    /// Accept a batch and its observation boundary. `Accepted(n)` takes the first `n` points:
    /// Recorder keeps the rest staged and offers them again.
    fn append_batch(
        &mut self,
        points: &[TrackPoint],
        continuation: Option<RideContinuation>,
    ) -> Result<AppendStatus, RecorderError>;
}

/// Trip projections and physical removal. A host without trips uses the unit implementation.
pub trait TripCatalog {
    fn store_scope(&self) -> Option<obc_app::device_core::StoreRevision> {
        None
    }

    /// Delete only the trip object with id `id`. The cascade over member routes is
    /// `CatalogMachine`'s ordering and reaches this executor as its own removals, so there is no
    /// member lookup here. `Ok(true)` = removed, `Ok(false)` = absent, `Err` = failure.
    fn delete_by_id(&mut self, id: CatalogObjectId) -> Result<bool, CatalogError> {
        let _ = id;
        Ok(false)
    }
    /// Load a complete trip projection, preserving the previous one on failure.
    fn rescan(&mut self) -> Result<(), CatalogError> {
        Ok(())
    }
    /// Re-feed the app's trip list ([`App::set_trips`](obc_app::App::set_trips)) and progress
    /// records — call **after** the route catalog is re-fed so the stage ids resolve.
    fn refeed(&self, app: &mut App) {
        let _ = app;
    }
    /// Day `k` of the stored trip with key `key`.
    fn day(&self, key: u64, k: u16) -> Option<obc_route::TripDay> {
        let _ = (key, k);
        None
    }
    /// Write one trip progress record by the bound rules; `keys` are the stored trips' keys.
    fn write_progress(
        &mut self,
        record: obc_app::trip::TripProgress,
        keys: &[u64],
    ) -> Result<(), obc_app::metadata::MetadataError> {
        let _ = (record, keys);
        Err(obc_app::metadata::MetadataError::Unsupported)
    }
}

/// The trip-less host: the web demo and any test that drives routes/rides without `.obt` grouping.
impl TripCatalog for () {}
