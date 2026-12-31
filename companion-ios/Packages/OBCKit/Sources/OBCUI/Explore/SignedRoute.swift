import Foundation
import OBCDomain

/// A signed route in a list, in one shape, such as a loop or a walk down from a lift.
struct SignedCard: Decodable, Hashable, Identifiable, Sendable {
    struct ID: Hashable, Sendable { let route: Int; var shape: String? }
    let route: Int
    let shape: String
    let bike: RouteActivity
    let name: String
    /// The shape in a word.
    let tag: String
    let meters, ascent, descent: Double
    let seconds: Double?
    let grade: String?
    /// How far its start is from the rider.
    let away: Double?
    /// Usually free of snow today.
    let isFree: Bool?
    var id: ID { ID(route: route, shape: shape) }

    private enum CodingKeys: String, CodingKey { case route = "id", shape, bike, name, tag, meters, ascent, descent, seconds, grade, away, isFree }
}

/// Routes with something in common, such as "Summit hikes".
struct ExploreGroup: Decodable, Equatable, Identifiable, Sendable { let id, title, icon: String }

/// What the map of Explore can hold.
enum ExploreCard: Equatable, Identifiable {
    case route(SignedCard), trail(TrailCard)

    var id: String { switch self { case .route(let route): String(route.route); case .trail(let trail): "trail \(trail.id)" } }
    var name: String { switch self { case .route(let route): route.name; case .trail(let trail): trail.listName } }
}

/// All that a page shows of a signed route.
struct SignedPage: Decodable, Equatable, Sendable {
    struct Fact: Decodable, Equatable, Sendable { let icon, text: String }
    struct Plan: Decodable, Equatable, Sendable { let points: [[Double]]; let turnarounds: [Int]; let isLoop: Bool }
    struct Link: Decodable, Equatable, Sendable { let id: Int; let name: String }
    let id: Int
    let shape, name, tag, kind: String
    let bike: RouteActivity
    let meters, ascent, descent: Double
    let seconds: Double?
    let grade: String?
    /// The name of the grade, and what it means.
    let gradeAbout: [String]?
    /// The stage, and the long trail that it is a part of.
    let part: String?
    let trail: Link?
    let line: [[Double]]
    let heights: [Double?]
    let plan: Plan
    let preference: String
    /// There is usually snow on it today.
    let isSnowy: Bool
    let facts: [Fact]
    let description, website: String?
    let credit: String
}

/// A long trail in a list. `line` has the pieces of its line.
struct TrailCard: Decodable, Equatable, Identifiable, Sendable {
    let id: Int
    let bike: RouteActivity
    let name: String
    /// "International", where another trail has the same name.
    let level: String?
    let number, grade: String?
    let meters, ascent: Double
    let stages: Int?
    let line: [[[Double]]]

    /// The name in a list.
    var listName: String { [name, level].compactMap { $0 }.joined(separator: " · ") }
}

struct TrailPage: Decodable, Equatable, Sendable {
    struct Stage: Decodable, Equatable, Identifiable, Sendable {
        let id: Int
        let number: Int?
        let name: String?
        /// The places at its ends.
        let from, to: String?
        let meters, ascent, seconds: Double?
        /// Its own line goes against the trail.
        let isBackwards: Bool
        /// The catalog has no line of it.
        let isMissing: Bool
    }
    let id: Int
    let bike: RouteActivity
    let name, kind: String
    let meters, ascent, descent: Double
    let seconds: Double?
    let grade: String?
    let heights: [Double?]
    /// How many stages the catalog holds, such as "12 of 116".
    let held: String?
    let stages: [Stage]
    let description, website: String?
    let credit: String
}

extension Coordinate {
    /// From `[longitude, latitude]`, as the web writes a place.
    init(_ pair: [Double]) { self.init(latitude: pair[1], longitude: pair[0]) }
}

extension PlannerPreset {
    init(_ preference: String) { self = Self.allCases.first { $0.preference.rawValue == preference } ?? .balanced }
}

extension SignedPage {
    var coordinates: [Coordinate] { line.map(Coordinate.init) }

    /// The route as the rider saves it: with the line and the figures of the catalog, and a plan that makes the same line.
    func record(id: RouteID, addedAt: Date = .now) -> PlannedRouteRecord {
        let line = coordinates
        let route = RouteGeometry(name: name, points: line.indices.map { RoutePoint(coordinate: line[$0], elevationMeters: $0 < heights.count ? heights[$0] : nil) })
        let last = plan.points.count - 1
        let points = plan.points.enumerated().map { index, at in
            let kind: PlanPoint.Kind = index == 0 ? .start : index == last && !plan.isLoop ? .finish : .via
            return PlanPoint(id: "point-\(index)", label: index == 0 ? "Start" : kind == .finish ? "Finish" : PlannerModel.shapeName,
                             coordinate: Coordinate(at), kind: kind, turnaround: plan.turnarounds.contains(index))
        }
        return PlannedRouteRecord(
            summary: RouteSummary(id: id, name: name, distanceMeters: meters, elevationGainMeters: ascent, estimatedDuration: seconds, pointCount: line.count,
                                  trackPreview: TrackPreview.normalizing(line)),
            route: route, bikeType: bike.bikeType ?? .touring, addedAt: addedAt,
            plan: PlannerPlan(points: points, mode: .route, name: name, bike: bike.rawValue, preset: PlannerPreset(preference).title, loop: plan.isLoop,
                              routeOrder: points.dropFirst().dropLast(plan.isLoop ? 0 : 1).map(\.id)))
    }
}
