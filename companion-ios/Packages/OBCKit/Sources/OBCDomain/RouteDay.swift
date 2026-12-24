import Foundation

/// A day of a route of several days. It starts where the one before it ended.
public struct RouteDay: Codable, Equatable, Sendable {
    /// The index of its last point in the points of the route.
    public let end: Int
    public let ascent, descent: Double
    /// The time on the move.
    public let seconds: TimeInterval?

    public init(end: Int, ascent: Double, descent: Double, seconds: TimeInterval?) { self.end = end; self.ascent = ascent; self.descent = descent; self.seconds = seconds }
}

extension RouteID {
    /// The ID of one day of the route, counted from 0.
    public func day(_ index: Int) -> RouteID { RouteID("\(rawValue)#\(index + 1)") }
    /// The route and the day of an ID from ``day(_:)``.
    public var dayPart: (route: RouteID, day: Int)? {
        guard let mark = rawValue.lastIndex(of: "#"), let number = Int(rawValue[rawValue.index(after: mark)...]) else { return nil }
        return (RouteID(String(rawValue[..<mark])), number - 1)
    }
}

extension PlannedRouteRecord {
    /// Each day as a route of its own, from the night before to the night after. Empty for a route of one day.
    public var dayRoutes: [PlannedRouteRecord] {
        let line = MeasuredLine(routePoints: days.isEmpty ? [] : route.points)
        return days.indices.compactMap { day($0, along: line) }
    }
    public func day(_ index: Int) -> PlannedRouteRecord? { days.indices.contains(index) ? day(index, along: MeasuredLine(routePoints: route.points)) : nil }

    private func day(_ index: Int, along line: MeasuredLine) -> PlannedRouteRecord? {
        let first = index == 0 ? 0 : days[index - 1].end, day = days[index]
        guard first >= 0, first < day.end, day.end < route.points.count else { return nil }
        let points = Array(route.points[first...day.end]), start = line.vertices[first].distance, end = line.vertices[day.end].distance, name = "\(summary.name), day \(index + 1)"
        return PlannedRouteRecord(
            summary: RouteSummary(id: id.day(index), name: name, distanceMeters: end - start, elevationGainMeters: day.ascent, estimatedDuration: day.seconds, pointCount: points.count,
                                  trackPreview: .normalizing(points.map(\.coordinate))),
            route: RouteGeometry(name: name, points: points, waypoints: Waypoint.placed(route.waypoints.filter { (start...end).contains($0.distanceAlongMeters) }, along: points)),
            bikeType: bikeType, addedAt: addedAt, plan: plan?.day(index))
    }
}

extension PlannerPlan {
    /// The plan of one day. The night before is its start, and the night after its finish.
    func day(_ index: Int) -> PlannerPlan? {
        var route = routePoints
        if isLoop, let start = route.first { route.append(start) }
        let ends = [0] + route.indices.filter { route[$0].kind == .night } + [route.count - 1]
        guard index >= 0, index + 1 < ends.count, ends[index] < ends[index + 1] else { return nil }
        var points = Array(route[ends[index]...ends[index + 1]])
        let last = points.count - 1, end = points[last].id
        var markers = markers.filter { marker in points.dropFirst().contains { $0.id == marker.legEnd } }
        for index in markers.indices where markers[index].legEnd == end { markers[index].legEnd = "finish" }
        points[0].kind = .start; points[0].leg = nil; points[0].drawn = nil; points[0].night = nil
        points[last].kind = .finish; points[last].id = "finish"; points[last].night = nil
        return PlannerPlan(points: points + markers, mode: .route, name: name, bike: bike, preset: preset, routeOrder: points.dropFirst().dropLast().map(\.id))
    }
}
