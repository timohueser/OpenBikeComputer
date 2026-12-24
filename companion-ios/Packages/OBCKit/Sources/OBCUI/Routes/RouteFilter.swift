import Foundation
import OBCDomain

/// What the rider asks of the routes or the rides in a list. Each part that is set has to fit.
struct RouteFilter: Equatable {
    /// From `low` to below `high`, in metres.
    struct Span: Equatable {
        var low = 0.0
        var high = Double.infinity
        /// "Under 20 km", "20 km or more" or "20 to 60 km".
        func words(unit: Double, name: String) -> String {
            func number(_ meters: Double) -> String { (meters / unit).formatted(.number.precision(.fractionLength(0)).locale(Locale(identifier: "en_US"))) }
            return low <= 0 ? "Under \(number(high)) \(name)" : high == .infinity ? "\(number(low)) \(name) or more" : "\(number(low)) to \(number(high)) \(name)"
        }
    }
    enum Days: String, CaseIterable {
        case one = "1 day", few = "2 to 4 days", many = "5 or more"
        var counts: ClosedRange<Int> { switch self { case .one: 1...1; case .few: 2...4; case .many: 5...Int.max } }
    }

    var activities: Set<RouteActivity> = []
    var length: Span?
    var climb: Span?
    var days: Days?

    var isEmpty: Bool { self == Self() }
    func fits(_ activity: RouteActivity, meters: Double, climb up: Double, days count: Int = 1) -> Bool {
        (activities.isEmpty || activities.contains(activity)) && (length.map { meters >= $0.low && meters < $0.high } ?? true)
            && (climb.map { up >= $0.low && up < $0.high } ?? true) && (days?.counts.contains(count) ?? true)
    }
}

/// The steps of a slider for a range, and how many values lie in each.
struct SpanScale: Equatable {
    static let steps = 16
    /// In metres.
    let step: Double
    /// The last one also counts all that lie above the scale.
    let bars: [Int]

    /// The step is 1, 2, 5, 10, 20, 50 … of `unit`. A few very long routes do not stretch the scale; a range that is set stays inside it.
    init(_ values: [Double], unit: Double, holding span: RouteFilter.Span?) {
        let sorted = values.sorted(), ends = [span?.low ?? 0, span?.high ?? 0].filter(\.isFinite)
        let reach = max(ends.max() ?? 0, sorted.isEmpty ? 0 : sorted[(sorted.count * 9 + 9) / 10 - 1]) / unit
        var power = 1.0, step = 0.0
        while step == 0 {
            step = [1, 2, 5].map { $0 * power }.first { $0 * Double(Self.steps) > reach } ?? 0
            power *= 10
        }
        self.step = step * unit
        var bars = Array(repeating: 0, count: Self.steps)
        for value in values { bars[min(Self.steps - 1, max(0, Int(value / unit / step)))] += 1 }
        self.bars = bars
    }

    /// The steps at which the two ends of `span` stand.
    func ends(of span: RouteFilter.Span?) -> ClosedRange<Int> {
        let low = min(Self.steps - 1, Int(((span?.low ?? 0) / step).rounded()))
        guard let high = span?.high, high.isFinite else { return low...Self.steps }
        return low...max(low + 1, min(Self.steps, Int((high / step).rounded())))
    }
    /// `ends` with one end moved to `place`. The two ends never meet.
    static func moved(_ ends: ClosedRange<Int>, isHigh: Bool, to place: Int) -> ClosedRange<Int> {
        isHigh ? ends.lowerBound...min(steps, max(ends.lowerBound + 1, place)) : max(0, min(ends.upperBound - 1, place))...ends.upperBound
    }
    /// Nil for the whole scale.
    func span(_ ends: ClosedRange<Int>) -> RouteFilter.Span? {
        ends == 0...Self.steps ? nil : .init(low: Double(ends.lowerBound) * step, high: ends.upperBound == Self.steps ? .infinity : Double(ends.upperBound) * step)
    }
}
