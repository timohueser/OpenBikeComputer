#if DEBUG
import Foundation
import OBCDomain
import OBCTransport

/// A loaded fixture set: the domain objects the mock serves. A value type, so the live
/// `MockControl` can copy-mutate it under its lock. Built by decoding editable JSON in
/// `OBCMock/Fixtures/`, or the tiny `builtIn` fallback if a file is missing.
public struct FixtureSet: Sendable {
    public var deviceInfo: DeviceInfo
    public var config: DeviceSettings
    public var battery: Int
    public var routes: [RouteEntry]
    public var rides: [RideEntry]

    public init(deviceInfo: DeviceInfo, config: DeviceSettings, battery: Int,
                routes: [RouteEntry], rides: [RideEntry]) {
        self.deviceInfo = deviceInfo
        self.config = config
        self.battery = battery
        self.routes = routes
        self.rides = rides
    }
}

/// A fixture route: a library-saved planned route, because the Planned list is library-first. It
/// carries the list summary with a normalized preview and the geometry.
///
/// `deviceObjectID` marks the routes the device also holds a copy of: they show the "on device"
/// badge, and `MockTransport.listRoutes()` serves exactly that subset, the way the real device's
/// catalog would.
public struct RouteEntry: Sendable {
    public var summary: RouteSummary
    public var points: [RoutePoint]
    public var waypoints: [Waypoint]
    /// The device object id this route is stored under on the mock device, or nil when it lives
    /// only in the phone's library.
    public var deviceObjectID: DeviceObjectID?
    /// The whole-object CRC-32 the mock device reports for this copy, the proof half of the app's
    /// identity-verified badge. Nil means derive it from the fixture geometry, which is what a
    /// seeded copy's committed CRC is; a real upload pins the committed payload's CRC here, so a
    /// re-listed copy proves against the same fingerprint.
    public var crc32: UInt32?

    public init(
        summary: RouteSummary,
        points: [RoutePoint] = [],
        waypoints: [Waypoint] = [],
        deviceObjectID: DeviceObjectID? = nil,
        crc32: UInt32? = nil
    ) {
        self.summary = summary
        self.points = points
        self.waypoints = waypoints
        self.deviceObjectID = deviceObjectID
        self.crc32 = crc32
    }

    /// The library record this fixture seeds: what the composition root writes into the mock run's
    /// store, so scenarios boot with a populated, library-first Planned list. `addedAt` fixes the
    /// list order, newest first, so pass descending dates for a stable fixture order. `scope` is
    /// the mock device's identity: a fixture the device holds seeds a fully scoped `deviceLink`,
    /// and passing nil seeds no link at all.
    public func record(addedAt: Date, scope: LibraryScope? = nil) -> PlannedRouteRecord {
        let link: DeviceRouteLink? =
            if let deviceObjectID, let scope {
                DeviceRouteLink(scope: scope, objectID: deviceObjectID)
            } else {
                nil
            }
        // The library keeps the estimate for the record's type.
        var summary = summary
        summary.estimatedDuration = BikeType.road.estimatedDuration(
            distanceMeters: summary.distanceMeters, ascentMeters: summary.elevationGainMeters)
        return PlannedRouteRecord(
            summary: summary,
            route: RouteGeometry(name: summary.name, points: points, waypoints: waypoints),
            deviceLink: link,
            addedAt: addedAt
        )
    }
}

/// A fixture ride: the enumerable summary, its tracklog, and its declared download size. The size
/// paces `downloadRides` progress and is a fiction independent of the payload, because the mock's
/// realism is timing and faults, not byte counts.
public struct RideEntry: Sendable {
    public var summary: RideSummary
    public var points: [RidePoint]
    public var downloadByteCount: Int

    public init(
        summary: RideSummary,
        points: [RidePoint] = [],
        downloadByteCount: Int? = nil
    ) {
        self.summary = summary
        self.points = points
        // Tracklogs are chunkier than routes; ~20 B/m gives a believable sync size.
        self.downloadByteCount = downloadByteCount ?? max(1, Int(summary.distanceMeters) * 20)
    }

    /// The canonical full ride, which `downloadRides` encodes into the payload, so a sync
    /// exercises the real decode path.
    public func ride() -> Ride {
        Ride(summary: summary, points: points)
    }
}

// MARK: - Loading

extension FixtureSet {
    /// Decode a bundled fixture set by name. Missing or unreadable resources fall back to `builtIn`.
    public static func load(_ named: String) -> FixtureSet {
        guard
            let url = Bundle.module.url(forResource: named, withExtension: "json"),
            let data = try? Data(contentsOf: url)
        else { return .builtIn }

        let decoder = JSONDecoder()
        decoder.dateDecodingStrategy = .iso8601
        guard let file = try? decoder.decode(FixtureFile.self, from: data) else { return .builtIn }
        return file.fixtureSet
    }

    /// Stable full store identity for built-in mock data.
    public static let defaultStoreID = "1111111111111111111111110bc00001"

    /// The map-format version every mock device reports unless a fixture overrides it. A mock
    /// device is a device, so it states one rather than serving a short read by default.
    public static let defaultObcmVersion: UInt8 = 14

    /// Minimal safety net when no JSON is present, which keeps the mock alive without resources.
    public static let builtIn = FixtureSet(
        deviceInfo: DeviceInfo(
            name: "OBC (mock)", firmwareVersion: "0.0.0-mock",
            serial: "OBC-MOCK-000000", storeID: defaultStoreID,
            obcmVersion: defaultObcmVersion),
        config: DeviceSettings(name: "OBC (mock)"),
        battery: 72, routes: [], rides: []
    )
}

// MARK: - JSON DTOs

/// Top-level fixture file. Kept separate from `FixtureSet`, so the on-disk shape can stay
/// human-editable.
private struct FixtureFile: Decodable {
    let deviceInfo: DeviceInfoDTO
    let config: ConfigDTO
    let battery: Int
    let routes: [RouteDTO]
    let rides: [RideDTO]

    var fixtureSet: FixtureSet {
        FixtureSet(
            deviceInfo: deviceInfo.domain,
            config: config.domain,
            battery: battery,
            routes: routes.map(\.entry),
            rides: rides.map(\.entry)
        )
    }
}

private struct DeviceInfoDTO: Decodable {
    let name: String
    let firmwareVersion: String
    let hardwareVersion: String?
    let serial: String?
    let protocolVersion: UInt16?
    let storeID: String?
    /// Optional in the JSON; it defaults so a mock device states the map format it reads, the way
    /// a real one does.
    let obcmVersion: UInt8?

    var domain: DeviceInfo {
        DeviceInfo(name: name, firmwareVersion: firmwareVersion,
                   hardwareVersion: hardwareVersion ?? "", serial: serial ?? "",
                   protocolVersion: protocolVersion ?? OBCProtocol.version,
                   storeID: storeID,
                   obcmVersion: obcmVersion ?? FixtureSet.defaultObcmVersion)
    }
}

private struct ConfigDTO: Decodable {
    let name: String
    let units: String?

    var domain: DeviceSettings {
        var settings = DeviceSettings(name: name)
        settings.isImperial = units == "imperial"
        return settings
    }
}

private struct GeoDTO: Decodable {
    let lat: Double
    let lon: Double
    /// Elevation in metres.
    let ele: Double?
    var coordinate: Coordinate { Coordinate(latitude: lat, longitude: lon) }
}

private struct WaypointDTO: Decodable {
    let name: String
    let note: String?
    let distanceAlongMeters: Double
    let lat: Double
    let lon: Double
}

private struct RouteDTO: Decodable {
    let id: String
    let name: String
    let distanceMeters: Double
    let elevationGainMeters: Double
    let estimatedDuration: TimeInterval?
    /// The device object id when the mock device holds a copy: it lights the badge and puts the
    /// route in the device catalog. Absent means the route is phone-library only. A bare number in
    /// the JSON, wrapped into the domain type.
    let deviceObjectID: DeviceObjectID?
    let track: [GeoDTO]
    let waypoints: [WaypointDTO]?

    var entry: RouteEntry {
        let summary = RouteSummary(
            id: RouteID(id), name: name,
            distanceMeters: distanceMeters, elevationGainMeters: elevationGainMeters,
            estimatedDuration: estimatedDuration, pointCount: track.count,
            trackPreview: TrackPreview.normalizing(track.map(\.coordinate))
        )
        let wps = (waypoints ?? []).enumerated().map { index, wp in
            Waypoint(index: index, name: wp.name, note: wp.note,
                     distanceAlongMeters: wp.distanceAlongMeters,
                     coordinate: Coordinate(latitude: wp.lat, longitude: wp.lon))
        }
        return RouteEntry(summary: summary,
                          points: track.map { RoutePoint(coordinate: $0.coordinate, elevationMeters: $0.ele) },
                          waypoints: wps,
                          deviceObjectID: deviceObjectID)
    }
}

private struct RideDTO: Decodable {
    let id: String
    let name: String
    let date: Date
    let distanceMeters: Double
    let movingTime: TimeInterval
    let averageSpeedMps: Double
    let climbMeters: Double
    let descentMeters: Double?
    let payloadBytes: Int?
    let track: [FixDTO]
    /// A bike type name in lowercase; absent is Road.
    let bikeType: String?
    /// The trip day the ride started on; absent for a ride without a trip.
    let trip: TripDayDTO?
    /// The effort limits at the ride's start; absent for a ride recorded without them.
    let zoneLimits: RideZoneLimits?

    /// A fix: `t` is seconds from the start, and a sensor value is absent without that sensor.
    struct FixDTO: Decodable {
        let lat: Double
        let lon: Double
        let ele: Double?
        let t: TimeInterval?
        let hr: Int?
        let pw: Int?
        let cad: Int?
        var coordinate: Coordinate { Coordinate(latitude: lat, longitude: lon) }
    }

    struct TripDayDTO: Decodable {
        let key: UInt64
        let dayIndex: Int
        let dayCount: Int
        let name: String
    }

    var entry: RideEntry {
        // A fix without a time sits evenly across the moving time, so the encoded payload is a
        // plausible recorded tracklog.
        let step = track.count > 1 ? movingTime / Double(track.count - 1) : 0
        let points = track.enumerated().map { index, fix in
            RidePoint(timestamp: date.addingTimeInterval(fix.t ?? Double(index) * step),
                      coordinate: fix.coordinate, elevationMeters: fix.ele,
                      heartRate: fix.hr, cadence: fix.cad, power: fix.pw)
        }
        // The sensor totals the device records for these samples.
        let heartRates = track.compactMap(\.hr), powers = track.compactMap(\.pw), cadences = track.compactMap(\.cad)
        func mean(_ values: [Int]) -> Int? { values.isEmpty ? nil : values.reduce(0, +) / values.count }
        let joules = zip(points, points.dropFirst()).reduce(0.0) { sum, pair in
            sum + Double(pair.1.power ?? 0) * pair.1.timestamp.timeIntervalSince(pair.0.timestamp)
        }
        let summary = RideSummary(
            id: RideID(id), name: name, date: date, distanceMeters: distanceMeters,
            movingTime: movingTime, averageSpeedMps: averageSpeedMps, climbMeters: climbMeters,
            descentMeters: descentMeters ?? 0, trackPreview: TrackPreview.normalizing(track.map(\.coordinate)),
            avgHeartRate: mean(heartRates), maxHeartRate: heartRates.max(), avgCadence: mean(cadences),
            avgPower: mean(powers), maxPower: powers.max(), energyKJ: powers.isEmpty ? nil : Int(joules / 1_000),
            activity: bikeType.flatMap(RouteActivity.init(rawValue:)) ?? .road,
            trip: trip.map { RideTrip(key: $0.key, dayIndex: $0.dayIndex, dayCount: $0.dayCount, name: $0.name) },
            zoneLimits: zoneLimits ?? .notSet
        )
        return RideEntry(summary: summary, points: points, downloadByteCount: payloadBytes)
    }
}
#endif
