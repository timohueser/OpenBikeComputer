import Foundation

/// The land that has maps for the phone.
public struct OfflineCoverage: Decodable, Sendable {
    public let format: Int
    public let bounds: [Double]
    public let zoom: Int

    /// The part of `area` that has maps. Nil without one.
    public func part(of area: [Double]) -> [Double]? {
        guard OfflineMap.valid(area) else { return nil }
        let part = [max(area[0], bounds[0]), max(area[1], bounds[1]), min(area[2], bounds[2]), min(area[3], bounds[3])]
        return OfflineMap.valid(part) ? part : nil
    }
}
