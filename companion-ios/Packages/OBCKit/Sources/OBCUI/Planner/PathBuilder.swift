import OBCDomain
import OBCPlanner

/// A stretch of the line with one surface, in metres along the line. `edges` are its points in the geometry.
struct PlannerSurfaceRun: Equatable, Sendable {
    let surface: RouteSurface
    let from: Double
    private(set) var to: Double
    private(set) var edges: Range<Int>

    static func runs(_ surfaces: [RouteSurface], on line: MeasuredLine) -> [PlannerSurfaceRun] {
        guard surfaces.count == line.vertices.count - 1 else { return [] }
        return surfaces.enumerated().reduce(into: []) { runs, edge in
            let to = line.vertices[edge.offset + 1].distance
            if runs.last?.surface == edge.element {
                runs[runs.count - 1].to = to; runs[runs.count - 1].edges = runs[runs.count - 1].edges.lowerBound..<edge.offset + 1
            } else {
                runs.append(.init(surface: edge.element, from: line.vertices[edge.offset].distance, to: to, edges: edge.offset..<edge.offset + 1))
            }
        }
    }
}

/// Joins routed runs and drawn or straight legs into one path. A piece that starts away from the
/// end of the path joins it with a straight line.
struct PathBuilder {
    /// All times are at its speed.
    let activity: RouteActivity
    private var metersPerSecond: Double { activity.speed / 3.6 }
    private var points: [RoutePoint] = [], elapsed: [Double] = [], indices: [Int] = [], surfaces: [RouteSurface] = []
    private var distance = 0.0, ascent = 0.0, seconds = 0.0

    var result: PlannedPath {
        PlannedPath(points: points, distance: distance, ascent: ascent, seconds: seconds, pointIndices: indices, elapsed: elapsed, surfaces: surfaces)
    }

    init(activity: RouteActivity) { self.activity = activity }

    mutating func append(_ run: PlannedPath) {
        let pace = activity.serviceSpeed / activity.speed
        let start = join(run.points, elapsed: run.elapsed.map { $0 * pace }, surfaces: run.surfaces)
        indices += run.pointIndices.dropFirst(indices.isEmpty ? 0 : 1).map { start + $0 }
        distance += run.distance; ascent += run.ascent; seconds += run.seconds * pace
    }

    /// A drawn or straight leg. Its end points take the nearest known elevation, so the leg adds no
    /// unknown elevation and a straight leg no climb. `ridden` false is a transfer: no riding distance, no
    /// riding time and no climb to its end, whose height the next leg tells.
    mutating func append(from: Coordinate, to: Coordinate, inner: [RoutePoint], ridden: Bool) {
        let head = inner.first?.elevationMeters ?? points.last?.elevationMeters
        let tail = inner.last?.elevationMeters ?? head
        let line = [RoutePoint(coordinate: from, elevationMeters: head)] + inner + [RoutePoint(coordinate: to, elevationMeters: ridden ? tail : nil)]
        let measured = MeasuredLine(routePoints: line)
        let times = measured.vertices.map { ridden ? $0.distance / metersPerSecond : 0 }
        let start = join(line, elapsed: times, surfaces: Array(repeating: .unknown, count: line.count - 1))
        if indices.isEmpty { indices.append(start) }
        indices.append(start + line.count - 1)
        if ridden { distance += measured.length }
        ascent += measured.climb(from: 0, to: measured.length); seconds += times.last ?? 0
    }

    /// Returns the index of the piece's first point in the path.
    private mutating func join(_ piece: [RoutePoint], elapsed times: [Double], surfaces edges: [RouteSurface]) -> Int {
        let repeats = points.last?.coordinate == piece.first?.coordinate
        if !repeats, let last = points.last, let first = piece.first {
            let gap = last.coordinate.routeDistance(to: first.coordinate)
            distance += gap; seconds += gap / metersPerSecond
        }
        if repeats, points[points.count - 1].elevationMeters == nil { points[points.count - 1] = piece[0] }
        let start = points.count - (repeats ? 1 : 0), base = seconds
        for index in piece.indices.dropFirst(repeats ? 1 : 0) {
            points.append(piece[index]); elapsed.append(base + times[index])
        }
        if !repeats, start > 0 { surfaces.append(.unknown) }
        surfaces += edges
        return start
    }
}
