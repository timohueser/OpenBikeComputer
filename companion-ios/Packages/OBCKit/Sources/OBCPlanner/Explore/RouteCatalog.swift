import Foundation
import OBCDomain

/// The files of the route catalog around a place (`specs/route-catalog.md`). A file never changes, so each one stays on disk, and
/// so does the last release: what was open once needs no signal.
public actor RouteCatalog {
    public struct File: Equatable, Sendable { public let name: String; public let json: Data }
    public struct Part: Sendable { public let release: PlannerRelease; public let files: [File] }

    private let disk: KeptFiles
    /// Gives the active release. True reads the catalogue again.
    private let active: @Sendable (Bool) async throws -> PlannerRelease
    private var blocks: [URL: Task<[String: Pointer], Error>] = [:]

    public init(folder: URL = URL.cachesDirectory.appending(path: "RouteCatalog"),
                transport: @escaping KeptFiles.Transport = KeptFiles.live,
                active: @escaping @Sendable (Bool) async throws -> PlannerRelease = { try await $0 ? PlannerService.shared.reloadedRelease() : PlannerService.shared.release() }) {
        disk = KeptFiles(folder: folder, transport: transport); self.active = active
    }

    /// The routes of a kind with their facts, and the long trails: all of a small release, else those around `place`.
    public func load(_ activity: RouteActivity, near place: Coordinate?) async throws -> Part {
        try await onActive { release in
            guard let routes = release.routes else { return Part(release: release, files: []) }
            let cells = GridCell.all(of: release, near: place), kind = activity == .touring ? "bicycle" : activity.rawValue
            var wanted = cells.map { (routes.replacing("{activity}", with: kind), $0) }
            if let facts = release.facts { wanted += cells.map { (facts, $0) } }
            if let trails = release.trails { wanted += Set(cells.map(\.parent)).sorted { $0.name < $1.name }.map { (trails, $0) } }
            let files = try await withThrowingTaskGroup(of: (Int, File).self) { group in
                for (index, (template, cell)) in wanted.enumerated() { group.addTask { (index, try await self.file(template, cell)) } }
                var files: [(Int, File)] = []
                for try await file in group { files.append(file) }
                return files.sorted { $0.0 < $1.0 }.map(\.1)
            }
            return Part(release: release, files: files)
        }
    }

    /// The whole record of a long trail.
    public func trail(_ id: Int) async throws -> Data {
        try await onActive { release in
            guard let url = release.trail.flatMap({ URL(string: $0.replacing("{id}", with: String(id))) }) else { throw PlannerFailure.unavailable }
            return try await self.disk.data("trail-\(id)-\(url.path.split(separator: "/").dropFirst().first ?? "")", from: url)
        }
    }

    /// Runs `body` with the active release. A file that is missing means that a newer release took its place. Without a signal the
    /// last release answers from the disk.
    private func onActive<T>(_ body: (PlannerRelease) async throws -> T) async throws -> T {
        let release: PlannerRelease
        do { release = try await active(false) } catch {
            try Task.checkCancellation()
            guard let data = disk.read("release.json"), let last = try? JSONDecoder().decode(PlannerRelease.self, from: data) else { throw error }
            return try await body(last)
        }
        func run(_ release: PlannerRelease) async throws -> T {
            let answer = try await body(release)
            if let data = try? JSONEncoder().encode(release) { disk.keep(data, as: "release.json") }
            return answer
        }
        do { return try await run(release) } catch is KeptFiles.Missing {
            let next = try await active(true)
            guard next.id != release.id else { throw PlannerFailure.invalidData }
            do { return try await run(next) } catch is KeptFiles.Missing { throw PlannerFailure.invalidData }
        }
    }

    // MARK: Files

    /// Where the bytes of a file of the grid are (`specs/planner-release.md`).
    private struct Pointer: Decodable { let sha256: String; let encoding: String; let bytes: Int }

    private func file(_ template: String, _ cell: GridCell) async throws -> File {
        guard let block = URL(string: template.replacing("{cell}", with: cell.block)), let pointer = try await pointers(block)["\(cell.name).json"] else { throw KeptFiles.Missing() }
        guard pointer.sha256.count == 64, pointer.sha256.allSatisfy(\.isHexDigit), let url = URL(string: "/objects/\(pointer.sha256)", relativeTo: block) else { throw PlannerFailure.invalidData }
        let data = try await disk.data(pointer.sha256, from: url, bytes: pointer.bytes)
        guard let json = pointer.encoding == "gzip" ? data.gunzipped() : data else { throw PlannerFailure.invalidData }
        return File(name: pointer.sha256, json: json)
    }

    /// The index of a block. The cells of a block share one request.
    private func pointers(_ url: URL) async throws -> [String: Pointer] {
        let task = blocks[url] ?? Task { [disk] in
            let data = try await disk.data(url.path.split(separator: "/").joined(separator: "-"), from: url)
            guard let block = try? JSONDecoder().decode([String: Pointer].self, from: data) else { throw PlannerFailure.invalidData }
            return block
        }
        blocks[url] = task
        do { return try await task.value } catch { blocks[url] = nil; throw error }
    }
}

/// A square of the grid that the catalog is cut into: zoom 9 for the routes, zoom 7 for the long trails.
struct GridCell: Hashable, Sendable {
    let zoom, x, y: Int
    var name: String { "\(zoom)-\(x)-\(y)" }
    /// The name of the block index that lists the cell.
    var block: String { "\(zoom - 4)-\(x >> 4)-\(y >> 4)" }
    var parent: GridCell { GridCell(zoom: zoom - 2, x: x >> 2, y: y >> 2) }

    /// The cells of the ground of `release`. Of more than twelve, those around `place`.
    static func all(of release: PlannerRelease, near place: Coordinate?) -> [GridCell] {
        let n = 512.0
        func column(_ lon: Double) -> Double { (lon + 180) / 360 * n }
        func row(_ lat: Double) -> Double { (1 - asinh(tan(lat * .pi / 180)) / .pi) / 2 * n }
        var cells = Set<GridCell>()
        for area in release.areas ?? [release.bounds] {
            // An area ends at the edge of a cell without touching the next one.
            let columns = Int(column(area[0]) + 1e-7)...max(Int(column(area[0]) + 1e-7), Int(column(area[2]) - 1e-7))
            let rows = Int(row(area[3]) + 1e-7)...max(Int(row(area[3]) + 1e-7), Int(row(area[1]) - 1e-7))
            for x in columns { for y in rows { cells.insert(GridCell(zoom: 9, x: x, y: y)) } }
        }
        let all = cells.sorted { ($0.x, $0.y) < ($1.x, $1.y) }
        guard all.count > 12 else { return all }
        let bounds = release.bounds, middle = place ?? Coordinate(latitude: (bounds[1] + bounds[3]) / 2, longitude: (bounds[0] + bounds[2]) / 2)
        let x = Int(column(middle.longitude)), y = Int(row(middle.latitude))
        return all.filter { abs($0.x - x) < 2 && abs($0.y - y) < 2 }
    }
}

extension Data {
    /// The content of a gzip file. The system reads the bare deflate stream between its header and its checksum.
    func gunzipped() -> Data? {
        let bytes = [UInt8](prefix(1024))
        guard count > 18, bytes[0] == 0x1f, bytes[1] == 0x8b, bytes[2] == 8 else { return nil }
        let flags = bytes[3]
        var start = 10
        if flags & 4 != 0 { start += 2 + Int(bytes[10]) + Int(bytes[11]) << 8 }
        for text in [UInt8(8), 16] where flags & text != 0 {
            guard start < bytes.count, let end = bytes[start...].firstIndex(of: 0) else { return nil }
            start = end + 1
        }
        if flags & 2 != 0 { start += 2 }
        guard start < count - 8 else { return nil }
        return try? (dropFirst(start).dropLast(8) as NSData).decompressed(using: .zlib) as Data
    }
}
