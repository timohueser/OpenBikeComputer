import Foundation
import MapLibre

/// Answers MapLibre's tile requests out of map packs: those of an installed map, whose tiles have the host
/// `offline`, and those of the online release, whose tiles are `TILEJSON/Z/X/Y`.
final class MapTilesProtocol: URLProtocol, @unchecked Sendable {
    private static let offline = "offline.openbikecomputer.invalid"
    private static let roots = Roots()
    private static let archives = Recent<PMTilesArchive>()
    private static let online = OnlinePacks { url, range in
        var request = URLRequest(url: url)
        if let range { request.setValue("bytes=\(range.lowerBound)-\(range.upperBound - 1)", forHTTPHeaderField: "Range") }
        let (data, response) = try await URLSession.shared.data(for: request)
        switch (response as? HTTPURLResponse)?.statusCode {
        case 404: return nil
        case range == nil ? 200 : 206: return data
        default: throw URLError(.badServerResponse)
        }
    }

    private final class Roots: @unchecked Sendable {
        private let lock = NSLock()
        private var roots: [String: URL] = [:]
        subscript(id: String) -> URL? {
            get { lock.withLock { roots[id] } }
            set { lock.withLock { roots[id] = newValue } }
        }
    }

    private let lock = NSLock()
    private var work: Task<Void, Never>?
    private var stopped = false

    @MainActor static func install() {
        let configuration = URLSessionConfiguration.default
        configuration.protocolClasses = [MapTilesProtocol.self] + (configuration.protocolClasses ?? [])
        MLNNetworkConfiguration.sharedManager.sessionConfiguration = configuration
    }
    static func register(id: String, directory: URL) { roots[id] = directory }

    override class func canInit(with request: URLRequest) -> Bool {
        guard let url = request.url else { return false }
        return url.host == offline || layer(url) != nil
    }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }

    override func startLoading() {
        let started = Task {
            do {
                guard let url = request.url else { throw URLError(.badURL) }
                let data = try await Self.answer(url)
                // MapLibre keeps an online tile for as long as the release's immutable objects last.
                let age = url.host == Self.offline ? [:] : ["Cache-Control": "public, max-age=31536000, immutable"]
                let response = HTTPURLResponse(url: url, statusCode: data == nil ? 404 : 200, httpVersion: nil, headerFields: age)!
                finish {
                    $0.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
                    if let data { $0.urlProtocol(self, didLoad: data) }
                    $0.urlProtocolDidFinishLoading(self)
                }
            } catch { finish { $0.urlProtocol(self, didFailWithError: error) } }
        }
        lock.withLock { work = started }
    }
    override func stopLoading() {
        lock.withLock { stopped = true; work?.cancel() }
    }
    private func finish(_ tell: (any URLProtocolClient) -> Void) {
        guard !lock.withLock({ stopped }), let client else { return }
        tell(client)
    }

    /// The TileJSON of an online request and, for a tile, its place.
    private static func layer(_ url: URL) -> (json: URL, tile: [Int])? {
        let parts = url.pathComponents
        guard let at = parts.lastIndex(where: { $0.hasSuffix(".json") }), at > 0, parts[at - 1] == "maps", [1, 4].contains(parts.count - at) else { return nil }
        let tile = parts[(at + 1)...].compactMap { Int($0) }
        guard tile.count == parts.count - at - 1 else { return nil }
        return (tile.reduce(url) { json, _ in json.deletingLastPathComponent() }, tile)
    }

    private static func answer(_ url: URL) async throws -> Data? {
        guard url.host == offline else {
            guard let (json, tile) = layer(url) else { throw URLError(.badURL) }
            if tile.count == 3 { return try await online.tile(json, z: tile[0], x: tile[1], y: tile[2]) }
            let (data, _) = try await URLSession.shared.data(from: json)
            guard var layer = try JSONSerialization.jsonObject(with: data) as? [String: Any] else { throw URLError(.cannotParseResponse) }
            layer["tiles"] = [json.absoluteString + "/{z}/{x}/{y}"]
            return try JSONSerialization.data(withJSONObject: layer)
        }
        let parts = url.path.split(separator: "/").map(String.init)
        guard parts.count == 5, ["basemap", "places", "overlays", "terrain"].contains(parts[1]),
              let z = Int(parts[2]), (0...22).contains(z), let x = Int(parts[3]), let y = Int(parts[4]),
              (0..<(1 << z)).contains(x), (0..<(1 << z)).contains(y), let root = roots[parts[0]] else {
            throw URLError(.fileDoesNotExist)
        }
        guard let file = MapPack.installed(root, kind: parts[1], z: z, x: x, y: y) else { return nil }
        return try await archives.value(file) { try await PMTilesArchive(file) }.tile(z: z, x: x, y: y)
    }
}
