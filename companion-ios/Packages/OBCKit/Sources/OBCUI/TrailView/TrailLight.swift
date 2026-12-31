import Foundation

/// The day, the hour and the weather of a view.
struct TrailLight: Codable, Equatable {
    enum Weather: String, Codable, CaseIterable {
        case sunny, cloudy, rainy
        var name: String { rawValue.capitalized }
        var glyph: Glyph { switch self { case .sunny: .sun; case .cloudy: .weather; case .rainy: .rain } }
    }

    /// YYYY-MM-DD
    private(set) var date: String
    /// HH:MM
    private(set) var time: String
    var weather: Weather

    init(day: Date, minute: Int, weather: Weather = .sunny) {
        date = Self.format.string(from: day)
        time = Self.clock(minute)
        self.weather = weather
    }

    /// The start of the day in UTC.
    var day: Date {
        get { Self.format.date(from: date) ?? .distantPast }
        set { date = Self.format.string(from: newValue) }
    }
    var minute: Int {
        get { let parts = time.split(separator: ":").compactMap { Int($0) }; return parts.count > 1 ? parts[0] * 60 + parts[1] : 0 }
        set { time = Self.clock(newValue) }
    }

    /// The same day of another month, or its last day.
    mutating func skip(months: Int) { day = Self.calendar.date(byAdding: .month, value: months, to: day) ?? day }
    mutating func skip(days: Int) { day = Self.calendar.date(byAdding: .day, value: days, to: day) ?? day }

    /// Six weeks from a Monday, with nil for the days of other months.
    static func weeks(ofMonthWith day: Date) -> [Date?] {
        guard let month = calendar.dateInterval(of: .month, for: day), let count = calendar.range(of: .day, in: .month, for: day)?.count else { return [] }
        let lead = (calendar.component(.weekday, from: month.start) + 5) % 7
        return (0..<42).map { cell in (lead..<lead + count).contains(cell) ? calendar.date(byAdding: .day, value: cell - lead, to: month.start) : nil }
    }

    /// "22 December", or with the year.
    static func words(_ day: Date, year: Bool = false) -> String {
        let style = Date.FormatStyle(locale: Locale(identifier: "en_GB"), calendar: calendar, timeZone: calendar.timeZone).day().month(.wide)
        return day.formatted(year ? style.year() : style)
    }
    static func month(_ day: Date) -> String {
        day.formatted(Date.FormatStyle(locale: Locale(identifier: "en_GB"), calendar: calendar, timeZone: calendar.timeZone).month(.wide).year())
    }
    /// The day of the rider's own calendar.
    static func today(_ now: Date = .now) -> Date {
        calendar.date(from: Calendar.current.dateComponents([.year, .month, .day], from: now)) ?? now
    }
    static func clock(_ minute: Int) -> String { String(format: "%02d:%02d", minute / 60, minute % 60) }

    static let calendar: Calendar = {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: 0)!
        return calendar
    }()
    private static let format: DateFormatter = {
        let format = DateFormatter()
        format.calendar = calendar; format.timeZone = calendar.timeZone; format.locale = Locale(identifier: "en_US_POSIX"); format.dateFormat = "yyyy-MM-dd"
        return format
    }()
}
