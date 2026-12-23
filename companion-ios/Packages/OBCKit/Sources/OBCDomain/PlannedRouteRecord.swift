import Foundation

/// A planned route as the phone's library keeps it. This, not the device wire blob, is the
/// long-term format: the `RouteBlob` payload is re-encoded from `route` when it is needed.
public struct PlannedRouteRecord: Identifiable, Equatable, Sendable {
    /// The list-row summary. It carries the display name: renames land here, not in `route`.
    public var summary: RouteSummary
    /// The canonical parsed model, exactly as the import decoder produced it.
    public var route: ImportedRoute
    /// Written into every upload of this route. The rider picks it in route detail.
    public var bikeType: BikeType
    /// The original interchange file, byte-exact.
    public var sourceFileName: String
    public var sourceFileData: Data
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

    public var id: RouteID { summary.id }

    public init(
        summary: RouteSummary,
        route: ImportedRoute,
        bikeType: BikeType = .road,
        sourceFileName: String,
        sourceFileData: Data,
        deviceLink: DeviceRouteLink? = nil,
        uploadedCRC32: UInt32? = nil,
        goesToDevice: Bool = false,
        addedAt: Date = Date(),
        plan: PlannerPlan? = nil
    ) {
        self.summary = summary
        self.route = route
        self.bikeType = bikeType
        self.sourceFileName = sourceFileName
        self.sourceFileData = sourceFileData
        self.deviceLink = deviceLink
        self.uploadedCRC32 = uploadedCRC32
        self.goesToDevice = goesToDevice
        self.addedAt = addedAt
        self.plan = plan
    }

    /// The detail screen's data, derived from the canonical geometry.
    public func detail() -> RouteDetail {
        let stats = RouteStats.compute(from: route.points)
        return RouteDetail(
            summary: summary,
            waypoints: route.waypoints,
            elevationProfile: stats.elevationProfile,
            maxGradePercent: stats.maxGradePercent
        )
    }
}
