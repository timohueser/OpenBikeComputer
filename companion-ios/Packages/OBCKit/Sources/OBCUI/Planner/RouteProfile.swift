import OBCDomain
import OBCPlanner
import SwiftUI

/// The heights of the route in the colours of its grades. The surfaces are a strip under them.
struct RouteProfile: View, Animatable {
    /// The height of the kilometres under the ground line.
    nonisolated static let scaleHeight: CGFloat = 17
    /// A point of the screen is never less than this many metres of height.
    nonisolated static let metersPerPoint = 1.7
    /// The room over the highest place for a flag.
    nonisolated static let flagHead: CGFloat = 27
    /// The height on a page that knows its line. A flat route needs less room.
    nonisolated static func height(of line: MeasuredLine) -> CGFloat {
        let columns = Columns(line: line, from: 0, to: line.length)
        return scaleHeight + flagHead + min(83, max(24, (columns.high - columns.low) / metersPerPoint))
    }
    /// A marker at the edge needs more room.
    private static let margin = Look.edge
    let line: MeasuredLine
    let surfaces: [PlannerSurfaceRun]
    /// The only surface that stays bright.
    let lit: RouteSurface?
    /// The part that shows, in metres.
    var from: Double
    var to: Double
    /// How much of the strip of the surfaces shows, from 0 to 1.
    var strip: Double
    /// The room over the highest place.
    var head: CGFloat = 20
    /// The place of the marker, in metres.
    var marker: Double?
    /// What stands over the marker.
    var flag: String?
    /// The part before the marker is done, so it is pale.
    var isRidden = false

    nonisolated var animatableData: AnimatablePair<AnimatablePair<Double, Double>, AnimatablePair<Double, Double>> {
        get { .init(.init(strip, marker ?? 0), .init(from, to)) }
        set {
            strip = newValue.first.first; from = newValue.second.first; to = newValue.second.second
            if marker != nil { marker = newValue.first.second }
        }
    }

    var body: some View {
        let columns = Columns(line: line, from: from, to: to), unit = LengthUnits.shared.length, unitName = LookNumber.lengthUnit
        Canvas { context, size in
            context.translateBy(x: Self.margin, y: 0)
            let frame = Frame(columns: columns, size: CGSize(width: size.width - 2 * Self.margin, height: size.height), strip: strip, head: head, unit: unit, unitName: unitName)
            draw(frame, in: &context)
        }
        .padding(.horizontal, -Self.margin)
        .accessibilityElement()
        .accessibilityLabel("Height profile")
        .accessibilityValue(flag ?? "From \(LookNumber.altitude(columns.low)) to \(LookNumber.altitude(columns.high))")
    }

    private func draw(_ frame: Frame, in context: inout GraphicsContext) {
        let columns = frame.columns, count = columns.heights.count - 1, base = frame.base, width = frame.size.width
        func point(_ column: Int) -> CGPoint { CGPoint(x: frame.x(columns.places[column]), y: frame.y(columns.heights[column])) }

        var start = 0
        while start < count {
            var end = start + 1
            while end < count, columns.bands[end] == columns.bands[start] { end += 1 }
            var shape = Path()
            shape.move(to: CGPoint(x: point(start).x, y: base))
            for column in start...end { shape.addLine(to: point(column)) }
            // A little wider, so that no gap shows between two bands.
            shape.addLine(to: CGPoint(x: point(end).x + 0.4, y: point(end).y))
            shape.addLine(to: CGPoint(x: point(end).x + 0.4, y: base))
            context.fill(shape, with: .color(Look.grade(columns.bands[start])))
            start = end
        }

        for run in surfaces where run.to > from && run.from < to {
            let left = frame.x(max(run.from, from)), right = frame.x(min(run.to, to)), isDim = lit != nil && lit != run.surface
            if isDim { context.fill(Path(CGRect(x: left, y: 0, width: right - left, height: base)), with: .color(Look.parchment.opacity(0.72))) }
            if strip > 0 {
                context.fill(Path(CGRect(x: left, y: base + 3, width: right - left + 0.3, height: 7)),
                             with: .color(Look.surface(run.surface).opacity(strip * (isDim ? 0.2 : 1))))
            }
        }

        var ridge = Path()
        ridge.addLines((0...count).map(point))
        context.stroke(ridge, with: .color(Look.ink), style: StrokeStyle(lineWidth: 1.5, lineJoin: .round))
        context.fill(Path(CGRect(x: 0, y: base, width: width, height: 1)), with: .color(Look.ink))

        let place = marker.flatMap { $0 >= from && $0 <= to ? frame.x($0) : nil }
        if let place, isRidden { context.fill(Path(CGRect(x: 0, y: 0, width: place, height: base)), with: .color(Look.parchment.opacity(0.62))) }
        /// The middle of a text of this width, kept inside the edges.
        func middle(_ x: CGFloat, _ half: CGFloat) -> CGFloat { min(max(x, half), width - half) }
        for tick in frame.ticks {
            let text = context.resolve(Text(tick.text).font(.figures(11)).foregroundStyle(Look.inkSoft)), half = text.measure(in: frame.size).width / 2
            context.draw(text, at: CGPoint(x: middle(frame.x(tick.meters), half), y: frame.size.height), anchor: .bottom)
        }

        var free = [0...width]
        if let place, let marker {
            context.fill(Path(CGRect(x: place - 0.75, y: 0, width: 1.5, height: base + 10 * strip)), with: .color(Look.ink))
            if let flag {
                let text = context.resolve(Text(flag).font(.figures(12)).foregroundStyle(Look.parchment)), half = text.measure(in: frame.size).width / 2 + 7
                let x = middle(place, half)
                context.fill(Path(roundedRect: CGRect(x: x - half, y: 0, width: 2 * half, height: 18), cornerRadius: 4), with: .color(Look.ink))
                context.draw(text, at: CGPoint(x: x, y: 9))
                free = [0...max(0, x - half - 6), min(width, x + half + 6)...width]
            }
            let dot = Path(ellipseIn: CGRect(x: place - 6.5, y: frame.y(line.elevation(at: marker)) - 6.5, width: 13, height: 13))
            context.fill(dot, with: .color(Look.amber))
            context.stroke(dot, with: .color(Look.onAmber), lineWidth: 2)
        }
        // The height of the top gives way to the flag.
        if let top = columns.heights.indices.max(by: { columns.heights[$0] < columns.heights[$1] }) {
            let text = context.resolve(Text(LookNumber.altitude(columns.high)).font(.figures(11)).foregroundStyle(Look.ink))
            let half = text.measure(in: frame.size).width / 2, peak = point(top), x = middle(peak.x, half)
            if free.contains(where: { $0.contains(x - half) && $0.contains(x + half) }) { context.draw(text, at: CGPoint(x: x, y: peak.y - 4), anchor: .bottom) }
        }
    }

    /// The line cut into 180 to 360 columns. A column of a long route is wider than the 100 m of a grade, so its grade covers a few columns.
    struct Columns {
        let from: Double, to: Double
        /// The edges of the columns, in metres. They stay at the same places of the route while the part moves, so the ridge keeps its form.
        let places: [Double]
        let heights: [Double], bands: [Int]
        let low: Double, high: Double

        init(line: MeasuredLine, from: Double, to: Double) {
            self.from = from; self.to = to
            guard line.hasElevation, to > from else { places = [from, to]; heights = [0, 0]; bands = [11]; low = 0; high = 0; return }
            let step = pow(2, floor(log2((to - from) / 180))), reach = max(100, step * 3) / 2
            let places = [from] + stride(from: (floor(from / step) + 1) * step, to: to, by: step) + [to]
            var heights = places.map { line.elevation(at: $0) }
            // The highest place can lie between two columns.
            if let top = line.vertices[line.index(at: from)...line.index(at: to)].dropFirst().max(by: { $0.elevation < $1.elevation }),
               let near = places.indices.min(by: { abs(places[$0] - top.distance) < abs(places[$1] - top.distance) }) { heights[near] = max(heights[near], top.elevation) }
            self.places = places; self.heights = heights
            bands = places.dropLast().map { place in
                let middle = (floor(place / step) + 0.5) * step, a = max(0, middle - reach), b = min(line.length, middle + reach)
                return RouteGrade.band(b - a >= 20 ? (line.elevation(at: b) - line.elevation(at: a)) / (b - a) * 100 : nil)
            }
            low = heights.min() ?? 0; high = heights.max() ?? 0
        }
    }

    /// Metres and heights as places on the screen.
    struct Frame {
        let columns: Columns
        let size: CGSize
        let strip: Double
        let head: CGFloat
        /// A kilometre or a mile, in metres.
        let unit: Double
        let unitName: String
        var base: CGFloat { size.height - RouteProfile.scaleHeight - 10 * strip }
        func x(_ meters: Double) -> CGFloat { CGFloat((meters - columns.from) / (columns.to - columns.from)) * size.width }
        func y(_ height: Double) -> CGFloat {
            // A flat route stays flat.
            let span = max(columns.high - columns.low, (base - head) * RouteProfile.metersPerPoint)
            return base - 3 - CGFloat((height - columns.low) / span) * (base - head)
        }
        var ticks: [(meters: Double, text: String)] {
            let from = columns.from / unit, to = columns.to / unit
            guard to > from, let step = [0.2, 0.5, 1, 2, 5, 10, 20, 25, 50, 100, 200, 250, 500, 1000].first(where: { (to - from) / $0 <= 5 }) else { return [] }
            return stride(from: (from / step).rounded(.up) * step, through: to, by: step).map { count in
                let number = count.formatted(.number.precision(.fractionLength(0...1)).locale(Locale(identifier: "en_US")))
                return (count * unit, count == 0 ? "0 \(unitName)" : number)
            }
        }
    }
}
