import Foundation

/// Sums over rides. The input is the rides as the list shows them, so an edited ride counts once,
/// with its edited values. Factory demo rides do not count.
public struct RideTotals: Equatable, Sendable {
    public var rideCount = 0
    public var distanceMeters = 0.0
    /// Seconds.
    public var movingTime: TimeInterval = 0
    public var climbMeters = 0.0

    public init(_ rides: some Sequence<RideSummary>) {
        for ride in rides where !ride.isDemo {
            rideCount += 1
            distanceMeters += ride.distanceMeters
            movingTime += ride.movingTime
            climbMeters += ride.climbMeters
        }
    }
}
