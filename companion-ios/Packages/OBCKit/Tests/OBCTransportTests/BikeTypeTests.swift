import Foundation
import Testing
import OBCDomain
@testable import OBCTransport

/// The `obcr-route.md` §1.2 estimate against the shared vector file, and the bike-type byte in
/// the OBCR header.
struct BikeTypeTests {
    private static let vectorsDir = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent()  // OBCTransportTests
        .deletingLastPathComponent()  // Tests
        .deletingLastPathComponent()  // OBCKit
        .deletingLastPathComponent()  // Packages
        .deletingLastPathComponent()  // companion-ios
        .deletingLastPathComponent()  // repo root
        .appendingPathComponent("specs/vectors")

    @Test
    func estimateMatchesTheSharedVectorFile() throws {
        let csv = try String(contentsOf: Self.vectorsDir.appendingPathComponent("eta.csv"), encoding: .utf8)
        let rows = csv.split(separator: "\n").drop { !$0.hasPrefix("bike,") }.dropFirst()
        for row in rows {
            let fields = row.split(separator: ",").map { UInt64($0.trimmingCharacters(in: .whitespaces))! }
            let bike = try #require(BikeType(rawValue: UInt8(fields[0])))
            let seconds = bike.estimatedSeconds(distanceMeters: UInt32(fields[1]), ascentMeters: UInt32(fields[2]))
            #expect(UInt64(seconds) == fields[3], "\(row)")
        }
        #expect(rows.count >= 4 * 10, "the vector file covers every type")
    }

    @Test
    func anUploadCarriesTheType() {
        let points = (0..<3).map {
            RoutePoint(coordinate: Coordinate(latitude: 47 + 0.01 * Double($0), longitude: 11), elevationMeters: 500)
        }
        let bytes = RouteObjectCodec.encode(points: points, waypoints: [], name: "Ridge Loop", bikeType: .mtb)
        #expect(RouteObject(bytes).bikeType == .mtb)
    }
}
