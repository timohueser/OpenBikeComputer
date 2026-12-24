import Foundation
import OBCDomain

/// A stage of a long trail as a way, in the direction of the trail.
struct StageWay: Decodable, Equatable, Sendable {
    let line: [[Double]]
    let heights: [Double?]
    /// The points that make the same line.
    let plan: [[Double]]
    let turnarounds: [Int]
    let meters, ascent, descent: Double
    let seconds: Double?
    let preference: String

    var points: [RoutePoint] { line.indices.map { RoutePoint(coordinate: Coordinate(line[$0]), elevationMeters: $0 < heights.count ? heights[$0] : nil) } }
}

/// The stages of a long trail that the catalog holds, in groups without a gap.
struct TrailWay: Equatable, Sendable {
    struct Part: Equatable, Sendable {
        let stage: TrailPage.Stage
        let way: StageWay
        /// The same stage the other way.
        var back: Part {
            let last = way.plan.count - 1
            return Part(stage: .init(id: stage.id, number: stage.number, name: stage.name, from: stage.to, to: stage.from, meters: stage.meters, ascent: way.descent, seconds: stage.seconds, isBackwards: !stage.isBackwards, isMissing: false),
                        way: StageWay(line: way.line.reversed(), heights: way.heights.reversed(), plan: way.plan.reversed(), turnarounds: way.turnarounds.map { last - $0 }, meters: way.meters, ascent: way.descent, descent: way.ascent, seconds: way.seconds, preference: way.preference))
        }
    }
    let id: Int
    let name: String
    let bike: RouteActivity
    let groups: [[Part]]
    /// It has all stages of the trail.
    let isWhole: Bool

    /// `ways` has one for each stage. Nil where the catalog has none.
    init(_ page: TrailPage, ways: [StageWay?]) {
        id = page.id; name = page.name; bike = page.bike
        var groups: [[Part]] = [[]]
        for (stage, way) in zip(page.stages, ways) {
            if let way, way.line.count > 1 { groups[groups.count - 1].append(Part(stage: stage, way: way)) } else { groups.append([]) }
        }
        self.groups = groups.filter { !$0.isEmpty }
        isWhole = self.groups.count == 1 && self.groups[0].count == page.stages.count
    }

    /// The most stages in a row.
    var longest: [Part] { groups.max { $0.count < $1.count } ?? [] }
    /// Such as "19–25". Nil when they are the whole trail.
    var numbers: String? { isWhole ? nil : longest.first?.stage.number.flatMap { first in longest.last?.stage.number.map { first == $0 ? "\(first)" : "\(first)–\($0)" } } }

    /// The line of all groups, with its heights.
    var line: MeasuredLine {
        MeasuredLine(pieces: groups.map { group in
            group.flatMap(\.way.points)
        })
    }
}

extension PlannedRouteRecord {
    /// Stages in a row as a route of several days: a day for each stage, and a night at each end between two.
    init?(_ parts: [TrailWay.Part], name: String, bike: RouteActivity, id: RouteID, addedAt: Date = .now) {
        guard !parts.isEmpty else { return nil }
        var points: [RoutePoint] = [], days: [RouteDay] = [], plan: [PlanPoint] = []
        for (index, part) in parts.enumerated() {
            let way = part.way, line = way.points
            points += points.last?.coordinate == line.first?.coordinate ? Array(line.dropFirst()) : line
            days.append(RouteDay(end: points.count - 1, ascent: way.ascent, descent: way.descent, seconds: way.seconds))
            for (at, place) in way.plan.enumerated() where at > 0 || plan.last?.coordinate != Coordinate(place) {
                let isEnd = at == way.plan.count - 1, isLast = index == parts.count - 1
                var point = PlanPoint(id: "point-\(plan.count)", label: PlannerModel.shapeName, coordinate: Coordinate(place), kind: .via, turnaround: way.turnarounds.contains(at))
                if plan.isEmpty { point.kind = .start; point.label = part.stage.from ?? "Start" }
                if isEnd, isLast { point.kind = .finish; point.label = part.stage.to ?? "Finish" }
                if isEnd, !isLast { point.kind = .night; point.night = index + 1; point.label = part.stage.to ?? parts[index + 1].stage.from ?? "Overnight spot" }
                plan.append(point)
            }
        }
        let ways = parts.map(\.way), seconds = ways.compactMap(\.seconds), harder = ways.first { $0.preference != "balanced" }?.preference ?? "balanced"
        self.init(
            summary: RouteSummary(id: id, name: name, distanceMeters: ways.reduce(0) { $0 + $1.meters }, elevationGainMeters: ways.reduce(0) { $0 + $1.ascent },
                                  estimatedDuration: seconds.count == ways.count ? seconds.reduce(0, +) : nil, pointCount: points.count, trackPreview: .normalizing(points.map(\.coordinate))),
            route: RouteGeometry(name: name, points: points), bikeType: bike.bikeType ?? .touring, addedAt: addedAt,
            plan: PlannerPlan(points: plan, mode: parts.count > 1 ? .trip : .route, name: name, bike: bike.rawValue, preset: PlannerPreset(harder).title, routeOrder: plan.dropFirst().dropLast().map(\.id)),
            days: parts.count > 1 ? days : [])
    }
}
