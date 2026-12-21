import Foundation
import MapLibre
import OBCPlanner

/// The catalogue supplies TileJSON metadata. MapLibre requests the tiles through this session only.
final class OnlineTilesProtocol: URLProtocol, @unchecked Sendable {
    private var loading: Task<Void, Never>?

    @MainActor static func install() {
        let config = URLSessionConfiguration.default
        config.protocolClasses = [OnlineTilesProtocol.self] + (config.protocolClasses ?? [])
        MLNNetworkConfiguration.sharedManager.sessionConfiguration = config
    }

    override class func canInit(with request: URLRequest) -> Bool {
        guard let url = request.url else { return false }
        let parts = url.pathComponents
        guard let maps = parts.lastIndex(of: "maps"), maps + 1 < parts.count else { return false }
        return ["basemap.json", "places.json", "terrain.json", "overlays.json"].contains(parts[maps + 1])
    }

    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        guard let url = request.url else { return }
        loading = Task {
            do {
                let data: Data?
                let type: String
                if url.pathExtension == "json" {
                    let bytes = try await TileStore.shared.get(url)
                    guard var metadata = try JSONSerialization.jsonObject(with: bytes) as? [String: Any] else {
                        throw URLError(.cannotParseResponse)
                    }
                    metadata["tiles"] = [url.absoluteString + "/{z}/{x}/{y}"]
                    data = try JSONSerialization.data(withJSONObject: metadata)
                    type = "application/json"
                } else {
                    data = try await TileStore.tile(url)
                    type = url.pathComponents.contains("terrain.json") ? "image/webp" : "application/x-protobuf"
                }
                try Task.checkCancellation()
                let response = HTTPURLResponse(url: url, statusCode: data == nil ? 404 : 200, httpVersion: nil,
                                               headerFields: ["Content-Type": type])!
                client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
                if let data { client?.urlProtocol(self, didLoad: data) }
                client?.urlProtocolDidFinishLoading(self)
            } catch {
                if !Task.isCancelled { client?.urlProtocol(self, didFailWithError: error) }
            }
        }
    }

    override func stopLoading() { loading?.cancel() }
}

private actor TileStore {
    static let shared = TileStore()
    private struct Pointer: Decodable { let sha256: String; let bytes: Int; let encoding: String }

    static func tile(_ url: URL) async throws -> Data? {
        let xyz = url.pathComponents.suffix(3).compactMap { Int($0) }
        guard xyz.count == 3 else { throw URLError(.badURL) }
        let z = xyz[0], x = xyz[1], y = xyz[2]
        guard (0...22).contains(z), (0..<(1 << z)).contains(x), (0..<(1 << z)).contains(y) else { throw URLError(.badURL) }
        let metadata = url.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        let layer = metadata.deletingPathExtension().lastPathComponent
        let base = z < 7 ? 0 : z < 9 ? 7 : 9
        func key(_ level: Int) -> String { "\(level)-\(x >> (z - level))-\(y >> (z - level))" }
        let index = metadata.deletingLastPathComponent().appending(path: "tiles/\(layer)/\(key(max(0, base - 2))).json")
        let bytes = try await shared.get(index)
        guard bytes.count <= 65536 else { throw URLError(.dataLengthExceedsMaximum) }
        let block = try JSONDecoder().decode([String: Pointer].self, from: bytes)
        guard let pack = stride(from: z, through: base, by: -1).lazy.compactMap({ block[key($0) + ".pmtiles"] }).first else { return nil }
        guard pack.encoding == "identity", pack.bytes >= 127, pack.sha256.count == 64,
              pack.sha256.allSatisfy({ $0.isASCII && $0.isHexDigit }),
              let object = URL(string: "/objects/" + pack.sha256, relativeTo: url)?.absoluteURL else {
            throw URLError(.cannotParseResponse)
        }
        try Task.checkCancellation()
        let prefix = try await shared.get(object, range: 0..<min(pack.bytes, 16384))
        let archive = try PMTilesArchive(prefix: prefix, size: pack.bytes)
        return try await archive.tile(z: z, x: x, y: y) { range in
            try Task.checkCancellation()
            return try await shared.get(object, range: range)
        }
    }

    // Neighbouring tiles share their block and archive header, even during the first screenful.
    private var pending: [String: Task<Data, Error>] = [:]
    private let cache = NSCache<NSString, NSData>()

    private init() { cache.totalCostLimit = 8 * 1024 * 1024 }

    func get(_ url: URL, range: Range<Int>? = nil) async throws -> Data {
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 20)
        if let range { request.setValue("bytes=\(range.lowerBound)-\(range.upperBound - 1)", forHTTPHeaderField: "Range") }
        let key = url.absoluteString + "#" + (request.value(forHTTPHeaderField: "Range") ?? "")
        if let data = cache.object(forKey: key as NSString) { return data as Data }
        if let task = pending[key] { return try await task.value }
        let task = Task { [request] in
            let (data, response) = try await retryingRefusals { try await URLSession.shared.data(for: request) }
            let status = (response as? HTTPURLResponse)?.statusCode
            if status == 404 && url.pathComponents.contains("tiles") { return Data("{}".utf8) }
            if let range {
                guard status == 206, data.count == range.count else { throw URLError(.badServerResponse) }
            } else if status != 200 { throw URLError(.badServerResponse) }
            return data
        }
        pending[key] = task
        defer { pending[key] = nil }
        let data = try await task.value
        cache.setObject(data as NSData, forKey: key as NSString, cost: data.count)
        return data
    }
}
