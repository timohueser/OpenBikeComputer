import Foundation
import OBCDomain

/// The route of a route answer, decoded from the integer deltas that `specs/route-api.md` specifies.
struct RouteAnswer: Decodable {
    /// `start` and `end` are opaque road positions. A request can pin its first or last point to one.
    struct Leg: Decodable { let from_index: Int; let to_index: Int; let start: String; let end: String; let totals: Totals }
    struct Totals: Decodable { let distance_m: Double; let ascent_m: Double; let seconds: Double }
    let package: String
    let profile: String
    let coordinates: [Coordinate]
    let elevation: [Double?]
    let elapsed: [Double]
    /// One for each edge, which joins a point and the next one.
    let surfaces: [RouteSurface]
    let legs: [Leg]
    let totals: Totals

    private enum CodingKeys: String, CodingKey {
        case package, profile, coordinates_udeg, elevation_dm, elapsed_s, edges, legs, totals
    }
    private struct Edges: Decodable { let surfaces: [Run]? }
    private struct Run: Decodable {
        let surface: RouteSurface, count: Int
        init(from decoder: any Decoder) throws {
            var pair = try decoder.unkeyedContainer()
            surface = try pair.decode(RouteSurface.self); count = try pair.decode(Int.self)
        }
    }

    init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        package = try values.decode(String.self, forKey: .package)
        profile = try values.decode(String.self, forKey: .profile)
        legs = try values.decode([Leg].self, forKey: .legs)
        totals = try values.decode(Totals.self, forKey: .totals)
        guard let coordinates = decodeCoordinates(try values.decode([Int].self, forKey: .coordinates_udeg)) else {
            throw DecodingError.dataCorruptedError(forKey: .coordinates_udeg, in: values, debugDescription: "Unpaired coordinate")
        }
        self.coordinates = coordinates
        var height = 0
        elevation = try values.decode([Int?].self, forKey: .elevation_dm).map { delta in
            delta.map { height &+= $0; return Double(height) / 10 }
        }
        var time = 0
        elapsed = try values.decode([Int].self, forKey: .elapsed_s).map { time &+= $0; return Double(time) }
        let edges = max(0, coordinates.count - 1), runs = try values.decodeIfPresent(Edges.self, forKey: .edges)?.surfaces
        guard let runs else { surfaces = Array(repeating: .unknown, count: edges); return }
        guard runs.allSatisfy({ (0...edges).contains($0.count) }), runs.reduce(0, { $0 + $1.count }) == edges else {
            throw DecodingError.dataCorruptedError(forKey: .edges, in: values, debugDescription: "The runs do not cover the edges")
        }
        surfaces = runs.flatMap { Array(repeating: $0.surface, count: $0.count) }
    }
}

/// The surface of an edge, in the order of `specs/route-api.md`.
public enum RouteSurface: String, Decodable, CaseIterable, Sendable {
    case unknown = "Unknown", paved = "Paved", compacted = "Compacted", gravel = "Gravel", dirt = "Dirt", rough = "Rough"

    /// `RoutePoint.surface` counts them in the same order.
    public var number: UInt8 { UInt8(Self.allCases.firstIndex(of: self)!) }
    public init(number: UInt8) { self = Int(number) < Self.allCases.count ? Self.allCases[Int(number)] : .unknown }
}

/// Coordinates from integer microdegree pairs, longitude first: the first pair absolute, each later pair the
/// difference from the one before. Nil for an unpaired value. Wrapping sums cannot trap on corrupt data.
func decodeCoordinates(_ udeg: [Int]) -> [Coordinate]? {
    guard udeg.count.isMultiple(of: 2) else { return nil }
    var longitude = 0, latitude = 0
    return stride(from: 0, to: udeg.count, by: 2).map { index in
        longitude &+= udeg[index]
        latitude &+= udeg[index + 1]
        return Coordinate(latitude: Double(latitude) / 1e6, longitude: Double(longitude) / 1e6)
    }
}
