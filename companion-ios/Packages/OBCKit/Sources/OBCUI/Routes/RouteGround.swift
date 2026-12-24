import OBCDomain
import OBCPlanner

extension PlannedRouteRecord {
    /// It has no ground, and the planner can know it. A signed route comes like this.
    var lacksGround: Bool {
        plan?.routePoints.contains { ($0.kind != .start || plan?.isLoop == true) && ($0.leg ?? .routed) == .routed } == true && !route.points.contains { RouteSurface(number: $0.surface) != .unknown }
    }

    /// The same route with the ground that the planner knows. Nil where the planner finds no road on its line.
    @MainActor func grounded(by service: any PlannerDataSource) async -> PlannedRouteRecord? {
        guard let plan else { return nil }
        let model = PlannerModel(service: service)
        model.open(plan, as: id, saved: false)
        await model.calculateRoute()
        guard let found = model.record()?.route.points else { return nil }
        return await Task.detached { takingGround(of: found) }.value
    }

    /// Takes the ground of the points beside its own line, in the order of the way.
    func takingGround(of points: [RoutePoint]) -> PlannedRouteRecord? {
        let own = MeasuredLine(routePoints: route.points), other = MeasuredLine(routePoints: points)
        guard own.length > 0, other.length > 0 else { return nil }
        var record = self, at = 0.0
        record.route.points = route.points.indices.map { index in
            let point = route.points[index]
            guard index > 0 else { return point }
            let from = own.vertices[index - 1], to = own.vertices[index], half = (to.distance - from.distance) / 2
            let beside = other.projection(of: own.coordinate(at: from.distance + half), near: at + half, window: 250 + half)
            let isBeside = beside.error < 40
            at = (isBeside ? beside.distance : at + half) + half
            return RoutePoint(coordinate: point.coordinate, elevationMeters: point.elevationMeters, surface: isBeside ? points[min(other.index(at: beside.distance) + 1, points.count - 1)].surface : 0,
                              elevationIncomplete: point.elevationIncomplete)
        }
        return record.lacksGround ? nil : record
    }
}
