import Foundation

/// A ride's line on a map: the tracklog simplified once at `baseToleranceMeters`.
/// A recorded segment start opens a new piece, so nothing is drawn across a gap.
public struct RideMapLine: Equatable, Sendable {
    public let id: RideID
    /// Each piece has at least two coordinates.
    public let pieces: [[Coordinate]]

    public static let baseToleranceMeters = 10.0
    /// Names how a line is built. Change it with `baseToleranceMeters` or `simplify`, so a cached
    /// line built the old way rebuilds.
    public static let formatVersion = 1

    public init(id: RideID, pieces: [[Coordinate]]) {
        self.id = id
        self.pieces = pieces.filter { $0.count > 1 }
    }

    public init(id: RideID, points: [RidePoint]) {
        var pieces: [[Coordinate]] = []
        var start = 0
        for index in points.indices where index == points.count - 1 || points[index + 1].segmentStart {
            pieces.append(points[start...index].map(\.coordinate))
            start = index + 1
        }
        self.init(id: id, pieces: pieces.map { Self.simplify($0, toleranceMeters: Self.baseToleranceMeters) })
    }

    /// Douglas-Peucker: keeps the fewest vertices whose line stays within `toleranceMeters` of
    /// every dropped vertex. Always keeps both ends.
    static func simplify(_ coordinates: [Coordinate], toleranceMeters: Double) -> [Coordinate] {
        simplifiedIndices(coordinates, toleranceMeters: toleranceMeters).map { coordinates[$0] }
    }

    /// The indices of the vertices that ``simplify(_:toleranceMeters:)`` keeps, ascending.
    static func simplifiedIndices(_ coordinates: [Coordinate], toleranceMeters: Double) -> [Int] {
        guard coordinates.count > 2 else { return Array(coordinates.indices) }
        let plane = Plane(origin: coordinates[0])
        let points = coordinates.map(plane.point)
        let limit = toleranceMeters * toleranceMeters
        var keep = [Bool](repeating: false, count: points.count)
        keep[0] = true
        keep[points.count - 1] = true
        // An explicit stack: a long ride recurses too deep for the main thread's stack.
        var spans = [(0, points.count - 1)]
        while let (first, last) = spans.popLast() {
            guard last - first > 1 else { continue }
            var farthest = first
            var farthestDistance = 0.0
            for index in (first + 1)..<last {
                let d = Plane.distanceSquared(from: points[index], toSegment: points[first], points[last])
                if d > farthestDistance {
                    farthest = index
                    farthestDistance = d
                }
            }
            guard farthestDistance > limit else { continue }
            keep[farthest] = true
            spans.append((first, farthest))
            spans.append((farthest, last))
        }
        return coordinates.indices.filter { keep[$0] }
    }
}

/// Planar metres around an origin: exact enough over one ride.
private struct Plane {
    let origin: Coordinate
    let metersPerDegreeLon: Double

    init(origin: Coordinate) {
        self.origin = origin
        metersPerDegreeLon = 111_320 * cos(origin.latitude * .pi / 180)
    }

    func point(_ c: Coordinate) -> (x: Double, y: Double) {
        ((c.longitude - origin.longitude) * metersPerDegreeLon, (c.latitude - origin.latitude) * 111_320)
    }

    static func distanceSquared(
        from p: (x: Double, y: Double), toSegment a: (x: Double, y: Double), _ b: (x: Double, y: Double)
    ) -> Double {
        let ab = (x: b.x - a.x, y: b.y - a.y)
        let lengthSquared = ab.x * ab.x + ab.y * ab.y
        let t = lengthSquared > 0
            ? min(max(((p.x - a.x) * ab.x + (p.y - a.y) * ab.y) / lengthSquared, 0), 1)
            : 0
        let dx = a.x + t * ab.x - p.x, dy = a.y + t * ab.y - p.y
        return dx * dx + dy * dy
    }
}
