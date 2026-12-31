import OBCDomain

/// How far along its route a ride is.
struct RouteProgress: Equatable, Sendable {
    /// A rider within this distance is on the route, in metres.
    static let near = 50.0
    /// The way of the rider over this distance tells their direction, in metres. Over a few steps it is the noise of the phone.
    static let stretch = 25.0

    let line: MeasuredLine
    /// The climb of the whole route as the other pages show it, in metres. It is not the sum of the line, which is smoothed another way.
    let climb: Double
    /// The last place on the route, in metres from its start.
    private(set) var along = 0.0
    /// How far from the route the rider is, in metres. Nil on the route.
    private(set) var off: Double?
    /// The last places. The first one is far enough back to tell where the rider comes from.
    private var trail: [Coordinate] = []

    init(_ line: MeasuredLine, climb: Double) { self.line = line; self.climb = climb }

    var toGo: Double { line.length - along }
    var climbLeft: Double {
        guard let whole = line.vertices.last?.climb, whole > 0 else { return 0 }
        return climb * line.climb(from: along, to: line.length) / whole
    }

    /// A rider who takes the route in the middle of a ride goes on from its nearest place, even from beside it.
    mutating func join(at place: Coordinate) {
        let found = line.projection(of: place, near: 0, window: line.length)
        along = found.distance
        off = found.error > Self.near ? found.error : nil
    }
    /// A rider who takes a detour is still at the same place.
    mutating func join(along: Double) { self.along = along }
    /// The place near the last one counts first. On a road that the route takes both ways, the direction of the rider tells which way it is.
    mutating func move(to place: Coordinate) {
        let window = 500.0, start = trail.lastIndex { $0.distance(to: place) >= Self.stretch }
        if let start { trail.removeFirst(start) }
        let behind = start.map { _ in trail[0] }
        trail.append(place)
        var found = line.projection(of: place, near: along, window: window, from: behind)
        // At the end of the window the place is only cut off there.
        if found.error > Self.near || abs(found.distance - along) >= window { found = line.projection(of: place, near: along, window: line.length, from: behind) }
        off = found.error > Self.near ? found.error : nil
        if off == nil { along = found.distance }
    }
}

extension [PlannedRouteRecord] {
    /// The route with the nearest start comes first.
    func nearest(to here: Coordinate?) -> Self {
        guard let here else { return self }
        return map { ($0, $0.route.points.first?.coordinate.distance(to: here) ?? .infinity) }.sorted { $0.1 < $1.1 }.map(\.0)
    }
}
