import Foundation
import OBCDomain
import OBCPlanner
import Testing
@testable import OBCUI

/// The route goes 10 km north. A stop lies beside it.
struct RideWayTests {
    private func at(_ north: Double, _ east: Double = 0) -> Coordinate {
        Coordinate(latitude: 46.9 + north / 111_320, longitude: 8.2 + east / (111_320 * cos(46.9 * .pi / 180)))
    }
    private func points(_ from: Double, _ to: Double) -> [Coordinate] { stride(from: from, through: to, by: from < to ? 100 : -100).map { at($0) } }
    private var route: MeasuredLine { MeasuredLine(coordinates: points(0, 10_000)) }
    private func stop(_ id: String, _ north: Double, _ east: Double) -> RideStop { RideStop(MapPlace(id: id, name: id, coordinate: at(north, east), kind: .shop)) }
    /// The router stays on the road of the route, and goes east to each stop and back.
    private func answer(_ question: RideWay.Question) -> PlannedPath {
        var line = [question.nodes[0]], indices = [0]
        func north(_ place: Coordinate) -> Double { ((place.latitude - 46.9) * 111_320 / 100).rounded() * 100 }
        for (index, node) in question.nodes.enumerated().dropFirst() {
            let from = north(line[line.count - 1]), to = north(node)
            if from != to { line += points(from, to).dropFirst() }
            let isStop = index <= question.stops.count
            if isStop { line.append(node) }
            indices.append(line.count - 1)
            if isStop, index < question.nodes.count - 1 { line.append(at(to)) }
        }
        return PlannedPath(points: line.map { RoutePoint(coordinate: $0) }, distance: 0, ascent: 0, seconds: 0, pointIndices: indices, elapsed: [])
    }
    private func visit(_ stop: RideStop, on way: RideWay, along: Double, here: Coordinate? = nil) -> RideWay {
        let question = way.question(for: stop, along: along, here: here ?? way.line.coordinate(at: along))
        return way.answered(question, by: answer(question))
    }

    @Test func aDetourIsOnlyThePartBesideTheRoute() throws {
        let plain = RideWay(route: route), shop = stop("shop", 5000, 300)
        let question = plain.question(for: shop, along: 1000, here: at(1000))
        #expect(question.turnarounds == [1] && abs(question.from - 3900) < 5 && abs(question.to - 6100) < 5)
        let way = plain.answered(question, by: answer(question)), detour = try #require(way.detours.first)
        #expect(way.detours.count == 1 && abs(detour.from - 5000) < 5 && abs(detour.to - 5000) < 5)
        #expect(abs(way.line.length - 10_600) < 5 && abs(way.stops[0].along - 5300) < 5)
        // Before the detour both ways are the same, and after it the route goes on.
        #expect(way.meets(plain, at: 4900) && !way.meets(plain, at: 5200))
        #expect(abs(way.onRoute(8600) - 8000) < 5 && abs(way.onWay(8000) - 8600) < 5 && abs(way.onRoute(3000) - 3000) < 5)
        #expect(way.part(from: 4000, past: "shop").count == 13)
    }

    @Test func aStopFarFromTheOthersLeavesThemAlone() {
        let one = visit(stop("shop", 3000, 300), on: RideWay(route: route), along: 0), two = visit(stop("water", 8000, 200), on: one, along: 0)
        #expect(two.detours.count == 2 && two.detours[0] == one.detours[0] && two.stops.map(\.stop.id) == ["shop", "water"])
        #expect(abs(two.line.length - 11_000) < 10 && abs(two.stops[1].along - 8800) < 10)
        // The later one can come first.
        #expect(visit(stop("shop", 3000, 300), on: visit(stop("water", 8000, 200), on: RideWay(route: route), along: 0), along: 0) == two)
    }

    @Test func twoStopsInOnePlaceAreOneDetour() {
        let one = visit(stop("shop", 5000, 300), on: RideWay(route: route), along: 0), two = visit(stop("water", 4600, 100), on: one, along: 0)
        #expect(two.detours.count == 1 && two.stops.map(\.stop.id) == ["water", "shop"])
        #expect(abs(two.line.length - 10_800) < 10)
        let (rest, others) = two.without(two.stops[0].stop, along: 0)
        #expect(rest == RideWay(route: route) && others.map(\.id) == ["shop"])
    }

    @Test func aStopOnADetourKeepsWhatIsRidden() {
        let one = visit(stop("shop", 5000, 300), on: RideWay(route: route), along: 0)
        // The rider is at the shop.
        let question = one.question(for: stop("water", 5200, 100), along: 5310, here: at(5000, 290))
        #expect(question.stops.map(\.id) == ["water"] && question.nodes.first == at(5000, 290) && question.ridden.count == 2)
        let two = one.answered(question, by: answer(question))
        #expect(two.detours.count == 1 && two.meets(one, at: 5290) && two.stops.map(\.stop.id) == ["water"])
        #expect(two.along(5290, of: one) == 5290)
        // After the shop is behind, its detour stays as it was.
        let three = visit(stop("water", 9000, 100), on: one, along: 7000)
        #expect(three.detours.count == 2 && three.detours[0] == one.detours[0])
    }

    @Test func aRiderWhoGivesUpAStopIsBesideTheRoute() {
        let shop = stop("shop", 5000, 300), one = visit(shop, on: RideWay(route: route), along: 0), plain = one.without(shop, along: 5200).way
        #expect(plain == RideWay(route: route) && abs(plain.along(5200, of: one) - 5000) < 5)
        #expect(plain.along(2000, of: one) == 2000 && one.along(2000, of: plain) == 2000)
    }

    @Test func aStopBehindTheRiderStartsWhereTheRiderIs() {
        let question = RideWay(route: route).question(for: stop("shop", 5000, 300), along: 7000, here: at(7000))
        #expect(question.nodes.first == at(7000) && question.from == 7000 && question.to > 9000)
    }

    @Test func withoutARouteTheStopIsTheEnd() {
        let way = visit(stop("shop", 600, 300), on: .none, along: 0, here: at(0))
        #expect(abs(way.line.length - 900) < 5 && way.stops.map(\.stop.id) == ["shop"] && way.route.length == 0)
        let next = visit(stop("water", 900, 100), on: way, along: 400, here: at(400))
        #expect(next.stops.map(\.stop.id) == ["shop", "water"] && next.meets(way, at: 300) && next.detours.count == 1)
    }

    @Test func theClimbOfTheWayFitsTheRouteOnTheOtherPages() {
        let hill = MeasuredLine(coordinates: points(0, 1000), elevations: (0...10).map { Double($0) * 10 })
        #expect(RideWay(route: hill).climb(of: 120) == 120 && RideWay(route: hill).climb(of: nil) == 100)
    }

    @Test func aLogKeepsTheWayOfTheRide() throws {
        let start = Date(timeIntervalSince1970: 1_800_000_000), way = visit(stop("shop", 5000, 300), on: RideWay(route: route), along: 0)
        var ride = RideRecording(id: "ride", start: start, activity: .touring, route: "r1")
        _ = ride.add(RideFix(time: start + 1, latitude: 46.9, longitude: 8.2))
        ride.take(way.detours, along: 12)
        var record = PlannedRouteRecord(route: ImportedRoute(points: [RoutePoint(coordinate: at(0), elevationMeters: 500), RoutePoint(coordinate: at(900))]), id: RouteID("own"),
                                        sourceFileName: "", sourceFileData: Data(), plan: PlannerPlan(points: [], name: "Rest", routeOrder: []))
        record.summary.elevationGainMeters = 77
        let events: [RideEvent] = [.start(id: "ride", at: start, activity: .touring, route: "r1"), .fix(RideFix(time: start + 1, latitude: 46.9, longitude: 8.2)), .detours(way.detours, along: 12)]
        func read(_ events: [RideEvent]) throws -> RideRecording? { RideRecording(try JSONDecoder().decode([RideEvent].self, from: JSONEncoder().encode(events))) }
        let again = try #require(try read(events))
        #expect(again.detours == way.detours && again.along == 12 && again.before == 1 && again.route == "r1")
        let own = try #require(try read(events + [.own(RideRoute(record))]))
        #expect(own.route == nil && own.detours.isEmpty && own.along == nil)
        let back = try #require(own.own?.record)
        #expect(back.id == record.id && back.route.points == record.route.points && back.summary.name == "Rest" && back.summary.elevationGainMeters == 77)
    }

    // MARK: The rest

    private func point(_ id: String, _ north: Double, _ kind: PlanPoint.Kind = .waypoint, leg: PlanPoint.Leg? = nil) -> PlanPoint {
        PlanPoint(id: id, label: id, coordinate: at(north), kind: kind, leg: leg, drawn: leg == .drawn ? [RoutePoint(coordinate: at(north - 50))] : nil)
    }
    private func record(_ plan: PlannerPlan?) -> PlannedRouteRecord {
        PlannedRouteRecord(route: ImportedRoute(name: "North", points: points(0, 10_000).map { RoutePoint(coordinate: $0) }), sourceFileName: "", sourceFileData: Data(), plan: plan)
    }

    @Test func theRestOfAPlanHasThePointsAhead() throws {
        let plan = PlannerPlan(points: [point("a", 0, .start), point("b", 2000), point("c", 6000), point("d", 10_000, .finish, leg: .straight)], bike: "gravel", preset: "Less climbing", routeOrder: ["b", "c"])
        let way = visit(stop("shop", 5000, 300), on: RideWay(route: route), along: 3000)
        let rest = try #require(PlannerPlan.rest(of: record(plan), on: way, along: 3000, here: at(3000), activity: .touring))
        #expect(rest.routePoints.map(\.id) == ["here", "shop", "c", "d"] && rest.routePoints[0].coordinate == at(3000))
        #expect(rest.routePoints.map(\.leg) == [nil, nil, nil, .straight] && rest.routePoints.last?.kind == .finish)
        #expect(rest.name == "North" && rest.bike == "gravel" && rest.preset == "Less climbing")
        #expect(PlannerPlan.rest(of: record(plan), on: way, along: way.line.length - 5, here: at(10_000), activity: .touring) == nil)
    }

    @Test func theRestOfALoopEndsAtItsStart() throws {
        let loop = MeasuredLine(coordinates: points(0, 5000) + points(5000, 0).dropFirst())
        let plan = PlannerPlan(points: [point("a", 0, .start), point("b", 5000)], loop: true, routeOrder: ["b"])
        let rest = try #require(PlannerPlan.rest(of: record(plan), on: RideWay(route: loop), along: 7000, here: at(3000), activity: .touring))
        #expect(rest.routePoints.map(\.label) == ["My position", "a"] && !rest.isLoop && rest.routePoints[1].coordinate == at(0))
    }

    @Test func aLineOfAFileStaysAsItIs() throws {
        let way = visit(stop("shop", 5000, 300), on: RideWay(route: route), along: 3000)
        let rest = try #require(PlannerPlan.rest(of: record(nil), on: way, along: 3050, here: at(3050), activity: .touring))
        #expect(rest.routePoints.count == 2 && rest.bike == "touring" && rest.routePoints[1].leg == .drawn)
        #expect(rest.routePoints[1].drawn?.contains { $0.coordinate.distance(to: at(5000, 300)) < 5 } == true)
        // The same for a leg that was drawn in the planner.
        let drawn = PlannerPlan(points: [point("a", 0, .start), point("d", 10_000, .finish, leg: .drawn)], routeOrder: [])
        let half = try #require(PlannerPlan.rest(of: record(drawn), on: way, along: 3050, here: at(3050), activity: .touring))
        #expect(half.routePoints.map(\.id) == ["here", "shop", "d"] && half.routePoints.dropFirst().allSatisfy { $0.leg == .drawn })
        #expect(half.routePoints[1].drawn?.first?.coordinate == at(3100) && (half.routePoints[2].drawn?.count ?? 0) > 45)
    }

    @MainActor @Test func theNextPlacesAreAhead() {
        func place(_ id: String, _ along: Double, _ east: Double = 0) -> MapPlace { MapPlace(id: id, name: id, coordinate: at(along, east), kind: .water, alongRouteMeters: along) }
        let places = WayPlaces(found: [.water: [place("c", 9000), place("a", 400), place("b", 2000)]]), way = visit(stop("shop", 5000, 300), on: RideWay(route: route), along: 0)
        let ahead = places.ahead(.water, on: way, along: 1500, here: nil)
        #expect(ahead.map(\.id) == ["b", "c"] && abs(ahead[0].meters - 500) < 1 && abs(ahead[1].meters - 8100) < 10)
        #expect(places.ahead(.food, on: way, along: 0, here: nil).isEmpty)
        // Without a route the nearest one is first.
        #expect(places.ahead(.water, on: nil, along: 0, here: at(2500)).map(\.id) == ["b", "a", "c"])
    }

    @MainActor @Test func aPlaceIsInTheListOnce() {
        func place(_ id: String, _ name: String, _ along: Double) -> MapPlace { MapPlace(id: id, name: name, coordinate: at(along), kind: .shop) }
        let all = [place("a", "Volg", 0), place("b", "Volg", 20), place("c", "Coop", 20), place("d", "Volg", 900)]
        #expect(WayPlaces.once(all).map(\.id) == ["a", "c", "d"])
    }
}
