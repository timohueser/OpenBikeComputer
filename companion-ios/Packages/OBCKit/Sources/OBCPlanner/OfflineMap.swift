import CryptoKit
import Foundation

public struct OfflineMap: Codable, Identifiable, Equatable, Sendable {
    public let id: String
    public let name: String
    public let region: String
    public let bounds: [Double]
    /// The hex SHA-256 of `routing/directory.bin`: the maps of one routing package share one install.
    public let routing: String
    public let installedBytes: Int64

    public func contains(_ bounds: [Double]) -> Bool {
        Self.valid(bounds) && Self.valid(self.bounds) && bounds[0] >= self.bounds[0]
            && bounds[1] >= self.bounds[1] && bounds[2] <= self.bounds[2] && bounds[3] <= self.bounds[3]
    }

    public static func valid(_ bounds: [Double]) -> Bool {
        bounds.count == 4 && bounds.allSatisfy(\.isFinite) && bounds[0] < bounds[2] && bounds[1] < bounds[3]
            && bounds[0] >= -180 && bounds[2] <= 180 && bounds[1] >= -85 && bounds[3] <= 85
    }
}

public struct OfflineFile: Codable, Equatable, Sendable {
    public let bytes: Int64
    public let sha256: String
    /// The installed bytes of the part of a routing object; nil for each other file.
    public var part_bytes: Int64?
    public init(bytes: Int64, sha256: String, part_bytes: Int64? = nil) {
        self.bytes = bytes; self.sha256 = sha256; self.part_bytes = part_bytes
    }
    var valid: Bool { bytes >= 0 && (part_bytes ?? 0) >= 0 && Self.validHash(sha256) }
    static func validHash(_ value: String) -> Bool {
        value.count == 64 && value.utf8.allSatisfy { (48...57).contains($0) || (97...102).contains($0) }
    }
}

struct OfflineManifest: Codable, Sendable {
    struct Offline: Codable, Sendable { let format: Int }
    let format: Int
    let region: String
    let bounds: [Double]
    let routing_package: String
    let offline: Offline
    let files: [String: OfflineFile]

    static let routingPackage = "routing/package.json"
    static let routingDirectory = "routing/directory.bin"
}

/// The objects of a routing install that the target folder lacks, and the installed bytes of the whole
/// install.
public struct OfflineRoutingPlan: Codable, Equatable, Sendable {
    public let objects: [OfflineFile]
    public let bytes: Int64
    public init(objects: [OfflineFile], bytes: Int64) { self.objects = objects; self.bytes = bytes }
}

/// The installer of the routing of offline areas: each call takes the areas of all maps of one routing
/// package, and an empty list deletes its install.
public protocol OfflineRouting: Sendable {
    func plan(package: URL, directory: URL, target: URL, areas: [[Double]]) async throws -> OfflineRoutingPlan
    /// `objects` holds each object of the plan, named by its SHA-256. `progress` gets the object bytes
    /// read and those of all missing objects.
    func install(package: URL, directory: URL, target: URL, areas: [[Double]], objects: URL,
                 progress: @escaping @Sendable (Int64, Int64) -> Void) async throws
}

struct OfflineBundle: Codable, Sendable {
    struct Entry: Codable, Sendable {
        struct Transport: Codable, Sendable {
            let bytes: Int64; let sha256: String; let encoding: String
            /// True for an object that the download service wrote for the selection: the pool lacks it.
            var service: Bool?
        }
        let bytes: Int64
        let sha256: String
        let transport: Transport
    }
    let format: Int
    let release: OfflineFile
    /// The object pool of the release.
    let objects_url: URL
    let files: [String: Entry]

    var objects: [Entry] {
        var seen: Set<String> = []
        return files.keys.sorted().compactMap { key in
            let entry = files[key]!
            return seen.insert(entry.sha256).inserted ? entry : nil
        }
    }

    func validate(release data: Data) throws -> OfflineManifest {
        guard format == 2, release.valid, Int64(data.count) == release.bytes,
              Self.hash(data) == release.sha256 else { throw PlannerFailure.invalidData }
        let manifest = try JSONDecoder().decode(OfflineManifest.self, from: data)
        guard manifest.format == 1, OfflineMap.valid(manifest.bounds), !manifest.region.isEmpty,
              manifest.region.range(of: "^[a-z][a-z0-9-]{0,63}$", options: .regularExpression) != nil,
              !files.isEmpty, Set(files.keys) == Set(manifest.files.keys), manifest.offline.format == 4,
              manifest.files[OfflineManifest.routingPackage] != nil,
              manifest.files[OfflineManifest.routingDirectory]?.sha256 == manifest.routing_package
        else { throw PlannerFailure.invalidData }
        var content: [String: Int64] = [:], transports: [String: Int64] = [:]
        for (path, entry) in files {
            let parts = path.split(separator: "/", omittingEmptySubsequences: false)
            let file = OfflineFile(bytes: entry.bytes, sha256: entry.sha256)
            let wire = OfflineFile(bytes: entry.transport.bytes, sha256: entry.transport.sha256)
            guard !parts.isEmpty, !parts.contains(where: { $0.isEmpty || $0 == "." || $0 == ".." }),
                  !path.contains("\\"), !path.contains("\0"), path != "release.json", file.valid, wire.valid,
                  manifest.files[path] == file,
                  ["identity", "gzip"].contains(entry.transport.encoding),
                  entry.transport.encoding != "identity" || wire == file else { throw PlannerFailure.invalidData }
            guard content[file.sha256].map({ $0 == file.bytes }) ?? true,
                  transports[wire.sha256].map({ $0 == wire.bytes }) ?? true else { throw PlannerFailure.invalidData }
            content[file.sha256] = file.bytes; transports[wire.sha256] = wire.bytes
        }
        return manifest
    }

    static func hash(_ data: Data) -> String { SHA256.hash(data: data).map { String(format: "%02x", $0) }.joined() }
}

public struct OfflineDownloadQuote: Codable, Sendable {
    public let map: OfflineMap
    public let transferBytes: Int64
    public let requiredBytes: Int64
    let source: URL
    let bundle: OfflineBundle
    let release: Data
    /// The routing objects that the install of this map downloads.
    let routing: [OfflineFile]

    public func named(_ name: String) -> Self {
        Self(map: OfflineMap(id: map.id, name: name, region: map.region, bounds: map.bounds, routing: map.routing,
                             installedBytes: map.installedBytes),
             transferBytes: transferBytes, requiredBytes: requiredBytes, source: source, bundle: bundle, release: release,
             routing: routing)
    }
}

public enum OfflineMapFailure: Error, LocalizedError {
    case notEnoughSpace(required: Int64, available: Int64)
    case unavailable(String)
    public var errorDescription: String? {
        switch self {
        case .notEnoughSpace(let required, let available):
            "This map needs \(ByteCountFormatter.string(fromByteCount: required, countStyle: .file)) free. Only \(ByteCountFormatter.string(fromByteCount: available, countStyle: .file)) is available. Choose a smaller area or remove a map."
        case .unavailable(let message): message
        }
    }
}
