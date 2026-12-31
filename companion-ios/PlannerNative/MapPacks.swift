import Foundation

/// The map packs of specs/planner-offline.md#grid-publication-and-selection.
enum MapPack {
    static func base(_ z: Int) -> Int { z < 7 ? 0 : z < 9 ? 7 : 9 }
    static func square(_ level: Int, z: Int, x: Int, y: Int) -> String { "\(level)-\(x >> (z - level))-\(y >> (z - level))" }
    /// The names that the pack of a tile can have. The first that exists holds the tile.
    static func names(z: Int, x: Int, y: Int) -> [String] {
        stride(from: z, through: base(z), by: -1).map { square($0, z: z, x: x, y: y) + ".pmtiles" }
    }
    static func installed(_ root: URL, kind: String, z: Int, x: Int, y: Int) -> URL? {
        names(z: z, x: x, y: y).lazy.map { root.appendingPathComponent("maps/tiles/\(kind)/\($0)") }
            .first { FileManager.default.fileExists(atPath: $0.path) }
    }
}

/// The tiles of an online release: the block index beside a layer's TileJSON names its packs.
struct OnlinePacks: Sendable {
    /// The bytes of an object, or of a range of it; nil for an object that does not exist.
    typealias Read = @Sendable (URL, Range<UInt64>?) async throws -> Data?
    private struct Pointer: Decodable { let sha256: String; let encoding: String }

    private let read: Read
    private let blocks = Recent<[String: Pointer]>()
    private let archives = Recent<PMTilesArchive>()

    init(read: @escaping Read) { self.read = read }

    /// The tile of the layer that the TileJSON `layer` describes; nil where the layer has none.
    func tile(_ layer: URL, z: Int, x: Int, y: Int) async throws -> Data? {
        let kind = layer.deletingPathExtension().lastPathComponent
        let block = MapPack.square(max(0, MapPack.base(z) - 2), z: z, x: x, y: y)
        let index = layer.deletingLastPathComponent().appendingPathComponent("tiles/\(kind)/\(block).json")
        let files = try await blocks.value(index) { [read] in
            guard let data = try await read(index, nil) else { return [:] }
            guard data.count <= 65536 else { throw URLError(.dataLengthExceedsMaximum) }
            return try JSONDecoder().decode([String: Pointer].self, from: data)
        }
        guard let pack = MapPack.names(z: z, x: x, y: y).lazy.compactMap({ files[$0] }).first else { return nil }
        guard pack.encoding == "identity", pack.sha256.count == 64, pack.sha256.allSatisfy({ $0.isHexDigit && $0.isASCII }),
              let object = URL(string: "/objects/\(pack.sha256)", relativeTo: layer)?.absoluteURL else { throw URLError(.cannotParseResponse) }
        let archive = try await archives.value(object) { [read] in
            try await PMTilesArchive { range in
                guard let data = try await read(object, range) else { throw URLError(.fileDoesNotExist) }
                return data
            }
        }
        return try await archive.tile(z: z, x: x, y: y)
    }
}

/// The last 64 loads by address. A failed load leaves, so the next reader tries again.
actor Recent<Value: Sendable> {
    private var loads: [(url: URL, task: Task<Value, any Error>)] = []

    func value(_ url: URL, load: @escaping @Sendable () async throws -> Value) async throws -> Value {
        let task: Task<Value, any Error>
        if let at = loads.firstIndex(where: { $0.url == url }) {
            let kept = loads.remove(at: at)
            loads.append(kept); task = kept.task
        } else {
            // Readers share a load, so it goes on when the reader that began it is cancelled.
            task = Task { try await load() }
            loads.append((url, task))
            if loads.count > 64 { loads.removeFirst() }
        }
        do { return try await task.value } catch {
            loads.removeAll { $0.task == task }
            throw error
        }
    }
}
