import OBCDomain
import OBCPlanner

extension PlannerPlan {
    static let hereName = "My position"

    /// A plan that only knows where the rider is.
    static func from(_ here: Coordinate, activity: RouteActivity) -> PlannerPlan {
        PlannerPlan(points: [start(here)], bike: activity.rawValue, routeOrder: [])
    }
    private static func start(_ here: Coordinate) -> PlanPoint { PlanPoint(id: "here", label: hereName, coordinate: here, kind: .start) }

    /// What is left of a route for a rider at `here`, `along` metres on `way`, with the stops of this ride. Nil at its end.
    static func rest(of route: PlannedRouteRecord?, on way: RideWay, along: Double, here: Coordinate, activity: RouteActivity) -> PlannerPlan? {
        let end = way.line.length, passed = along + 20
        guard end > passed else { return nil }
        func line(from: Double, to: Double) -> [RoutePoint] {
            way.line.vertices.filter { $0.distance > from && $0.distance < to }
                .map { RoutePoint(coordinate: $0.coordinate, elevationMeters: way.line.hasElevation ? $0.elevation : nil) }
        }
        let name = route.flatMap { $0.summary.name.isEmpty ? nil : $0.summary.name }
        guard let plan = route?.plan, plan.routePoints.count > 1 else {
            // A line without a plan stays as it is, with its detours.
            let ahead = (route?.route.waypoints ?? []).filter { way.route.nearest(to: $0.coordinate, after: 0).distance > way.onRoute(along) }
            var rest = keptLine([RoutePoint(coordinate: here)] + line(from: along, to: end + 1), waypoints: ahead, startName: hereName)
            rest?.name = name; rest?.bike = activity.rawValue
            return rest
        }

        struct Leg { var point: PlanPoint; let end: Double; var isNew = false }
        var legs: [Leg] = [], last = 0.0
        for point in plan.routePoints.dropFirst() {
            last = way.route.nearest(to: point.coordinate, after: last).distance
            legs.append(Leg(point: point, end: way.onWay(last)))
        }
        // The end of a loop is its start again.
        if plan.isLoop, var start = plan.routePoints.first { start.id = "end"; legs.append(Leg(point: start, end: end)) }
        legs = legs.dropLast().filter { $0.end > passed } + legs.suffix(1).map { Leg(point: $0.point, end: end) }
        // The rider is in the middle of the first leg.
        legs[0].isNew = true
        for (stop, place) in way.stops where place > along && !plan.points.contains(where: { $0.id == stop.id }) {
            let index = legs.firstIndex { $0.end >= place } ?? legs.count - 1
            legs[index].isNew = true
            legs.insert(Leg(point: PlanPoint(id: stop.id, label: stop.name, coordinate: stop.coordinate, kind: .waypoint, placeKind: stop.kind, leg: legs[index].point.leg), end: place, isNew: true), at: index)
        }
        for index in legs.indices where legs[index].isNew {
            let isDrawn = legs[index].point.leg == .drawn
            legs[index].point.leg = isDrawn ? .drawn : nil
            legs[index].point.drawn = isDrawn ? line(from: index > 0 ? legs[index - 1].end : along, to: legs[index].end) : nil
        }
        legs[legs.count - 1].point.kind = .finish
        let points = legs.map(\.point), ids = Set(points.map(\.id))
        return PlannerPlan(points: [start(here)] + points + plan.markers.filter { $0.legEnd.map(ids.contains) ?? true },
                           mode: plan.mode, name: name, bike: plan.bike, preset: plan.preset, routeOrder: points.dropLast().map(\.id))
    }
}
