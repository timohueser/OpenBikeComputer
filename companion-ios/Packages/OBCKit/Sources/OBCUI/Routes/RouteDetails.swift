#if os(iOS)
import OBCDomain
import SwiftUI

/// What a page tells of a route under its profile: its days, or the places on its way and its climbs.
struct RouteDetails: View {
    let parts: RouteParts
    /// The chosen day of a route of several.
    var day: Int?
    var open: (Int) -> Void = { _ in }
    /// Shows a place or a part of the way on the map.
    let show: (ClosedRange<Double>) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let day, parts.days.indices.contains(day) {
                lists(parts.days[day], color: Look.day(day))
                if day + 1 < parts.days.count {
                    title("Next day")
                    DayRow(number: day + 2, day: parts.days[day + 1], isFirst: true, isLast: true) { open(day + 1) }
                }
            } else if !parts.days.isEmpty { days } else { lists(parts, color: Look.route) }
        }
        .padding(.bottom, 24)
    }

    @ViewBuilder private func lists(_ parts: RouteParts, color: Color) -> some View {
        if !parts.stops.isEmpty {
            title("Waypoints")
            ForEach(parts.stops) { stop in
                Button { show(stop.along...stop.along) } label: { StopRow(stop: stop, height: parts.line.hasElevation ? parts.line.elevation(at: stop.along) : nil, color: color, isFirst: stop.id == 0, isLast: stop.id == parts.stops.count - 1) }
                    .buttonStyle(MenuPress())
            }
        }
        if !parts.climbs.isEmpty {
            title("Climbs")
            ForEach(parts.climbs) { climb in Button { show(climb.span) } label: { ClimbRow(climb: climb, line: parts.line) }.buttonStyle(MenuPress()) }
        }
    }

    private var days: some View {
        LazyVStack(alignment: .leading, spacing: 0) {
            let hasWeeks = RouteParts.hasWeeks(parts.days.count)
            if !hasWeeks { title("Days") }
            ForEach(parts.days.indices, id: \.self) { index in
                if hasWeeks, index % 7 == 0 {
                    let week = parts.days[index..<min(index + 7, parts.days.count)]
                    title("Week \(index / 7 + 1)") { Facts(meters: week.reduce(0) { $0 + $1.meters }, climb: week.reduce(0) { $0 + ($1.ascent ?? 0) }).opacity(0.75) }
                }
                DayRow(number: index + 1, day: parts.days[index], isFirst: index == 0 || hasWeeks && index % 7 == 0, isLast: index == parts.days.count - 1 || hasWeeks && index % 7 == 6) { open(index) }
            }
        }
    }

    private func title(_ text: String) -> some View { title(text) { EmptyView() } }
    private func title(_ text: String, @ViewBuilder side: () -> some View) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(text).font(.look(19, .bold)).foregroundStyle(Look.ink).accessibilityAddTraits(.isHeader)
            Spacer()
            side()
        }
        .padding(.horizontal, Look.edge).padding(.top, 10).frame(height: 48)
    }
}

private extension View {
    /// The line of the route behind the badge of a row: down to it, and on from it. Nil where it ends.
    func threaded(above: Color?, below: Color?) -> some View {
        frame(maxHeight: .infinity).background {
            VStack(spacing: 0) { Rectangle().fill(above ?? .clear); Rectangle().fill(below ?? .clear) }.frame(width: 3)
        }
    }
}

private struct DayRow: View {
    let number: Int
    let day: RouteParts
    /// No row of a day stands over it, or under it.
    var isFirst = false
    var isLast = false
    let open: () -> Void

    var body: some View {
        Button(action: open) {
            HStack(spacing: 12) {
                PointBadge(face: .night(number)).threaded(above: isFirst ? nil : Look.day(number - 2), below: isLast ? nil : Look.day(number - 1))
                VStack(alignment: .leading, spacing: 3) {
                    if let from = day.from, let to = day.to { Text("\(from) \(Icon(.arrow, 14).inText) \(to)").font(.look(16, .semibold)).lineLimit(2).multilineTextAlignment(.leading) } else { Text("Day \(number)").font(.look(16, .semibold)) }
                    Facts(meters: day.meters, climb: day.ascent ?? 0, seconds: day.seconds)
                }
                Spacer(minLength: 6)
                Icon(.chevron, 16).foregroundStyle(Look.inkSoft)
            }
            .foregroundStyle(Look.ink).padding(.horizontal, Look.edge).frame(minHeight: 60).contentShape(Rectangle())
        }
        .buttonStyle(MenuPress())
        .accessibilityElement(children: .combine).accessibilityLabel("Day \(number)")
    }
}

private struct StopRow: View {
    let stop: RouteParts.Stop
    let height: Double?
    let color: Color
    let isFirst, isLast: Bool

    var body: some View {
        HStack(spacing: 12) {
            PointBadge(face: stop.face, kind: stop.kind).threaded(above: isFirst ? nil : color, below: isLast ? nil : color)
            VStack(alignment: .leading, spacing: 2) {
                Text(stop.name).font(.look(16, .semibold)).lineLimit(2).multilineTextAlignment(.leading)
                if let about = stop.note ?? stop.kind?.title { Text(about).font(.look(14)).foregroundStyle(Look.inkSoft).lineLimit(2).multilineTextAlignment(.leading) }
            }
            Spacer(minLength: 8)
            VStack(alignment: .trailing, spacing: 2) {
                Text(LookNumber.along(stop.along)).font(.figures(14))
                if let height { Text(LookNumber.altitude(height)).font(.figures(12)).foregroundStyle(Look.inkSoft) }
            }
        }
        .foregroundStyle(Look.ink).padding(.horizontal, Look.edge).frame(minHeight: 52).contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// A climb: its shape in the colours of its grades, how high, how long and how steep, and where it starts.
private struct ClimbRow: View {
    let climb: RouteParts.Climb
    let line: MeasuredLine

    var body: some View {
        HStack(spacing: 12) {
            ClimbShape(line: line, span: climb.span).frame(width: 64, height: 40)
            VStack(alignment: .leading, spacing: 2) {
                HStack(alignment: .firstTextBaseline, spacing: 3) {
                    Icon(.up, 10).alignmentGuide(.firstTextBaseline) { $0[.bottom] + 1.5 }
                    Text(LookNumber.height(climb.ascent)).font(.figures(17)); Text(LookNumber.heightUnit).font(.figures(12))
                }
                Text("\(LookNumber.distance(climb.length)) at \(Int(climb.grade.rounded())) %").font(.figures(13)).foregroundStyle(Look.inkSoft)
            }
            Spacer(minLength: 8)
            Text(LookNumber.along(climb.span.lowerBound)).font(.figures(14))
        }
        .foregroundStyle(Look.ink).padding(.horizontal, Look.edge).frame(minHeight: 56).contentShape(Rectangle())
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("Climb of \(LookNumber.height(climb.ascent)) \(LookNumber.heightUnit)")
        .accessibilityValue("\(LookNumber.distance(climb.length)) at \(Int(climb.grade.rounded())) percent, from \(LookNumber.along(climb.span.lowerBound))")
    }
}

private struct ClimbShape: View {
    let line: MeasuredLine
    let span: ClosedRange<Double>

    var body: some View {
        Canvas { context, size in
            let columns = RouteProfile.Columns(line: line, from: span.lowerBound, to: span.upperBound), high = max(1, columns.high - columns.low), count = columns.heights.count - 1
            func point(_ column: Int) -> CGPoint {
                CGPoint(x: (columns.places[column] - columns.from) / (columns.to - columns.from) * size.width, y: size.height - 5 - (columns.heights[column] - columns.low) / high * (size.height - 7))
            }
            for column in 0..<count {
                var shape = Path()
                shape.addLines([CGPoint(x: point(column).x, y: size.height), point(column), point(column + 1), CGPoint(x: point(column + 1).x, y: size.height)])
                // A little wider, so that no gap shows between two columns.
                context.fill(shape, with: .color(Look.grade(columns.bands[column]))); context.stroke(shape, with: .color(Look.grade(columns.bands[column])), lineWidth: 0.4)
            }
            var ridge = Path()
            ridge.addLines((0...count).map(point))
            context.stroke(ridge, with: .color(Look.ink), style: StrokeStyle(lineWidth: 1.5, lineJoin: .round))
        }
        .accessibilityHidden(true)
    }
}
#endif
