import XCTest
import OBCDomain
@testable import OBCTransport

/// The OBCR v5 route encoder: geometry, exact stats and waypoints survive an upload.
final class RouteObjectCodecTests: XCTestCase {
    private static let vectorsDir = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()  // OBCTransportTests
        .deletingLastPathComponent()  // Tests
        .deletingLastPathComponent()  // OBCKit
        .deletingLastPathComponent()  // Packages
        .deletingLastPathComponent()  // companion-ios
        .deletingLastPathComponent()  // repo root
        .appendingPathComponent("specs/vectors")

    private func fixture(_ name: String) throws -> Data {
        let url = Self.vectorsDir.appendingPathComponent(name)
        guard let data = FileManager.default.contents(atPath: url.path) else {
            XCTFail("fixture \(name) missing at \(url.path)")
            throw DeviceError.readFailed
        }
        return data
    }

    /// Pins the reader of these tests against a file that the firmware code wrote.
    func testReadsTheSharedWaypointsFixture() throws {
        let decoded = RouteObject(try fixture("route-waypoints.obcr"))

        XCTAssertEqual(decoded.version, 5)
        XCTAssertEqual(decoded.name, "Vector Loop")
        XCTAssertEqual(decoded.totalDistanceMeters, 2207)
        XCTAssertEqual(decoded.totalAscentMeters, 76)
        XCTAssertEqual(decoded.points.count, 9, "9 stored points, one chunk, seams counted once")

        XCTAssertEqual(decoded.points[0].coordinate.latitude, 48.0, accuracy: 1e-5)

        XCTAssertEqual(decoded.waypoints.count, 2)
        XCTAssertEqual(decoded.waypoints[0].name, "Brunnen")
        XCTAssertEqual(decoded.waypoints[0].distanceAlongMeters, 0)
        XCTAssertEqual(decoded.waypoints[0].coordinate.longitude, 7.8201, accuracy: 1e-5)
        XCTAssertEqual(decoded.waypoints[0].coordinate.latitude, 48.0001, accuracy: 1e-5)
        XCTAssertEqual(decoded.waypoints[1].name, "Pass Summit")
        XCTAssertEqual(decoded.waypoints[1].distanceAlongMeters, 1700)

        // The fixture's fountain has `<sym>Drinking Water</sym>` and sits 13 m left of travel.
        // The summit's `<type>Viewpoint</type>` is unmapped and sits on a vertex, so on-route.
        XCTAssertEqual(decoded.waypoints[0].category, .water)
        XCTAssertEqual(decoded.waypoints[0].lateralOffsetMeters, -13)
        XCTAssertNil(decoded.waypoints[1].category)
        XCTAssertEqual(decoded.waypoints[1].lateralOffsetMeters, 0)
    }

    func testRoundTripPreservesGeometryStatsAndWaypoints() throws {
        // A climb then a descent, so ascent and descent are both non-zero, with a zig-zag
        // longitude so the decimator keeps every vertex.
        let elevations: [Double] = [500, 512, 524, 540, 560, 548, 536, 520, 505]
        let points = elevations.enumerated().map { i, ele in
            RoutePoint(
                coordinate: Coordinate(latitude: 47.0 + 0.002 * Double(i), longitude: 11.0 + 0.001 * Double(i % 2)),
                elevationMeters: ele
            )
        }
        let route = RouteGeometry(
            name: "Round Trip Ridge", points: points,
            waypoints: [
                Waypoint(index: 0, name: "Trailhead", distanceAlongMeters: 0, coordinate: points[0].coordinate),
                Waypoint(
                    index: 1, name: "Summit", distanceAlongMeters: 900, coordinate: points[4].coordinate,
                    category: .water, lateralOffsetMeters: -120.4
                ),
            ]
        )

        let decoded = RouteObject(RouteObjectCodec.encode(
            points: route.points, waypoints: route.waypoints, name: route.name!, bikeType: .road))

        XCTAssertEqual(decoded.version, 5)
        XCTAssertEqual(decoded.name, "Round Trip Ridge")

        // The figures match the line of the app at whole-metre resolution.
        let line = MeasuredLine(routePoints: points)
        XCTAssertEqual(Double(decoded.totalDistanceMeters), line.length, accuracy: 1)
        XCTAssertEqual(Double(decoded.totalAscentMeters), try XCTUnwrap(line.vertices.last).climb, accuracy: 1)
        XCTAssertEqual(Double(decoded.totalDescentMeters), try XCTUnwrap(line.vertices.last).descent, accuracy: 1)

        // Nothing is dropped or added for this short, well-separated track.
        XCTAssertEqual(decoded.points.count, points.count)
        XCTAssertEqual(try XCTUnwrap(decoded.points.first).coordinate.latitude, 47.0, accuracy: 1e-6)
        XCTAssertEqual(
            try XCTUnwrap(decoded.points.last).coordinate.latitude,
            points.last!.coordinate.latitude, accuracy: 1e-6
        )

        // The lateral offset is stored as whole metres, so -120.4 comes back as -120.
        XCTAssertEqual(decoded.waypoints.map(\.name), ["Trailhead", "Summit"])
        XCTAssertEqual(decoded.waypoints[1].distanceAlongMeters, 900)
        XCTAssertEqual(decoded.waypoints[1].coordinate.longitude, points[4].coordinate.longitude, accuracy: 1e-6)
        XCTAssertNil(decoded.waypoints[0].category, "an uncategorized waypoint stays generic")
        XCTAssertEqual(decoded.waypoints[0].lateralOffsetMeters, 0)
        XCTAssertEqual(decoded.waypoints[1].category, .water)
        XCTAssertEqual(decoded.waypoints[1].lateralOffsetMeters, -120)
    }

    func testDecimationDropsCollinearInteriorPoints() throws {
        // A dead-straight, densely sampled line: every interior point is within the chord epsilon.
        let points = (0...200).map { i in
            RoutePoint(coordinate: Coordinate(latitude: 47.0 + 0.0001 * Double(i), longitude: 11.0), elevationMeters: 300)
        }
        let decoded = RouteObject(RouteObjectCodec.encode(points: points, waypoints: [], name: "Straight", bikeType: .road))
        XCTAssertLessThan(decoded.points.count, points.count, "collinear interior points are decimated away")
        XCTAssertGreaterThanOrEqual(decoded.points.count, 2)
        XCTAssertEqual(try XCTUnwrap(decoded.points.first).coordinate.latitude, 47.0, accuracy: 1e-6)
        XCTAssertEqual(
            try XCTUnwrap(decoded.points.last).coordinate.latitude,
            points.last!.coordinate.latitude, accuracy: 1e-6
        )
    }

    func testMissingCoverageSurvivesTheCodec() {
        let points = [
            RoutePoint(coordinate: Coordinate(latitude: 0, longitude: 0), elevationMeters: 0),
            RoutePoint(coordinate: Coordinate(latitude: 0, longitude: 0.0005), elevationMeters: nil, surface: 3),
            RoutePoint(coordinate: Coordinate(latitude: 0, longitude: 0.001), elevationMeters: 100, surface: 3, elevationIncomplete: true),
        ]
        let decoded = RouteObject(RouteObjectCodec.encode(points: points, waypoints: [], name: "Gap", bikeType: .road))
        XCTAssertEqual(decoded.points[0].elevationMeters, 0)
        XCTAssertNil(decoded.points[1].elevationMeters)
        XCTAssertTrue(decoded.points[2].elevationIncomplete)
        XCTAssertEqual(decoded.points[2].surface, 3)
        XCTAssertEqual(decoded.totalAscentMeters, 0)
    }

    func testDensifyingIncompleteElevationKeepsOnlyTheMeasuredEndpoints() throws {
        let points = [
            RoutePoint(coordinate: Coordinate(latitude: 47, longitude: 8), elevationMeters: 100),
            RoutePoint(coordinate: Coordinate(latitude: 47, longitude: 8.1), elevationMeters: 200, surface: 1, elevationIncomplete: true),
        ]
        let decoded = RouteObject(RouteObjectCodec.encode(points: points, waypoints: [], name: "Gap", bikeType: .road))
        XCTAssertGreaterThan(decoded.points.count, 2)
        XCTAssertEqual(decoded.points.first?.elevationMeters, 100)
        XCTAssertEqual(decoded.points.last?.elevationMeters, 200)
        for point in decoded.points.dropFirst().dropLast() {
            XCTAssertNil(point.elevationMeters, "a synthetic point is not a measured endpoint")
        }
        XCTAssertTrue(decoded.points.dropFirst().allSatisfy(\.elevationIncomplete))
        XCTAssertEqual(decoded.totalAscentMeters, 0)
    }

    func testEmptyGeometryEncodesToEmptyData() {
        XCTAssertTrue(RouteObjectCodec.encode(points: [], waypoints: [], name: "Nothing", bikeType: .road).isEmpty)
    }

    // MARK: Encoder-determinism pin

    /// Adoption re-links an unlinked device copy by comparing a fresh OBCR re-encode's CRC-32
    /// against the catalog, so byte-determinism is load-bearing: one different byte would silently
    /// degrade adoption to a re-upload. An encoder change must re-pin `goldenCRC` on purpose.
    func testEncoderIsByteDeterministicForAdoption() {
        let elevations: [Double] = [500, 512, 524, 540, 560, 548, 536, 520, 505]
        let points = elevations.enumerated().map { i, ele in
            RoutePoint(
                coordinate: Coordinate(
                    latitude: 47.0 + 0.002 * Double(i), longitude: 11.0 + 0.001 * Double(i % 2)),
                elevationMeters: ele)
        }
        let route = RouteGeometry(
            name: "Determinism Pin", points: points,
            waypoints: [Waypoint(index: 0, name: "Start", distanceAlongMeters: 0,
                                 coordinate: points[0].coordinate,
                                 category: .water, lateralOffsetMeters: -42)])

        let first = RouteObjectCodec.encode(points: route.points, waypoints: route.waypoints, name: route.name!, bikeType: .road)
        let second = RouteObjectCodec.encode(points: route.points, waypoints: route.waypoints, name: route.name!, bikeType: .road)
        XCTAssertEqual(first, second, "the OBCR encode must be byte-identical run to run")

        let goldenCRC: UInt32 = 0xAA1B381C
        XCTAssertEqual(
            CRC32.checksum(first), goldenCRC,
            "OBCR encoding changed; adoption's re-encode CRC moved — re-pin goldenCRC consciously")

        // `payloadCRC(for:)` is the CRC adoption compares, so it must equal the raw encode's CRC.
        let record = PlannedRouteRecord(
            summary: RouteSummary(
                id: RouteID("pin"), name: "Determinism Pin",
                distanceMeters: 0, elevationGainMeters: 0),
            route: route)
        XCTAssertEqual(RouteObjectCodec.payloadCRC(for: record), goldenCRC)
    }
}
