import Foundation
import OBCDomain
import Testing
@testable import OBCUI

struct RecordRideTests {
    private let start = Date(timeIntervalSince1970: 1_800_000_000)
    /// `meters` north of a place, `seconds` after the start.
    private func fix(_ meters: Double, _ seconds: Double, height: Double? = nil, accuracy: Double = 5, speed: Double? = 5) -> RideFix {
        RideFix(time: start + seconds, latitude: 46.9 + meters / 111_320, longitude: 8.2, accuracy: accuracy, elevation: height, speed: speed)
    }
    private func recording(route: String? = nil) -> RideRecording { RideRecording(id: "ride", start: start, activity: .touring, route: route) }

    @Test func onlySharpNewPositionsOnTheMoveCount() {
        var ride = recording()
        // From before the start, not sharp, no position at all; then the first one that counts.
        #expect([fix(0, -3), fix(0, 1, accuracy: 80), fix(0, 1, accuracy: -1), fix(0, 2)].map { ride.add($0) } == [false, false, false, true])
        // Too close to the last one, a phone that wanders while it stands still, on the move, and older than the last one.
        #expect([fix(3, 3), fix(15, 4, speed: 0), fix(15, 5, speed: 5), fix(40, 4)].map { ride.add($0) } == [false, false, true, false])
        // One without a speed can stand still.
        #expect([fix(30, 6, speed: nil), fix(36, 7, speed: nil)].map { ride.add($0) } == [false, true])
        #expect(ride.points.count == 3)
        #expect(abs(ride.distance - 36) < 0.1)
    }

    @Test func aStopIsNotOnTheMove() {
        var ride = recording()
        for step in 0...10 { _ = ride.add(fix(Double(step) * 10, Double(step) * 2)) }
        _ = ride.add(fix(110, 620)); _ = ride.add(fix(120, 622))
        #expect(ride.moving == 22)
        #expect(abs(ride.average - 120 / 22) < 0.01)
    }

    @Test func aPauseLeavesAGap() {
        var ride = recording()
        _ = ride.add(fix(0, 0)); _ = ride.add(fix(100, 10))
        ride.pause()
        #expect(ride.isPaused)
        // During the pause, and one of the pause that comes late. The first one after the pause counts even at the same place.
        let paused = ride.add(fix(300, 60))
        ride.resume(start + 610)
        #expect([paused] + [fix(500, 605), fix(100, 612), fix(200, 622)].map { ride.add($0) } == [false, false, true, true])
        #expect(ride.points.map(\.segmentStart) == [false, false, true, false])
        #expect(abs(ride.distance - 200) < 0.5)
        #expect(ride.moving == 20)
    }

    @Test func theSavedRideHasTheFiguresOfTheScreen() {
        var ride = recording()
        for step in 0...20 { _ = ride.add(fix(Double(step) * 50, Double(step) * 10, height: 500 + Double(min(step, 20 - step)) * 10)) }
        let saved = ride.ride(named: "Sarnen")
        #expect(saved.summary.climbMeters == 100 && saved.summary.descentMeters == 100)
        #expect(saved.summary.distanceMeters == ride.distance && saved.summary.movingTime == 200)
        #expect(saved.summary.activity == .touring && saved.summary.date == start && saved.points == ride.points)
    }

    @Test func aRideOutlivesTheApp() throws {
        let log = RideLog(file: FileManager.default.temporaryDirectory.appending(path: UUID().uuidString).appending(path: "ride.log"))
        defer { log.clear() }
        var ride = recording(route: "r1")
        try log.append(.start(id: "ride", at: start, activity: .touring, route: "r1"))
        for fix in [fix(0, 0, height: 500), fix(100, 10, height: 510)] where ride.add(fix) { try log.append(.fix(fix)) }
        ride.pause(); try log.append(.pause)
        ride.resume(start + 70); try log.append(.resume(start + 70))
        for fix in [fix(200, 72), fix(300, 82)] where ride.add(fix) { try log.append(.fix(fix)) }
        // Another route, and none at all.
        ride.follow(nil); try log.append(.route(nil))
        ride.follow("r2"); try log.append(.route("r2"))
        _ = ride.add(fix(400, 92)); try log.append(.fix(fix(400, 92)))
        // The phone went off in the middle of a line.
        let end = try FileHandle(forWritingTo: log.file)
        try end.seekToEnd(); try end.write(contentsOf: Data("\n{\"fix\":{\"_0\":{\"ti".utf8)); try end.close()
        // There is no pause in the log, and the way in the meantime is no part of the ride.
        let distance = ride.distance
        ride.resume(start + 900); try log.append(.resume(start + 900))
        for fix in [fix(5000, 902), fix(5100, 912)] where ride.add(fix) { try log.append(.fix(fix)) }

        ride.pause()
        #expect(RideRecording(log.read()) == ride)
        #expect(RideRecording(log.read())?.route == "r2")
        #expect(ride.points.count == 7 && abs(ride.distance - distance - 100) < 0.5)
        log.clear()
        #expect(RideRecording(log.read()) == nil)
    }

    @MainActor @Test func theTimeCountsSecondsInTheFirstHour() {
        var ride = recording()
        for step in 0...10 { _ = ride.add(fix(Double(step) * 100, Double(step) * 60)) }
        #expect([Figure.moving(ride).value, Figure.moving(ride).unit] == ["10:00", "min"])
        for step in 11...75 { _ = ride.add(fix(Double(step) * 100, Double(step) * 60)) }
        #expect([Figure.moving(ride).value, Figure.moving(ride).unit] == ["1:15", "h"])
    }

    @Test func aRideWithoutHeightsHasNoHighestPlace() {
        var flat = recording(), hill = recording()
        for step in 0...3 { _ = flat.add(fix(Double(step) * 50, Double(step) * 10)); _ = hill.add(fix(Double(step) * 50, Double(step) * 10, height: 500 + Double(step))) }
        #expect(flat.highest == nil && hill.highest == 503)
    }

    @Test func aRideIsNamedAfterItsRouteItsPlacesOrTheDay() {
        var calendar = Calendar(identifier: .gregorian); calendar.timeZone = TimeZone(identifier: "UTC")!
        let ride = RideRecording(id: "ride", start: Date(timeIntervalSince1970: 8 * 3600), activity: .hiking, route: nil)
        #expect(ride.name(route: "Brünig", from: "Sarnen", to: "Lungern", calendar: calendar) == "Brünig")
        #expect(ride.name(route: nil, from: "Sarnen", to: "Lungern", calendar: calendar) == "Sarnen → Lungern")
        #expect(ride.name(route: nil, from: "Sarnen", to: "Sarnen", calendar: calendar) == "Sarnen")
        #expect(ride.name(route: nil, from: nil, to: "Lungern", calendar: calendar) == "Lungern")
        #expect(ride.name(route: nil, from: nil, to: nil, calendar: calendar) == "Morning hike")
    }
}

struct RecordProgressTests {
    private func at(_ north: Double, _ east: Double = 0) -> Coordinate {
        Coordinate(latitude: 46.9 + north / 111_320, longitude: 8.2 + east / (111_320 * cos(46.9 * .pi / 180)))
    }

    @Test func whatIsLeftGetsLessAlongTheRoute() {
        let line = MeasuredLine(coordinates: (0...20).map { at(Double($0) * 100) }, elevations: (0...20).map { Double($0) * 10 })
        var progress = RouteProgress(line, climb: 240)
        #expect(progress.toGo == line.length && abs(progress.climbLeft - 240) < 1)
        progress.move(to: at(500, 10))
        #expect(abs(progress.toGo - 1500) < 2 && abs(progress.climbLeft - 180) < 1 && progress.off == nil)
    }

    @Test func offTheRouteTheLastPlaceStays() {
        var progress = RouteProgress(MeasuredLine(coordinates: [at(0), at(5000)]), climb: 0)
        progress.move(to: at(1000))
        progress.move(to: at(1200, 300))
        #expect(abs((progress.off ?? 0) - 300) < 3 && abs(progress.along - 1000) < 2)
        // A shortcut comes back to the route far from where it left.
        progress.move(to: at(4000, 5))
        #expect(progress.off == nil && abs(progress.along - 4000) < 3)
    }

    @Test func aRouteTakenOnTheWayGoesOnFromItsNearestPlace() {
        var progress = RouteProgress(MeasuredLine(coordinates: [at(0), at(5000)]), climb: 0)
        progress.join(at: at(3000, 300))
        #expect(abs(progress.along - 3000) < 2 && abs((progress.off ?? 0) - 300) < 3)
    }

    /// The way back has the same places as the way out, so only the direction tells them apart.
    @Test(arguments: [0.0, 5]) func aTurnAtTheEndOfARoadGoesOnToTheWayBack(noise: Double) {
        let out = (0...30).map { at(Double($0) * 100) }
        var progress = RouteProgress(MeasuredLine(coordinates: out + out.dropLast().reversed()), climb: 0)
        func ride(_ stretch: StrideThrough<Double>) {
            for (step, north) in stretch.enumerated() { progress.move(to: at(north + (step % 3 == 0 ? noise : -noise), step % 2 == 0 ? noise : -noise)) }
        }
        ride(stride(from: 0, through: 3000, by: 12))
        #expect(abs(progress.along - 3000) < 25)
        ride(stride(from: 3000, through: 2000, by: -12))
        #expect(abs(progress.along - 4000) < 25)
        // A rider who turns around early is on the way back too.
        progress = RouteProgress(progress.line, climb: 0)
        ride(stride(from: 0, through: 1500, by: 12)); ride(stride(from: 1500, through: 500, by: -12))
        #expect(abs(progress.along - 5500) < 25)
        // One who comes to the road in its middle and first goes to the start is then on the way out.
        progress = RouteProgress(progress.line, climb: 0)
        for east in stride(from: 300.0, through: 0, by: -12) { progress.move(to: at(1500, east)) }
        ride(stride(from: 1500, through: 0, by: -12)); ride(stride(from: 0, through: 1000, by: 12))
        #expect(abs(progress.along - 1000) < 25)
    }

    @Test func theWayBackOverTheSameRoadIsNotTheWayOut() {
        var progress = RouteProgress(MeasuredLine(coordinates: [at(0), at(3000), at(0, 5)]), climb: 0)
        for north in stride(from: 0.0, through: 1000, by: 100) { progress.move(to: at(north)) }
        #expect(abs(progress.along - 1000) < 5)
        for north in stride(from: 1100.0, through: 3000, by: 100) { progress.move(to: at(north)) }
        for north in stride(from: 2900.0, through: 1000, by: -100) { progress.move(to: at(north, 5)) }
        #expect(abs(progress.along - 5000) < 10)
    }

    @Test func aRouteIsRiddenAsItWasPlanned() {
        let planned = { PlannedRouteRecord(points: [], bikeType: .touring, plan: $0) }
        #expect(planned(PlannerPlan(points: [], bike: "hiking", routeOrder: [])).activity == .hiking)
        #expect(planned(nil).activity == .touring)
    }
    @Test func theRouteWithTheNearestStartIsFirst() {
        func route(_ name: String, _ north: Double) -> PlannedRouteRecord {
            let points = [at(north), at(north + 500)].map { RoutePoint(coordinate: $0) }
            return PlannedRouteRecord(name, name: name, points: points)
        }
        let routes = [route("far", 9000), route("near", 300), route("middle", 2000)]
        #expect(routes.nearest(to: at(0)).map(\.summary.name) == ["near", "middle", "far"])
        #expect(routes.nearest(to: nil).map(\.summary.name) == ["far", "near", "middle"])
    }
}
