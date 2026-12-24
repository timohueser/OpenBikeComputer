import Testing
import Foundation
import OBCDomain
import OBCPlanner
import OBCTransport
@testable import OBCUI

private let freiburg = MapPlace(id: "freiburg", name: "Freiburg", coordinate: .init(latitude: 47.997922, longitude: 7.842534))
private let titisee = MapPlace(id: "titisee", name: "Titisee", coordinate: .init(latitude: 47.905528, longitude: 8.153371))
private let cafe = MapPlace(id: "cafe", name: "Valley café", coordinate: .init(latitude: 47.9592, longitude: 7.9935), kind: .cafe)
private let water = MapPlace(id: "water", name: "Village fountain", coordinate: .init(latitude: 47.9451, longitude: 8.0385), kind: .water)
private let camping = MapPlace(id: "camping", name: "Forest campsite", coordinate: .init(latitude: 47.9288, longitude: 8.0798), kind: .camping)

private extension PlannerModel {
    convenience init(plan: PlannerPlan, service: any PlannerDataSource) {
        self.init(service: service)
        restore(plan, as: RouteID("plan"), saved: false)
    }
    /// From Freiburg to Titisee over `stops`, without an undo step. A campsite ends the first day.
    static func sample(_ service: any PlannerDataSource, over stops: [MapPlace] = []) -> PlannerModel {
        func point(_ place: MapPlace, _ kind: PlanPoint.Kind) -> PlanPoint {
            PlanPoint(id: place.id, label: place.name, coordinate: place.coordinate, kind: kind, night: kind == .night ? 1 : nil)
        }
        return PlannerModel(plan: PlannerPlan(
            points: [point(freiburg, .start)] + stops.map { point($0, $0.kind == .camping ? .night : .waypoint) } + [point(titisee, .finish)],
            routeOrder: stops.map(\.id)), service: service)
    }
}

@MainActor
struct PlannerModelTests {
    @Test func aNewRouteIsOneUndoStep() async {
        let model = PlannerModel.sample(PlannerTestSource(), over: [cafe, camping])
        #expect(!model.canSave && model.geometry.isEmpty)
        await model.calculateRoute()
        let geometry = model.geometry, points = model.points, export = model.exportRoute(name: "Black Forest")
        #expect(model.canSave && export.name == "Black Forest" && export.points.map(\.coordinate) == geometry && export.waypoints.count == 2)
        model.newRoute()
        #expect(!model.hasRoute && model.geometry.isEmpty && model.points.isEmpty && model.nights.isEmpty)
        model.undo()
        await model.calculateRoute()
        #expect(model.geometry == geometry && model.points == points && model.dayCount == 2)
        model.redo()
        #expect(!model.hasRoute)
        model.setStart(freiburg)
        #expect(!model.canRedo)
    }

    @Test func aPlaceIsAddedOnceAndTheEndsFollowTheOrder() {
        let model = PlannerModel.sample(PlannerTestSource())
        model.addPoint(cafe)
        model.addPoint(cafe)
        #expect(model.points.count == 3)
        model.movePoint(fromOffsets: IndexSet(integer: 1), toOffset: 0)
        #expect(model.start == cafe && model.points[1].place == freiburg)
        model.undo()
        model.removePoint(id: "freiburg")
        #expect(model.start == cafe && model.finish?.id == "titisee")
        model.removePoint(id: "titisee")
        #expect(model.start == cafe && model.finish == nil && !model.hasRoute)
    }

    @Test func aPresetGoesWithAnActivityThatDoesNotHaveIt() {
        var plan = PlannerModel.sample(PlannerTestSource()).exportPlan()
        plan.bike = "mtb"; plan.preset = PlannerPreset.technical.title
        let model = PlannerModel(plan: plan, service: PlannerTestSource())
        #expect(model.preset == .technical)
        model.setActivity(.hiking)
        #expect(model.preset == .balanced)
    }

    @Test func aKeptLineStaysAsItIsWithItsHeights() async throws {
        let points = [(47.99, 7.85), (47.98, 7.90), (47.95, 7.95)].enumerated()
            .map { RoutePoint(coordinate: Coordinate(latitude: $1.0, longitude: $1.1), elevationMeters: 300 + 50 * Double($0)) }
        let source = PlannerTestSource(), model = PlannerModel(plan: try #require(PlannerPlan.keptLine(points)), service: source)
        await model.calculateRoute()
        #expect(Array(model.geometry.dropFirst().dropLast()) == points.map(\.coordinate) && !model.canUndo && model.canSave)
        #expect(model.stats.ascentMeters == 100 && model.routePoints.allSatisfy { $0.elevationMeters != nil })
        #expect(await source.requests.isEmpty)
    }

    /// The points of each kept line have the same ids.
    @Test func aKeptLineThatOpensOverAnotherOneStaysAsItIs() async throws {
        func line(_ latitude: Double) -> [RoutePoint] {
            [0, 0.05, 0].enumerated().map { RoutePoint(coordinate: Coordinate(latitude: latitude + $1, longitude: 7.8 + Double($0) / 20), elevationMeters: 300) }
        }
        let source = PlannerTestSource(), model = PlannerModel(plan: try #require(PlannerPlan.keptLine(line(47.9))), service: source)
        await model.calculateRoute()
        model.open(try #require(PlannerPlan.keptLine(line(48.1))), as: RouteID("other"))
        #expect(model.isSaved)
        await model.calculateRoute()
        #expect(Array(model.geometry.dropFirst().dropLast()) == line(48.1).map(\.coordinate))
        model.undo()
        await model.calculateRoute()
        #expect(Array(model.geometry.dropFirst().dropLast()) == line(47.9).map(\.coordinate) && !model.canUndo)
        #expect(await source.requests.isEmpty)
    }

    @Test func onlyAClearRiseCountsOnADrawnLine() async throws {
        // Heights of a device: they go up 20 m and down 20 m again, and wobble by 1 m all the way.
        let points = (0...40).map { step -> RoutePoint in
            let hill = min(step, 40 - step), wobble = step % 2
            return RoutePoint(coordinate: Coordinate(latitude: 47.9 + Double(wobble) / 1000, longitude: 7.8 + Double(step) / 1000), elevationMeters: Double(300 + hill + wobble))
        }
        let model = PlannerModel(plan: try #require(PlannerPlan.keptLine(points)), service: PlannerTestSource())
        await model.calculateRoute()
        let clear: ClosedRange<Double> = 18...21
        #expect(clear.contains(model.stats.ascentMeters))
        #expect(clear.contains(model.stats.descentMeters))
        let whole = model.stats(from: 0, to: model.routeLine.length)
        #expect(whole.ascentMeters == model.stats.ascentMeters && whole.descentMeters == model.stats.descentMeters)
    }

    @Test func aTransferAddsNoClimb() {
        func at(_ step: Double, _ height: Double) -> RoutePoint { RoutePoint(coordinate: Coordinate(latitude: 47.9, longitude: 7.8 + step / 100), elevationMeters: height) }
        func leg(_ from: RoutePoint, _ to: RoutePoint) -> PlannedPath {
            PlannedPath(points: [from, to], distance: 750, ascent: 30, seconds: 180, pointIndices: [0, 1], elapsed: [0, 180])
        }
        var path = PathBuilder(activity: .touring)
        path.append(leg(at(0, 370), at(1, 400)))
        path.append(from: at(1, 0).coordinate, to: at(5, 0).coordinate, inner: [], ridden: false)
        path.append(leg(at(5, 1800), at(6, 1830)))
        #expect(path.result.points.map(\.elevationMeters) == [370, 400, 1800, 1830])
        #expect(path.result.ascent == 60 && path.result.pointIndices == [0, 1, 2, 3])
    }

    @Test func anEndOfTheRouteIsAPlaceWithAName() {
        let model = PlannerModel.sample(PlannerTestSource())
        model.nameNear = { _ in "Near Kirchzarten" }
        model.addPoint(MapPlace(id: "bend", name: PlannerModel.shapeName, coordinate: cafe.coordinate), kind: .shape)
        model.removePoint(id: "titisee")
        #expect(model.points.map(\.kind) == [.visit, .visit] && model.finish?.name == "Near Kirchzarten")
        model.undo()
        #expect(model.points.map(\.kind) == [.visit, .shape, .visit])
        model.movePoint(id: "bend", after: nil)
        #expect(model.points.map(\.kind) == [.visit, .visit, .visit] && model.start?.name == "Near Kirchzarten")
    }

    @Test func severalChangesOfASearchAreOneUndoStep() {
        let model = PlannerModel.sample(PlannerTestSource()), before = model.state
        model.asOne { model.addPoint(cafe); model.addPoint(water); model.reverse() }
        #expect(model.points.map(\.id) == ["titisee", "water", "cafe", "freiburg"])
        model.undo()
        #expect(model.state == before && !model.canUndo)
        model.redo()
        #expect(model.points.count == 4 && !model.canRedo)
        model.asOne {}
        #expect(model.points.count == 4 && model.canUndo)
    }

    @Test func aTransferRunsOnlyFromANight() {
        let at = { (lon: Double) in Coordinate(latitude: 47.9, longitude: lon) }
        func plan(_ stop: PlanPoint.Kind) -> PlannerPlan {
            PlannerPlan(points: [
                PlanPoint(id: "start", label: "A", coordinate: at(7.80), kind: .start),
                PlanPoint(id: "night-1", label: "B", coordinate: at(7.82), kind: stop, night: stop == .night ? 1 : nil),
                PlanPoint(id: "finish", label: "C", coordinate: at(7.90), kind: .finish, leg: .transfer),
            ], routeOrder: ["night-1"])
        }
        #expect(PlannerModel(plan: plan(.waypoint), service: PlannerTestSource()).exportPlan().routePoints.map(\.leg) == [nil, nil, nil])
        let model = PlannerModel(plan: plan(.night), service: PlannerTestSource())
        #expect(model.exportPlan().routePoints.map(\.leg) == [nil, nil, .transfer])
        model.setPointKind(id: "night-1", kind: .shape)
        #expect(model.exportPlan().routePoints.map(\.leg) == [nil, nil, nil], "the night goes, and its transfer with it")
    }

    @Test func projectionsAndMapFeaturesRetainPlaceDetails() async throws {
        let model = PlannerModel.sample(PlannerTestSource())
        await model.calculateRoute()
        let data = Data(#"{"source":"n123","name":"Camp","city":"","kind":"campsite","lon":8,"lat":48,"website":"camp.example","phone":"+49 123","description":"Small tents only."}"#.utf8)
        let record = try JSONDecoder().decode(PlannerPlace.self, from: data)
        let place = MapPlace(id: record.source, name: record.name, coordinate: record.coordinate, kind: .camping,
            website: record.website, phone: record.phone, description: record.description)
        let positioned = model.positionedPlace(place)
        #expect(positioned.website == place.website && positioned.phone == place.phone && positioned.description == place.description)
        let features = try #require(JSONSerialization.jsonObject(with: NativePlaceKind.geoJSON([record])) as? [String: Any])
        let properties = try #require((features["features"] as? [[String: Any]])?.first?["properties"] as? [String: Any])
        #expect(properties["website"] as? String == place.website && properties["description"] as? String == place.description)
        #expect(properties["category"] as? String == "camp")
        #expect(NativePlaceKind.searchKinds(in: ["hotel", "station"]) == ["lodging", "transport"])
        for (type, letter) in [(1,"n"),(2,"w"),(3,"r")] {
            #expect(NativePlaceKind.source(for: NSNumber(value: (Int64(type) << 44) | 123)) == "\(letter)123")
        }
        #expect(NativePlaceKind.source(for: "n123") == "n123")
    }

    @Test func reverseKeepsPointOrderAndTheNight() async {
        let model = PlannerModel.sample(PlannerTestSource(), over: [cafe, water, camping])
        await model.calculateRoute()
        let points = model.points
        model.reverse()
        await model.calculateRoute()
        #expect(model.start?.id == "titisee" && model.finish?.id == "freiburg")
        #expect(model.points == Array(points.reversed()) && model.dayCount == 2)
        #expect(model.canSave && model.stats.distanceMeters > 0)
        model.undo()
        #expect(model.start?.id == "freiburg" && model.dayCount == 2 && model.points == points)
    }

    @Test func markersLeaveTheLineAloneAndShapesDoNotExportStops() async {
        let model = PlannerModel.sample(PlannerTestSource())
        await model.calculateRoute()
        let initial = model.routePoints
        model.addPoint(cafe, kind: .marker)
        #expect(model.routePoints == initial && model.markers.map(\.legEnd) == ["titisee"])
        model.setPointKind(id: cafe.id, kind: .shape)
        await model.calculateRoute()
        let shaped = model.routePoints
        #expect(shaped != initial && model.markers.isEmpty && model.points.count == 3)
        #expect(model.exportRoute(name: "Ride").waypoints.isEmpty)
        model.setPointKind(id: cafe.id, kind: .visit)
        await model.calculateRoute()
        #expect(model.exportRoute(name: "Ride").waypoints.count == 1)
        #expect(model.routePoints.map(\.coordinate) == model.geometry)
    }

    @Test func aVisitInsideTheRouteMayTurnBackButAShapingPointAndTheEndsMayNot() async {
        let source = PlannerTestSource()
        let model = PlannerModel.sample(source)
        model.addPoint(cafe)
        model.addPoint(water, kind: .shape)
        await model.calculateRoute()
        #expect(model.points.map(\.kind) == [.visit, .visit, .shape, .visit])
        #expect(await source.turnarounds == [[1]])
    }

    @Test func overnightMovesWithItsPointAndEndpointMovesClearItAtomically() async throws {
        let model = PlannerModel.sample(PlannerTestSource(), over: [cafe, water, camping])
        await model.calculateRoute()
        let id = try #require(model.nights.first?.id)
        model.movePoint(fromOffsets: IndexSet(integer: 3), toOffset: 1)
        await model.calculateRoute()
        #expect(model.nights.first?.id == id && model.points[1].id == id && model.dayCount == 2)
        model.movePoint(fromOffsets: IndexSet(integer: 1), toOffset: model.points.count)
        #expect(model.points.last?.id == id && model.nights.first?.id == nil && model.dayCount == 1)
        model.undo()
        #expect(model.points[1].id == id && model.nights.first?.id == id && model.dayCount == 2)
        model.movePoint(fromOffsets: IndexSet(integer: 1), toOffset: 0)
        #expect(model.points.first?.id == id && model.nights.first?.id == nil)
        model.undo()
        #expect(model.nights.first?.id == id)
    }
    @Test func mapSelectedPlacesUseTheCurrentRoutePosition() async {
        let model = PlannerModel.sample(PlannerTestSource())
        await model.calculateRoute()
        let middle = model.routeLine.coordinate(at: model.routeLine.length / 2)
        let place = MapPlace(id: "tile-poi", name: "Water", coordinate:
            Coordinate(latitude: middle.latitude + 0.001, longitude: middle.longitude), kind: .water, hours: "24/7")
        let positioned = model.positionedPlace(place)
        #expect(positioned.alongRouteMeters > 0 && positioned.alongRouteMeters < model.routeLine.length)
        #expect(positioned.offRouteMeters > 0)
        #expect(positioned.id == place.id && positioned.hours == place.hours && positioned.kind == .water)
    }
    @Test func staleRepliesAndFailuresCannotReplaceOrSaveTheCurrentRoute() async {
        let source = ControlledPlannerSource()
        let model = PlannerModel.sample(source)
        let first = Task { await model.calculateRoute() }
        await source.waitForRequest(1)
        model.setActivity(.road)
        let second = Task { await model.calculateRoute() }
        await source.waitForRequest(2)
        await source.finish(1)
        await second.value
        let accepted = model.routePoints
        #expect(model.canSave && model.stats.seconds == 19.0 / 25, "the service rides 19 km/h, and a road bike 25 km/h")
        await source.finish(0)
        await first.value
        #expect(model.routePoints == accepted && model.stats.seconds == 19.0 / 25)
        model.setActivity(.touring)
        // The old line stays until the answer, but it cannot be saved as the changed plan.
        #expect(!model.canSave && model.routePoints == accepted)
        let failed = Task { await model.calculateRoute() }
        await source.waitForRequest(3)
        await source.finish(2, fail: true)
        await failed.value
        #expect(!model.canSave && model.geometry.isEmpty && model.routeError != nil)
    }

    @Test func aNewPointJoinsTheLegItIsNearestToWhileTheRouteIsOnItsWay() async {
        let model = PlannerModel.sample(PlannerTestSource())
        await model.calculateRoute()
        func place(_ id: String, at share: Double) -> MapPlace {
            .init(id: id, name: id, coordinate: model.routeLine.coordinate(at: model.routeLine.length * share))
        }
        let late = place("late", at: 0.8), early = place("early", at: 0.2), sign = place("sign", at: 0.5)
        model.addPoint(late)
        model.addPoint(early, kind: .marker)
        await model.calculateRoute()
        model.addPoint(sign)
        #expect(model.points.map(\.id) == ["freiburg", "sign", "late", "titisee"])
        model.setPointKind(id: "early", kind: .visit)
        #expect(model.points.map(\.id) == ["freiburg", "early", "sign", "late", "titisee"])
    }

    @Test func finishingAtAStopDropsThePointsAfterItInOneUndoStep() async {
        let model = PlannerModel.sample(PlannerTestSource())
        model.addPoint(cafe, kind: .shape)
        let points = model.points
        model.finish(at: points[1].id)
        #expect(model.points.map(\.id) == Array(points.map(\.id).prefix(2)) && model.points.last?.kind == .visit)
        model.undo()
        #expect(model.points == points)
    }

    @Test func aRowMovesBehindTheRowItLandsUnder() {
        let model = PlannerModel.sample(PlannerTestSource())
        model.addPoint(cafe)
        model.movePoint(id: cafe.id, after: "titisee")
        #expect(model.points.map(\.id) == ["freiburg", "titisee", cafe.id])
        model.movePoint(id: cafe.id, after: nil)
        #expect(model.points.map(\.id) == [cafe.id, "freiburg", "titisee"])
    }

    @Test func surfacesFollowTheEdgesAndAPartHasItsOwnFigures() async {
        let model = PlannerModel.sample(SurfaceSource())
        await model.calculateRoute()
        let length = model.routeLine.length, middle = model.routeLine.vertices[1].distance
        #expect(model.surfaces.map(\.surface) == [.paved, .gravel])
        #expect(model.surfaces.first?.from == 0 && model.surfaces.last?.to == length)
        #expect(model.lines(on: .gravel) == [Array(model.geometry[1...])])
        #expect(model.stats.ascentMeters == 100 && model.stats.descentMeters == 40)
        let half = model.stats(from: 0, to: middle / 2), rest = model.stats(from: middle, to: length)
        #expect(half.ascentMeters == 50 && half.descentMeters == 0 && abs(half.seconds - 300 * 19 / 21) < 0.001, "a gravel bike rides 21 km/h")
        #expect(rest.ascentMeters == 0 && rest.descentMeters == 40)
        #expect(SurfaceKeys.shares(of: model.surfaces, in: 0...middle).map(\.surface) == [.paved])
        // Each saved point has the ground that leads to it.
        #expect(model.record()?.route.points.map { RouteSurface(number: $0.surface) } == [.unknown, .paved, .gravel])
    }

    @Test func aSavedTripKnowsWhereEachDayEnds() async throws {
        let model = PlannerModel.sample(PlannerTestSource(), over: [cafe, camping])
        await model.calculateRoute()
        let trip = try #require(model.record())
        #expect(trip.days.map(\.end) == [2, 3] && trip.route.points[2].coordinate == camping.coordinate)
        #expect(abs(trip.days.compactMap(\.seconds).reduce(0, +) - model.stats.seconds) < 0.001)
        #expect(trip.saved.dayCount == 2 && trip.saved.places == ["Freiburg", "Valley café", "Forest campsite", "Titisee"])
        let day = PlannerModel.sample(PlannerTestSource(), over: [cafe])
        await day.calculateRoute()
        #expect(day.record()?.days == [])
    }

    @Test func anOpenedRouteIsSavedUntilItChangesAndUndoBringsTheOldPlanBack() {
        let model = PlannerModel.sample(PlannerTestSource())
        let plan = model.exportPlan(), own = model.routeID, saved = RouteID("saved")
        model.open(plan, as: saved)
        #expect(model.isSaved && model.routeID == saved)
        model.setActivity(.road)
        #expect(!model.isSaved)
        model.undo()
        #expect(model.isSaved)
        model.undo()
        #expect(!model.isSaved && model.routeID == own)
    }

    @Test func aPlanSavedAgainKeepsItsPlaceInTheLibrary() async throws {
        let model = PlannerModel.sample(PlannerTestSource()), library = InMemoryLibraryStore()
        await model.calculateRoute()
        library.savePlan(model)
        var first = try #require(library.plannedRoutes().first)
        first.uploadedCRC32 = 7; first.addedAt = .distantPast
        library.savePlannedRoute(first)
        model.rename("Over the pass")
        library.savePlan(model)
        let routes = library.plannedRoutes()
        #expect(routes.count == 1 && routes[0].id == model.routeID && routes[0].summary.name == "Over the pass")
        #expect(routes[0].uploadedCRC32 == 7 && routes[0].addedAt == .distantPast && routes[0].plan == model.exportPlan())
        #expect(routes[0].summary.distanceMeters == model.stats.distanceMeters && routes[0].summary.elevationGainMeters == model.stats.ascentMeters)
    }

    @Test func backToStartRoutesTheWholeRoundAndUndoOpensThePlan() async {
        let model = PlannerModel.sample(PlannerTestSource())
        model.addPoint(cafe)
        await model.calculateRoute()
        let open = model.stats.distanceMeters, points = model.points
        model.closeLoop()
        await model.calculateRoute()
        #expect(model.isLoop && model.points == points && model.finish == model.start)
        #expect(model.routeTitle == "Loop from Freiburg" && model.stats.distanceMeters > open)
        #expect(model.routePoints.last?.coordinate == model.start?.coordinate)
        #expect(model.exportRoute(name: "").waypoints.map(\.name) == ["Valley café", "Titisee"])
        model.undo()
        #expect(!model.isLoop && model.finish?.id == "titisee")
    }

    @Test func aLoopKeepsItsStartThroughEdits() {
        let model = PlannerModel.sample(PlannerTestSource())
        model.closeLoop()
        model.addPoint(cafe)
        #expect(model.points.map(\.id) == ["freiburg", "titisee", "cafe"])
        model.movePoint(fromOffsets: IndexSet(integer: 0), toOffset: 2)
        model.movePoint(fromOffsets: IndexSet(integer: 2), toOffset: 0)
        model.movePoint(fromOffsets: IndexSet(integer: 2), toOffset: 1)
        #expect(model.points.map(\.id) == ["freiburg", "cafe", "titisee"])
        model.reverse()
        #expect(model.isLoop && model.points.map(\.id) == ["freiburg", "titisee", "cafe"])
        model.setFinish(water)
        #expect(!model.isLoop && model.finish == water && model.points.count == 4)
        model.undo()
        model.removePoint(id: "titisee")
        #expect(model.isLoop && model.hasRoute)
        model.removePoint(id: "cafe")
        #expect(!model.isLoop && !model.hasRoute)
    }

    @Test func theWaypointsOfAKeptLineAreMarkersAndExportAgain() async throws {
        let line = [(47.99, 7.85), (47.97, 7.95), (47.93, 8.00)].map { RoutePoint(coordinate: Coordinate(latitude: $0.0, longitude: $0.1)) }
        let spring = Waypoint(index: 0, name: "Spring", note: "Cold all year", distanceAlongMeters: 0,
                              coordinate: Coordinate(latitude: 47.975, longitude: 7.93), category: .water)
        let hut = Waypoint(index: 1, name: "Hut", distanceAlongMeters: 0, coordinate: Coordinate(latitude: 47.94, longitude: 7.99),
                           category: .accommodation)
        let model = PlannerModel(plan: try #require(PlannerPlan.keptLine(line, waypoints: [hut, spring])), service: PlannerTestSource())
        await model.calculateRoute()
        #expect(model.points.count == 2 && model.markers.map(\.place.name) == ["Hut", "Spring"])
        let waypoints = model.exportRoute(name: "Ride").waypoints
        #expect(waypoints.map(\.name) == ["Spring", "Hut"] && waypoints.map(\.category) == [.water, .accommodation])
        #expect(waypoints.map(\.index) == [0, 1] && waypoints[0].distanceAlongMeters < waypoints[1].distanceAlongMeters)
        // Off the line, as the import placed it: a signed offset and the note stay.
        #expect(waypoints[0].note == "Cold all year" && (-200 ... -50).contains(waypoints[0].lateralOffsetMeters))
        #expect(model.exportPlan().markers.first { $0.label == "Spring" }?.note == "Cold all year")
    }

    @Test func aPlanWithNightsRoundTripsThroughThePlanner() throws {
        let at = { (lon: Double) in Coordinate(latitude: 47.9, longitude: lon) }
        let plan = PlannerPlan(points: [
            PlanPoint(id: "start", label: "Freiburg", coordinate: at(7.8), kind: .start),
            PlanPoint(id: "night-1", label: "Camp", coordinate: at(7.9), kind: .night, night: 1, placeKind: "camping",
                      leg: .drawn, drawn: [RoutePoint(coordinate: at(7.85), elevationMeters: 420)]),
            PlanPoint(id: "v", label: "Shaping point", coordinate: at(7.95), kind: .via, turnaround: true),
            PlanPoint(id: "w", label: "Fountain", coordinate: at(8.0), kind: .waypoint, placeKind: "water"),
            PlanPoint(id: "night-2", label: "Hut", coordinate: at(8.05), kind: .night, night: 2),
            PlanPoint(id: "finish", label: "Titisee", coordinate: at(8.15), kind: .finish),
            PlanPoint(id: "m", label: "View", coordinate: at(8.1), kind: .marker, legEnd: "finish"),
        ], mode: .trip, bike: "road", preset: "Less climbing", routeOrder: ["night-1", "v", "w", "night-2"])
        let model = PlannerModel(plan: plan, service: PlannerTestSource())
        #expect(model.dayCount == 3 && model.activity == .road && model.preset == .lessClimbing)
        #expect(model.exportPlan() == plan)
        var other = plan; other.bike = "mtb"
        #expect(PlannerModel(plan: other, service: PlannerTestSource()).preset == .balanced)
    }

    @Test func aReverseMovesEachMarkerToTheLegItNowLiesOn() {
        let at = { (lon: Double) in Coordinate(latitude: 47.9, longitude: lon) }
        let plan = PlannerPlan(points: [
            PlanPoint(id: "start", label: "Home", coordinate: at(7.8), kind: .start),
            PlanPoint(id: "night-1", label: "Turn", coordinate: at(7.9), kind: .night, night: 1),
            PlanPoint(id: "finish", label: "Home", coordinate: at(7.8001), kind: .finish),
            PlanPoint(id: "out", label: "Out", coordinate: at(7.85), kind: .marker, legEnd: "night-1"),
            PlanPoint(id: "back", label: "Back", coordinate: at(7.85), kind: .marker, legEnd: "finish"),
        ], mode: .trip, routeOrder: ["night-1"])
        let model = PlannerModel(plan: plan, service: PlannerTestSource())
        model.reverse()
        #expect(model.exportPlan().markers.map(\.legEnd) == ["start", "night-1"])
    }

    @Test func onlyTheActivitiesOfTheReleaseAreOffered() async {
        let model = PlannerModel.sample(PlannerTestSource())
        #expect(model.activities == RouteActivity.allCases)
        await model.calculateRoute()
        await model.loadActivities()
        #expect(model.activities == [.road, .gravel, .mtb, .touring])
    }

    @Test func aDraggedPointPlansOnlyItsTwoLegsAndATransferStaysOne() async throws {
        let at = { (lon: Double) in Coordinate(latitude: 47.9, longitude: lon) }
        let plan = PlannerPlan(points: [
            PlanPoint(id: "start", label: "A", coordinate: at(7.80), kind: .start),
            PlanPoint(id: "b", label: "B", coordinate: at(7.82), kind: .waypoint, leg: .drawn, drawn: [RoutePoint(coordinate: at(7.81))]),
            PlanPoint(id: "c", label: "C", coordinate: at(7.84), kind: .waypoint, leg: .drawn, drawn: [RoutePoint(coordinate: at(7.83))]),
            PlanPoint(id: "night-1", label: "D", coordinate: at(7.86), kind: .night, night: 1, leg: .drawn,
                      drawn: [RoutePoint(coordinate: at(7.85))]),
            PlanPoint(id: "finish", label: "E", coordinate: at(7.90), kind: .finish, leg: .transfer),
        ], routeOrder: ["b", "c", "night-1"])
        let source = PlannerTestSource()
        let model = PlannerModel(plan: plan, service: source)
        await model.calculateRoute()
        #expect(await source.requests.isEmpty)

        let moved = Coordinate(latitude: 47.91, longitude: 7.84)
        model.movePoint(id: "c", to: moved)
        await model.calculateRoute()
        #expect(await source.requests == [[at(7.82), moved, at(7.86)]])
        #expect(model.exportPlan().routePoints.map(\.leg) == [nil, .drawn, nil, nil, .transfer])
        #expect(model.points[2].place.name == PlannerModel.mapPointName && model.points[2].place.kind == .town)

        model.movePoint(id: "night-1", to: Coordinate(latitude: 47.91, longitude: 7.87))
        #expect(model.exportPlan().routePoints.map(\.leg) == [nil, .drawn, nil, nil, .transfer], "a moved transfer stays one")
        model.undo(); model.undo()
        #expect(model.points.map(\.place.coordinate) == [7.80, 7.82, 7.84, 7.86, 7.90].map(at))
    }
}

@MainActor @Test func theSignedRoutesFollowTheActivityUntilTheRiderTakesThemOff() throws {
    let name = "layers-\(UUID().uuidString)", store = try #require(UserDefaults(suiteName: name))
    defer { store.removePersistentDomain(forName: name) }
    let layers = MapLayers(store: store)
    let networks = RouteActivity.allCases.map { activity -> RouteNetwork in layers.follow(activity); return layers.network }
    #expect(networks == [.cycling, .cycling, .mtb, .cycling, .hiking])
    layers.network = .none
    layers.follow(.mtb)
    #expect(layers.network == .none && MapLayers(store: store).network == .none)
}

private actor PlannerTestSource: PlannerDataSource {
    /// The points and turnarounds of each route request.
    var requests: [[Coordinate]] = []
    var turnarounds: [[Int]] = []
    func release() async throws -> PlannerRelease { testRelease }
    func profiles(release: PlannerRelease) -> [String]? { ["gravel", "gravel/less-climbing", "mtb", "road", "touring"] }
    func route(points: [Coordinate], turnarounds: [Int], activity: RouteActivity, preference: RoutePreference, release: PlannerRelease) async throws -> PlannedPath {
        requests.append(points)
        self.turnarounds.append(turnarounds)
        let samples = points.map { RoutePoint(coordinate: $0, elevationMeters: 300) }
        let length = MeasuredLine(routePoints: samples).length
        let elapsed = MeasuredLine(routePoints: samples).vertices.map { $0.distance / 4 }
        return PlannedPath(points: samples, distance: length, ascent: 0, seconds: length / 4,
                           pointIndices: Array(points.indices), elapsed: elapsed)
    }
    func search(_ query: PlannerSearchQuery, release: PlannerRelease) async throws -> [PlannerPlace] { [] }
}

private actor ControlledPlannerSource: PlannerDataSource {
    private var requests: [[Coordinate]] = []
    private var replies: [Int: CheckedContinuation<PlannedPath, any Error>] = [:]
    private var waiters: [(Int, CheckedContinuation<Void, Never>)] = []
    func release() async throws -> PlannerRelease { testRelease }
    func route(points: [Coordinate], turnarounds: [Int], activity: RouteActivity, preference: RoutePreference, release: PlannerRelease) async throws -> PlannedPath {
        try await withCheckedThrowingContinuation { continuation in
            let index = requests.count
            requests.append(points); replies[index] = continuation
            for waiter in waiters where requests.count >= waiter.0 { waiter.1.resume() }
            waiters.removeAll { requests.count >= $0.0 }
        }
    }
    func waitForRequest(_ count: Int) async {
        if requests.count >= count { return }
        await withCheckedContinuation { waiters.append((count, $0)) }
    }
    func finish(_ index: Int, fail: Bool = false) {
        guard let reply = replies.removeValue(forKey: index) else { return }
        if fail { reply.resume(throwing: PlannerFailure.noRoad); return }
        let points = requests[index].map { RoutePoint(coordinate: $0) }
        reply.resume(returning: PlannedPath(points: points, distance: 1000, ascent: 0, seconds: Double(index),
                                           pointIndices: Array(points.indices), elapsed: [0,Double(index)]))
    }
    func search(_ query: PlannerSearchQuery, release: PlannerRelease) async throws -> [PlannerPlace] { [] }
}

let testRelease: PlannerRelease = try! JSONDecoder().decode(PlannerRelease.self, from: Data("""
{"id":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","region":"test","bounds":[7,47,9,49],"basemap":"https://test/basemap.json","places":"https://test/places.json","glyphs":"https://test/fonts/{fontstack}/{range}.pbf","sprites":"https://test/sprites","terrain":"https://test/{z}/{x}/{y}.webp","terrain_attribution":"Terrain","search":"https://test/search","routing":"https://test/routing","manifest":"https://test/manifest.json","overlays":"https://test/overlays.json"}
""".utf8))

/// A climb of 100 m on a paved road, then 40 m down on gravel.
private struct SurfaceSource: PlannerDataSource {
    func release() async throws -> PlannerRelease { testRelease }
    func route(points: [Coordinate], turnarounds: [Int], activity: RouteActivity, preference: RoutePreference, release: PlannerRelease) async throws -> PlannedPath {
        let top = Coordinate(latitude: (points[0].latitude + points[1].latitude) / 2, longitude: (points[0].longitude + points[1].longitude) / 2)
        let line = [RoutePoint(coordinate: points[0], elevationMeters: 300), RoutePoint(coordinate: top, elevationMeters: 400), RoutePoint(coordinate: points[1], elevationMeters: 360)]
        return PlannedPath(points: line, distance: MeasuredLine(routePoints: line).length, ascent: 100, seconds: 900, pointIndices: [0, 2], elapsed: [0, 600, 900],
                           surfaces: [.paved, .gravel])
    }
    func search(_ query: PlannerSearchQuery, release: PlannerRelease) async throws -> [PlannerPlace] { [] }
}
