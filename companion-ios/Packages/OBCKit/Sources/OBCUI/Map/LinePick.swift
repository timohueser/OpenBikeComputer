import Foundation
import OBCDomain

/// A line that a tap on a map can choose. It can have gaps.
struct MapLine: Identifiable, Equatable {
    let id: String
    let pieces: [[Coordinate]]

    init(id: String, pieces: [[Coordinate]]) { self.id = id; self.pieces = pieces }
    init(id: String, points: [Coordinate]) { self.init(id: id, pieces: [points]) }

    /// A point of it lies in the box of west, south, east and north.
    func crosses(_ box: [Double]) -> Bool { pieces.contains { $0.contains { Self.holds(box, $0) } } }
    /// Easy to see in the box: all of it, not at its edge, and more than a dot.
    func stands(in box: [Double]) -> Bool {
        let width = box[2] - box[0], height = box[3] - box[1], x = width * 0.08, y = height * 0.08
        let inner = [box[0] + x, box[1] + y, box[2] - x, box[3] - y], corners = [self].corners
        guard corners.count == 2, corners.allSatisfy({ Self.holds(inner, $0) }) else { return false }
        return corners[1].longitude - corners[0].longitude > x || corners[1].latitude - corners[0].latitude > y
    }
    private static func holds(_ box: [Double], _ at: Coordinate) -> Bool { at.longitude > box[0] && at.latitude > box[1] && at.longitude < box[2] && at.latitude < box[3] }
}

extension [MapLine] {
    /// The lines within `reach` metres of a place, the nearest first.
    func near(_ place: Coordinate, reach: Double) -> [String] {
        let across = 111_320 * cos(place.latitude * .pi / 180), up = 110_574.0
        func flat(_ at: Coordinate) -> (x: Double, y: Double) { ((at.longitude - place.longitude) * across, (at.latitude - place.latitude) * up) }
        var found: [(id: String, meters: Double)] = []
        for line in self {
            var least = Double.infinity
            for piece in line.pieces {
                var last: (x: Double, y: Double)?
                for point in piece {
                    let b = flat(point), a = last ?? b, dx = b.x - a.x, dy = b.y - a.y, size = dx * dx + dy * dy
                    let t = size > 0 ? Swift.max(0, Swift.min(1, -(a.x * dx + a.y * dy) / size)) : 0
                    least = Swift.min(least, hypot(a.x + t * dx, a.y + t * dy)); last = b
                }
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
        for line in self { for at in line.pieces.joined() {
            low = (Swift.min(low.0, at.latitude), Swift.min(low.1, at.longitude)); high = (Swift.max(high.0, at.latitude), Swift.max(high.1, at.longitude))
        } }
        return low.0 > high.0 ? [] : [Coordinate(latitude: low.0, longitude: low.1), Coordinate(latitude: high.0, longitude: high.1)]
    }
}
