import Foundation

/// A point of interest along a route. Waypoints travel with a `RouteBlob` as a route-object
/// side table, not as a separate wire object, and are ordered by `index` along the route.
public struct Waypoint: Identifiable, Equatable, Sendable {
    /// Ordinal position along the route (0-based, monotonic). Doubles as `id`.
    public let index: Int
    public var name: String
    public var note: String?
    /// Cumulative distance from the route start, in metres.
    public let distanceAlongMeters: Double
    public let coordinate: Coordinate
    /// What this waypoint is. `nil` means generic, such as a hand-placed point.
    public var category: WaypointCategory?
    /// Signed lateral distance from the route line, in metres: positive is right of the
    /// direction of travel, negative is left, `0` is on-route. Fixed by the same
    /// projection that yields `distanceAlongMeters` (`obcr-route.md`), because a riding device
    /// cannot re-measure it from the decimated geometry it keeps.
    public var lateralOffsetMeters: Double

    public var id: Int { index }

    public init(
        index: Int,
        name: String,
        note: String? = nil,
        distanceAlongMeters: Double,
        coordinate: Coordinate,
        category: WaypointCategory? = nil,
        lateralOffsetMeters: Double = 0
    ) {
        self.index = index
        self.name = name
        self.note = note
        self.distanceAlongMeters = distanceAlongMeters
        self.coordinate = coordinate
        self.category = category
        self.lateralOffsetMeters = lateralOffsetMeters
    }
}
