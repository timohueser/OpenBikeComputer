import Foundation
import Observation
import OBCDomain
import OBCPlanner
import OBCTransport

/// The saved routes and the rides, which all pages share. It reads the lists once for each change.
@MainActor @Observable
final class Library {
    /// What the rider deleted last, so that it can come back.
    enum Deleted: Equatable { case route(PlannedRouteRecord), ride(RideSummary) }

    @ObservationIgnored private(set) var store: any LibraryStore
    @ObservationIgnored let own: any LibraryStore
    /// The newest first.
    private(set) var routes: [SavedRoute] = []
    private(set) var rides: [RideSummary] = []
    /// Counts the changes, also those that no list shows.
    private(set) var revision = 0
    private(set) var deleted: Deleted?
    /// The words of the bar over the tabs: what was deleted, or what went wrong with a file.
    private(set) var notice: String?
    @ObservationIgnored private var lines: [RideID: [[Coordinate]]] = [:]
    /// The routes whose ground was looked for. Once is enough until the app starts again.
    @ObservationIgnored private var grounded: Set<RouteID> = []

    /// The files of the rides that were deleted in an earlier run go now: nothing can bring them back any more.
    init(_ store: any LibraryStore) {
        self.store = store; own = store
        store.purgeDeletedRides()
        read()
    }
    /// Puts other routes and rides in the place of the rider's own ones. Nil shows the own ones.
    func show(_ other: (any LibraryStore)?) { store = other ?? own; forgetDeleted(); lines = [:]; changed() }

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
        if case .route(let gone) = deleted, gone.id == route.id { forgetDeleted() }
        changed()
    }
    func save(_ ride: RideSummary) { store.saveRideSummary(ride); changed() }

    func delete(_ route: RouteID, words: String? = nil) {
        guard let record = store.plannedRoute(route) else { return }
        store.deletePlannedRoute(route)
        deleted = .route(record); notice = words ?? "\(record.summary.name) deleted"; changed()
    }
    func delete(_ ride: RideSummary) {
        store.markRideDeleted(ride.id)
        deleted = .ride(ride); notice = "\(ride.name) deleted"; changed()
    }
    /// Brings back what was deleted last.
    func undoDelete() {
        switch deleted {
        case .route(let record): store.savePlannedRoute(record)
        case .ride(let ride): store.unmarkRideDeleted(ride.id)
        case nil: return
        }
        forgetDeleted(); changed()
    }
    /// The bar over the tabs has nothing more to say.
    func forgetDeleted() { deleted = nil; notice = nil }

    func canFindGround(of route: PlannedRouteRecord) -> Bool { !grounded.contains(route.id) && route.lacksGround }
    /// Asks the planner for the ground of a route, and keeps it with the route.
    func findGround(of route: PlannedRouteRecord, with service: any PlannerDataSource) async {
        grounded.insert(route.id)
        guard let found = await route.grounded(by: service), var record = store.plannedRoute(route.id), record.route == route.route else { return }
        record.route = found.route
        save(record)
    }

    /// Reads a GPX file into the library, with the figures of the planner. The same file again gives the route that is there.
    func add(_ file: URL, with service: any PlannerDataSource) async -> RouteID? {
        let read = await Task.detached {
            // Another app opens its file only while we ask for it.
            let isAsked = file.startAccessingSecurityScopedResource()
            defer {
                if isAsked { file.stopAccessingSecurityScopedResource() }
                // iOS puts a copy from another app here, and leaves it to us.
                let inbox = URL.documentsDirectory.appending(path: "Inbox")
                if file.deletingLastPathComponent().resolvingSymlinksInPath().path == inbox.resolvingSymlinksInPath().path { try? FileManager.default.removeItem(at: file) }
            }
            return (try? Data(contentsOf: file)).flatMap { GPXReader.plan($0, named: file.deletingPathExtension().lastPathComponent) }
        }.value
        if let read, routes.contains(where: { $0.id == read.id }) { return read.id }
        if let read {
            let model = PlannerModel(service: service)
            model.open(read.plan, as: read.id, saved: false)
            await model.calculateRoute()
            if let record = model.record() { save(record); return read.id }
        }
        deleted = nil; notice = "No route in \(file.lastPathComponent)"; revision += 1
        return nil
    }
}
