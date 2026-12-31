import Foundation
import OBCDomain
import Testing
@testable import OBCPlanner

@Suite("Offline maps")
struct OfflineMapsTests {
    @Test func gridCoverageRoundsOutwardAndClipsToPublishedBounds() throws {
        let data = Data(#"{"format":1,"zoom":9,"bounds":[7.45,47.5,10.5,49.85]}"#.utf8)
        let coverage = try JSONDecoder().decode(OfflineCoverage.self, from: data)
        let cells = coverage.cells(covering: [7.5,47.6,8.3,48.2])
        #expect(cells.count == 4)
        #expect(cells.map { $0[0] }.min() == 7.45)
        #expect(cells.map { $0[2] }.max() == 8.4375)
        #expect(coverage.contains([7.5,47.6,8.3,48.2]))
        #expect(!coverage.contains([7,47.6,8.3,48.2]))
        #expect(coverage.cells(covering: [0,0,1,1]).isEmpty)
    }

    @Test func aQuoteUsesItsPinnedSourceAndInstallsFromThePoolAndTheService() async throws {
        let root = temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [RefusingQuoteHTTP.self]
        let url = URL(string: "https://planner.test/")!
        let release = PlannerRelease(id: String(repeating: "a", count: 64), region: "test", bounds: [7,47,9,49], basemap: url,
            places: url, glyphs: "", sprites: "", terrain: "", terrain_attribution: "", search: url, routing: url, manifest: url,
            overlays: url, downloads: URL(string: "https://stable.test/entry")!)
        let planner = PlannerService(release: release) { _ in throw URLError(.notConnectedToInternet) }
        let store = OfflineMapStore(root: root, routing: FakeRouting(), planner: planner,
                                    session: URLSession(configuration: configuration), capacity: { _ in 1 << 30 })
        let quote = try await store.prepare(bounds: [7,47,9,49], name: "Pinned area") { _, _ in }
        #expect(quote.source == OfflineQuoteHTTP.source)
        #expect(quote.map.name == "Pinned area")
        #expect(quote.map.bounds == [7,47,9,49])
        #expect(quote.map.id == quote.bundle.release.sha256)
        // The pool serves only the routing files, and the source only the map file, which the service writes. The
        // service refuses the map file once: the download waits and tries again.
        try await store.install(quote, allowMobileData: true) { _, _, _ in }
        #expect(try await store.maps() == [quote.map])
        #expect(RefusingQuoteHTTP.refused)
    }

    /// The live catalogue names no `downloads`: the store uses the shared service of the legacy planner.
    @Test func aCatalogueWithoutDownloadsUsesTheSharedOfflineService() async throws {
        let root = temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let configuration = URLSessionConfiguration.ephemeral
        configuration.protocolClasses = [OfflineQuoteHTTP.self]
        let host = "https://planner.test"
        let active: [String: Any] = ["id": String(repeating: "a", count: 64), "region": "test", "bounds": [7, 47, 9, 49],
            "basemap": host + "/basemap.json", "places": host + "/places.json", "glyphs": host + "/fonts/{fontstack}/{range}.pbf",
            "sprites": host + "/sprites", "terrain": host + "/{z}/{x}/{y}.webp", "terrain_attribution": "Terrain",
            "search": host + "/search", "routing": host + "/routing", "manifest": host + "/manifest.json",
            "overlays": host + "/overlays.json"]
        let catalog = try JSONSerialization.data(withJSONObject: ["format": 2, "active": active])
        let planner = PlannerService(catalogURL: URL(string: host + "/planner/catalog.json")!) { request in
            (catalog, HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!)
        }
        let release = try await planner.release()
        #expect(release.downloads == nil)
        let store = OfflineMapStore(root: root, routing: FakeRouting(), planner: planner,
                                    session: URLSession(configuration: configuration), capacity: { _ in 1 << 30 })
        let quote = try await store.prepare(bounds: [7,47,9,49], name: "Shared service") { _, _ in }
        #expect(quote.source == OfflineQuoteHTTP.source)
    }

    @Test func installationVerifiesAndLinksFilesBeforeMakingThemAvailable() async throws {
        let root = temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let (prepared, bytes) = try fixture()
        let quote = prepared.named("Trip area")
        #expect(quote.map.name == "Trip area")
        let store = OfflineMapStore(root: root, routing: FakeRouting())
        try stage(quote, bytes: bytes, root: root)
        try await store.install(quote, allowMobileData: false) { _, _, _ in }
        #expect(try await store.maps() == [quote.map])
        #expect(try await store.pending() == nil)
        let installed = root.appending(path: "releases/\(quote.map.id)/maps/data.json")
        #expect(try Data(contentsOf: installed) == bytes)
        let object = root.appending(path: "objects/\(OfflineBundle.hash(bytes))")
        let attributes = try FileManager.default.attributesOfItem(atPath: object.path)
        #expect((attributes[.referenceCount] as? NSNumber)?.intValue == 2)
        // Reinstall from verified objects needs no transport files or network.
        try await store.install(quote, allowMobileData: false) { _, _, _ in }
        try await store.remove(quote.map)
        #expect(try await store.maps().isEmpty)
        #expect(!FileManager.default.fileExists(atPath: object.path))
    }

    @Test func mapsOfOnePackageInstallTheirUnionAndTheLastRemovalDeletesIt() async throws {
        let root = temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let cell = Data("cell".utf8)
        let object = OfflineFile(bytes: Int64(cell.count), sha256: OfflineBundle.hash(cell), part_bytes: 10)
        let routing = FakeRouting(objects: [object])
        let store = OfflineMapStore(root: root, routing: routing)
        let (first, firstBytes) = try fixture(content: "first", bounds: [7,47,8,48])
        let (second, secondBytes) = try fixture(content: "second", bounds: [7.5,47.5,8.5,48.5])
        #expect(first.map.routing == second.map.routing)
        for (quote, bytes) in [(first, firstBytes), (second, secondBytes)] {
            try stage(quote, bytes: bytes, root: root)
            try cell.write(to: root.appending(path: "downloads/\(object.sha256)"))
            try await store.install(quote, allowMobileData: false) { _, _, _ in }
            #expect(!FileManager.default.fileExists(atPath: root.appending(path: "objects/\(object.sha256)").path))
        }
        try await store.remove(first.map)
        try await store.remove(second.map)
        let calls = await routing.calls
        #expect(calls.map(\.areas) == [[first.map.bounds], [first.map.bounds, second.map.bounds], [second.map.bounds], []])
        // `maps.json` lists a map only after its install, and keeps a removed map until the install of the others.
        #expect(calls.map(\.listed) == [[], [first.map.id], [first.map.id, second.map.id], [second.map.id]])
        #expect(calls.allSatisfy { $0.target == store.routing(first.map) })
        #expect(try await store.maps().isEmpty)
    }

    @Test func aStoppedRoutingInstallLinksNothingAndADiscardLeavesNothing() async throws {
        let root = temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let cell = Data("cell".utf8)
        let object = OfflineFile(bytes: Int64(cell.count), sha256: OfflineBundle.hash(cell), part_bytes: 10)
        // Two parts with equal bytes share one object, which downloads once.
        let routing = FakeRouting(objects: [object, object], stops: true)
        let store = OfflineMapStore(root: root, routing: routing)
        let (quote, bytes) = try fixture()
        try stage(quote, bytes: bytes, root: root)
        try cell.write(to: root.appending(path: "downloads/\(object.sha256)"))
        await #expect(throws: CancellationError.self) {
            try await store.install(quote, allowMobileData: false) { _, _, _ in }
        }
        let exists = { (path: String) in FileManager.default.fileExists(atPath: root.appending(path: path).path) }
        #expect(try await store.maps().isEmpty)
        #expect(try await store.pending()?.routing == [object, object])
        #expect(exists("objects/\(object.sha256)"))
        #expect(!exists("releases/\(quote.map.id)"))
        #expect(FileManager.default.fileExists(atPath: store.routing(quote.map).path))
        // The stopped install wrote no `package.json`: the discard deletes the folder without the installer.
        try await store.discardPending()
        #expect(await routing.calls.count == 1)
        #expect(!FileManager.default.fileExists(atPath: store.routing(quote.map).path))
        #expect(!exists("objects/\(object.sha256)") && !exists("pending.json") && !exists("downloads"))
        #expect(try FileManager.default.contentsOfDirectory(atPath: root.appending(path: "releases").path).isEmpty)
    }

    /// A removal that stopped before `maps.json` leaves a listed map without its cells: the reinstall of the
    /// listed maps fails on them, and the discard goes on.
    @Test func aDiscardKeepsTheListedMapsWhoseCellsAreGone() async throws {
        let root = temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let routing = FakeRouting()
        let store = OfflineMapStore(root: root, routing: routing)
        let (listed, listedBytes) = try fixture(content: "listed")
        try stage(listed, bytes: listedBytes, root: root)
        try await store.install(listed, allowMobileData: false) { _, _, _ in }
        let (paused, _) = try fixture(content: "paused", bounds: [8,48,9,49])
        try stage(paused, bytes: Data("bad".utf8), root: root)
        await #expect(throws: PlannerFailure.invalidData) {
            try await store.install(paused, allowMobileData: false) { _, _, _ in }
        }
        await routing.fail(PlannerFailure.invalidData)
        try await store.discardPending()
        #expect(try await store.pending() == nil)
        #expect(try await store.maps() == [listed.map])
        #expect(FileManager.default.fileExists(atPath: store.routing(listed.map).path))
    }

    @Test func aNewMapOfThePackageDropsTheCachedSource() async throws {
        let root = temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let store = OfflineMapStore(root: root, routing: FakeRouting())
        let (first, firstBytes) = try fixture(content: "first")
        let (second, secondBytes) = try fixture(content: "second", bounds: [9.5,49.5,10,50])
        try stage(first, bytes: firstBytes, root: root)
        try await store.install(first, allowMobileData: false) { _, _, _ in }
        let local = RecordingSource(local: true), opens = Counter()
        let planner = LocalFirstPlanner(store: store, online: RecordingSource(local: false)) { _, _, _ in
            await opens.add()
            return local
        }
        let release = try await planner.release()
        let points = [Coordinate(latitude: 48, longitude: 8), Coordinate(latitude: 48.1, longitude: 8.1)]
        for _ in 0..<2 { _ = try await planner.route(points: points, activity: .gravel, preference: .balanced, release: release) }
        #expect(await opens.count == 1)
        try stage(second, bytes: secondBytes, root: root)
        try await store.install(second, allowMobileData: false) { _, _, _ in }
        _ = try await planner.route(points: points, activity: .gravel, preference: .balanced, release: release)
        #expect(await opens.count == 2)
    }

    @Test func corruptTransportNeverReplacesAnInstalledMapAndCanBeRetried() async throws {
        let root = temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let store = OfflineMapStore(root: root, routing: FakeRouting())
        let (old, oldBytes) = try fixture(content: "old")
        try stage(old, bytes: oldBytes, root: root)
        try await store.install(old, allowMobileData: false) { _, _, _ in }
        let (next, nextBytes) = try fixture(content: "new")
        try stage(next, bytes: Data("bad".utf8), root: root)
        await #expect(throws: PlannerFailure.invalidData) {
            try await store.install(next, allowMobileData: false) { _, _, _ in }
        }
        #expect(try await store.maps() == [old.map])
        #expect(try await store.pending()?.map == next.map)
        try stage(next, bytes: nextBytes, root: root)
        try await store.install(next, allowMobileData: false) { _, _, _ in }
        #expect(try await store.maps().count == 2)
    }

    @Test func compressedFilesAreVerifiedAndTemporaryCopiesAreRemoved() async throws {
        let root = temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let (quote, _) = try fixture(content: "hello\n", compressed: true)
        let gzip = Data([31,139,8,0,0,0,0,0,2,3,203,72,205,201,201,231,2,0,32,48,58,54,6,0,0,0])
        try stage(quote, bytes: gzip, root: root)
        let store = OfflineMapStore(root: root, routing: FakeRouting())
        try await store.install(quote, allowMobileData: false) { _, _, _ in }
        #expect(try Data(contentsOf: root.appending(path: "releases/\(quote.map.id)/maps/data.json")) == Data("hello\n".utf8))
        #expect(try FileManager.default.contentsOfDirectory(atPath: root.appending(path: "downloads").path).isEmpty)
    }

    @Test func lowStorageBlocksInstallationBeforeItBecomesPending() async throws {
        let root = temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let (quote, _) = try fixture()
        let store = OfflineMapStore(root: root, routing: FakeRouting(), capacity: { _ in 0 })
        await #expect(throws: OfflineMapFailure.self) {
            try await store.install(quote, allowMobileData: true) { _, _, _ in }
        }
        #expect(try await store.maps().isEmpty)
        #expect(try await store.pending() == nil)
    }

    /// A resumed install plans the parts that the folder still lacks, whose objects can be downloaded already.
    @Test func theSpaceCheckCountsThePartsOfDownloadedRoutingObjects() async throws {
        let root = temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let cell = Data("cell".utf8)
        let object = OfflineFile(bytes: Int64(cell.count), sha256: OfflineBundle.hash(cell), part_bytes: 1 << 40)
        let (quote, bytes) = try fixture()
        let store = OfflineMapStore(root: root, routing: FakeRouting(objects: [object]), capacity: { _ in 1 << 30 })
        try stage(quote, bytes: bytes, root: root)
        try cell.write(to: root.appending(path: "objects/\(object.sha256)"))
        do {
            try await store.install(quote, allowMobileData: true) { _, _, _ in }
            Issue.record("The install passed the space check")
        } catch OfflineMapFailure.notEnoughSpace(_, _) {}
        #expect(try await store.maps().isEmpty)
    }

    @Test(arguments: ["../escape", "/absolute", "maps/../../escape", "release.json"])
    func rejectsUnsafeBundlePaths(_ path: String) throws {
        let (quote, _) = try fixture(path: path)
        #expect(throws: PlannerFailure.invalidData) { try quote.bundle.validate(release: quote.release) }
    }

    @Test func localRequestsDoNotTouchNetworkAndCoverageFallsBack() async throws {
        let root = temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let (quote, bytes) = try fixture()
        let store = OfflineMapStore(root: root, routing: FakeRouting())
        try stage(quote, bytes: bytes, root: root)
        try await store.install(quote, allowMobileData: false) { _, _, _ in }
        let local = RecordingSource(local: true), online = RecordingSource(local: false)
        let planner = LocalFirstPlanner(store: store, online: online) { _, _, _ in local }
        let release = try await planner.release()
        #expect(release.isLocal)
        let partial = try await planner.mapRelease(bounds: [8,48,10,50], allowNetwork: false)
        #expect(partial.isLocal)
        await #expect(throws: PlannerFailure.offlineUnavailable) {
            try await planner.mapRelease(bounds: [10,50,11,51], allowNetwork: false)
        }
        let points = [Coordinate(latitude: 48, longitude: 8), Coordinate(latitude: 48.1, longitude: 8.1)]
        _ = try await planner.route(points: points, activity: .gravel, preference: .balanced, release: release)
        let results = try await planner.search(.init(text: "absent", view: [8,48,8.1,48.1]), release: release)
        #expect(results.isEmpty)
        #expect(await online.calls.isEmpty)
        #expect(await local.calls == ["release", "release", "release", "route", "release", "search"])
        let far = [points[0], Coordinate(latitude: 50, longitude: 10)]
        _ = try await planner.route(points: far, activity: .gravel, preference: .balanced, release: release)
        #expect(await online.calls == ["release", "route"])
        await online.fail(.unavailable)
        await #expect(throws: PlannerFailure.offlineUnavailable) {
            try await planner.route(points: far, activity: .gravel, preference: .balanced, release: release)
        }
        await local.fail(.noRoad)
        await online.fail(nil)
        _ = try await planner.route(points: points, activity: .gravel, preference: .balanced, release: release)
        #expect(await online.calls.suffix(2) == ["release", "route"])
        await local.cancel()
        let before = await online.calls.count
        await #expect(throws: CancellationError.self) {
            try await planner.route(points: points, activity: .gravel, preference: .balanced, release: release)
        }
        #expect(await online.calls.count == before)
    }

    @Test func viewportSelectionMovesBetweenDownloadsAndOnlineCoverage() async throws {
        let root = temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let store = OfflineMapStore(root: root, routing: FakeRouting())
        let (first, firstBytes) = try fixture(bounds: [7,47,8,48])
        let (second, secondBytes) = try fixture(content: "second", bounds: [9,49,10,50])
        for (quote, bytes) in [(first, firstBytes), (second, secondBytes)] {
            try stage(quote, bytes: bytes, root: root)
            try await store.install(quote, allowMobileData: false) { _, _, _ in }
        }
        let a = RecordingSource(local: true, id: "first", bounds: first.map.bounds)
        let b = RecordingSource(local: true, id: "second", bounds: second.map.bounds)
        let online = RecordingSource(local: false, id: "online", bounds: [7,47,11,51])
        let planner = LocalFirstPlanner(store: store, online: online) { map, _, _ in map.id == first.map.id ? a : b }
        for (bounds, id) in [([7.2,47.2,7.8,47.8], "first"), ([9.2,49.2,9.8,49.8], "second"),
                             ([10.2,50.2,10.8,50.8], "online")] {
            #expect(try await planner.mapRelease(bounds: bounds).id == id)
        }
    }

    @Test func exactSourceDetailsStayOfflineAtCoverageEdges() async throws {
        let root = temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let (quote, bytes) = try fixture()
        let store = OfflineMapStore(root: root, routing: FakeRouting())
        try stage(quote, bytes: bytes, root: root)
        try await store.install(quote, allowMobileData: false) { _, _, _ in }
        let local = RecordingSource(local: true), online = RecordingSource(local: false)
        let planner = LocalFirstPlanner(store: store, online: online) { _, _, _ in local }
        let release = try await planner.release()
        for view in [[8.985,47.99,9.005,48.01], [6.99,46.99,7.01,47.01]] {
            var query = PlannerSearchQuery(text: "Place", view: view)
            query.source = "n123"
            _ = try await planner.search(query, release: release)
        }
        #expect(await online.calls.isEmpty)
        #expect(await local.searchViews == [[8.985,47.99,9,48.01], [7,47,7.01,47.01]])
        var outside = PlannerSearchQuery(text: "Place", view: [9.01,48,9.03,48.02])
        outside.source = "n456"
        _ = try await planner.search(outside, release: release)
        #expect(await online.calls.last == "search")
    }

    @Test func onlyTheServiceReadsSentencesWhileItAnswers() async throws {
        let root = temporary()
        defer { try? FileManager.default.removeItem(at: root) }
        let (quote, bytes) = try fixture()
        let store = OfflineMapStore(root: root, routing: FakeRouting())
        try stage(quote, bytes: bytes, root: root)
        try await store.install(quote, allowMobileData: false) { _, _, _ in }
        let local = RecordingSource(local: true), online = RecordingSource(local: false)
        let planner = LocalFirstPlanner(store: store, online: online) { _, _, _ in local }
        let release = try await planner.release(), inside = [8, 48, 8.1, 48.1], across = [8.9, 48, 9.1, 48.1]
        func asks(_ bounds: [Double], isSentence: Bool) async throws -> [Int] {
            let before = [await local.asked, await online.asked]
            _ = try await planner.ask(.init(body: Data(), bounds: bounds, isSentence: isSentence), release: release)
            return [await local.asked - before[0], await online.asked - before[1]]
        }
        #expect(try await asks(inside, isSentence: false) == [1, 0])
        #expect(try await asks(across, isSentence: false) == [0, 1])
        #expect(try await asks(inside, isSentence: true) == [0, 1])
        await online.fail(.unavailable)
        #expect(try await asks(inside, isSentence: true) == [1, 1])
        #expect(try await asks(across, isSentence: false) == [1, 1])
        await #expect(throws: PlannerFailure.offlineUnavailable) { try await asks([10, 48, 10.1, 48.1], isSentence: false) }
    }
}

private func temporary() -> URL { FileManager.default.temporaryDirectory.appending(path: UUID().uuidString) }
private let pool = URL(string: "https://pool.test/planner/objects")!
/// The two routing files of each fixture: its maps share one routing package.
private let routingFiles = [OfflineManifest.routingPackage: Data("package".utf8),
                            OfflineManifest.routingDirectory: Data("directory".utf8)]
private func fixture(content: String = "map bytes", path: String = "maps/data.json", compressed: Bool = false,
                     bounds: [Double] = [7,47,9,49]) throws -> (OfflineDownloadQuote, Data) {
    let data = Data(content.utf8), file = OfflineFile(bytes: Int64(data.count), sha256: OfflineBundle.hash(data))
    let routing = routingFiles.mapValues { OfflineFile(bytes: Int64($0.count), sha256: OfflineBundle.hash($0)) }
    let package = routing[OfflineManifest.routingDirectory]!.sha256
    let release = try JSONEncoder().encode(OfflineManifest(format: 1, region: "test", bounds: bounds, routing_package: package,
        offline: .init(format: 4), files: routing.merging([path: file]) { a, _ in a }))
    let gzip = Data([31,139,8,0,0,0,0,0,2,3,203,72,205,201,201,231,2,0,32,48,58,54,6,0,0,0])
    let transport = compressed ? gzip : data
    let entry = OfflineBundle.Entry(bytes: file.bytes, sha256: file.sha256,
        transport: .init(bytes: Int64(transport.count), sha256: OfflineBundle.hash(transport),
                         encoding: compressed ? "gzip" : "identity", service: true))
    let entries = routing.mapValues { OfflineBundle.Entry(bytes: $0.bytes, sha256: $0.sha256,
        transport: .init(bytes: $0.bytes, sha256: $0.sha256, encoding: "identity")) }
    let bundle = OfflineBundle(format: 2, release: .init(bytes: Int64(release.count), sha256: OfflineBundle.hash(release)),
                               objects_url: pool, files: entries.merging([path: entry]) { a, _ in a })
    let map = OfflineMap(id: bundle.release.sha256, name: "Test area", region: "test", bounds: bounds, routing: package,
                         installedBytes: file.bytes)
    return (.init(map: map, transferBytes: entry.transport.bytes, requiredBytes: 0,
                  source: URL(string: "https://invalid.test/")!, bundle: bundle, release: release, routing: []), data)
}
/// Puts `bytes` as the transport of the map file of `quote`, and its routing files as verified objects.
private func stage(_ quote: OfflineDownloadQuote, bytes: Data, root: URL) throws {
    let directory = root.appending(path: "downloads"), objects = root.appending(path: "objects")
    for folder in [directory, objects] { try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true) }
    for (path, entry) in quote.bundle.files {
        if let routing = routingFiles[path] { try routing.write(to: objects.appending(path: entry.sha256)) }
        else { try bytes.write(to: directory.appending(path: entry.transport.sha256)) }
    }
}

private actor Counter {
    var count = 0
    func add() { count += 1 }
}

/// Records the areas of each install, and the maps that `maps.json` lists at that moment. It keeps a
/// folder with `directory.bin` for an install of some areas and deletes it for none; with `stops`, an
/// install of some areas stops after it wrote the folder. After `fail`, each install throws.
private actor FakeRouting: OfflineRouting {
    struct Call: Sendable { let target: URL; let areas: [[Double]]; let listed: [String] }
    var calls: [Call] = []
    let objects: [OfflineFile]
    let stops: Bool
    var failure: (any Error)?
    init(objects: [OfflineFile] = [], stops: Bool = false) { self.objects = objects; self.stops = stops }
    func fail(_ error: any Error) { failure = error }
    func plan(package: URL, directory: URL, target: URL, areas: [[Double]]) throws -> OfflineRoutingPlan {
        OfflineRoutingPlan(objects: objects, bytes: 0)
    }
    func install(package: URL, directory: URL, target: URL, areas: [[Double]], objects: URL,
                 progress: @escaping @Sendable (Int64, Int64) -> Void) throws {
        let list = target.deletingLastPathComponent().deletingLastPathComponent().appending(path: "maps.json")
        let listed = FileManager.default.fileExists(atPath: list.path)
            ? try JSONDecoder().decode([OfflineMap].self, from: Data(contentsOf: list)).map(\.id) : []
        calls.append(Call(target: target, areas: areas, listed: listed))
        if let failure { throw failure }
        if areas.isEmpty {
            try? FileManager.default.removeItem(at: target)
            return
        }
        try FileManager.default.createDirectory(at: target, withIntermediateDirectories: true)
        try Data().write(to: target.appending(path: "directory.bin"))
        if stops { throw CancellationError() }
    }
}

private actor RecordingSource: PlannerDataSource {
    var calls: [String] = []
    var searchViews: [[Double]] = []
    var asked = 0
    var failure: PlannerFailure?
    var cancelled = false
    let local: Bool
    let id: String
    let bounds: [Double]
    init(local: Bool, id: String = "test", bounds: [Double] = [7,47,9,49]) {
        self.local = local; self.id = id; self.bounds = bounds
    }
    func fail(_ error: PlannerFailure?) { failure = error }
    func cancel() { cancelled = true }
    func release() throws -> PlannerRelease {
        calls.append("release")
        let url = URL(string: "https://planner.test/")!
        return PlannerRelease(id: id, region: "test", bounds: bounds, basemap: url, places: url,
            glyphs: "", sprites: "", terrain: "", terrain_attribution: "", search: url, routing: url,
            manifest: local ? URL(fileURLWithPath: "/release.json") : url, overlays: url)
    }
    func route(points: [Coordinate], turnarounds: [Int], activity: RouteActivity, preference: RoutePreference, release: PlannerRelease) throws -> PlannedPath {
        calls.append("route")
        if cancelled { throw CancellationError() }
        if let failure { throw failure }
        return PlannedPath(points: [], distance: 1, ascent: 0, seconds: 1, pointIndices: [], elapsed: [])
    }
    func ask(_ question: PlannerQuestion, release: PlannerRelease) throws -> PlannerAnswer {
        asked += 1
        if let failure { throw failure }
        return try PlannerAnswer(json: "{}")
    }
    func search(_ query: PlannerSearchQuery, release: PlannerRelease) -> [PlannerPlace] {
        calls.append("search")
        if let view = query.view { searchViews.append(view) }
        return []
    }
}

private class OfflineQuoteHTTP: URLProtocol, @unchecked Sendable {
    static let jobID = String(repeating: "d", count: 64)
    static let source = URL(string: "https://pinned.test/planner-api/services/" + String(repeating: "f", count: 64) + "/downloads/bundles/" + jobID)!
    private static let fixed = try! fixture()
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func startLoading() {
        let (quote, map) = Self.fixed
        let url = request.url!
        let data: Data
        let code: Int
        let entries = ["https://stable.test/entry/jobs", "https://releases.openbikecomputer.com/planner-offline/jobs"]
        if entries.contains(url.absoluteString) && request.httpMethod == "POST" {
            data = try! JSONSerialization.data(withJSONObject: ["id": Self.jobID, "state": "ready", "source": Self.source.absoluteString])
            code = 200
        } else if url == Self.source.appending(path: "bundle.json") {
            data = try! JSONEncoder().encode(quote.bundle); code = 200
        } else if url == Self.source.appending(path: "release.json") {
            data = quote.release; code = 200
        } else if let file = routingFiles.values.first(where: { url == pool.appending(path: OfflineBundle.hash($0)) }) {
            data = file; code = 200
        } else if url == Self.source.appending(path: "objects/\(OfflineBundle.hash(map))") {
            (data, code) = Self.refuse() ? (Data(), 503) : (map, 200)
        } else { data = Data(); code = 404 }
        let headers = code == 503 ? ["Retry-After": "0"] : nil
        client?.urlProtocol(self, didReceive: HTTPURLResponse(url: url, statusCode: code, httpVersion: nil, headerFields: headers)!, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: data)
        client?.urlProtocolDidFinishLoading(self)
    }
    override func stopLoading() {}
    /// Whether the service refuses this request for the map file.
    class func refuse() -> Bool { false }
}

/// The quote service of one test, which refuses the first request for the map file as a server over its limit.
private final class RefusingQuoteHTTP: OfflineQuoteHTTP, @unchecked Sendable {
    nonisolated(unsafe) static var refused = false
    override class func refuse() -> Bool { defer { refused = true }; return !refused }
}
