import OBCPlanner
import SwiftUI

/// A number with its unit, and its name under it.
struct Figure: View {
    let value: String
    var unit = ""
    let name: String
    var mark: Glyph?
    var size: CGFloat = 20

    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            HStack(alignment: .firstTextBaseline, spacing: 3) {
                if let mark { Icon(mark, 10).alignmentGuide(.firstTextBaseline) { $0[.bottom] + 2 } }
                Text(value).font(.figures(size)).contentTransition(.numericText())
                if !unit.isEmpty { Text(unit).font(.figures(12)) }
            }
            .foregroundStyle(Look.ink)
            Text(name).font(.look(13)).foregroundStyle(Look.inkSoft).contentTransition(.opacity)
        }
        .lineLimit(1).minimumScaleFactor(0.7)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(name).accessibilityValue("\(value) \(unit)")
    }
}

/// Figures in one row, with a hairline between them. They share the whole width, and get smaller together where they need more.
struct FigureRow: View {
    let figures: [Figure]

    var body: some View {
        ViewThatFits(in: .horizontal) { row(figures); row(smaller(by: 2)); row(smaller(by: 4)) }
            .animation(.arrive, value: figures.map(\.value))
    }

    private func smaller(by points: CGFloat) -> [Figure] { figures.map { var figure = $0; figure.size -= points; return figure } }
    private func row(_ figures: [Figure]) -> some View {
        HStack(spacing: 0) {
            ForEach(Array(figures.enumerated()), id: \.offset) { index, figure in
                if index > 0 {
                    Spacer(minLength: 6)
                    Rectangle().fill(Look.line).frame(width: 1, height: 38)
                    Spacer(minLength: 6).frame(maxWidth: 12)
                }
                // All keep their size before the gaps grow, so no number is smaller than the one beside it.
                figure.layoutPriority(1)
            }
        }
    }
}

/// Numbers as the web planner writes them, in the units of the rider.
@MainActor enum LookNumber {
    private static var units: LengthUnits { .shared }
    static var lengthUnit: String { units.isMiles ? "mi" : "km" }
    static var heightUnit: String { units.isMiles ? "ft" : "m" }
    static var speedUnit: String { units.isMiles ? "mph" : "km/h" }

    static func length(_ meters: Double) -> String { let count = meters / units.length; return count >= 99.95 ? grouped(count) : tenths(count) }
    static func distance(_ meters: Double) -> String { "\(length(meters)) \(lengthUnit)" }
    /// A place on the route, by its distance from the start.
    static func along(_ meters: Double) -> String { "\(lengthUnit) \(length(meters))" }
    static func along(_ part: ClosedRange<Double>) -> String { "\(along(part.lowerBound))–\(length(part.upperBound))" }
    /// How far from the route a place is.
    static func off(_ meters: Double) -> String { meters < 1000 ? "\(height(meters)) \(heightUnit) off" : "\(distance(meters)) off" }
    /// A climb, which no source knows to the metre.
    static func height(_ meters: Double) -> String { grouped((meters / units.height / 10).rounded() * 10) }
    static func altitude(_ meters: Double) -> String { "\(grouped(meters / units.height)) \(heightUnit)" }
    static func speed(_ perSecond: Double) -> Double { perSecond * 3600 / units.length }
    static func tenths(_ value: Double) -> String { value.formatted(.number.precision(.fractionLength(1)).locale(english)) }
    static func grouped(_ value: Double) -> String { value.formatted(.number.precision(.fractionLength(0)).locale(english)) }
    static func time(_ seconds: Double) -> String { let minutes = Int((seconds / 60).rounded()); return String(format: "%d:%02d", minutes / 60, minutes % 60) }
    private static let english = Locale(identifier: "en_US")
}

/// Distance and climb in one quiet line, for rows and cards.
struct Facts: View {
    let meters: Double
    let climb: Double
    var seconds: Double?
    /// A line without heights has no climb to tell.
    private var climbs: Bool { climb >= 0.5 }

    var body: some View {
        HStack(spacing: 12) {
            HStack(alignment: .firstTextBaseline, spacing: 2) { Text(LookNumber.length(meters)); Text(LookNumber.lengthUnit).font(.figures(11)) }
            if climbs {
                HStack(alignment: .firstTextBaseline, spacing: 2) {
                    Icon(.up, 9).alignmentGuide(.firstTextBaseline) { $0[.bottom] + 1 }
                    Text(LookNumber.height(climb)); Text(LookNumber.heightUnit).font(.figures(11))
                }
            }
            if let seconds { HStack(alignment: .firstTextBaseline, spacing: 2) { Text(LookNumber.time(seconds)); Text("h").font(.figures(11)) } }
        }
        .font(.figures(14)).foregroundStyle(Look.ink)
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(LookNumber.distance(meters) + (climbs ? ", \(LookNumber.height(climb)) \(LookNumber.heightUnit) of climb" : "") + (seconds.map { ", \(LookNumber.time($0)) hours" } ?? ""))
    }
}
