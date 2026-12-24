import Foundation
import OBCDomain
import OBCTransport
import Testing
@testable import OBCUI

/// The lists of the routes and the rides: the months, the words of a search and the orders.
struct RoutesTests {
    private static let calendar: Calendar = { var calendar = Calendar(identifier: .gregorian); calendar.timeZone = TimeZone(identifier: "Europe/Zurich")!; return calendar }()
    private func day(_ year: Int, _ month: Int, _ day: Int) -> Date { Self.calendar.date(from: DateComponents(year: year, month: month, day: day, hour: 10))! }
    private func ride(_ name: String, _ date: Date, km: Double = 10, _ activity: RouteActivity = .gravel) -> RideSummary {
        RideSummary(id: RideID(name), name: name, date: date, distanceMeters: km * 1000, activity: activity)
    }
    private func route(_ name: String, km: Double = 10, climb: Double = 100, at: Coordinate = .init(latitude: 47, longitude: 8), activity: RouteActivity = .gravel) -> SavedRoute {
        PlannedRouteRecord(summary: RouteSummary(id: RouteID(name), name: name, distanceMeters: km * 1000, elevationGainMeters: climb, pointCount: 2),
                           route: RouteGeometry(name: name, points: [RoutePoint(coordinate: at), RoutePoint(coordinate: .init(latitude: at.latitude + 0.1, longitude: at.longitude))]),
                           bikeType: activity.bikeType ?? .touring).saved
    }

    // MARK: Months

    @Test func theRidesStandInTheirMonthTheNewestFirst() {
        let rides = [ride("a", day(2025, 12, 31)), ride("b", day(2026, 1, 1)), ride("c", day(2026, 7, 3)), ride("d", day(2026, 7, 20))]
        let months = RideMonths(rides, calendar: Self.calendar)
        #expect(months.months.map { [$0.year, $0.number] } == [[2026, 7], [2026, 1], [2025, 12]])
        #expect(months.months[0].rides.map(\.name) == ["d", "c"])
        #expect(months.years == [2026, 2025])
        #expect(months.year(2026).map { $0?.rides.count ?? 0 } == [1, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0])
        #expect(months.undated.isEmpty)
    }
    @Test func aRideWithoutADayStandsInNoMonth() {
        let months = RideMonths([ride("a", Date(timeIntervalSince1970: 400)), ride("b", day(2026, 5, 1))], calendar: Self.calendar)
        #expect(months.months.map(\.rides.count) == [1])
        #expect(months.undated.map(\.name) == ["a"])
    }
    @Test func aMonthAddsNoWalkToTheRides() {
        let month = RideMonths([ride("a", day(2026, 5, 1), km: 30), ride("b", day(2026, 5, 2), km: 8, .hiking)], calendar: Self.calendar).months[0]
        #expect(month.meters(onFoot: false) == 30_000)
        #expect(month.meters(onFoot: true) == 8_000)
    }

    // MARK: Search and order

    @Test(arguments: [("brunig", true), ("BRÜ grim", true), ("july 2026", true), ("jul", true), ("2025", false), ("gravel", true), ("rünig", false), ("", true)])
    func eachWordStartsOneOfTheRide(_ text: String, _ fits: Bool) {
        #expect(NameSearch(text).fits(ride("Over the Brünig and the Grimsel", day(2026, 7, 3)).searchWords) == fits)
    }
    @Test func theNearestRouteComesFirstOnceThePlaceIsKnown() {
        let far = route("far", at: .init(latitude: 46, longitude: 8)), near = route("near", at: .init(latitude: 47, longitude: 8))
        #expect(RouteOrder.nearest.sort([far, near], here: .init(latitude: 47.01, longitude: 8)).map(\.name) == ["near", "far"])
        #expect(RouteOrder.nearest.sort([far, near], here: nil).map(\.name) == ["far", "near"])
    }
    @Test func aNumberInANameCountsAsANumber() {
        #expect(RouteOrder.name.sort([route("Day 10"), route("Day 9"), route("day 2")], here: nil).map(\.name) == ["day 2", "Day 9", "Day 10"])
    }

    // MARK: Filters

    @Test func eachPartOfAFilterHasToFit() {
        var filter = RouteFilter(activities: [.gravel, .touring], length: .init(low: 20_000, high: 60_000))
        #expect(filter.fits(.gravel, meters: 20_000, climb: 0) && filter.fits(.touring, meters: 59_999, climb: 0))
        #expect(!filter.fits(.gravel, meters: 60_000, climb: 0) && !filter.fits(.hiking, meters: 30_000, climb: 0))
        filter = RouteFilter(climb: .init(low: 500), days: .many)
        #expect(filter.fits(.road, meters: 1, climb: 500, days: 12) && !filter.fits(.road, meters: 1, climb: 499, days: 12) && !filter.fits(.road, meters: 1, climb: 500, days: 4))
        #expect(RouteFilter().isEmpty && !filter.isEmpty)
    }
    @Test func aFewLongRoutesDoNotStretchTheScale() {
        let scale = SpanScale(Array(repeating: 12_000, count: 19) + [400_000], unit: 1000, holding: nil)
        #expect(scale.step == 1000)
        #expect(scale.bars[12] == 19 && scale.bars[15] == 1)
        #expect(SpanScale([12_000], unit: 1000, holding: .init(low: 0, high: 60_000)).step == 5000)
    }
    @Test func theEndsOfARangeStayApart() {
        let scale = SpanScale([90_000], unit: 1000, holding: nil), whole = scale.ends(of: nil)
        #expect(scale.step == 10_000 && whole == 0...16 && scale.span(whole) == nil)
        let part = SpanScale.moved(SpanScale.moved(whole, isHigh: false, to: 2), isHigh: true, to: 1)
        #expect(part == 2...3 && scale.span(part) == .init(low: 20_000, high: 30_000) && scale.ends(of: scale.span(part)) == part)
        #expect(SpanScale.moved(part, isHigh: false, to: 9) == 2...3 && SpanScale.moved(part, isHigh: true, to: 40) == 2...16)
    }
    @Test func aRangeInWords() {
        #expect(RouteFilter.Span(high: 20_000).words(unit: 1000, name: "km") == "Under 20 km")
        #expect(RouteFilter.Span(low: 20_000).words(unit: 1000, name: "km") == "20 km or more")
        #expect(RouteFilter.Span(low: 1000, high: 1500).words(unit: 1, name: "m") == "1,000 to 1,500 m")
    }
    @Test func aStopFindsItsRouteAndSaysSo() {
        let at = Coordinate(latitude: 47, longitude: 8)
        let points = [PlanPoint(id: "a", label: "Start", coordinate: at, kind: .start), PlanPoint(id: "b", label: "Grafenort", coordinate: at, kind: .waypoint),
                      PlanPoint(id: "c", label: "Shaping point", coordinate: at, kind: .via), PlanPoint(id: "d", label: "Engelberg", coordinate: at, kind: .finish)]
        let route = PlannedRouteRecord(summary: RouteSummary(id: RouteID("r"), name: "To the monastery", distanceMeters: 1, elevationGainMeters: 1), route: RouteGeometry(points: []),
                                       plan: PlannerPlan(points: points, routeOrder: ["b", "c"])).saved
        #expect(route.places == ["Grafenort", "Engelberg"])
        #expect(NameSearch("graf").fits(route.searchWords) && NameSearch("graf").place(of: route) == "Grafenort")
        #expect(NameSearch("monast").place(of: route) == nil && !NameSearch("shaping").fits(route.searchWords))
    }

    // MARK: A tap on a map with many lines

    private let lines = [MapLine(id: "a", points: [.init(latitude: 47, longitude: 8), .init(latitude: 47, longitude: 9)]),
                         MapLine(id: "b", points: [.init(latitude: 47.001, longitude: 8), .init(latitude: 47.001, longitude: 9)])]

    @Test func aTapTakesTheNearestLineAndTheNextTapTheOneBesideIt() {
        let tap = Coordinate(latitude: 47.0002, longitude: 8.5)
        #expect(lines.choice(at: tap, reach: 200, after: nil) == "a")
        #expect(lines.choice(at: tap, reach: 200, after: "a") == "b")
        #expect(lines.choice(at: tap, reach: 200, after: "b") == "a")
        #expect(lines.choice(at: tap, reach: 10, after: nil) == nil)
    }
    @Test func theCornersHoldAllLines() {
        #expect(lines.corners == [.init(latitude: 47, longitude: 8), .init(latitude: 47.001, longitude: 9)])
        #expect([MapLine]().corners.isEmpty)
    }

    // MARK: Undo

    @MainActor @Test func aDeletedRouteAndADeletedRideComeBack() {
        let store = InMemoryLibraryStore()
        store.saveRide(Ride(summary: ride("Morning", day(2026, 7, 3)), points: []))
        let library = Library(store)
        library.save(PlannedRouteRecord(summary: RouteSummary(id: RouteID("r"), name: "Rigi", distanceMeters: 1, elevationGainMeters: 1, pointCount: 0), route: RouteGeometry(name: "Rigi", points: []), bikeType: .gravel))
        library.delete(RouteID("r"))
        #expect(library.routes.isEmpty && library.notice == "Rigi deleted")
        library.undoDelete()
        #expect(library.routes.map(\.name) == ["Rigi"] && library.deleted == nil)
        library.delete(library.rides[0])
        #expect(library.rides.isEmpty && library.notice == "Morning deleted")
        library.undoDelete()
        #expect(library.rides.map(\.name) == ["Morning"])
    }

    // MARK: GPX

    @Test func aRideWithAPauseHasTwoPartsInItsFile() {
        let start = Date(timeIntervalSince1970: 1_780_000_000)
        let points = [RidePoint(timestamp: start, coordinate: .init(latitude: 47.1, longitude: 8.2), elevationMeters: 500, heartRate: 120, segmentStart: true),
                      RidePoint(timestamp: start.addingTimeInterval(60), coordinate: .init(latitude: 47.2, longitude: 8.3), elevationMeters: nil, segmentStart: true)]
        let text = GPXFile.text(of: points, name: "Up & <down>")
        #expect(text.components(separatedBy: "<trkseg>").count == 3)
        #expect(text.contains("<name>Up &amp; &lt;down&gt;</name>"))
        #expect(text.contains("<trkpt lat=\"47.100000\" lon=\"8.200000\"><ele>500.0</ele><time>2026-05-28T20:26:40Z</time>"))
        #expect(XMLParser(data: Data(text.utf8)).parse())
    }
    @Test func aRouteHasItsNamedPlacesInItsFile() {
        let at = Coordinate(latitude: 47, longitude: 8)
        let route = RouteGeometry(name: "Rigi", points: [RoutePoint(coordinate: at, elevationMeters: 440)], waypoints: [Waypoint(index: 0, name: "Hut", distanceAlongMeters: 0, coordinate: at)])
        let text = GPXFile.text(of: route, name: "Rigi")
        #expect(text.contains("<wpt lat=\"47.000000\" lon=\"8.000000\"><name>Hut</name></wpt>"))
        #expect(XMLParser(data: Data(text.utf8)).parse())
    }
    @Test(arguments: [("Sarnen → Rigi", "Sarnen → Rigi.gpx"), ("a/b:c", "a-b-c.gpx"), ("..", "Route.gpx"), (" .hidden", "hidden.gpx")])
    func theFileHasTheNameOfTheRoute(_ name: String, _ file: String) { #expect(GPXFile.fileName(for: name) == file) }
}
