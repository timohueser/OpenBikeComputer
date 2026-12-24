import Foundation
import OBCDomain

/// Canonical JSON library in app-private storage. Each ride has an atomic summary
/// manifest that names an immutable points file. Lists never decode point files.
/// Full ride writes use file and directory persistence barriers.
public struct FileLibraryStore: LibraryStore, Sendable {
    private let directory: URL
    private var durabilityRoot: URL
    private var archiveCheckpoint: @Sendable (ArchiveCheckpoint) throws -> Void = { _ in }

    /// `directory` is created on first use. Its parent must be an existing,
    /// durable directory that the caller can open and sync.
    public init(directory: URL) {
        self.directory = directory.standardizedFileURL
        self.durabilityRoot = directory.standardizedFileURL.deletingLastPathComponent()
    }

    /// Fault seam for the archive transaction, before each named operation.
    enum ArchiveCheckpoint: CaseIterable { case pointsWrite, pointsSync, manifestWrite, manifestSync, publish, directorySync }

    init(directory: URL, archiveCheckpoint: @escaping @Sendable (ArchiveCheckpoint) throws -> Void) {
        self.init(directory: directory)
        self.archiveCheckpoint = archiveCheckpoint
    }

    /// The production location: Application Support, backed up, app-private.
    public static func standard() -> FileLibraryStore {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        var store = FileLibraryStore(directory: base.appendingPathComponent("OBCLibrary", isDirectory: true))
        // Library exists inside the app container; Application Support can be created below it.
        store.durabilityRoot = base.deletingLastPathComponent()
        return store
    }

    // MARK: Planned routes

    public func savedRoutes() -> [SavedRoute] {
        contents(of: plannedDir)
            .compactMap { dir -> SavedRoute? in
                if let file: SavedRouteFile = read(dir.appendingPathComponent(Self.listFile)), file.version == SavedRouteFile.version { return file.domain }
                guard let saved = plannedRoute(in: dir)?.saved else { return nil }
                write(SavedRouteFile(saved), to: dir.appendingPathComponent(Self.listFile), formatting: [.sortedKeys])
                return saved
            }
            .sorted { $0.addedAt > $1.addedAt }
    }

    public func plannedRoute(_ id: RouteID) -> PlannedRouteRecord? { plannedRoute(in: plannedDir(id)) }

    private func plannedRoute(in dir: URL) -> PlannedRouteRecord? {
        guard let file: PlannedRouteFile = read(dir.appendingPathComponent("route.json")), file.version == Self.schemaVersion else { return nil }
        return file.record
    }

    /// The file for the list goes first and comes last, so it never tells of another route than the full one.
    public func savePlannedRoute(_ record: PlannedRouteRecord) {
        let dir = plannedDir(record.id), list = dir.appendingPathComponent(Self.listFile)
        ensure(dir)
        try? FileManager.default.removeItem(at: list)
        write(PlannedRouteFile(record), to: dir.appendingPathComponent("route.json"))
        write(SavedRouteFile(record.saved), to: list, formatting: [.sortedKeys])
    }

    public func deletePlannedRoute(_ id: RouteID) { try? FileManager.default.removeItem(at: plannedDir(id)) }

    // MARK: Rides

    public func rideSummaries() -> [RideSummary] {
        contents(of: ridesDir)
            .compactMap { url -> RideSummary? in
                guard url.hasDirectoryPath,
                    let file: RideSummaryFile = read(url.appendingPathComponent("summary.json")),
                    file.version == Self.rideSchemaVersion
                else { return nil }
                return file.summary.domain
            }
            .sorted { $0.date > $1.date }
    }

    public func ridePoints(_ id: RideID) -> [RidePoint]? {
        guard let manifest = rideManifest(id),
              let file: RidePointsFile = read(rideDir(id).appendingPathComponent(manifest.pointsFile)),
              file.version == Self.rideSchemaVersion else { return nil }
        return file.points.map(\.domain)
    }

    /// The cache lives outside the ride's archive directory, which holds only archive files. Its
    /// key names the points file it was built from, so a re-archived ride rebuilds it.
    public func rideMapLine(_ id: RideID) -> RideMapLine? {
        guard let key = rideManifest(id)?.pointsFile else { return nil }
        let url = rideLineURL(id)
        if let file: RideMapLineFile = read(url), file.key == key, file.version == RideMapLine.formatVersion {
            return file.domain(id)
        }
        guard let points = ridePoints(id) else { return nil }
        let line = RideMapLine(id: id, points: points)
        ensure(url.deletingLastPathComponent())
        write(RideMapLineFile(line, key: key), to: url, formatting: [.sortedKeys])
        return line
    }

    public func saveRide(_ ride: Ride) throws {
        try commitRide(ride, downloaded: false)
    }

    public func archiveRide(_ ride: Ride) throws -> RideArchiveReceipt? {
        if let source = ride.summary.source, !source.matches(ride.id) {
            throw RideArchiveError.invalidSource
        }
        try commitRide(ride, downloaded: true)
        return ride.summary.source.map { RideArchiveReceipt(source: $0) }
    }

    public func archivedRideReceipt(_ id: RideID) -> RideArchiveReceipt? {
        archivedRideSource(id).map { RideArchiveReceipt(source: $0) }
    }

    public func archivedRideSource(_ id: RideID) -> RideSource? {
        guard let manifest = rideManifest(id), manifest.downloaded,
              let source = manifest.summary.source, source.matches(id) else { return nil }
        do {
            let pointsURL = rideDir(id).appendingPathComponent(manifest.pointsFile)
            let bytes = try Data(contentsOf: pointsURL)
            guard bytes.count == manifest.pointsLength,
                  CRC32.checksum(bytes) == manifest.pointsCRC32 else { return nil }
            // A previous process can stop after rename but before the final barrier.
            // Stabilize that visible generation before it can suppress another download.
            try archiveCheckpoint(.pointsSync)
            try DurableArchiveIO.syncFile(pointsURL)
            try archiveCheckpoint(.manifestSync)
            try DurableArchiveIO.syncFile(rideDir(id).appendingPathComponent("summary.json"))
            try archiveCheckpoint(.directorySync)
            try DurableArchiveIO.syncAncestors(rideDir(id), through: durabilityRoot)
            try DurableArchiveIO.syncFile(rideDir(id).appendingPathComponent("summary.json"))
            return source
        } catch { return nil }
    }

    private func rideManifest(_ id: RideID) -> RideSummaryFile? {
        guard let file: RideSummaryFile = read(rideDir(id).appendingPathComponent("summary.json")),
              file.version == Self.rideSchemaVersion,
              file.summary.id == id.rawValue, file.validPointsName else { return nil }
        return file
    }

    private func commitRide(_ ride: Ride, downloaded: Bool) throws {
        let points = try encode(RidePointsFile(ride.points), formatting: [.sortedKeys])
        let pointsName = "points-\(UUID().uuidString).json"
        let manifest = RideSummaryFile(ride.summary, pointsFile: pointsName,
                                       pointsLength: points.count, pointsCRC32: CRC32.checksum(points),
                                       downloaded: downloaded)
        let summary = try encode(manifest)
        let dir = rideDir(ride.id)
        let summaryURL = dir.appendingPathComponent("summary.json")
        if FileManager.default.fileExists(atPath: summaryURL.path), rideManifest(ride.id) == nil {
            throw RideArchiveError.unreadableArchive
        }
        // Only our own unreferenced transaction files may occupy an unfinished archive.
        if rideManifest(ride.id) == nil,
           contents(of: dir).contains(where: { !RideSummaryFile.isTransactionFile($0.lastPathComponent) }) {
            throw RideArchiveError.unreadableArchive
        }
        try DurableArchiveIO.createDirectory(dir, beneath: durabilityRoot)
        let pointsURL = dir.appendingPathComponent(pointsName)
        let pending = dir.appendingPathComponent("manifest-\(UUID().uuidString).json")
        var published = false
        defer {
            if !published { try? FileManager.default.removeItem(at: pending) }
            if !published { try? FileManager.default.removeItem(at: pointsURL) }
        }
        try archiveCheckpoint(.pointsWrite)
        try points.write(to: pointsURL, options: .withoutOverwriting)
        try archiveCheckpoint(.pointsSync)
        try DurableArchiveIO.syncFile(pointsURL)
        try DurableArchiveIO.syncAncestors(dir, through: durabilityRoot)
        try archiveCheckpoint(.manifestWrite)
        try summary.write(to: pending, options: .withoutOverwriting)
        try archiveCheckpoint(.manifestSync)
        try DurableArchiveIO.syncFile(pending)
        try archiveCheckpoint(.publish)
        try DurableArchiveIO.rename(pending, to: summaryURL)
        published = true
        try archiveCheckpoint(.directorySync)
        try DurableArchiveIO.syncAncestors(dir, through: durabilityRoot)
        try DurableArchiveIO.syncFile(summaryURL)
        // A failed/uncertain commit keeps both generations for safe retry.
        for file in contents(of: dir)
        where RideSummaryFile.isTransactionFile(file.lastPathComponent)
            && file.lastPathComponent != pointsName {
            try? FileManager.default.removeItem(at: file)
        }
    }

    public func saveRideSummary(_ summary: RideSummary) {
        guard var manifest = rideManifest(summary.id) else { return }
        // A local rename cannot change the archived device identity.
        var updated = summary
        updated.source = manifest.summary.source
        manifest.summary = RideSummaryDTO(updated)
        write(manifest, to: rideDir(summary.id).appendingPathComponent("summary.json"))
    }

    public func syncedRideIDs() -> Set<RideID> {
        Set(contents(of: ridesDir).compactMap { dir in
            guard let file: RideSummaryFile = read(dir.appendingPathComponent("summary.json")),
                  file.version == Self.rideSchemaVersion, file.downloaded else { return nil }
            return RideID(file.summary.id)
        })
    }

    public func deletedRideIDs() -> Set<RideID> {
        guard let file: DeletedRidesFile = read(deletedURL), file.version == Self.schemaVersion
        else { return [] }
        return Set(file.ids.map(RideID.init))
    }

    public func markRideDeleted(_ id: RideID) { setDeleted(deletedRideIDs().union([id])) }
    public func unmarkRideDeleted(_ id: RideID) { setDeleted(deletedRideIDs().subtracting([id])) }

    private func setDeleted(_ ids: Set<RideID>) {
        guard ids != deletedRideIDs() else { return }
        ensure(directory)
        write(DeletedRidesFile(version: Self.schemaVersion, ids: ids.map(\.rawValue).sorted()), to: deletedURL)
    }

    public func purgeDeletedRides() {
        for id in deletedRideIDs() { for url in [rideDir(id), rideLineURL(id)] { try? FileManager.default.removeItem(at: url) } }
    }

    // MARK: Paths + IO

    private static let schemaVersion = 1
    /// The summary manifest and complete canonical point records share one version.
    fileprivate static let rideSchemaVersion = 4

    private var plannedDir: URL { directory.appendingPathComponent("planned", isDirectory: true) }
    private static let listFile = "list.json"
    private func plannedDir(_ id: RouteID) -> URL { plannedDir.appendingPathComponent(Self.fileSafe(id.rawValue), isDirectory: true) }
    private var ridesDir: URL { directory.appendingPathComponent("rides", isDirectory: true) }
    private var deletedURL: URL { directory.appendingPathComponent("deleted-rides.json") }

    private func rideDir(_ id: RideID) -> URL {
        ridesDir.appendingPathComponent(Self.fileSafe(id.rawValue), isDirectory: true)
    }

    private func rideLineURL(_ id: RideID) -> URL {
        directory.appendingPathComponent("ride-lines/\(Self.fileSafe(id.rawValue)).json")
    }

    /// Injective file-name encoding for ids (`%` is never passed through, so
    /// escapes can't collide with a literal).
    private static func fileSafe(_ raw: String) -> String {
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-._"))
        return raw.unicodeScalars
            .map { allowed.contains($0) ? String($0) : "%\(String($0.value, radix: 16, uppercase: true))" }
            .joined()
    }

    private func contents(of dir: URL) -> [URL] {
        (try? FileManager.default.contentsOfDirectory(at: dir, includingPropertiesForKeys: nil)) ?? []
    }

    private func ensure(_ dir: URL) {
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }

    private func read<T: Decodable>(_ url: URL) -> T? {
        guard let data = try? Data(contentsOf: url) else { return nil }
        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .secondsSince1970
        return try? decoder.decode(T.self, from: data)
    }

    /// Small metadata files stay pretty-printed, so they are diffable and debuggable. The bulky
    /// points file passes `[.sortedKeys]` alone: compact is roughly a third of the pretty size on
    /// a real tracklog.
    private func write<T: Encodable>(
        _ value: T, to url: URL,
        formatting: JSONEncoder.OutputFormatting = [.prettyPrinted, .sortedKeys]
    ) {
        guard let data = try? encode(value, formatting: formatting) else { return }
        try? data.write(to: url, options: .atomic)
    }

    private func encode<T: Encodable>(
        _ value: T, formatting: JSONEncoder.OutputFormatting = [.prettyPrinted, .sortedKeys]
    ) throws -> Data {
        let encoder = JSONEncoder()
        encoder.dateEncodingStrategy = .secondsSince1970
        encoder.outputFormatting = formatting
        return try encoder.encode(value)
    }
}

// MARK: - On-disk schema
//
// DTOs, not `Codable` on the domain types: the file shape is pinned here, so a domain refactor
// cannot silently re-shape saved libraries.

private struct PlannedRouteFile: Codable {
    var version: Int
    var summary: RouteSummaryDTO
    var route: RouteGeometryDTO
    /// The bike-type wire value.
    var bikeType: UInt8
    /// The device object id this route is stored under, nil when not on the device.
    /// It stays a bare `UInt64` on disk; the domain type wraps it.
    var deviceObjectID: UInt64?
    /// A device link needs its object id, serial, and store identity.
    /// Incomplete links remain unbound until content reconciliation.
    var deviceSerial: String?
    var deviceStoreID: String?
    /// The committed upload payload's CRC-32, the device-copy fingerprint. Nil reads as outdated
    /// and self-heals on the next upload.
    var uploadedCRC32: UInt32?
    var goesToDevice: Bool?
    var addedAt: Date
    /// The planner plan, in the `specs/planner-plan.md` shape.
    var plan: PlanDTO?
    var days: [RouteDay]?

    init(_ record: PlannedRouteRecord) {
        version = 1
        summary = RouteSummaryDTO(record.summary)
        route = RouteGeometryDTO(record.route)
        bikeType = record.bikeType.rawValue
        deviceObjectID = record.deviceLink?.objectID.raw
        deviceSerial = record.deviceLink?.serial
        deviceStoreID = record.deviceLink?.storeID
        uploadedCRC32 = record.uploadedCRC32
        goesToDevice = record.goesToDevice
        addedAt = record.addedAt
        plan = record.plan.map(PlanDTO.init)
        days = record.days.isEmpty ? nil : record.days
    }

    var record: PlannedRouteRecord {
        let link: DeviceRouteLink? =
            if let deviceObjectID, let deviceSerial, let deviceStoreID {
                DeviceRouteLink(
                    serial: deviceSerial, storeID: deviceStoreID,
                    objectID: DeviceObjectID(deviceObjectID))
            } else {
                nil
            }
        return PlannedRouteRecord(
            summary: summary.domain,
            route: route.domain,
            bikeType: BikeType(rawValue: bikeType) ?? .road,
            deviceLink: link,
            uploadedCRC32: uploadedCRC32,
            goesToDevice: goesToDevice ?? (link != nil),
            addedAt: addedAt,
            plan: plan?.plan,
            days: days ?? []
        )
    }
}

/// What a list shows of a route. `route.json` makes it again when it is missing.
private struct SavedRouteFile: Codable {
    static let version = 2
    var version = Self.version
    var id: String
    var name: String
    var meters: Double
    var ascent: Double
    var seconds: Double?
    var activity: RouteActivity
    var concernsDevice: Bool
    var addedAt: Date
    /// The latitude and the longitude of each point in turn, in steps of 0.00001 degrees.
    var line: [Int]
    var days: [Int]
    var places: [String]

    init(_ route: SavedRoute) {
        id = route.id.rawValue; name = route.name; meters = route.meters; ascent = route.ascent; seconds = route.seconds
        activity = route.activity; concernsDevice = route.concernsDevice; addedAt = route.addedAt
        line = route.line.flatMap { [Int(($0.latitude * 1e5).rounded()), Int(($0.longitude * 1e5).rounded())] }
        days = route.days; places = route.places
    }
    var domain: SavedRoute {
        SavedRoute(id: RouteID(id), name: name, meters: meters, ascent: ascent, seconds: seconds, activity: activity, concernsDevice: concernsDevice, addedAt: addedAt,
                   line: stride(from: 0, to: line.count - 1, by: 2).map { Coordinate(latitude: Double(line[$0]) / 1e5, longitude: Double(line[$0 + 1]) / 1e5) }, days: days, places: places)
    }
}

/// A saved plan. One that no longer decodes, such as one in an older plan format, is dropped, so
/// its route still loads and opens as the kept line.
private struct PlanDTO: Codable {
    var plan: PlannerPlan?

    init(_ plan: PlannerPlan) { self.plan = plan }
    init(from decoder: Decoder) throws { plan = try? PlannerPlan(from: decoder) }
    func encode(to encoder: Encoder) throws { try plan.encode(to: encoder) }
}

private struct RouteSummaryDTO: Codable {
    var id: String
    var name: String
    var distanceMeters: Double
    var elevationGainMeters: Double
    var estimatedDuration: Double?
    var pointCount: Int
    var preview: TrackPreviewDTO?

    init(_ summary: RouteSummary) {
        id = summary.id.rawValue
        name = summary.name
        distanceMeters = summary.distanceMeters
        elevationGainMeters = summary.elevationGainMeters
        estimatedDuration = summary.estimatedDuration
        pointCount = summary.pointCount
        preview = summary.trackPreview.map(TrackPreviewDTO.init)
    }

    var domain: RouteSummary {
        RouteSummary(
            id: RouteID(id),
            name: name,
            distanceMeters: distanceMeters,
            elevationGainMeters: elevationGainMeters,
            estimatedDuration: estimatedDuration,
            pointCount: pointCount,
            trackPreview: preview?.domain
        )
    }
}

private struct TrackPreviewDTO: Codable {
    /// `[x, y]` pairs in unit space, compact for the short preview polylines.
    var points: [[Double]]
    var aspectRatio: Double
    /// `[lat, lon]` pairs, index-aligned with `points`: the source geography the basemap preview
    /// draws.
    var coordinates: [[Double]]

    init(_ preview: TrackPreview) {
        points = preview.points.map { [$0.x, $0.y] }
        aspectRatio = preview.aspectRatio
        coordinates = preview.coordinates.map { [$0.latitude, $0.longitude] }
    }

    var domain: TrackPreview {
        TrackPreview(
            points: points.compactMap { $0.count == 2 ? TrackPreview.Point(x: $0[0], y: $0[1]) : nil },
            aspectRatio: aspectRatio,
            coordinates: coordinates.compactMap {
                $0.count == 2 ? Coordinate(latitude: $0[0], longitude: $0[1]) : nil
            }
        )
    }
}

private struct RouteGeometryDTO: Codable {
    var name: String?
    /// `[lat, lon]` or `[lat, lon, ele]` per point.
    var points: [[Double]]
    var waypoints: [WaypointDTO]
    var surfaces: [UInt8]
    var elevationIncomplete: [Bool]

    init(_ route: RouteGeometry) {
        name = route.name
        points = route.points.map { point in
            let base = [point.coordinate.latitude, point.coordinate.longitude]
            return point.elevationMeters.map { base + [$0] } ?? base
        }
        waypoints = route.waypoints.map(WaypointDTO.init)
        surfaces = route.points.map(\.surface)
        elevationIncomplete = route.points.map(\.elevationIncomplete)
    }

    var domain: RouteGeometry {
        RouteGeometry(
            name: name,
            points: points.enumerated().compactMap { index, values in
                guard values.count >= 2 else { return nil }
                return RoutePoint(
                    coordinate: Coordinate(latitude: values[0], longitude: values[1]),
                    elevationMeters: values.count >= 3 ? values[2] : nil,
                    surface: index < surfaces.count ? surfaces[index] : 0,
                    elevationIncomplete: index < elevationIncomplete.count && elevationIncomplete[index]
                )
            },
            waypoints: waypoints.map(\.domain)
        )
    }
}

private struct WaypointDTO: Codable {
    var index: Int
    var name: String
    var note: String?
    var distanceAlongMeters: Double
    var lat: Double
    var lon: Double
    /// The category wire id, nil for generic, and the signed lateral offset.
    var category: UInt8?
    var lateralOffsetMeters: Double

    init(_ waypoint: Waypoint) {
        index = waypoint.index
        name = waypoint.name
        note = waypoint.note
        distanceAlongMeters = waypoint.distanceAlongMeters
        lat = waypoint.coordinate.latitude
        lon = waypoint.coordinate.longitude
        category = waypoint.category?.rawValue
        lateralOffsetMeters = waypoint.lateralOffsetMeters
    }

    var domain: Waypoint {
        Waypoint(
            index: index, name: name, note: note,
            distanceAlongMeters: distanceAlongMeters,
            coordinate: Coordinate(latitude: lat, longitude: lon),
            category: category.flatMap(WaypointCategory.init(wireID:)),
            lateralOffsetMeters: lateralOffsetMeters
        )
    }
}

private struct RideSummaryFile: Codable {
    var version = FileLibraryStore.rideSchemaVersion
    var summary: RideSummaryDTO
    var pointsFile: String
    var pointsLength: Int
    var pointsCRC32: UInt32
    var downloaded: Bool

    init(_ summary: RideSummary, pointsFile: String, pointsLength: Int,
         pointsCRC32: UInt32, downloaded: Bool) {
        self.summary = RideSummaryDTO(summary)
        self.pointsFile = pointsFile
        self.pointsLength = pointsLength
        self.pointsCRC32 = pointsCRC32
        self.downloaded = downloaded
    }

    var validPointsName: Bool {
        pointsFile.hasPrefix("points-") && Self.isTransactionFile(pointsFile)
    }

    static func isTransactionFile(_ name: String) -> Bool {
        for prefix in ["points-", "manifest-"] where name.hasPrefix(prefix) && name.hasSuffix(".json") {
            return UUID(uuidString: String(name.dropFirst(prefix.count).dropLast(5))) != nil
        }
        return false
    }
}

private struct RidePointsFile: Codable {
    var version = FileLibraryStore.rideSchemaVersion
    var points: [RidePointDTO]
    init(_ points: [RidePoint]) { self.points = points.map(RidePointDTO.init) }
}

private struct RideMapLineFile: Codable {
    var version = RideMapLine.formatVersion
    var key: String
    /// Each piece is latitude, longitude pairs, flattened.
    var pieces: [[Double]]

    init(_ line: RideMapLine, key: String) {
        self.key = key
        pieces = line.pieces.map { $0.flatMap { [$0.latitude, $0.longitude] } }
    }

    func domain(_ id: RideID) -> RideMapLine {
        RideMapLine(id: id, pieces: pieces.map { flat in
            stride(from: 0, to: flat.count - 1, by: 2).map { Coordinate(latitude: flat[$0], longitude: flat[$0 + 1]) }
        })
    }
}

private struct RidePointDTO: Codable {
    var timestamp: Date
    var latitude: Double
    var longitude: Double
    var elevation: Double?
    var heartRate: Int?
    var cadence: Int?
    var power: Int?
    var segmentStart: Bool

    init(_ point: RidePoint) {
        timestamp = point.timestamp
        latitude = point.coordinate.latitude
        longitude = point.coordinate.longitude
        elevation = point.elevationMeters
        heartRate = point.heartRate
        cadence = point.cadence
        power = point.power
        segmentStart = point.segmentStart
    }

    var domain: RidePoint {
        RidePoint(timestamp: timestamp, coordinate: Coordinate(latitude: latitude, longitude: longitude),
                  elevationMeters: elevation, heartRate: heartRate, cadence: cadence,
                  power: power, segmentStart: segmentStart)
    }
}

private struct RideSummaryDTO: Codable {
    var isDemo: Bool
    var source: RideSource?
    var id: String
    var name: String
    var date: Date
    var distanceMeters: Double
    var movingTime: Double
    var averageSpeedMps: Double
    var climbMeters: Double
    var descentMeters: Double
    var preview: TrackPreviewDTO?
    var avgHeartRate: Int?
    var maxHeartRate: Int?
    var avgCadence: Int?
    var avgPower: Int?
    var maxPower: Int?
    var energyKJ: Int?
    var activity: RouteActivity?
    var trip: RideTripDTO?
    var zoneLimits: RideZoneLimits

    init(_ summary: RideSummary) {
        source = summary.source
        isDemo = summary.isDemo
        id = summary.id.rawValue
        name = summary.name
        date = summary.date
        distanceMeters = summary.distanceMeters
        movingTime = summary.movingTime
        averageSpeedMps = summary.averageSpeedMps
        climbMeters = summary.climbMeters
        descentMeters = summary.descentMeters
        preview = summary.trackPreview.map(TrackPreviewDTO.init)
        avgHeartRate = summary.avgHeartRate
        maxHeartRate = summary.maxHeartRate
        avgCadence = summary.avgCadence
        avgPower = summary.avgPower
        maxPower = summary.maxPower
        energyKJ = summary.energyKJ
        activity = summary.activity
        trip = summary.trip.map(RideTripDTO.init)
        zoneLimits = summary.zoneLimits
    }

    var domain: RideSummary {
        RideSummary(
            id: RideID(id), name: name, date: date,
            distanceMeters: distanceMeters, movingTime: movingTime,
            averageSpeedMps: averageSpeedMps, climbMeters: climbMeters, descentMeters: descentMeters,
            trackPreview: preview?.domain,
            avgHeartRate: avgHeartRate, maxHeartRate: maxHeartRate,
            avgCadence: avgCadence, avgPower: avgPower, maxPower: maxPower, energyKJ: energyKJ,
            activity: activity ?? .road, trip: trip?.domain,
            zoneLimits: zoneLimits, source: source, isDemo: isDemo
        )
    }
}

private struct RideTripDTO: Codable {
    var key: UInt64
    var dayIndex: Int
    var dayCount: Int
    var name: String

    init(_ trip: RideTrip) {
        key = trip.key
        dayIndex = trip.dayIndex
        dayCount = trip.dayCount
        name = trip.name
    }

    var domain: RideTrip { RideTrip(key: key, dayIndex: dayIndex, dayCount: dayCount, name: name) }
}

private struct DeletedRidesFile: Codable {
    var version: Int
    var ids: [String]
}
