/// What a route is for and how a ride was done. The raw value is the mode of the routing profile.
public enum RouteActivity: String, CaseIterable, Codable, Sendable {
    case road, gravel, mtb, touring, hiking
    public init(_ bike: BikeType) {
        switch bike { case .road: self = .road; case .gravel: self = .gravel; case .mtb: self = .mtb; case .touring: self = .touring }
    }
    public var name: String { bikeType?.name ?? "Hiking" }
    /// The type on the device, which has none for hiking.
    public var bikeType: BikeType? {
        switch self { case .road: .road; case .gravel: .gravel; case .mtb: .mtb; case .touring: .touring; case .hiking: nil }
    }
    public var isOnFoot: Bool { self == .hiking }
}

extension PlannedRouteRecord {
    /// How the route was planned to be ridden. The device has no type for hiking, so the plan knows it better.
    public var activity: RouteActivity { plan?.bike.flatMap(RouteActivity.init(rawValue:)) ?? RouteActivity(bikeType) }
}
