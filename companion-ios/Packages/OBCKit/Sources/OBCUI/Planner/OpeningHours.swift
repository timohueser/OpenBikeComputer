import Foundation

/// The week of an OpenStreetMap `opening_hours` value of the common shape: rules of a day set (`Mo-Fr`, `Sa,Su,PH`, none for
/// every day) and time ranges (`08:00-12:00,16:00-20:00`, or `off`), or `24/7`. After a `;` a rule replaces the earlier hours
/// of its days, after a `,` it adds to them. A day that no rule names is closed.
/// A value of any other shape has no week, so the app shows its text and does not guess.
struct OpeningHours: Equatable {
    /// Minutes from the start of the day. A range past midnight ends after 24:00.
    struct Range: Equatable {
        var from: Int, to: Int
        var text: String { to - from == OpeningHours.day ? "Open 24 hours" : "\(OpeningHours.clock(from))–\(OpeningHours.clock(to))" }
    }
    enum State: Equatable {
        /// `until` is nil for a place that never closes.
        case open(until: String?)
        /// `opens` is nil for a place with no hours at all.
        case closed(opens: String?)
        var isOpen: Bool { if case .open = self { true } else { false } }
    }
    /// Days with the same hours. The hours are empty when it is closed.
    struct Row: Equatable { let days: String; let hours: [String]; let isToday: Bool }

    fileprivate static let day = 24 * 60
    private static let names = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su", "PH"]
    static let shortNames = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]

    /// Monday first.
    private var week: [[Range]] = Array(repeating: [], count: 7)
    private var holidays: [Range]?

    init?(_ spec: String) {
        let text = spec.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty else { return nil }
        // A comma stands between two rules when a day follows the hours before it.
        let marked = text.replacing(/([\d]|off|closed)\s*,\s*(?=[A-Z])/) { "\($0.output.1)+" }
        for part in marked.split(separator: ";") {
            for (index, rule) in part.split(separator: "+").enumerated() {
                let rule = rule.trimmingCharacters(in: .whitespaces)
                if rule.isEmpty { continue }
                guard let (days, ranges) = Self.parse(rule) else { return nil }
                for day in days {
                    let before = index > 0 ? (day == 7 ? holidays ?? [] : week[day]) : []
                    let hours = ranges.isEmpty ? [] : Self.joined(before + ranges)
                    if day == 7 { holidays = hours } else { week[day] = hours }
                }
            }
        }
    }

    func state(at date: Date = Date(), calendar: Calendar = .current) -> State {
        let today = Self.weekday(date, calendar), minute = calendar.component(.hour, from: date) * 60 + calendar.component(.minute, from: date)
        if week.allSatisfy({ $0.contains { $0.to - $0.from == Self.day } }) { return .open(until: nil) }
        let running = week[today].first { $0.from <= minute && minute < $0.to } ?? week[(today + 6) % 7].first { minute + Self.day < $0.to }
        if let running { return .open(until: Self.clock(running.to)) }
        if let next = week[today].map(\.from).filter({ $0 > minute }).min() { return .closed(opens: Self.clock(next)) }
        for ahead in 1...7 {
            let day = (today + ahead) % 7
            if let next = week[day].map(\.from).min() { return .closed(opens: "\(ahead == 1 ? "tomorrow" : Self.shortNames[day]) \(Self.clock(next))") }
        }
        return .closed(opens: nil)
    }

    /// The days that follow each other with the same hours are one row, and the public holidays are the last.
    func rows(at date: Date = Date(), calendar: Calendar = .current) -> [Row] {
        let today = Self.weekday(date, calendar)
        var groups: [ClosedRange<Int>] = []
        for day in week.indices {
            if let last = groups.last, week[last.lowerBound] == week[day] { groups[groups.count - 1] = last.lowerBound...day } else { groups.append(day...day) }
        }
        let rows = groups.map { days in
            Row(days: days.count == 7 ? "Every day" : days.count == 1 ? Self.shortNames[days.lowerBound] : "\(Self.shortNames[days.lowerBound])–\(Self.shortNames[days.upperBound])",
                hours: week[days.lowerBound].map(\.text), isToday: days.contains(today))
        }
        return rows + (holidays.map { [Row(days: "Public holidays", hours: $0.map(\.text), isToday: false)] } ?? [])
    }

    /// The calendar starts the week on Sunday with 1, the value on Monday.
    private static func weekday(_ date: Date, _ calendar: Calendar) -> Int { (calendar.component(.weekday, from: date) + 5) % 7 }
    fileprivate static func clock(_ minutes: Int) -> String { minutes == day ? "24:00" : String(format: "%02d:%02d", minutes % day / 60, minutes % 60) }

    /// The hours in order, those that meet as one.
    private static func joined(_ ranges: [Range]) -> [Range] {
        ranges.sorted { $0.from < $1.from }.reduce(into: []) { all, next in
            if let last = all.last, next.from <= last.to { all[all.count - 1].to = max(last.to, next.to) } else { all.append(next) }
        }
    }

    private static func parse(_ rule: String) -> (days: [Int], ranges: [Range])? {
        if rule == "24/7" { return (Array(0..<7), [Range(from: 0, to: day)]) }
        guard let match = rule.wholeMatch(of: /(?:((?:[A-Z][a-zH])(?:\s*[-,]\s*[A-Z][a-zH])*)\s+)?(off|closed|[\d:,\-\s]+)/) else { return nil }
        guard let named = match.output.1.map({ parseDays(String($0)) }) ?? Array(0..<7) else { return nil }
        let times = match.output.2
        if times == "off" || times == "closed" { return (named, []) }
        var ranges: [Range] = []
        for part in times.split(separator: ",") {
            let ends = part.split(separator: "-").map { minutes($0.trimmingCharacters(in: .whitespaces)) }
            guard ends.count == 2, let from = ends[0], let to = ends[1] else { return nil }
            ranges.append(Range(from: from, to: to > from ? to : to + day))
        }
        return ranges.isEmpty ? nil : (named, ranges)
    }

    private static func parseDays(_ text: String) -> [Int]? {
        var days: [Int] = []
        for group in text.split(separator: ",") {
            let ends = group.split(separator: "-").map { names.firstIndex(of: $0.trimmingCharacters(in: .whitespaces)) }
            guard let first = ends.first ?? nil, let last = ends.last ?? nil, ends.count <= 2 else { return nil }
            if ends.count == 1 { days.append(first); continue }
            guard first < 7, last < 7 else { return nil }
            days += (0...(last - first + 7) % 7).map { (first + $0) % 7 }
        }
        return days
    }

    private static func minutes(_ text: String) -> Int? {
        let parts = text.split(separator: ":")
        guard parts.count == 2, let hour = Int(parts[0]), let minute = Int(parts[1]), (0...24).contains(hour), (0..<60).contains(minute) else { return nil }
        return hour * 60 + minute
    }
}
