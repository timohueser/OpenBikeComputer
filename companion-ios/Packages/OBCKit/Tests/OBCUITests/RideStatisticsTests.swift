import Foundation
import OBCDomain
import Testing
@testable import OBCUI

struct RideStatisticsTests {
    private let calendar = { var calendar = Calendar(identifier: .gregorian); calendar.timeZone = TimeZone(identifier: "Europe/Zurich")!; return calendar }()
    private func day(_ year: Int, _ month: Int, _ day: Int, _ hour: Int = 9) -> Date { calendar.date(from: DateComponents(year: year, month: month, day: day, hour: hour))! }
    private func ride(_ name: String, _ date: Date, km: Double, climb: Double = 100, bike: RouteActivity = .road, trip: RideTrip? = nil, isDemo: Bool = false) -> RideSummary {
        RideSummary(id: RideID(name), name: name, date: date, distanceMeters: km * 1000, movingTime: km * 180, climbMeters: climb, activity: bike, trip: trip, isDemo: isDemo)
    }
    private func statistics(_ rides: [RideSummary], _ year: Int?, onFoot: Bool = false) -> RideStatistics { .init(rides, onFoot: onFoot, year: year, now: day(2026, 12, 22), calendar: calendar) }

    @Test func aYearHasTwelveMonthsAndAllYearsHaveNoGap() {
        // The first ride starts in 2024 in Zurich and in 2023 in UTC.
        let rides = [ride("a", day(2024, 1, 1, 0), km: 10), ride("b", day(2026, 3, 5), km: 20), ride("c", day(2026, 3, 9), km: 30), ride("demo", day(2025, 3, 9), km: 99, isDemo: true)]
        let year = statistics(rides, 2026), all = statistics(rides, nil)
        #expect(year.bars.map(\.id) == Array(1...12))
        #expect(year.bars.map(\.totals.rideCount) == [0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0])
        #expect(year.totals.distanceMeters == 50_000)
        #expect(all.bars.map(\.id) == [2024, 2025, 2026])
        #expect(all.bars.map(\.totals.rideCount) == [1, 0, 2])
        #expect(statistics([], nil).bars.map(\.id) == [2026])
        // The clock of the device was not set.
        #expect(statistics(rides + [ride("clock", day(1970, 1, 1), km: 5)], nil).bars.map(\.id) == [2024, 2025, 2026])
    }

    @Test func aKindKeepsItsPlaceInAYearWhereItIsNotTheLargest() {
        let rides = [ride("a", day(2025, 5, 1), km: 90, bike: .touring), ride("b", day(2026, 5, 1), km: 40, bike: .gravel), ride("c", day(2026, 5, 2), km: 10, bike: .touring)]
        let year = statistics(rides, 2026)
        #expect(year.order == [.touring, .gravel])
        #expect(year.kinds.mapValues(\.distanceMeters) == [.gravel: 40_000, .touring: 10_000])
    }

    @Test func aHikeIsInNoTotalOfTheRides() {
        let rides = [ride("ride", day(2026, 5, 1), km: 40), ride("hike", day(2026, 5, 1), km: 12, climb: 900, bike: .hiking)]
        let bike = statistics(rides, 2026), foot = statistics(rides, 2026, onFoot: true)
        #expect(bike.totals.distanceMeters == 40_000 && bike.order == [.road] && bike.steepestDay?.value == 100)
        #expect(foot.totals.distanceMeters == 12_000 && foot.order == [.hiking] && foot.longest?.title == "Longest hike")
    }

    @Test func ofEqualDaysTheLaterOneCounts() {
        let rides = (1...20).map { ride("\($0)", day(2026, 4, $0), km: 10) }
        #expect(statistics(rides, 2026).steepestDay?.name == "20")
    }

    @Test func theLargestValues() {
        let trip = { RideTrip(key: 7, dayIndex: $0, dayCount: 2, name: "Over the pass") }
        let rides = [
            ride("long", day(2026, 6, 1), km: 80, climb: 300),
            ride("up", day(2026, 7, 1, 8), km: 20, climb: 900), ride("down", day(2026, 7, 1, 15), km: 20, climb: 200),
            // The second day of this trip is in the next year.
            ride("day 1", day(2025, 12, 31), km: 60, trip: trip(0)), ride("day 2", day(2026, 1, 1), km: 50, trip: trip(1)),
        ]
        let year = statistics(rides, 2026), all = statistics(rides, nil)
        #expect(year.longest?.name == "long")
        #expect(year.steepestDay?.name == "up" && year.steepestDay?.value == 1_100)
        #expect(year.longestTrip == nil)
        #expect(all.longestTrip?.name == "Over the pass" && all.longestTrip?.value == 110_000)
    }
}
