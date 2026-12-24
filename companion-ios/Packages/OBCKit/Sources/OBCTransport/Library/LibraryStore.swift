import Foundation
import OBCDomain

/// The phone-side library: the routes of the planner, and the rides of the phone and the device.
/// It keeps the lists browsable without a device, and it is what makes a re-sync idempotent.
///
/// A seam like `DeviceTransport`: screens and flows see only this protocol, and the composition
/// root picks the conformer.
///
/// Stores hold canonical domain models, never device wire bytes. Calls are synchronous and
/// expected from the main actor. Ride reads are split: the lists browse the summaries, and a
/// tracklog loads one ride at a time when a detail opens, because a season of rides must never be
/// decoded whole at launch.
public protocol LibraryStore: Sendable {
    // MARK: Planned routes

    /// Every saved planned route without its points, newest first.
    func savedRoutes() -> [SavedRoute]
    func plannedRoute(_ id: RouteID) -> PlannedRouteRecord?
    /// Insert or replace a record under its id: also the write path for renames and for the
    /// uploaded-to-device flip.
    func savePlannedRoute(_ record: PlannedRouteRecord)
    func deletePlannedRoute(_ id: RouteID)

    // MARK: Rides

    /// Every ride's summary, newest first. Never decodes tracklogs.
    func rideSummaries() -> [RideSummary]
    /// One ride's full tracklog. Nil when the ride is unknown or its points do not decode.
    func ridePoints(_ id: RideID) -> [RidePoint]?
    /// One ride's line for a map. Nil when its points do not load. A persistent store caches it.
    func rideMapLine(_ id: RideID) -> RideMapLine?
    /// Save one ride's summary and points. Report a write failure before sync records success.
    func saveRide(_ ride: Ride) throws
    /// Commit the downloaded ride and local sync state together. Only a persistent store
    /// can return a receipt; an in-memory preview returns nil.
    func archiveRide(_ ride: Ride) throws -> RideArchiveReceipt?
    /// Source of a complete current archive, distinct from download/deletion history.
    func archivedRideSource(_ id: RideID) -> RideSource?
    /// Revalidate durable storage before returning proof for an existing archive.
    func archivedRideReceipt(_ id: RideID) -> RideArchiveReceipt?
    /// Update a ride's summary without touching its stored points: the rename write path.
    /// Re-encoding a full tracklog to change a name would be exactly the whole-ride coupling the
    /// split read removed.
    func saveRideSummary(_ summary: RideSummary)

    /// The rides that came from a device: sync state, never proof for a device source.
    func syncedRideIDs() -> Set<RideID>

    /// Ride ids the user deleted on the phone. The device keeps its copy, so the list merge must
    /// hide these device rides instead of resurrecting them on every sync or reload.
    func deletedRideIDs() -> Set<RideID>
    func markRideDeleted(_ id: RideID)
    /// The ride is back, unless its files are gone.
    func unmarkRideDeleted(_ id: RideID)
    /// Removes the files of the deleted rides. The marks stay, so the device does not send them again.
    func purgeDeletedRides()
}

/// Confirmation that the local archive's persistence barriers completed.
/// No device receipt is sent by this operation.
public struct RideArchiveReceipt: Equatable, Sendable {
    public let source: RideSource
    init(source: RideSource) { self.source = source }
}

public enum RideArchiveError: Error, Equatable {
    case unsupportedStore
    case invalidSource
    case unreadableArchive
}

extension LibraryStore {
    /// Every planned route with its points. This decodes each file, so no list uses it.
    public func plannedRoutes() -> [PlannedRouteRecord] { savedRoutes().compactMap { plannedRoute($0.id) } }

    /// The route that a ride follows: a saved one, or one day of it.
    public func route(toFollow id: RouteID) -> PlannedRouteRecord? {
        guard let part = id.dayPart else { return plannedRoute(id) }
        return plannedRoute(part.route)?.day(part.day)
    }

    public func archiveRide(_ ride: Ride) throws -> RideArchiveReceipt? {
        throw RideArchiveError.unsupportedStore
    }
    public func archivedRideSource(_ id: RideID) -> RideSource? { nil }

    public func archivedRideReceipt(_ id: RideID) -> RideArchiveReceipt? { nil }

    public func rideMapLine(_ id: RideID) -> RideMapLine? {
        ridePoints(id).map { RideMapLine(id: id, points: $0) }
    }
}

/// The conformer without a file system, for tests.
public final class InMemoryLibraryStore: LibraryStore, @unchecked Sendable {
    private let lock = NSLock()
    private var planned: [RouteID: PlannedRouteRecord] = [:]
    private var summaries: [RideID: RideSummary] = [:]
    private var points: [RideID: [RidePoint]] = [:]
    private var synced: Set<RideID> = []
    private var deleted: Set<RideID> = []

    public init() {}

    public func savedRoutes() -> [SavedRoute] {
        lock.withLock { planned.values.map(\.saved).sorted { $0.addedAt > $1.addedAt } }
    }

    public func plannedRoute(_ id: RouteID) -> PlannedRouteRecord? {
        lock.withLock { planned[id] }
    }

    public func deletePlannedRoute(_ id: RouteID) {
        lock.withLock { planned[id] = nil }
    }

    public func savePlannedRoute(_ record: PlannedRouteRecord) {
        lock.withLock { planned[record.id] = record }
    }

    public func rideSummaries() -> [RideSummary] {
        lock.withLock { summaries.values.sorted { $0.date > $1.date } }
    }

    public func ridePoints(_ id: RideID) -> [RidePoint]? {
        lock.withLock { points[id] }
    }

    public func saveRide(_ ride: Ride) {
        lock.withLock {
            summaries[ride.id] = ride.summary
            points[ride.id] = ride.points
        }
    }

    public func archiveRide(_ ride: Ride) throws -> RideArchiveReceipt? {
        if let source = ride.summary.source, !source.matches(ride.id) {
            throw RideArchiveError.invalidSource
        }
        lock.withLock {
            summaries[ride.id] = ride.summary
            points[ride.id] = ride.points
            synced.insert(ride.id)
        }
        return nil
    }

    public func archivedRideSource(_ id: RideID) -> RideSource? {
        lock.withLock { points[id] == nil ? nil : summaries[id]?.source }
    }

    public func saveRideSummary(_ summary: RideSummary) {
        lock.withLock { summaries[summary.id] = summary }
    }

    public func syncedRideIDs() -> Set<RideID> {
        lock.withLock { synced }
    }

    public func deletedRideIDs() -> Set<RideID> {
        lock.withLock { deleted }
    }

    public func markRideDeleted(_ id: RideID) {
        lock.withLock { _ = deleted.insert(id) }
    }

    public func unmarkRideDeleted(_ id: RideID) {
        lock.withLock { _ = deleted.remove(id) }
    }

    public func purgeDeletedRides() {
        lock.withLock { for id in deleted { summaries[id] = nil; points[id] = nil } }
    }
}
