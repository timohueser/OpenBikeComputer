import Foundation

/// What a waypoint is, in the device's own vocabulary: the place categories of its map, so one icon
/// language covers both sources.
///
/// The raw values are the stable wire ids stored in an OBCR waypoint record's category byte
/// (`obcr-route.md`). `0` is not a case: it means generic, which this type models as `nil`.
public enum WaypointCategory: UInt8, CaseIterable, Sendable {
    case water = 1
    case campsite = 2
    case accommodation = 3
    case resupply = 4
    case pharmacy = 5
    case bikeShop = 6
    case peak = 7
    case station = 8
    case food = 10
    case cableCar = 11
    case pass = 12
    case shelter = 13
    case toilets = 14
    case rest = 15
    case viewpoint = 16

    /// The stored category byte (`0` = generic) for an optional category.
    public static func wireID(_ category: WaypointCategory?) -> UInt8 {
        category?.rawValue ?? 0
    }

    /// The category a stored byte names, or `nil` for generic, including any value that is
    /// no case. A newer producer may know a category this build does not, so it renders generic.
    public init?(wireID: UInt8) {
        self.init(rawValue: wireID)
    }
}
