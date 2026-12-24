import Foundation
import OBCDomain

/// A line that a tap on a map can choose.
struct MapLine: Identifiable, Equatable {
    let id: String
    let points: [Coordinate]

    /// A point of it lies in the box of west, south, east and north.
    func crosses(_ box: [Double]) -> Bool { points.contains { $0.longitude > box[0] && $0.latitude > box[1] && $0.longitude < box[2] && $0.latitude < box[3] } }
}

extension [MapLine] {
    /// The lines within `reach` metres of a place, the nearest first.
    func near(_ place: Coordinate, reach: Double) -> [String] {
        let across = 111_320 * cos(place.latitude * .pi / 180), up = 110_574.0
        func flat(_ at: Coordinate) -> (x: Double, y: Double) { ((at.longitude - place.longitude) * across, (at.latitude - place.latitude) * up) }
        var found: [(id: String, meters: Double)] = []
        for line in self {
            var least = Double.infinity, last: (x: Double, y: Double)?
            for point in line.points {
                let b = flat(point), a = last ?? b, dx = b.x - a.x, dy = b.y - a.y, size = dx * dx + dy * dy
                let t = size > 0 ? Swift.max(0, Swift.min(1, -(a.x * dx + a.y * dy) / size)) : 0
                least = Swift.min(least, hypot(a.x + t * dx, a.y + t * dy)); last = b
            }
            if least <= reach { found.append((line.id, least)) }
        }
        return found.sorted { $0.meters < $1.meters }.map(\.id)
    }
    /// What a tap chooses: the nearest line, or at a tap on the chosen one the next line there. Nil where no line is near.
    func choice(at place: Coordinate, reach: Double, after chosen: String?) -> String? {
        let near = near(place, reach: reach)
        guard let chosen, let index = near.firstIndex(of: chosen) else { return near.first }
        return near[(index + 1) % near.count]
    }
    /// The corners of the ground of all lines.
    var corners: [Coordinate] {
        var low = (90.0, 180.0), high = (-90.0, -180.0)
        for line in self { for at in line.points {
            low = (Swift.min(low.0, at.latitude), Swift.min(low.1, at.longitude)); high = (Swift.max(high.0, at.latitude), Swift.max(high.1, at.longitude))
        } }
        return low.0 > high.0 ? [] : [Coordinate(latitude: low.0, longitude: low.1), Coordinate(latitude: high.0, longitude: high.1)]
    }
}
