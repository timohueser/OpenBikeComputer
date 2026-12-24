import Foundation
import OBCDomain
import OBCTransport

extension LibraryStore {
    /// Saves the plan under its route. A route that is saved again keeps its date and its copy on the device,
    /// which reads out of date until the next upload.
    @MainActor func savePlan(_ model: PlannerModel) {
        if let record = model.record(over: plannedRoutes().first { $0.id == model.routeID }) { savePlannedRoute(record) }
    }
}

extension PlannerModel {
    /// The plan as a route. `saved` is the one that it replaces. Nil while the plan has no line.
    func record(over saved: PlannedRouteRecord? = nil) -> PlannedRouteRecord? {
        let route = exportRoute(name: routeTitle)
        guard route.points.count > 1 else { return nil }
        // The lists show the figures of the planner. A count over the saved points alone gives slightly different ones.
        let summary = RouteSummary(
            id: routeID, name: routeTitle, distanceMeters: stats.distanceMeters, elevationGainMeters: stats.ascentMeters,
            estimatedDuration: stats.seconds, pointCount: route.points.count,
            trackPreview: TrackPreview.normalizing(route.points.map(\.coordinate)))
        return PlannedRouteRecord(
            summary: summary, route: route, bikeType: activity.bikeType ?? saved?.bikeType ?? .touring,
            deviceLink: saved?.deviceLink, uploadedCRC32: saved?.uploadedCRC32, goesToDevice: saved?.goesToDevice ?? false,
            addedAt: saved?.addedAt ?? .now, plan: exportPlan())
    }
}
