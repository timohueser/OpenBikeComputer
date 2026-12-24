import Foundation
import OBCDomain
import OBCTransport
import Testing

@Suite("The lists of the library")
struct SavedRouteTests {
    private let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    private var store: FileLibraryStore { FileLibraryStore(directory: folder) }

    private func record(_ id: String, _ name: String, at seconds: Double = 0) -> PlannedRouteRecord {
        let line = (0..<4).map { Coordinate(latitude: 46.123456 + Double($0) * 0.001, longitude: 8.654321) }
        let route = RouteGeometry(name: name, points: line.map { RoutePoint(coordinate: $0, elevationMeters: 500) })
        return PlannedRouteRecord(summary: RouteSummary(id: RouteID(id), name: name, distanceMeters: 1200, elevationGainMeters: 80, estimatedDuration: 900), route: route,
                                  bikeType: .gravel, addedAt: Date(timeIntervalSince1970: seconds))
    }

    @Test func aListTellsTheSameAsTheRoute() throws {
        let old = record("a", "Lake", at: 1), new = record("b", "Pass", at: 2)
        store.savePlannedRoute(old); store.savePlannedRoute(new)
        #expect(store.savedRoutes() == [new.saved, old.saved])
        #expect(store.plannedRoute(old.id) == old)
        var renamed = old
        renamed.summary.name = "Lake at noon"; renamed.goesToDevice = true
        store.savePlannedRoute(renamed)
        #expect(store.savedRoutes().last?.name == "Lake at noon" && store.savedRoutes().last?.concernsDevice == true)
    }
    @Test func aRouteOfSeveralDaysKeepsThemAndItsGround() throws {
        var route = record("a", "Tour")
        route.route.points = route.route.points.enumerated().map { RoutePoint(coordinate: $1.coordinate, elevationMeters: 500, surface: $0 == 2 ? 3 : 1) }
        route.days = [RouteDay(end: 1, ascent: 30, descent: 10, seconds: 300), RouteDay(end: 3, ascent: 50, descent: 70, seconds: 600)]
        route.plan = PlannerPlan(points: [
            PlanPoint(id: "start", label: "Start", coordinate: route.route.points[0].coordinate, kind: .start),
            PlanPoint(id: "night-1", label: "Hut", coordinate: route.route.points[1].coordinate, kind: .night, night: 1),
            PlanPoint(id: "finish", label: "Village", coordinate: route.route.points[3].coordinate, kind: .finish),
        ], routeOrder: ["night-1"])
        store.savePlannedRoute(route)
        #expect(store.plannedRoute(route.id) == route)
        let saved = try #require(store.savedRoutes().first)
        #expect(saved == route.saved && saved.dayCount == 2 && saved.places == ["Hut", "Village"])
        // The night belongs to both days, so the drawn line has no hole.
        #expect(saved.pieces.count == 2 && saved.pieces[0].last == saved.pieces[1].first && saved.pieces[1].last == saved.line.last)
    }
    @Test func aMissingListFileComesBack() throws {
        let route = record("a", "Lake")
        store.savePlannedRoute(route)
        let list = folder.appending(path: "planned/a/list.json")
        try FileManager.default.removeItem(at: list)
        #expect(store.savedRoutes() == [route.saved])
        #expect(FileManager.default.fileExists(atPath: list.path))
    }
    @Test func aDeletedRouteIsGone() {
        store.savePlannedRoute(record("a", "Lake"))
        store.deletePlannedRoute(RouteID("a"))
        #expect(store.savedRoutes().isEmpty && store.plannedRoute(RouteID("a")) == nil)
    }
    @Test func aDeletedRideComesBackUntilItsFilesGo() throws {
        let ride = Ride(summary: RideSummary(id: RideID("r"), name: "Out", date: .distantPast, distanceMeters: 10), points: [])
        try store.saveRide(ride)
        store.markRideDeleted(ride.id); store.unmarkRideDeleted(ride.id)
        #expect(store.deletedRideIDs().isEmpty)
        store.purgeDeletedRides()
        #expect(store.rideSummaries().count == 1)
        store.markRideDeleted(ride.id); store.purgeDeletedRides()
        #expect(store.rideSummaries().isEmpty && store.deletedRideIDs() == [ride.id])
    }
}
