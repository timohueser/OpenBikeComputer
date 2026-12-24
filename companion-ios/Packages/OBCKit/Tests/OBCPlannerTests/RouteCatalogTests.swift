import Foundation
import OBCDomain
import Testing
@testable import OBCPlanner

@Suite("Route catalog files")
struct RouteCatalogTests {
    private let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    /// The files of a host, and the paths that were asked for.
    private actor Host {
        var files: [String: Data] = [:]
        var asked: [String] = []
        var isOff = false
        func put(_ path: String, _ data: Data) { files[path] = data }
        func switchOff() { isOff = true }
        func answer(_ url: URL) throws -> (Data, URLResponse) {
            guard !isOff else { throw URLError(.notConnectedToInternet) }
            asked.append(url.path)
            let data = files[url.path]
            return (data ?? Data(), HTTPURLResponse(url: url, statusCode: data == nil ? 404 : 200, httpVersion: nil, headerFields: nil)!)
        }
    }
    private static func release(_ name: String, bounds: [Double]) -> PlannerRelease {
        let host = URL(string: "https://maps.test")!
        return PlannerRelease(id: name, region: "test", bounds: bounds, basemap: host, places: host, glyphs: "", sprites: "", terrain: "", terrain_attribution: "",
                              search: host, routing: host, manifest: host, overlays: host, routes: "https://maps.test/\(name)/{activity}/{cell}.json",
                              trail: "https://maps.test/\(name)/long/{id}.json")
    }
    /// Puts `text` in the host as the packed file of the only cell of the bounds.
    private func put(_ text: String, digest: Character, release: String, in host: Host) async throws {
        let packed = try gzip(Data(text.utf8)), hash = String(repeating: digest, count: 64)
        await host.put("/objects/\(hash)", packed)
        await host.put("/\(release)/hiking/5-16-11.json", Data(#"{"9-267-180.json": {"sha256": "\#(hash)", "encoding": "gzip", "bytes": \#(packed.count), "decoded_bytes": 1}}"#.utf8))
    }
    private func gzip(_ data: Data) throws -> Data {
        Data([0x1f, 0x8b, 8, 8, 0, 0, 0, 0, 0, 3]) + Data("a.json\0".utf8) + (try (data as NSData).compressed(using: .zlib) as Data) + Data(count: 8)
    }
    private static let oneCell = [8.0, 46.8, 8.1, 46.9]

    @Test func aCellComesThroughItsBlockAndStaysOnThePhone() async throws {
        let host = Host(), release = Self.release("one", bounds: Self.oneCell)
        try await put(#"{"routes": []}"#, digest: "a", release: "one", in: host)
        await host.put("/one/long/7.json", Data("{}".utf8))
        let online = RouteCatalog(folder: folder, transport: { try await host.answer($0.url!) }, active: { _ in release })
        let part = try await online.load(.hiking, near: nil)
        #expect(part.files.map { String(decoding: $0.json, as: UTF8.self) } == [#"{"routes": []}"#])
        #expect(try await online.trail(7) == Data("{}".utf8))

        await host.switchOff()
        let offline = RouteCatalog(folder: folder, transport: { try await host.answer($0.url!) }, active: { _ in throw PlannerFailure.unavailable })
        #expect(try await offline.load(.hiking, near: nil).files == part.files)
        #expect(try await offline.trail(7) == Data("{}".utf8))
        await #expect(throws: PlannerFailure.unavailable) { try await offline.load(.mtb, near: nil) }
    }

    @Test func aReleaseThatIsGoneGivesWayToTheNextOne() async throws {
        let host = Host(), old = Self.release("old", bounds: Self.oneCell), new = Self.release("new", bounds: Self.oneCell)
        try await put("new", digest: "b", release: "new", in: host)
        let catalog = RouteCatalog(folder: folder, transport: { try await host.answer($0.url!) }, active: { $0 ? new : old })
        let part = try await catalog.load(.hiking, near: nil)
        #expect(part.release.id == "new" && part.files.map(\.json) == [Data("new".utf8)])
    }

    @Test func aLargeReleaseLoadsTheCellsAroundThePlace() {
        let alps = Self.release("alps", bounds: [5, 44, 16, 49]), lucerne = Coordinate(latitude: 47.05, longitude: 8.3)
        let near = GridCell.all(of: alps, near: lucerne)
        #expect(near.count == 9 && near.contains(GridCell(zoom: 9, x: 267, y: 180)))
        // The live region: three columns and three rows.
        #expect(GridCell.all(of: Self.release("lucerne", bounds: [7.6, 46.47, 8.95, 47.25]), near: lucerne).map(\.name)
            == [266, 267, 268].flatMap { x in [179, 180, 181].map { "9-\(x)-\($0)" } })
        // Bounds at the edges of a cell stay inside it.
        #expect(GridCell.all(of: Self.release("one", bounds: [7.734375, 46.558860303117164, 8.4375, 47.040182144806664]), near: nil).map(\.name) == ["9-267-180"])
    }
}
