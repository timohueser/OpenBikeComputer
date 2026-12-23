import Foundation
import OBCDomain
import OBCTransport

extension LibraryStore {
    /// Saves the plan under its route. A route that is saved again keeps its source file, its date and its copy on the device,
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
        let bikeType = activity.bikeType ?? saved?.bikeType ?? .touring, fileName = GPXFile.fileName(for: routeTitle)
        var record = PlannedRouteRecord(
            route: route, id: routeID, bikeType: bikeType, sourceFileName: saved?.sourceFileName ?? fileName,
            // A plan has no source file: it is its own source.
            sourceFileData: saved?.sourceFileData ?? Data(),
            deviceLink: saved?.deviceLink, uploadedCRC32: saved?.uploadedCRC32, goesToDevice: saved?.goesToDevice ?? false,
            addedAt: saved?.addedAt ?? .now, plan: exportPlan())
        // The lists show the figures of the planner. A count over the saved points alone gives slightly different ones.
        record.summary.distanceMeters = stats.distanceMeters
        record.summary.elevationGainMeters = stats.ascentMeters
        record.summary.estimatedDuration = stats.seconds
        return record
    }
}
