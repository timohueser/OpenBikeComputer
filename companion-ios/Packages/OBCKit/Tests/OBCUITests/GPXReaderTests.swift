import Foundation
import OBCDomain
import OBCPlanner
import OBCTransport
@testable import OBCUI
import Testing

struct GPXReaderTests {
    private static func file(_ body: String) -> Data { Data("<gpx version=\"1.1\" xmlns=\"http://www.topografix.com/GPX/1/1\">\(body)</gpx>".utf8) }
    /// Two points 1.1 km apart, the second at `time`.
    private static func track(_ time: String = "", kind: String = "") -> Data {
        file("""
        <metadata><name>Test &amp; Tour</name></metadata><wpt lat="47.006" lon="8.001"><name>Hut</name><desc>Closed on Mondays</desc></wpt>
        <trk><name>Another name</name>\(kind)<trkseg><trkpt lat="47.00" lon="8"><ele>500</ele>\(time.isEmpty ? "" : "<time>2026-05-01T08:00:00Z</time>")</trkpt>
        <trkpt lat="999" lon="8"><ele>1</ele></trkpt><trkpt lat="47.01" lon="8"><ele>540.5</ele>\(time)</trkpt></trkseg></trk>
        """)
    }

    @Test func aFileGivesItsLineItsNameAndItsPlaces() throws {
        let plan = try #require(GPXReader.plan(Self.track(), named: "file")).plan
        #expect(plan.name == "Test & Tour" && plan.bike == nil)
        #expect(plan.points.map(\.kind) == [.start, .finish, .marker])
        #expect(plan.points[1].drawn?.map(\.elevationMeters) == [500, 540.5], "a point off the globe is no point")
        #expect(plan.points[2].label == "Hut" && plan.points[2].note == "Closed on Mondays")
    }
    @Test func withoutATrackTheRouteIsTheLine() throws {
        let body = "<rte><rtept lat=\"47\" lon=\"8\"></rtept><rtept lat=\"47.1\" lon=\"8\"/></rte>"
        let plan = try #require(GPXReader.plan(Self.file(body), named: "Old route")).plan
        #expect(plan.name == "Old route" && plan.points.map(\.coordinate.latitude) == [47, 47.1])
    }
    @Test(arguments: ["", "<trk><trkseg><trkpt lat=\"47\" lon=\"8\"/></trkseg></trk>", "<trk><trkseg>", "<wpt lat=\"47\" lon=\"8\"/>"])
    func aFileWithoutALineGivesNothing(_ body: String) { #expect(GPXReader.plan(Self.file(body), named: "x") == nil) }

    @Test(arguments: [("", "<type>mountain_biking</type>", RouteActivity.mtb), ("", "<type>Hiking</type>", .hiking), ("<time>2026-05-01T08:20:00Z</time>", "", .hiking), ("<time>2026-05-01T08:03:00Z</time>", "", nil)])
    func theFileTellsWhoItIsFor(_ time: String, _ kind: String, _ activity: RouteActivity?) {
        #expect(GPXReader.plan(Self.track(time, kind: kind), named: "x")?.plan.bike == activity?.rawValue)
    }

    @MainActor @Test func aFileComesInWithoutASignalAndOnlyOnce() async throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "\(UUID().uuidString).gpx")
        try Self.track("<time>2026-05-01T08:20:00Z</time>").write(to: file)
        defer { try? FileManager.default.removeItem(at: file) }
        let library = Library(InMemoryLibraryStore())
        let first = await library.add(file, with: NoSignal()), again = await library.add(file, with: NoSignal())
        #expect(first != nil && first == again)
        let route = try #require(library.routes.first)
        #expect(library.routes.count == 1 && route.name == "Test & Tour" && route.activity == .hiking && library.notice == nil)
        // 1.1 km at 4.5 km/h.
        #expect(abs((route.seconds ?? 0) - 890) < 5 && abs(route.ascent - 40.5) < 0.1)
        try Data("no file".utf8).write(to: file)
        #expect(await library.add(file, with: NoSignal()) == nil && library.notice == "No route in \(file.lastPathComponent)")
    }
}

private struct NoSignal: PlannerDataSource {
    func release() async throws -> PlannerRelease { throw PlannerFailure.unavailable }
    func route(points: [Coordinate], turnarounds: [Int], activity: RouteActivity, preference: RoutePreference, release: PlannerRelease) async throws -> PlannedPath { throw PlannerFailure.unavailable }
    func search(_ query: PlannerSearchQuery, release: PlannerRelease) async throws -> [PlannerPlace] { [] }
}
