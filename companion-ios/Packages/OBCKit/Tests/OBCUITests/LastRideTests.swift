import Foundation
import OBCDomain
import Testing
@testable import OBCUI

struct LastRideTests {
    private let calendar = { var calendar = Calendar(identifier: .gregorian); calendar.timeZone = TimeZone(identifier: "Europe/Zurich")!; return calendar }()
    private func at(_ month: Int, _ day: Int, _ hour: Int) -> Date { calendar.date(from: DateComponents(year: 2026, month: month, day: day, hour: hour))! }
    private func ride(_ name: String, _ date: Date) -> RideSummary {
        RideSummary(id: RideID(name), name: name, date: date, distanceMeters: 1000, movingTime: 600, climbMeters: 10)
    }

    @Test func theLatestRideShowsForFourWeeks() {
        let rides = [ride("old", at(11, 1, 9)), ride("latest", at(11, 24, 23)), ride("older", at(10, 1, 9))]
        #expect(LastRide.of(rides, now: at(12, 22, 1), calendar: calendar)?.name == "latest")
        #expect(LastRide.of(rides, now: at(12, 23, 1), calendar: calendar) == nil)
        #expect(LastRide.of([], now: at(12, 22, 1), calendar: calendar) == nil)
    }

    @Test func aDayEndsAtMidnight() {
        #expect(LastRide.ago(at(12, 22, 1), now: at(12, 22, 23), calendar: calendar) == "today")
        #expect(LastRide.ago(at(12, 21, 23), now: at(12, 22, 1), calendar: calendar) == "yesterday")
        #expect(LastRide.ago(at(12, 18, 9), now: at(12, 22, 8), calendar: calendar) == "4 days ago")
    }
}
