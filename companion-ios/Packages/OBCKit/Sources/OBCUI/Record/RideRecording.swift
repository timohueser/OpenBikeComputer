import Foundation
import OBCDomain

/// One position of the phone.
struct RideFix: Codable, Equatable, Sendable {
    let time: Date
    let latitude: Double
    let longitude: Double
    /// The radius that the position lies in, in metres.
    var accuracy = 5.0
    var elevation: Double?
    /// In metres per second. Nil when the phone does not know it.
    var speed: Double?

    var coordinate: Coordinate { Coordinate(latitude: latitude, longitude: longitude) }
}

/// What happens on a ride, in the order in which the log keeps it.
enum RideEvent: Codable, Equatable, Sendable {
    /// `route` is the saved route that the ride follows.
    case start(id: String, at: Date, activity: RouteActivity, route: String?)
    case fix(RideFix)
    case pause
    case resume(Date)
    /// The ride goes on along another saved route, or without one.
    case route(String?)
    /// It goes on along a route that only this ride has.
    case own(RideRoute)
    /// The detours change. The rider is `along` metres on the new way.
    case detours([RideDetour], along: Double)
}

/// A route that was planned during the ride. The library does not have it.
struct RideRoute: Codable, Equatable, Sendable {
    let id: String
    let line: RideLine
    let distance: Double
    let climb: Double
    let plan: PlannerPlan?

    init(_ record: PlannedRouteRecord) {
        id = record.id.rawValue; line = RideLine(record.route.points); plan = record.plan
        distance = record.summary.distanceMeters; climb = record.summary.elevationGainMeters
    }
    var record: PlannedRouteRecord {
        let summary = RouteSummary(id: RouteID(id), name: plan?.name ?? "", distanceMeters: distance, elevationGainMeters: climb)
        return PlannedRouteRecord(summary: summary, route: RouteGeometry(points: line.points), plan: plan)
    }
}

/// A ride while it is recorded.
struct RideRecording: Equatable, Sendable {
    /// A position with a larger radius than this is not part of the ride, in metres.
    static let sharp = 30.0

    let id: RideID
    let start: Date
    let activity: RouteActivity
    private(set) var route: String?
    /// The route of this ride only, in place of a saved one.
    private(set) var own: RideRoute?
    private(set) var detours: [RideDetour] = []
    /// How many points there were before the ride took this way.
    private(set) var before = 0
    /// Where on the way the rider took it, in metres. Nil for the nearest place.
    private(set) var along: Double?
    private(set) var points: [RidePoint] = []
    private(set) var line = MeasuredLine(coordinates: [])
    /// The time on the move, without stops and pauses.
    private(set) var moving: TimeInterval = 0
    private(set) var isPaused = false
    /// A position from before this is an old one that the phone still held.
    private var since: Date

    init(id: String, start: Date, activity: RouteActivity, route: String?) {
        self.id = RideID(id); self.start = start; self.activity = activity; self.route = route
        since = start
    }

    /// The ride of a log. It is paused, because nothing was recorded after the last event.
    init?(_ events: [RideEvent]) {
        guard case .start(let id, let at, let activity, let route)? = events.first else { return nil }
        self.init(id: id, start: at, activity: activity, route: route)
        for event in events.dropFirst() {
            switch event {
            case .start: return nil
            case .fix(let fix): keep(fix)
            case .pause: pause()
            case .resume(let at): resume(at)
            case .route(let route): follow(route)
            case .own(let route): follow(own: route)
            case .detours(let detours, let along): take(detours, along: along)
            }
        }
        measure()
        pause()
    }

    var distance: Double { line.length }
    var ascent: Double { line.vertices.last?.climb ?? 0 }
    var descent: Double { line.vertices.last?.descent ?? 0 }
    /// Metres per second, without the stops.
    var average: Double { moving > 0 ? distance / moving : 0 }
    var highest: Double? { line.hasElevation ? line.vertices.map(\.elevation).max() : nil }

    mutating func pause() { isPaused = true }
    mutating func follow(_ route: String?) { self.route = route; own = nil; take([], along: nil) }
    mutating func follow(own route: RideRoute) { self.route = nil; own = route; take([], along: nil) }
    mutating func take(_ detours: [RideDetour], along: Double?) { self.detours = detours; self.along = along; before = points.count }
    /// A ride that iOS ended has no pause in its log, and what comes after this is a new piece all the same.
    mutating func resume(_ at: Date) { isPaused = false; since = at }

    /// Takes a position into the ride. False for one that does not belong to it.
    mutating func add(_ fix: RideFix) -> Bool {
        guard !isPaused, fix.accuracy >= 0, fix.accuracy <= Self.sharp, fix.time >= max(since, points.last?.timestamp ?? since) else { return false }
        // A phone that stands still wanders by a few metres. One without a speed can stand still.
        let step = (fix.speed ?? 0) < 0.4 ? 20.0 : 5
        if let last = points.last, last.timestamp >= since, last.coordinate.distance(to: fix.coordinate) < step { return false }
        keep(fix); measure()
        return true
    }

    private mutating func keep(_ fix: RideFix) {
        let follows = points.last.map { $0.timestamp >= since } ?? false
        if follows, let last = points.last {
            let seconds = fix.time.timeIntervalSince(last.timestamp)
            if last.coordinate.distance(to: fix.coordinate) > seconds * 0.3 { moving += seconds }
        }
        points.append(RidePoint(timestamp: fix.time, coordinate: fix.coordinate, elevationMeters: fix.elevation, segmentStart: !points.isEmpty && !follows))
    }
    private mutating func measure() { line = MeasuredLine(ridePoints: points) }

    func ride(named name: String) -> Ride {
        let summary = RideSummary(id: id, name: name, date: start, distanceMeters: distance, movingTime: moving, averageSpeedMps: average, climbMeters: ascent,
                                  descentMeters: descent, trackPreview: .normalizing(points.map(\.coordinate)), activity: activity)
        return Ride(summary: summary, points: points)
    }
    /// The name of a ride: its route, or where it went from and to. Without either it is the time of the day.
    func name(route: String?, from: String?, to: String?, calendar: Calendar = .current) -> String {
        if let route { return route }
        if let from, let to, from != to { return "\(from) → \(to)" }
        if let place = from ?? to { return place }
        let part = switch calendar.component(.hour, from: start) { case 5..<12: "Morning"; case 12..<18: "Afternoon"; case 18..<23: "Evening"; default: "Night" }
        return "\(part) \(activity.isOnFoot ? "hike" : "ride")"
    }
}

/// The events of the ride on disk, one in a line, so a ride outlives the app.
struct RideLog: Sendable {
    /// The log of this phone. It is there from the start of a ride to its end.
    static let phone = RideLog(file: .applicationSupportDirectory.appending(path: "Record/ride.log"))

    let file: URL

    func append(_ event: RideEvent) throws {
        // The break comes first, so a line that was cut off does not take the next one with it.
        let line = try Data("\n".utf8) + JSONEncoder().encode(event)
        guard FileManager.default.fileExists(atPath: file.path) else {
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            // The phone writes it while it is locked.
            return try line.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        }
        let end = try FileHandle(forWritingTo: file)
        defer { try? end.close() }
        try end.seekToEnd()
        try end.write(contentsOf: line)
    }
    /// A line that was cut off is left out.
    func read() -> [RideEvent] {
        guard let data = try? Data(contentsOf: file) else { return [] }
        return data.split(separator: UInt8(ascii: "\n")).compactMap { try? JSONDecoder().decode(RideEvent.self, from: $0) }
    }
    func clear() { try? FileManager.default.removeItem(at: file) }
}
