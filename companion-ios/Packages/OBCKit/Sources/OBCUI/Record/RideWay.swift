import OBCDomain
import OBCPlanner

/// A line as the log of the ride keeps it: latitude, longitude, and the height where it is known.
struct RideLine: Codable, Equatable, Sendable {
    var points: [RoutePoint]

    init(_ points: [RoutePoint]) { self.points = points }
    init(from decoder: any Decoder) throws {
        points = try decoder.singleValueContainer().decode([[Double]].self).filter { $0.count > 1 }
            .map { RoutePoint(coordinate: Coordinate(latitude: $0[0], longitude: $0[1]), elevationMeters: $0.count > 2 ? $0[2] : nil) }
    }
    func encode(to encoder: any Encoder) throws {
        var line = encoder.singleValueContainer()
        try line.encode(points.map { [$0.coordinate.latitude, $0.coordinate.longitude] + ($0.elevationMeters.map { [$0] } ?? []) })
    }
}

/// A place that the rider goes to on this ride only.
struct RideStop: Codable, Equatable, Identifiable, Sendable {
    let id: String
    let name: String
    let latitude: Double
    let longitude: Double
    /// Its own kind, such as `bakery`, or a `MapPlace.Kind`.
    let kind: String

    init(_ place: MapPlace) {
        id = place.id; name = place.name; kind = place.ownKind ?? place.kind.rawValue
        latitude = place.coordinate.latitude; longitude = place.coordinate.longitude
    }
    var coordinate: Coordinate { Coordinate(latitude: latitude, longitude: longitude) }
    var place: MapPlace {
        MapPlace(id: id, name: name, coordinate: coordinate, kind: MapPlace.Kind(rawValue: kind) ?? NativePlaceKind.kind(for: kind), ownKind: NativePlaceKind.entries[kind] == nil ? nil : kind)
    }
}

/// Where the way leaves the route, visits its stops and comes back.
struct RideDetour: Codable, Equatable, Sendable {
    /// Where it leaves the route and where it comes back, in metres from the start of the route.
    var from: Double
    var to: Double
    var line: RideLine
    var stops: [RideStop]
    /// The point of the line at each stop.
    var places: [Int]
}

/// The way of a ride: its route, with the detours of this ride. Without a route it is only the detours.
struct RideWay: Equatable, Sendable {
    /// A place in metres along the way, and in metres along the route.
    private struct Knot: Equatable { let way: Double, route: Double }

    let route: MeasuredLine
    let detours: [RideDetour]
    let line: MeasuredLine
    /// The stops in the order of the ride, in metres along the way.
    let stops: [(stop: RideStop, along: Double)]
    /// The start and the end of each detour, between the start and the end of the way.
    private let knots: [Knot]

    /// Nowhere to go.
    static let none = RideWay(route: MeasuredLine(coordinates: []))
    static func == (a: Self, b: Self) -> Bool { a.route == b.route && a.detours == b.detours }

    init(route: MeasuredLine, detours: [RideDetour] = []) {
        self.route = route; self.detours = detours
        var points: [RoutePoint] = [], starts: [Int] = [], behind = -1.0
        func follow(to end: Double) {
            points += route.vertices.filter { $0.distance > behind && $0.distance <= end }
                .map { RoutePoint(coordinate: $0.coordinate, elevationMeters: route.hasElevation ? $0.elevation : nil) }
        }
        for detour in detours {
            follow(to: detour.from)
            starts.append(points.count); points += detour.line.points
            behind = detour.to
        }
        follow(to: route.length)
        let line = MeasuredLine(routePoints: points)
        self.line = line
        stops = zip(detours, starts).flatMap { detour, start in zip(detour.stops, detour.places).map { ($0, line.vertices[start + $1].distance) } }
        knots = [Knot(way: 0, route: 0)] + zip(detours, starts).flatMap { detour, start in
            [Knot(way: line.vertices[start].distance, route: detour.from), Knot(way: line.vertices[start + detour.line.points.count - 1].distance, route: detour.to)]
        } + [Knot(way: line.length, route: route.length)]
    }

    /// The climb of the way in metres, for a route that has `route` metres of it on the other pages.
    func climb(of route: Double?) -> Double {
        let whole = line.vertices.last?.climb ?? 0
        guard let route, let measured = self.route.vertices.last?.climb, measured > 0 else { return whole }
        return whole * route / measured
    }

    /// The place on the route for a place on the way, and the other way round.
    func onRoute(_ along: Double) -> Double { place(along, \.way, \.route) }
    func onWay(_ along: Double) -> Double { place(along, \.route, \.way) }
    private func place(_ at: Double, _ from: KeyPath<Knot, Double>, _ to: KeyPath<Knot, Double>) -> Double {
        guard let next = knots.firstIndex(where: { $0[keyPath: from] >= at }) else { return knots[knots.count - 1][keyPath: to] }
        guard next > 0 else { return knots[0][keyPath: to] }
        let a = knots[next - 1], b = knots[next], span = b[keyPath: from] - a[keyPath: from]
        return a[keyPath: to] + (b[keyPath: to] - a[keyPath: to]) * (at - a[keyPath: from]) / span
    }

    /// Whether both ways go through the same place after `along` metres. A rider there can change from one to the other.
    func meets(_ other: RideWay, at along: Double) -> Bool {
        guard !line.vertices.isEmpty, !other.line.vertices.isEmpty else { return along == 0 }
        return line.coordinate(at: along).distance(to: other.line.coordinate(at: along)) < 1
    }
    /// Where a rider is on this way after `along` metres of another one.
    func along(_ along: Double, of other: RideWay) -> Double { meets(other, at: along) ? along : onWay(other.onRoute(along)) }

    /// The way from `along` metres to the end of the detour with a stop.
    func part(from along: Double, past stop: String) -> [Coordinate] {
        guard let index = detours.firstIndex(where: { $0.stops.contains { $0.id == stop } }) else { return [] }
        return line.vertices.filter { $0.distance >= along && $0.distance <= knots[2 * index + 2].way }.map(\.coordinate)
    }

    // MARK: Stops

    /// What the router has to answer for a new stop. The rest of the way stays as it is.
    struct Question: Equatable, Sendable {
        let nodes: [Coordinate]
        var from: Double
        var to: Double
        /// The part of a detour that is ridden already.
        let ridden: [RoutePoint]
        let stops: [RideStop]
        let others: [RideDetour]
        /// The rider may turn around at a stop.
        var turnarounds: [Int] { stops.indices.map { $0 + 1 }.filter { $0 < nodes.count - 1 } }
    }

    /// The question for a stop on the way ahead of a rider at `here`, `along` metres on the way.
    func question(for stop: RideStop, along: Double, here: Coordinate) -> Question {
        let past = onRoute(along), near = route.nearest(to: stop.coordinate, after: past)
        // The way there may leave the route some way before the nearest place, and come back some way after it.
        let reach = 500 + 2 * near.error
        var from = max(past, near.distance - reach), to = min(route.length, near.distance + reach)
        var new = [stop], ridden: [RoutePoint] = []
        var ahead = detours.enumerated().map { (detour: $1, start: knots[2 * $0 + 1].way, end: knots[2 * $0 + 2].way) }
        var others = ahead.filter { $0.end <= along }.map(\.detour)
        ahead.removeAll { $0.end <= along }
        // Two detours in the same place become one.
        while let index = ahead.firstIndex(where: { $0.detour.from <= to && $0.detour.to >= from }) {
            let (detour, start, _) = ahead.remove(at: index)
            from = min(from, detour.from); to = max(to, detour.to)
            new = stops.filter { known in known.along > along && detour.stops.contains(known.stop) }.map(\.stop) + new
            if start < along { ridden = Array(detour.line.points.prefix(line.index(at: along) - line.index(at: start) + 1)) }
        }
        others += ahead.map(\.detour)
        if route.length > 0 { new = new.map { ($0, route.nearest(to: $0.coordinate, after: past).distance) }.sorted { $0.1 < $1.1 }.map(\.0) }
        let start = ridden.isEmpty && from > past ? route.coordinate(at: from) : here
        return Question(nodes: [start] + new.map(\.coordinate) + (route.length > 0 ? [route.coordinate(at: to)] : []),
                        from: from, to: to, ridden: ridden, stops: new, others: others)
    }

    /// The way with the answer of the router. A detour is only the part beside the route.
    func answered(_ question: Question, by path: PlannedPath) -> RideWay {
        let points = path.points, places = Array(path.pointIndices.dropFirst().prefix(question.stops.count))
        guard places.count == question.stops.count, let firstStop = places.first, let lastStop = places.last else { return self }
        var from = question.from, to = question.to, first = 0, last = points.count - 1
        if route.length > 0 {
            func onRoute(_ point: Int, near along: Double, after before: Int) -> Double? {
                let window = points[point].coordinate.distance(to: points[before].coordinate) * 1.3 + 30
                let found = route.projection(of: points[point].coordinate, near: along, window: window)
                return found.error < 15 ? found.distance : nil
            }
            if question.ridden.isEmpty {
                for point in 0...firstStop { guard let along = onRoute(point, near: from, after: first), along >= from - 1 else { break }; first = point; from = along }
            }
            for point in (lastStop..<points.count).reversed() { guard let along = onRoute(point, near: to, after: last), along <= to + 1 else { break }; last = point; to = along }
        }
        let detour = RideDetour(from: from, to: max(from, to), line: RideLine(question.ridden + points[first...last]), stops: question.stops,
                                places: places.map { $0 - first + question.ridden.count })
        var detours = question.others
        detours.insert(detour, at: detours.firstIndex { $0.from > from } ?? detours.count)
        return RideWay(route: route, detours: detours)
    }

    /// The way without the detour to `stop`, and the other stops of that detour that are still ahead.
    func without(_ stop: RideStop, along: Double) -> (way: RideWay, others: [RideStop]) {
        guard let index = detours.firstIndex(where: { $0.stops.contains(stop) }) else { return (self, []) }
        var rest = detours
        let detour = rest.remove(at: index)
        return (RideWay(route: route, detours: rest), stops.filter { $0.along > along && $0.stop != stop && detour.stops.contains($0.stop) }.map(\.stop))
    }
}

extension MeasuredLine {
    /// The nearest place on the line after `along` metres. A road that the line takes twice counts the first time.
    func nearest(to place: Coordinate, after along: Double) -> (distance: Double, error: Double) {
        guard along < length else { return (along, vertices.last?.coordinate.distance(to: place) ?? 0) }
        let found = (index(at: along)..<vertices.count - 1).map { index in
            let start = max(along, vertices[index].distance), half = max(0, vertices[index + 1].distance - start) / 2
            return projection(of: place, near: start + half, window: max(0, half - 0.01))
        }
        let limit = (found.map(\.error).min() ?? 0) + 50
        return found.drop { $0.error > limit }.prefix { $0.error <= limit }.min { $0.error < $1.error } ?? (along, 0)
    }
}
