import OBCDomain
import SwiftUI

/// How far, how high and how long.
struct RouteFacts: View {
    let meters: Double
    /// Nil while the line is not read, or without heights.
    let ascent, descent: Double?
    var seconds: Double?
    /// Of a part of a route: where it is, and its mean grade in percent.
    var part: (place: String, grade: Double)?

    var body: some View {
        FigureRow(figures: [
            Figure(value: LookNumber.length(meters), unit: LookNumber.lengthUnit, name: part?.place ?? "Distance"),
            Figure(value: ascent.map(LookNumber.height) ?? "–", unit: LookNumber.heightUnit, name: "Ascent", mark: .up),
            Figure(value: descent.map(LookNumber.height) ?? "–", unit: LookNumber.heightUnit, name: "Descent", mark: .downhill),
        ] + last)
    }
    private var last: [Figure] {
        if let part { [Figure(value: "\(part.grade < -0.5 ? "−" : "")\(Int(abs(part.grade).rounded()))", unit: "%", name: "Mean grade")] }
        else if let seconds { [Figure(value: LookNumber.time(seconds), unit: "h", name: "Time")] } else { [] }
    }
}

extension RouteFacts {
    /// Of the whole of `parts`, or of the part in the window of its profile.
    init(parts: RouteParts, window: ClosedRange<Double>?) {
        guard let window, parts.line.hasElevation else { self.init(meters: parts.meters, ascent: parts.ascent, descent: parts.descent, seconds: parts.seconds); return }
        let line = parts.line, from = window.lowerBound, to = window.upperBound
        self.init(meters: to - from, ascent: line.climb(from: from, to: to), descent: line.descent(from: from, to: to),
                  part: (LookNumber.along(window), to > from ? (line.elevation(at: to) - line.elevation(at: from)) / (to - from) * 100 : 0))
    }
}
