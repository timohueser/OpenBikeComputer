import Foundation

/// A geographic point of a planned route — position + optional elevation, no time.
public struct RoutePoint: Hashable, Sendable {
    public let coordinate: Coordinate
    /// Elevation in metres, when the source carried one.
    public let elevationMeters: Double?
    /// Incoming segment surface class from OBCR; zero means unknown.
    public let surface: UInt8
    public let elevationIncomplete: Bool

    public init(coordinate: Coordinate, elevationMeters: Double? = nil, surface: UInt8 = 0, elevationIncomplete: Bool = false) {
        self.coordinate = coordinate
        self.elevationMeters = elevationMeters
        self.surface = surface & 7
        self.elevationIncomplete = elevationIncomplete
    }
}

/// The line of a route and the places on it.
public struct RouteGeometry: Equatable, Sendable {
    public var name: String?
    public var points: [RoutePoint]
    public var waypoints: [Waypoint]

    public init(
        name: String? = nil,
        points: [RoutePoint],
        waypoints: [Waypoint] = []
    ) {
        self.name = name
        self.points = points
        self.waypoints = waypoints
    }
}
