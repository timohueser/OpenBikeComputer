import Foundation

/// A polyline measured along its length: every vertex carries its cumulative distance,
/// elevation and cumulative climb, so a position on the line is one number, a distance in
/// metres.
///
/// A line is made of pieces. The segment into a piece start is a gap: it carries no distance and no
/// climb, nothing projects onto it and nothing is drawn across it.
public struct MeasuredLine: Equatable, Sendable {
    public struct Vertex: Equatable, Sendable {
        public let coordinate: Coordinate
        /// Metres along the line from the start, with gaps counting nothing.
        public let distance: Double
        /// Elevation in metres. A missing source value repeats the last known one.
        public let elevation: Double
        /// Cumulative climb in metres, counted from a rise of `climbHysteresisMeters`.
        public let climb: Double
        /// Cumulative descent in metres, with the same hysteresis.
        public let descent: Double
    }

    /// Climb counts only after a rise this far above the last confirmed elevation. The device uses the same
    /// band (`ELE_DEADBAND_M` in `obc-elevation`).
    public static let climbHysteresisMeters = 3.0

    public let vertices: [Vertex]
    /// Vertex indices that start a new piece. Never contains 0.
    public let pieceStarts: Set<Int>
    /// Whether any source point carried an elevation. Without one, every vertex reads 0 m.
    public let hasElevation: Bool

    /// The line's length in metres.
    public var length: Double { vertices.last?.distance ?? 0 }

    /// `elevations` is index-aligned with `coordinates`; a short or empty array reads as
    /// missing. `pieceStarts` lists the vertices a gap leads into. `distanceBetween` changes
    /// the metric without changing the vertex and gap rules.
    public init(
        coordinates: [Coordinate], elevations: [Double?] = [], pieceStarts: [Int] = [],
        distanceBetween: (Coordinate, Coordinate) -> Double = { $0.routeDistance(to: $1) }
    ) {
        let starts = Set(pieceStarts.filter { $0 > 0 && $0 < coordinates.count })
        var vertices: [Vertex] = []
        vertices.reserveCapacity(coordinates.count)
        var distance = 0.0
        var climb = 0.0
        var descent = 0.0
        var confirmed: Double?
        var elevation = elevations.lazy.compactMap { $0 }.first ?? 0
        for (index, coordinate) in coordinates.enumerated() {
            let known = index < elevations.count ? elevations[index] : nil
            if let known { elevation = known }
            if starts.contains(index) {
                confirmed = nil
            } else if index > 0 {
                distance += distanceBetween(coordinates[index - 1], coordinate)
            }
            if let last = confirmed {
                if elevation >= last + Self.climbHysteresisMeters {
                    climb += elevation - last
                    confirmed = elevation
                } else if elevation <= last - Self.climbHysteresisMeters {
                    descent += last - elevation
                    confirmed = elevation
                }
            } else if known != nil {
                confirmed = elevation
            }
            vertices.append(Vertex(
                coordinate: coordinate, distance: distance, elevation: elevation, climb: climb, descent: descent
            ))
        }
        self.vertices = vertices
        self.pieceStarts = starts
        hasElevation = elevations.contains { $0 != nil }
    }

    public init(routePoints: [RoutePoint]) {
        self.init(
            coordinates: routePoints.map(\.coordinate),
            elevations: routePoints.map(\.elevationMeters)
        )
    }

    /// Pieces with a gap between each two of them.
    public init(pieces: [[RoutePoint]]) {
        let points = Array(pieces.joined())
        self.init(coordinates: points.map(\.coordinate), elevations: points.map(\.elevationMeters),
                  pieceStarts: pieces.reduce(into: [0]) { $0.append($0[$0.count - 1] + $1.count) })
    }

    /// A recorded track: each segment start opens a new piece.
    public init(ridePoints: [RidePoint]) {
        self.init(
            coordinates: ridePoints.map(\.coordinate),
            elevations: ridePoints.map(\.elevationMeters),
            pieceStarts: ridePoints.indices.filter { $0 > 0 && ridePoints[$0].segmentStart }
        )
    }

    // MARK: Lookup by distance

    /// The index of the last vertex at or before `distance`, so the position lies on the
    /// segment that starts there. A distance shared by a piece end and the next piece start
    /// resolves to the piece end.
    public func index(at distance: Double) -> Int {
        guard vertices.count > 1 else { return 0 }
        var low = 0
        var high = vertices.count - 1
        while low < high {
            let mid = (low + high + 1) / 2
            if vertices[mid].distance <= distance { low = mid } else { high = mid - 1 }
        }
        // Exactly on a piece boundary, the position belongs to the piece end.
        while low > 0, vertices[low].distance == distance, pieceStarts.contains(low) {
            low -= 1
        }
        return low
    }

    public func coordinate(at distance: Double) -> Coordinate {
        interpolate(at: distance) { a, b, t in
            Coordinate(
                latitude: a.coordinate.latitude + (b.coordinate.latitude - a.coordinate.latitude) * t,
                longitude: a.coordinate.longitude + (b.coordinate.longitude - a.coordinate.longitude) * t
            )
        }
    }

    public func elevation(at distance: Double) -> Double {
        interpolate(at: distance) { a, b, t in a.elevation + (b.elevation - a.elevation) * t }
    }

    /// `count` elevations at even distances from the start to the end: a profile on a true
    /// distance axis. Empty when the line has no elevation.
    public func elevationProfile(count: Int) -> [Double] {
        guard hasElevation, count > 1, vertices.count > 1 else { return [] }
        return (0..<count).map { elevation(at: length * Double($0) / Double(count - 1)) }
    }

    /// Climb between two distances, from the cumulative walk: O(log n), so it can run on
    /// every drag frame.
    public func climb(from: Double, to: Double) -> Double {
        max(0, cumulative(\.climb, at: to) - cumulative(\.climb, at: from))
    }
    public func descent(from: Double, to: Double) -> Double {
        max(0, cumulative(\.descent, at: to) - cumulative(\.descent, at: from))
    }

    private func cumulative(_ key: KeyPath<Vertex, Double>, at distance: Double) -> Double {
        interpolate(at: distance) { a, b, t in a[keyPath: key] + (b[keyPath: key] - a[keyPath: key]) * t }
    }

    private func interpolate<T>(at distance: Double, _ mix: (Vertex, Vertex, Double) -> T) -> T {
        precondition(!vertices.isEmpty, "an empty line has no positions")
        let clamped = min(max(distance, 0), length)
        let i = index(at: clamped)
        guard i + 1 < vertices.count else { return mix(vertices[i], vertices[i], 0) }
        let a = vertices[i], b = vertices[i + 1]
        let span = b.distance - a.distance
        let t = span > 0 ? (clamped - a.distance) / span : 0
        return mix(a, b, t)
    }

    /// The line between two distances, cut at its gaps.
    public func lines(from: Double, to: Double) -> [[Coordinate]] {
        guard vertices.count > 1 else { return [] }
        let from = max(0, from), to = min(length, to), first = index(at: from), last = index(at: to)
        var lines = [[coordinate(at: from)]]
        for index in first..<max(first, last) {
            if pieceStarts.contains(index + 1) { lines.append([]) }
            lines[lines.count - 1].append(vertices[index + 1].coordinate)
        }
        lines[lines.count - 1].append(coordinate(at: to))
        return lines.filter { $0.count > 1 }
    }
    /// The whole line, cut at its gaps.
    public var lines: [[Coordinate]] {
        let starts = [0] + pieceStarts.sorted()
        return zip(starts, starts.dropFirst() + [vertices.count]).map { vertices[$0..<$1].map(\.coordinate) }.filter { $0.count > 1 }
    }

    // MARK: Projection

    /// The distance on the line that is nearest to `point`, and how far the point is from it, in
    /// metres. Two candidates within `tieMeters` of each other count as a tie, and the one nearer
    /// `near` wins it: a finger on the lane between the legs of an out-and-back stays on its leg.
    ///
    /// A traveller who came from `behind` is on the leg that runs the same way, also when another
    /// leg is up to `besideMeters` nearer. That leg can be outside the window.
    public func projection(
        of point: Coordinate, near: Double, window: Double, from behind: Coordinate? = nil
    ) -> (distance: Double, error: Double) {
        guard vertices.count > 1 else { return (0, 0) }
        let first = index(at: max(near - window, 0))
        let last = min(index(at: min(near + window, length)) + 1, vertices.count - 1)
        // Planar metres around the search centre; the window is small next to the Earth.
        let origin = vertices[first].coordinate
        let metersPerDegreeLon = 111_320 * cos(origin.latitude * .pi / 180)
        func planar(_ c: Coordinate) -> (x: Double, y: Double) {
            ((c.longitude - origin.longitude) * metersPerDegreeLon, (c.latitude - origin.latitude) * 111_320)
        }
        let p = planar(point), course = behind.map(planar).map { (x: p.x - $0.x, y: p.y - $0.y) }
        // The nearest place on the legs that run the way of the traveller, and on those against it.
        var ahead = (distance: near, error: Double.infinity), against = ahead
        let tie = Self.tieMeters * Self.tieMeters
        for i in first..<last where !pieceStarts.contains(i + 1) {
            let a = planar(vertices[i].coordinate), b = planar(vertices[i + 1].coordinate)
            let ab = (x: b.x - a.x, y: b.y - a.y)
            let lengthSquared = ab.x * ab.x + ab.y * ab.y
            let t = lengthSquared > 0
                ? min(max(((p.x - a.x) * ab.x + (p.y - a.y) * ab.y) / lengthSquared, 0), 1)
                : 0
            let dx = a.x + t * ab.x - p.x, dy = a.y + t * ab.y - p.y
            let error = dx * dx + dy * dy
            let segment = vertices[i + 1].distance - vertices[i].distance
            let candidate = vertices[i].distance + t * segment
            func isBetter(than best: (distance: Double, error: Double)) -> Bool {
                error < best.error - tie || abs(error - best.error) <= tie && abs(candidate - near) < abs(best.distance - near)
            }
            if let course, ab.x * course.x + ab.y * course.y < 0 {
                if isBetter(than: against) { against = (candidate, error) }
            } else if isBetter(than: ahead) { ahead = (candidate, error) }
        }
        let isAgainst = ahead.error.squareRoot() > against.error.squareRoot() + Self.besideMeters
        if isAgainst, window < length { return projection(of: point, near: near, window: length, from: behind) }
        let best = isAgainst ? against : ahead
        return (min(max(best.distance, near - window), near + window), best.error.squareRoot())
    }

    /// Where the line passes `places`, which come in its order, in metres. On a way that it takes twice, a place counts
    /// where the line comes to it first after the place before.
    public func passes(_ places: [Coordinate]) -> [Double] {
        var along = 0.0
        return places.map { place in along = pass(of: place, after: along); return along }
    }
    private func pass(of place: Coordinate, after start: Double) -> Double {
        let across = 111_320 * cos(place.latitude * .pi / 180)
        func way(to at: Coordinate) -> (x: Double, y: Double) { ((at.longitude - place.longitude) * across, (at.latitude - place.latitude) * 111_320) }
        var found: [(distance: Double, error: Double)] = []
        for i in index(at: start)..<max(index(at: start), vertices.count - 1) where !pieceStarts.contains(i + 1) {
            let a = way(to: vertices[i].coordinate), b = way(to: vertices[i + 1].coordinate), x = b.x - a.x, y = b.y - a.y, square = x * x + y * y
            let share = square > 0 ? min(max(-(a.x * x + a.y * y) / square, 0), 1) : 0
            found.append((max(start, vertices[i].distance + share * (vertices[i + 1].distance - vertices[i].distance)), hypot(a.x + share * x, a.y + share * y)))
        }
        guard let least = found.map(\.error).min(), var at = found.firstIndex(where: { $0.error <= least + Self.besideMeters }) else { return start }
        while at + 1 < found.count, found[at + 1].error <= found[at].error { at += 1 }
        return found[at].distance
    }

    /// Projection candidates closer to each other than this are one place.
    public static let tieMeters = 1.0
    /// How far apart the two directions of one road can lie, with the error of a phone.
    public static let besideMeters = 15.0
}
