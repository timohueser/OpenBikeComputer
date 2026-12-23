import Foundation
import OBCDomain

/// The ride that Home shows large: the latest one, as long as it is recent.
enum LastRide {
    static let days = 28

    static func of(_ rides: [RideSummary], now: Date, calendar: Calendar) -> RideSummary? {
        rides.max { $0.date < $1.date }.flatMap { days(since: $0.date, now: now, calendar: calendar) <= days ? $0 : nil }
    }

    static func ago(_ date: Date, now: Date, calendar: Calendar) -> String {
        switch days(since: date, now: now, calendar: calendar) {
        case ...0: "today"
        case 1: "yesterday"
        case let days: "\(days) days ago"
        }
    }

    private static func days(since date: Date, now: Date, calendar: Calendar) -> Int {
        calendar.dateComponents([.day], from: calendar.startOfDay(for: date), to: calendar.startOfDay(for: now)).day ?? 0
    }
}
