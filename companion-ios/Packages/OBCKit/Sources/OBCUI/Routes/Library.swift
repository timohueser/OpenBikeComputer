import Foundation
import Observation
import OBCDomain
import OBCTransport

/// The saved routes and the rides, which all pages share. It reads the lists once for each change.
@MainActor @Observable
final class Library {
    /// What the rider deleted last, so that it can come back.
    enum Deleted: Equatable {
        case route(PlannedRouteRecord), ride(RideSummary)
        var name: String { switch self { case .route(let route): route.summary.name; case .ride(let ride): ride.name } }
    }

    @ObservationIgnored private(set) var store: any LibraryStore
    @ObservationIgnored let own: any LibraryStore
    /// The newest first.
    private(set) var routes: [SavedRoute] = []
    private(set) var rides: [RideSummary] = []
    /// Counts the changes, also those that no list shows.
    private(set) var revision = 0
    private(set) var deleted: Deleted?
    @ObservationIgnored private var lines: [RideID: [[Coordinate]]] = [:]

    /// The files of the rides that were deleted in an earlier run go now: nothing can bring them back any more.
    init(_ store: any LibraryStore) {
        self.store = store; own = store
        store.purgeDeletedRides()
        read()
    }
    /// Puts other routes and rides in the place of the rider's own ones. Nil shows the own ones.
    func show(_ other: (any LibraryStore)?) { store = other ?? own; deleted = nil; lines = [:]; changed() }

    /// Someone changed the files.
    func changed() { read(); revision += 1 }
    private func read() {
        let gone = store.deletedRideIDs()
        routes = store.savedRoutes()
        rides = store.rideSummaries().filter { !$0.isDemo && !gone.contains($0.id) }
    }

    /// The line of a ride for a picture. It stays, because a page asks for it each time that it draws.
    func pieces(of ride: RideID) -> [[Coordinate]] {
        if let known = lines[ride] { return known }
        let read = store.rideMapLine(ride)?.pieces ?? []
        lines[ride] = read
        return read
    }

    func save(_ route: PlannedRouteRecord) {
        store.savePlannedRoute(route)
        if case .route(let gone) = deleted, gone.id == route.id { deleted = nil }
        changed()
    }
    func save(_ ride: RideSummary) { store.saveRideSummary(ride); changed() }

    func delete(_ route: RouteID) {
        guard let record = store.plannedRoute(route) else { return }
        store.deletePlannedRoute(route)
        deleted = .route(record); changed()
    }
    func delete(_ ride: RideSummary) {
        store.markRideDeleted(ride.id)
        deleted = .ride(ride); changed()
    }
    /// Brings back what was deleted last.
    func undoDelete() {
        switch deleted {
        case .route(let record): store.savePlannedRoute(record)
        case .ride(let ride): store.unmarkRideDeleted(ride.id)
        case nil: return
        }
        deleted = nil; changed()
    }
    func forgetDeleted() { deleted = nil }
}
