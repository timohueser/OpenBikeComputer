import Foundation
import OBCDomain
import OBCPlanner

/// What a page tells of a route: its line, its figures, its ground, the places on its way and its climbs. A day of it has the same.
struct RouteParts: Equatable, Sendable {
    struct Stop: Identifiable, Equatable, Sendable {
        let id: Int
        let face: PointFace
        let name: String
        let note: String?
        let kind: MapPlace.Kind?
        /// Metres along the line.
        let along: Double
        let coordinate: Coordinate
    }
    struct Climb: Identifiable, Equatable, Sendable {
        let span: ClosedRange<Double>
        let ascent: Double
        var id: Double { span.lowerBound }
        var length: Double { span.upperBound - span.lowerBound }
        /// The mean of the whole climb, in percent.
        var grade: Double { ascent / length * 100 }
    }

    let line: MeasuredLine
    let meters: Double
    /// Nil without heights.
    let ascent, descent: Double?
    let seconds: TimeInterval?
    /// Empty where nobody knows the ground.
    let surfaces: [PlannerSurfaceRun]
    /// In the order of the way. Empty where no place has a name.
    let stops: [Stop]
    let climbs: [Climb]
    /// Empty for a route of one day.
    var days: [RouteParts] = []

    var from: String? { stops.first.flatMap(\.ownName) }
    var to: String? { stops.last.flatMap(\.ownName) }
    /// The chosen day, or all of it.
    func shown(_ day: Int?) -> RouteParts { day.flatMap { days.indices.contains($0) ? days[$0] : nil } ?? self }
}

extension RouteParts.Stop {
    /// Nil for a place that only has the name of its part, such as "Start".
    fileprivate var ownName: String? { PlannerPlan.unnamed.contains(name) ? nil : name }
}

extension RouteParts {
    /// Reads a saved route with all its days.
    init(_ record: PlannedRouteRecord) { self.init(record, script: try? WebScript("search")) }

    private init(_ record: PlannedRouteRecord, script: WebScript?) {
        let points = record.route.points, line = MeasuredLine(routePoints: points), runs = PlannerSurfaceRun.runs(points.dropFirst().map { RouteSurface(number: $0.surface) }, on: line)
        let heights = points.lazy.compactMap(\.elevationMeters), up = record.summary.elevationGainMeters
        self.line = line
        meters = record.summary.distanceMeters; seconds = record.summary.estimatedDuration
        ascent = line.hasElevation ? up : nil
        // From the ascent and the heights of both ends, so a loop goes as far down as up.
        descent = heights.first.flatMap { first in heights.last.map { max(0, up + first - $0) } }
        surfaces = runs.contains { $0.surface != .unknown } ? runs : []
        days = record.dayRoutes.map { Self($0, script: script) }
        // Those of a long route are with its days.
        stops = days.isEmpty ? Self.stops(record.plan, on: line) : []
        climbs = days.isEmpty ? script.flatMap { Self.climbs(of: line, with: $0) } ?? [] : []
    }

    /// Reads a recorded ride.
    init(_ ride: RideSummary, points: [RidePoint]) {
        let line = MeasuredLine(ridePoints: points)
        self.init(line: line, meters: ride.distanceMeters, ascent: ride.climbMeters, descent: ride.descentMeters, seconds: ride.movingTime, surfaces: [], stops: [],
                  climbs: (try? WebScript("search")).flatMap { Self.climbs(of: line, with: $0) } ?? [])
    }

    /// The places of a plan. Points that only shape the line have none.
    static func stops(_ plan: PlannerPlan?, on line: MeasuredLine) -> [Stop] {
        guard let plan, line.length > 0 else { return [] }
        var way = plan.routePoints, number = 0
        if plan.isLoop, var end = way.first { end.kind = .finish; way.append(end) }
        way.removeAll { $0.kind == .via || $0.kind == .pass }
        let passes = line.passes(way.map(\.coordinate))
        var stops = zip(way, passes).map { point, along in
            var face = PointFace.finish, along = along
            switch point.kind {
            case .start: face = .start; along = 0
            case .finish: along = line.length
            default: number += 1; face = .stop(number)
            }
            return Stop(id: 0, face: face, name: point.label, note: point.note, kind: point.mapKind, along: along, coordinate: point.coordinate)
        }
        stops += plan.markers.map { point in
            Stop(id: 0, face: .marker, name: point.label, note: point.note, kind: point.mapKind,
                 along: line.projection(of: point.coordinate, near: line.length / 2, window: line.length).distance, coordinate: point.coordinate)
        }
        guard stops.contains(where: { $0.ownName != nil }) else { return [] }
        return stops.enumerated().sorted { ($0.element.along, $0.offset) < ($1.element.along, $1.offset) }.enumerated().map { index, item in
            let stop = item.element
            return Stop(id: index, face: stop.face, name: stop.name, note: stop.note, kind: stop.kind, along: stop.along, coordinate: stop.coordinate)
        }
    }

    /// The climbs by the rule of the web planner and the device.
    static func climbs(of line: MeasuredLine, with script: WebScript) -> [Climb]? {
        struct Heights: Encodable { let along, heights: [Double] }
        struct Found: Decodable { let from, to: Int; let gain: Double }
        guard line.hasElevation else { return [] }
        let all = line.vertices, starts = [0] + line.pieceStarts.sorted()
        // No climb goes over a gap.
        return try? zip(starts, starts.dropFirst() + [all.count]).flatMap { first, end in
            let part = all[first..<end], found: [Found] = try script.call("climbs", Heights(along: part.map(\.distance), heights: part.map { $0.elevation.rounded() }))
            return found.map { Climb(span: part[first + $0.from].distance...part[first + $0.to].distance, ascent: $0.gain) }
        }
    }
}

private extension PlanPoint {
    var mapKind: MapPlace.Kind? { placeKind.flatMap(MapPlace.Kind.init) }
}
