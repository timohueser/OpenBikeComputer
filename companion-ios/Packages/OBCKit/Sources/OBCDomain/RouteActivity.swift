/// What a route is for and how a ride was done. The raw value is the mode of the routing profile.
public enum RouteActivity: String, CaseIterable, Codable, Sendable {
    case road, gravel, mtb, touring, hiking
    public init(_ bike: BikeType) {
        switch bike { case .road: self = .road; case .gravel: self = .gravel; case .mtb: self = .mtb; case .touring: self = .touring }
    }
    public var name: String { self == .mtb ? "Mountain" : rawValue.capitalized }
    /// The type on the device, which has none for hiking.
    public var bikeType: BikeType? {
        switch self { case .road: .road; case .gravel: .gravel; case .mtb: .mtb; case .touring: .touring; case .hiking: nil }
    }
    public var isOnFoot: Bool { self == .hiking }
    /// The speed on the flat in km/h, at the Moderate pace of the web planner.
    public var speed: Double { switch self { case .road: 25; case .gravel: 21; case .touring: 19; case .mtb: 15.6; case .hiking: 4.5 } }
    /// The speed on the flat that the route service times with (`specs/route-api.md`).
    public var serviceSpeed: Double { switch self { case .road, .gravel, .touring: 19; case .mtb, .hiking: speed } }
}

extension PlannedRouteRecord {
    /// How the route was planned to be ridden. The device has no type for hiking, so the plan knows it better.
    public var activity: RouteActivity { plan?.bike.flatMap(RouteActivity.init(rawValue:)) ?? RouteActivity(bikeType) }
}
