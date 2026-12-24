import Foundation
import OBCDomain
import OBCPlanner
import OBCTransport
import Testing
@testable import OBCUI

/// What the page of a route tells of it.
struct RoutePartsTests {
    /// Steps of 100 m to the east.
    private static func at(_ steps: Double) -> Coordinate { Coordinate(latitude: 0, longitude: steps * 100 / 111_195) }
    private func line(_ steps: [Double], height: (Double) -> Double = { _ in 500 }) -> [RoutePoint] {
        steps.map { RoutePoint(coordinate: Self.at($0), elevationMeters: height($0)) }
    }
    private func point(_ id: String, _ name: String, _ steps: Double, _ kind: PlanPoint.Kind, night: Int? = nil, legEnd: String? = nil) -> PlanPoint {
        PlanPoint(id: id, label: name, coordinate: Self.at(steps), kind: kind, night: night, legEnd: legEnd)
    }
    private func record(_ points: [RoutePoint], plan: PlannerPlan? = nil, days: [RouteDay] = [], ascent: Double = 0) -> PlannedRouteRecord {
        let length = MeasuredLine(routePoints: points).length
        return PlannedRouteRecord(summary: RouteSummary(id: RouteID("a"), name: "Tour", distanceMeters: length, elevationGainMeters: ascent),
                                  route: RouteGeometry(name: "Tour", points: points), plan: plan, days: days)
    }

    @Test func aPlaceOnAWayThereAndBackCountsInTheOrderOfThePlan() {
        // 1 km out and the same way back, past the same fountain twice.
        let there = MeasuredLine(routePoints: line((0...10).map(Double.init) + (0..<10).reversed().map(Double.init)))
        let passes = there.passes([Self.at(0), Self.at(3.4), Self.at(10), Self.at(3.4), Self.at(0)])
        #expect(passes.map { ($0 / 10).rounded() * 10 } == [0, 340, 1000, 1660, 2000])
    }

    @Test func theStopsStandInTheOrderOfTheWay() {
        let plan = PlannerPlan(points: [
            point("start", "Sarnen", 0, .start), point("lake", "Lake", 6, .waypoint), point("shape", "Shaping point", 8, .via), point("pass", "Pass", 14, .waypoint),
            point("view", "Rock", 9, .marker, legEnd: "pass"),
        ], loop: true, routeOrder: ["lake", "shape", "pass"])
        let parts = RouteParts(record(line((0...20).map(Double.init) + (0..<20).reversed().map(Double.init)), plan: plan))
        #expect(parts.stops.map(\.name) == ["Sarnen", "Lake", "Rock", "Pass", "Sarnen"])
        #expect(parts.stops.map(\.face) == [.start, .stop(1), .marker, .stop(2), .finish])
        #expect(parts.stops.last?.along == parts.line.length && parts.from == "Sarnen" && parts.to == "Sarnen")
        // Of a signed route only the shape is known.
        let bare = PlannerPlan(points: [point("start", "Start", 0, .start), point("shape", "Shaping point", 8, .via), point("finish", "Finish", 20, .finish)], routeOrder: ["shape"])
        #expect(RouteParts(record(line((0...20).map(Double.init)), plan: bare)).stops.isEmpty)
    }

    @Test func aClimbHasItsPlaceAndItsGrade() throws {
        // 1 km flat, then 200 m of height over 2 km, then down.
        let parts = RouteParts(record(line((0...40).map(Double.init)) { $0 < 10 ? 500 : $0 < 30 ? 500 + ($0 - 10) * 10 : 700 - ($0 - 30) * 10 }, ascent: 200))
        let climb = try #require(parts.climbs.first)
        #expect(parts.climbs.count == 1 && climb.ascent == 200 && abs(climb.span.lowerBound - 1000) < 5 && abs(climb.span.upperBound - 3000) < 5 && abs(climb.grade - 10) < 0.1)
        #expect(parts.descent == 100 && parts.surfaces.isEmpty)
    }

    @Test func eachDayIsARouteOfItsOwn() throws {
        let plan = PlannerPlan(points: [
            point("start", "Altdorf", 0, .start), point("a", "Bridge", 4, .waypoint), point("night-1", "Engelberg", 10, .night, night: 1),
            point("b", "Lake", 15, .waypoint), point("night-2", "Meiringen", 20, .night, night: 2), point("finish", "Grindelwald", 30, .finish),
            point("rock", "Rock", 17, .marker, legEnd: "night-2"),
        ], mode: .trip, routeOrder: ["a", "night-1", "b", "night-2"])
        let days = [RouteDay(end: 10, ascent: 10, descent: 0, seconds: 100), RouteDay(end: 20, ascent: 20, descent: 5, seconds: 200), RouteDay(end: 30, ascent: 30, descent: 0, seconds: nil)]
        let tour = record(line((0...30).map(Double.init)), plan: plan, days: days, ascent: 60), parts = RouteParts(tour)
        #expect(parts.stops.isEmpty && parts.days.map(\.from) == ["Altdorf", "Engelberg", "Meiringen"] && parts.days.map(\.to) == ["Engelberg", "Meiringen", "Grindelwald"])
        #expect(parts.days[1].stops.map(\.name) == ["Engelberg", "Lake", "Rock", "Meiringen"])
        #expect(parts.days[1].stops.map { ($0.along / 10).rounded() * 10 } == [0, 500, 700, 1000])
        #expect(parts.days.map(\.ascent) == [10, 20, 30] && parts.days.map(\.seconds) == [100, 200, nil])
        // A ride finds its day again.
        let store = InMemoryLibraryStore()
        store.savePlannedRoute(tour)
        let day = try #require(tour.day(1))
        #expect(day.id != tour.id && store.route(toFollow: day.id) == day && store.route(toFollow: tour.id) == tour && store.route(toFollow: tour.id.day(3)) == nil)
        #expect(day.summary.name == "Tour, day 2" && day.plan?.routePoints.map(\.id) == ["night-1", "b", "finish"])
    }

    @Test func aRouteTakesTheGroundOfTheRoadsBesideIt() throws {
        // The planner goes 5 m beside the line, but far away from it after 2 km.
        let own = record(line([0, 10, 20, 30]), plan: PlannerPlan(points: [point("start", "Start", 0, .start), point("finish", "Finish", 30, .finish)], routeOrder: []))
        let road = (0...30).map { step in
            RoutePoint(coordinate: Coordinate(latitude: step > 20 ? 0.01 : 0.00005, longitude: Self.at(Double(step)).longitude), surface: step > 10 ? RouteSurface.gravel.number : RouteSurface.paved.number)
        }
        let found = try #require(own.takingGround(of: road))
        #expect(own.lacksGround && !found.lacksGround && found.route.points.map(\.surface) == [0, RouteSurface.paved.number, RouteSurface.gravel.number, 0])
        #expect(own.takingGround(of: line([0, 30])) == nil)
    }
}
