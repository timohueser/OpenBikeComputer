import OBCDomain

extension PlannedRouteRecord {
    /// A route over `points`, as the planner saves it.
    init(_ id: String = "route", name: String = "", points: [RoutePoint], bikeType: BikeType = .road, plan: PlannerPlan? = nil) {
        self.init(
            summary: RouteSummary(
                id: RouteID(id), name: name, distanceMeters: MeasuredLine(routePoints: points).length, elevationGainMeters: 0,
                trackPreview: .normalizing(points.map(\.coordinate))),
            route: RouteGeometry(name: name, points: points), bikeType: bikeType, plan: plan)
    }
}
