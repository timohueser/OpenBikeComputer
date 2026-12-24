import XCTest
import OBCDomain
import OBCTransport

/// The file-backed library store: the canonical models round-trip across instances (that is,
/// app relaunches), and a deleted ride stays deleted.
final class LibraryStoreTests: XCTestCase {
    private func pointsURL(in directory: URL, id: String) throws -> URL {
        let ride = directory.appendingPathComponent("rides/\(id)")
        let data = try Data(contentsOf: ride.appendingPathComponent("summary.json"))
        let manifest = try XCTUnwrap(JSONSerialization.jsonObject(with: data) as? [String: Any])
        return ride.appendingPathComponent(try XCTUnwrap(manifest["pointsFile"] as? String))
    }

    // MARK: Fixtures

    private func makeRecord(
        id: String = "imported-1",
        name: String = "Schwarzwald Tour",
        addedAt: Date = Date(timeIntervalSince1970: 1_000)
    ) -> PlannedRouteRecord {
        let points = [
            RoutePoint(coordinate: Coordinate(latitude: 48.0, longitude: 8.0), elevationMeters: 500),
            RoutePoint(coordinate: Coordinate(latitude: 48.1, longitude: 8.1), elevationMeters: 620, surface: 3, elevationIncomplete: true),
            RoutePoint(coordinate: Coordinate(latitude: 48.2, longitude: 8.05)),
        ]
        let route = RouteGeometry(
            name: name, points: points,
            waypoints: [
                Waypoint(index: 0, name: "Bakery", note: "coffee", distanceAlongMeters: 1_200,
                         coordinate: Coordinate(latitude: 48.05, longitude: 8.02))
            ]
        )
        let summary = RouteSummary(
            id: RouteID(id), name: name,
            distanceMeters: 24_000, elevationGainMeters: 800,
            estimatedDuration: 5_400, pointCount: points.count,
            trackPreview: TrackPreview.normalizing(points.map(\.coordinate))
        )
        return PlannedRouteRecord(
            summary: summary, route: route,
            addedAt: addedAt,
            plan: PlannerPlan.keptLine(points)
        )
    }

    private func makeRide(
        id: String = "ride-1",
        name: String = "Dawn Patrol",
        date: Date = Date(timeIntervalSince1970: 2_000)
    ) -> Ride {
        Ride(
            summary: RideSummary(
                id: RideID(id), name: name, date: date,
                distanceMeters: 31_000, movingTime: 4_500,
                averageSpeedMps: 6.9, climbMeters: 410,
                trackPreview: TrackPreview.normalizing([
                    Coordinate(latitude: 47.0, longitude: 7.0),
                    Coordinate(latitude: 47.1, longitude: 7.2),
                ]),
                activity: .touring,
                trip: RideTrip(key: 42, dayIndex: 1, dayCount: 3, name: "Alpen Traverse"),
                zoneLimits: RideZoneLimits(maxHeartRate: 185, ftpWatts: 250)
            ),
            points: [
                RidePoint(timestamp: Date(timeIntervalSince1970: 2_000),
                          coordinate: Coordinate(latitude: 47.0, longitude: 7.0), elevationMeters: 300),
                RidePoint(timestamp: Date(timeIntervalSince1970: 2_060),
                          coordinate: Coordinate(latitude: 47.1, longitude: 7.2)),
            ]
        )
    }

    /// A fresh on-disk store in its own temp directory, cleaned up after the test.
    private func makeFileStore() -> (store: FileLibraryStore, directory: URL) {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("obc-library-tests-\(UUID().uuidString)", isDirectory: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: dir) }
        return (FileLibraryStore(directory: dir), dir)
    }

    // MARK: Planned routes

    func testPlannedRouteRoundTripsAcrossInstances() {
        let (store, dir) = makeFileStore()
        let older = makeRecord(id: "imported-a", addedAt: Date(timeIntervalSince1970: 1_000))
        let newer = makeRecord(id: "imported-b", name: "Vosges Crossing",
                               addedAt: Date(timeIntervalSince1970: 9_000))
        store.savePlannedRoute(older)
        store.savePlannedRoute(newer)

        // A second instance over the same directory = the app relaunched.
        let relaunched = FileLibraryStore(directory: dir).plannedRoutes()
        XCTAssertEqual(relaunched, [newer, older], "newest first, every field intact")
        // Without the preview coordinates a relaunched route drops to the grid preview.
        XCTAssertEqual(
            relaunched.first?.summary.trackPreview?.coordinates,
            newer.summary.trackPreview?.coordinates
        )
        XCTAssertFalse(relaunched.first?.summary.trackPreview?.coordinates.isEmpty ?? true)
    }

    func testResaveUpdatesInPlace() {
        let (store, dir) = makeFileStore()
        var record = makeRecord()
        store.savePlannedRoute(record)

        record.summary.name = "Schwarzwald Day 2"
        // A later upload lands on device object 7, under the connected device's scope.
        record.deviceLink = DeviceRouteLink(serial: "OBC-24-000317", storeID: "0000000000000000000000000000002a", objectID: DeviceObjectID(7))
        store.savePlannedRoute(record)

        let reloaded = FileLibraryStore(directory: dir).plannedRoutes()
        XCTAssertEqual(reloaded.count, 1)
        XCTAssertEqual(reloaded.first, record)
    }

    func testUnreadableRecordIsSkippedNotFatal() {
        let (store, dir) = makeFileStore()
        store.savePlannedRoute(makeRecord())
        let rogue = dir.appendingPathComponent("planned/rogue", isDirectory: true)
        try? FileManager.default.createDirectory(at: rogue, withIntermediateDirectories: true)
        try? Data("not json".utf8).write(to: rogue.appendingPathComponent("route.json"))

        XCTAssertEqual(FileLibraryStore(directory: dir).plannedRoutes().count, 1)
    }

    func testScopedLinkRoundTripsThroughDisk() throws {
        let (store, dir) = makeFileStore()
        var record = makeRecord()
        record.deviceLink = DeviceRouteLink(
            serial: "OBC-24-000317", storeID: "111111111111111111111111dead0001", objectID: DeviceObjectID(9))
        record.uploadedCRC32 = 0x1234_5678
        store.savePlannedRoute(record)

        let loaded = try XCTUnwrap(FileLibraryStore(directory: dir).plannedRoutes().first)
        XCTAssertEqual(loaded.deviceLink, record.deviceLink)
        XCTAssertEqual(loaded.uploadedCRC32, 0x1234_5678)
        XCTAssertTrue(
            loaded.deviceLink?.matches(LibraryScope(serial: "OBC-24-000317", storeID: "111111111111111111111111dead0001")) == true)
        XCTAssertFalse(
            loaded.deviceLink?.matches(LibraryScope(serial: "OBC-24-000317", storeID: "222222222222222222222222dead0001")) == true,
            "an era change invalidates the link")
        let file = dir.appendingPathComponent("planned/imported-1/route.json")
        var json = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
        json.removeValue(forKey: "deviceStoreID")
        try JSONSerialization.data(withJSONObject: json).write(to: file)
        XCTAssertNil(store.plannedRoutes().first?.deviceLink)
    }

    /// A file that does not say whether the route goes to the device belongs to one that was sent there.
    func testARouteOnTheDeviceStaysThere() throws {
        let (store, dir) = makeFileStore()
        var record = makeRecord()
        record.deviceLink = DeviceRouteLink(
            serial: "OBC-24-000317", storeID: "111111111111111111111111dead0001", objectID: DeviceObjectID(9))
        store.savePlannedRoute(record)
        store.savePlannedRoute(makeRecord(id: "imported-2"))
        for id in ["imported-1", "imported-2"] {
            let file = dir.appendingPathComponent("planned/\(id)/route.json")
            var json = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
            json.removeValue(forKey: "goesToDevice")
            try JSONSerialization.data(withJSONObject: json).write(to: file)
        }
        let kept = Dictionary(uniqueKeysWithValues: store.plannedRoutes().map { ($0.id.rawValue, $0.goesToDevice) })
        XCTAssertEqual(kept, ["imported-1": true, "imported-2": false])
    }

    func testARideWithoutAnActivityIsStillARide() throws {
        let (store, dir) = makeFileStore()
        let ride = makeRide()
        try store.saveRide(ride)
        let file = dir.appendingPathComponent("rides/ride-1/summary.json")
        var json = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
        var summary = try XCTUnwrap(json["summary"] as? [String: Any])
        XCTAssertNotNil(summary.removeValue(forKey: "activity"))
        json["summary"] = summary
        try JSONSerialization.data(withJSONObject: json).write(to: file)
        XCTAssertEqual(store.rideSummaries().map(\.activity), [.road])
        XCTAssertEqual(store.ridePoints(ride.id), ride.points)
    }

    func testAPlanThatNoLongerDecodesLeavesItsRoute() throws {
        let (store, dir) = makeFileStore()
        var record = makeRecord()
        record.uploadedCRC32 = 0x1234_5678
        store.savePlannedRoute(record)
        let file = dir.appendingPathComponent("planned/imported-1/route.json")
        var json = try XCTUnwrap(try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
        var plan = try XCTUnwrap(json["plan"] as? [String: Any])
        plan.removeValue(forKey: "routeOrder")
        json["plan"] = plan
        try JSONSerialization.data(withJSONObject: json).write(to: file)

        let loaded = try XCTUnwrap(FileLibraryStore(directory: dir).plannedRoutes().first)
        XCTAssertNil(loaded.plan)
        XCTAssertEqual(loaded.route, record.route)
        XCTAssertEqual(loaded.uploadedCRC32, 0x1234_5678)
    }
    // MARK: Rides and the synced set

    func testRideSummariesRoundTripNewestFirst() throws {
        let (store, dir) = makeFileStore()
        let older = makeRide(id: "ride-a", date: Date(timeIntervalSince1970: 2_000))
        let newer = makeRide(id: "ride-b", name: "Lunch Loop", date: Date(timeIntervalSince1970: 8_000))
        try store.saveRide(older)
        try store.saveRide(newer)

        let summaries = FileLibraryStore(directory: dir).rideSummaries()
        XCTAssertEqual(summaries, [newer.summary, older.summary], "newest first, every field intact")
        XCTAssertEqual(
            summaries.first?.trackPreview?.coordinates,
            newer.summary.trackPreview?.coordinates,
            "the basemap coordinates survive the round-trip"
        )
    }

    func testRidePointsRoundTripAcrossInstances() throws {
        let (store, dir) = makeFileStore()
        let ride = makeRide()
        try store.saveRide(ride)

        XCTAssertEqual(FileLibraryStore(directory: dir).ridePoints(ride.id), ride.points)
        XCTAssertNil(store.ridePoints(RideID("never-synced")), "an unknown id has no tracklog")
    }

    /// A corrupt tracklog leaves the summary available after reopening the library.
    func testRideSummariesNeverDecodeThePointsFiles() throws {
        let (store, dir) = makeFileStore()
        let ride = makeRide()
        try store.saveRide(ride)
        try Data("not json".utf8).write(to: pointsURL(in: dir, id: ride.id.rawValue))

        let reopened = FileLibraryStore(directory: dir)
        XCTAssertEqual(reopened.rideSummaries(), [ride.summary],
                       "a broken tracklog never costs the list row")
        XCTAssertNil(reopened.ridePoints(ride.id),
                     "the corrupt points read degrades to summary-only, not a crash")
    }

    /// The map line is built once: a later read needs no points file, and a re-saved ride
    /// rebuilds it from the new points.
    func testRideMapLineIsCachedUntilThePointsChange() throws {
        let (store, dir) = makeFileStore()
        let ride = makeRide()
        try store.saveRide(ride)
        let line = try XCTUnwrap(store.rideMapLine(ride.id))
        XCTAssertEqual(line.pieces, [ride.points.map(\.coordinate)])

        try Data("not json".utf8).write(to: try pointsURL(in: dir, id: "ride-1"))
        XCTAssertEqual(FileLibraryStore(directory: dir).rideMapLine(ride.id), line)

        let moved = Ride(summary: ride.summary, points: [ride.points[0]] + [
            RidePoint(timestamp: Date(timeIntervalSince1970: 2_060), coordinate: Coordinate(latitude: 47.2, longitude: 7.3)),
        ])
        try store.saveRide(moved)
        XCTAssertEqual(store.rideMapLine(ride.id)?.pieces, [moved.points.map(\.coordinate)])

    }

    /// A line cached by another build of the simplifier rebuilds from the points.
    func testRideMapLineFromAnotherFormatRebuilds() throws {
        let (store, dir) = makeFileStore()
        let ride = makeRide()
        try store.saveRide(ride)
        _ = store.rideMapLine(ride.id)
        let url = dir.appendingPathComponent("ride-lines/ride-1.json")
        var cached = try XCTUnwrap(JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any])
        cached["version"] = RideMapLine.formatVersion + 1
        cached["pieces"] = [[0.0, 0.0, 1.0, 1.0]]
        try JSONSerialization.data(withJSONObject: cached).write(to: url)

        XCTAssertEqual(store.rideMapLine(ride.id)?.pieces, [ride.points.map(\.coordinate)])
    }

    func testMissingPointsFileKeepsTheSummaryRow() throws {
        let (store, dir) = makeFileStore()
        let ride = makeRide()
        try store.saveRide(ride)
        try? FileManager.default.removeItem(
            at: try pointsURL(in: dir, id: "ride-1"))

        XCTAssertEqual(store.rideSummaries(), [ride.summary])
        XCTAssertNil(store.ridePoints(ride.id))
    }

    func testSaveRideSummaryUpdatesTheRowWithoutRewritingPoints() throws {
        let (store, dir) = makeFileStore()
        let ride = makeRide()
        try store.saveRide(ride)
        let pointsURL = try pointsURL(in: dir, id: "ride-1")
        let pointBytes = try Data(contentsOf: pointsURL)

        var renamed = ride.summary
        renamed.name = "Dawn Patrol II"
        store.saveRideSummary(renamed)

        XCTAssertEqual(FileLibraryStore(directory: dir).rideSummaries(), [renamed])
        XCTAssertEqual(try Data(contentsOf: pointsURL), pointBytes)
        XCTAssertEqual(store.ridePoints(ride.id), ride.points)
    }

    func testRideSaveReportsFilesystemFailureAndCanRetry() throws {
        for file in ["points.json", "summary.json"] {
            let (store, dir) = makeFileStore()
            let ride = makeRide()
            let blocker = dir.appendingPathComponent("rides/ride-1/\(file)")
            try FileManager.default.createDirectory(at: blocker, withIntermediateDirectories: true)

            XCTAssertThrowsError(try store.saveRide(ride))
            XCTAssertTrue(store.rideSummaries().isEmpty)
            XCTAssertTrue(store.syncedRideIDs().isEmpty)
            XCTAssertNil(store.ridePoints(ride.id), "a failed first publication exposes no generation")

            try FileManager.default.removeItem(at: blocker)
            try store.saveRide(ride)
            let relaunched = FileLibraryStore(directory: dir)
            XCTAssertEqual(relaunched.rideSummaries(), [ride.summary])
            XCTAssertEqual(relaunched.ridePoints(ride.id), ride.points)
        }
    }

    func testRideEncodingFailureLeavesBothFilesUnchanged() throws {
        let (store, dir) = makeFileStore()
        let ride = makeRide()
        try store.saveRide(ride)
        let points = try pointsURL(in: dir, id: "ride-1")
        let summary = dir.appendingPathComponent("rides/ride-1/summary.json")
        let pointBytes = try Data(contentsOf: points)
        let summaryBytes = try Data(contentsOf: summary)
        var invalid = ride
        invalid.points = []
        invalid.summary.distanceMeters = .nan

        XCTAssertThrowsError(try store.saveRide(invalid))
        XCTAssertEqual(try Data(contentsOf: points), pointBytes)
        XCTAssertEqual(try Data(contentsOf: summary), summaryBytes)
    }

    func testDeletedTombstonesSurviveRelaunch() throws {
        let (store, dir) = makeFileStore()
        let ride = makeRide()
        store.markRideDeleted(ride.id)

        XCTAssertEqual(FileLibraryStore(directory: dir).deletedRideIDs(), [ride.id])
    }

    func testAwkwardIDsStayDistinctOnDisk() throws {
        // Device ride ids are firmware-owned strings: path separators must not merge records.
        let (store, dir) = makeFileStore()
        let a = makeRide(id: "rides/2026-07-01 08:12")
        let b = makeRide(id: "rides_2026-07-01 08:12", name: "Twin")
        try store.saveRide(a)
        try store.saveRide(b)

        let reloaded = FileLibraryStore(directory: dir).rideSummaries()
        XCTAssertEqual(Set(reloaded.map(\.id)), [a.id, b.id])
    }

    // MARK: The in-memory conformer (mock runs)

    func testInMemoryStoreBehavesLikeALibrary() {
        let store = InMemoryLibraryStore()
        let record = makeRecord()
        let ride = makeRide()

        store.savePlannedRoute(record)
        _ = try? store.archiveRide(ride)
        XCTAssertEqual(store.plannedRoutes(), [record])
        XCTAssertEqual(store.rideSummaries(), [ride.summary])
        XCTAssertEqual(store.ridePoints(ride.id), ride.points)

        var renamed = ride.summary
        renamed.name = "Dawn Patrol II"
        store.saveRideSummary(renamed)
        XCTAssertEqual(store.rideSummaries(), [renamed])
        XCTAssertEqual(store.ridePoints(ride.id), ride.points, "a rename never touches points")

        XCTAssertEqual(store.syncedRideIDs(), [ride.id])
        store.markRideDeleted(ride.id)
        XCTAssertEqual(store.deletedRideIDs(), [ride.id])
    }
}
