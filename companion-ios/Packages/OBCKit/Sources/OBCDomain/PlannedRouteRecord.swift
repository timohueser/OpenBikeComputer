import Foundation

/// A planned route as the phone's library keeps it. This, not the device wire blob, is the
/// long-term format: the `RouteBlob` payload is re-encoded from `route` when it is needed.
public struct PlannedRouteRecord: Identifiable, Equatable, Sendable {
    /// The list-row summary. It carries the display name: renames land here, not in `route`.
    public var summary: RouteSummary
    public var route: RouteGeometry
    /// Written into every upload of this route. It follows the activity of the plan.
    public var bikeType: BikeType
    /// The durable `{serial, StoreId, id}` link to the copy on one device in one id era: a
    /// bare object id would match every device. `nil` until an upload commits; a device-side
    /// delete clears it at reconcile. Only meaningful when ``DeviceRouteLink/matches(_:)`` holds.
    public var deviceLink: DeviceRouteLink?
    /// The CRC-32 of the upload payload the device last committed. `nil` when the copy's content is
    /// unknown, which reads as out of date.
    public var uploadedCRC32: UInt32?
    /// The rider wants this route on the device. It goes there when the device is near, and again after each change.
    public var goesToDevice: Bool
    /// When the route entered the library. The list orders newest first.
    public var addedAt: Date
    /// The planner plan the line was made from. Nil for a route that was never planned.
    public var plan: PlannerPlan?
    /// Empty for a route of one day.
    public var days: [RouteDay]

    public var id: RouteID { summary.id }

    public init(
        summary: RouteSummary,
        route: RouteGeometry,
        bikeType: BikeType = .road,
        deviceLink: DeviceRouteLink? = nil,
        uploadedCRC32: UInt32? = nil,
        goesToDevice: Bool = false,
        addedAt: Date = Date(),
        plan: PlannerPlan? = nil,
        days: [RouteDay] = []
    ) {
        self.summary = summary
        self.route = route
        self.bikeType = bikeType
        self.deviceLink = deviceLink
        self.uploadedCRC32 = uploadedCRC32
        self.goesToDevice = goesToDevice
        self.addedAt = addedAt
        self.plan = plan
        self.days = days
    }
}

/// A day of a route of several days. It starts where the one before it ended.
public struct RouteDay: Codable, Equatable, Sendable {
    /// The index of its last point in the points of the route.
    public let end: Int
    public let ascent, descent: Double
    /// The time on the move.
    public let seconds: TimeInterval?

    public init(end: Int, ascent: Double, descent: Double, seconds: TimeInterval?) { self.end = end; self.ascent = ascent; self.descent = descent; self.seconds = seconds }
}

/// A planned route in a list: all but its points, which load when a page needs them.
public struct SavedRoute: Identifiable, Equatable, Sendable {
    public let id: RouteID
    public let name: String
    public let meters, ascent: Double
    public let seconds: TimeInterval?
    public let activity: RouteActivity
    /// The rider wants it on the device, or the device has a copy.
    public let concernsDevice: Bool
    public let addedAt: Date
    /// Enough of the points for a picture, in steps of 0.00001 degrees.
    public let line: [Coordinate]
    /// Where each day ends in `line`. Empty for a route of one day.
    public let days: [Int]
    /// The names of the places on its way, for a search.
    public let places: [String]

    public init(id: RouteID, name: String, meters: Double, ascent: Double, seconds: TimeInterval? = nil, activity: RouteActivity, concernsDevice: Bool = false, addedAt: Date, line: [Coordinate], days: [Int] = [], places: [String] = []) {
        self.id = id; self.name = name; self.meters = meters; self.ascent = ascent; self.seconds = seconds
        self.activity = activity; self.concernsDevice = concernsDevice; self.addedAt = addedAt; self.line = line; self.days = days; self.places = places
    }

    public var dayCount: Int { max(1, days.count) }
    /// The line of each day, or the whole line of a route of one day.
    public var pieces: [[Coordinate]] {
        days.isEmpty ? [line] : zip([0] + days, days).map { $0 < $1 && $1 < line.count ? Array(line[$0...$1]) : [] }.filter { !$0.isEmpty }
    }
}

extension PlannedRouteRecord {
    public var saved: SavedRoute {
        let preview = summary.trackPreview ?? .normalizing(route.points.map(\.coordinate))
        func step(_ degrees: Double) -> Double { (degrees * 1e5).rounded() / 1e5 }
        // The preview takes its points at even steps.
        let share = Double(preview.coordinates.count - 1) / Double(max(1, route.points.count - 1))
        return SavedRoute(id: id, name: summary.name, meters: summary.distanceMeters, ascent: summary.elevationGainMeters, seconds: summary.estimatedDuration, activity: activity,
                          concernsDevice: goesToDevice || deviceLink != nil, addedAt: addedAt,
                          line: preview.coordinates.map { Coordinate(latitude: step($0.latitude), longitude: step($0.longitude)) },
                          days: days.map { Int((Double($0.end) * share).rounded()) }, places: plan?.placeNames ?? [])
    }
}
