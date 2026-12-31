#if DEBUG
import Foundation
import Testing
@testable import OBCUI

struct OpeningHoursTests {
    private let calendar = Calendar(identifier: .gregorian)
    /// 2026-10-02 is a Friday.
    private func october(_ day: Int, _ hour: Int) -> Date {
        calendar.date(from: DateComponents(year: 2026, month: 10, day: day, hour: hour))!
    }
    private func state(_ spec: String, _ date: Date) -> OpeningHours.State? { OpeningHours(spec)?.state(at: date, calendar: calendar) }
    private func rows(_ spec: String, _ date: Date) -> [String]? {
        OpeningHours(spec)?.rows(at: date, calendar: calendar).map { "\($0.isToday ? "*" : "")\($0.days) \($0.hours.isEmpty ? "Closed" : $0.hours.joined(separator: " "))" }
    }

    @Test func theStateSaysWhenItChanges() {
        let spec = "Mo-Fr 08:00-12:00,14:00-18:00; Sa 08:00-16:00; Su off"
        #expect(state(spec, october(2, 9)) == .open(until: "12:00"))
        #expect(state(spec, october(2, 13)) == .closed(opens: "14:00"))
        #expect(state(spec, october(2, 20)) == .closed(opens: "tomorrow 08:00"))
        #expect(state(spec, october(3, 17)) == .closed(opens: "Mon 08:00"))
        #expect(state("24/7", october(4, 3)) == .open(until: nil))
        #expect(state("Mo-Su off", october(4, 3)) == .closed(opens: nil))
    }

    @Test func timeAfterMidnightBelongsToTheNextDay() {
        let weekend = "Sa-Mo 22:00-02:00"
        #expect(state(weekend, october(3, 1)) == .closed(opens: "22:00"))
        #expect(state(weekend, october(3, 23)) == .open(until: "02:00"))
        #expect(state(weekend, october(6, 1)) == .open(until: "02:00"))
        #expect(state(weekend, october(6, 3)) == .closed(opens: "Sat 22:00"))
    }

    @Test func daysWithTheSameHoursAreOneRow() {
        #expect(rows("Mo-Fr 08:00-20:00, Sa 08:00-18:00; PH off", october(2, 9)) == ["*Mon–Fri 08:00–20:00", "Sat 08:00–18:00", "Sun Closed", "Public holidays Closed"])
        #expect(rows("Mo, Tu, Th, Fr 07:00-12:00, 14:00-18:30; Su,PH 08:00-12:00", october(4, 9))
            == ["Mon–Tue 07:00–12:00 14:00–18:30", "Wed Closed", "Thu–Fri 07:00–12:00 14:00–18:30", "Sat Closed", "*Sun 08:00–12:00", "Public holidays 08:00–12:00"])
        #expect(rows("08:00-24:00", october(2, 9)) == ["*Every day 08:00–24:00"])
        #expect(rows("24/7", october(2, 9)) == ["*Every day Open 24 hours"])
    }

    @Test func aSemicolonReplacesHoursAndACommaAddsToThem() {
        #expect(rows("Mo-Su 09:00-18:00; Fr 10:00-20:00; Sa,Su closed", october(2, 9)) == ["Mon–Thu 09:00–18:00", "*Fri 10:00–20:00", "Sat–Sun Closed"])
        #expect(rows("Mo-Su 09:00-12:00, Fr 11:00-20:00", october(2, 9)) == ["Mon–Thu 09:00–12:00", "*Fri 09:00–20:00", "Sat–Sun 09:00–12:00"])
    }

    @Test func otherShapesHaveNoWeek() {
        for spec in ["", "sunrise-sunset", "Apr-Oct: Mo-Fr 09:00-17:00", "Mo-Fr 09:00", "SH 10:00-12:00", "Mo-Fr 18:00+", "by appointment", "Mo[1] 10:00-12:00"] {
            #expect(OpeningHours(spec) == nil, "\(spec)")
        }
    }
}
#endif
