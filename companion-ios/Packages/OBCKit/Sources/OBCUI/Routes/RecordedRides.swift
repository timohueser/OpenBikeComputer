#if os(iOS)
import OBCDomain
import SwiftUI

/// The rides by month. Over a long list stands the year, a bar for each month, and a tap goes to the month.
struct RecordedRides: View {
    let rides: [RideSummary]
    let isSearching: Bool
    let library: Library
    let stills: RouteStills
    let open: (RideID) -> Void
    /// The row at the top.
    @State private var top: String?

    private enum Item: Identifiable {
        case month(RideMonths.Month), undated([RideSummary]), ride(RideSummary)
        var id: String {
            switch self { case .month(let month): Self.id(month.id); case .undated: "undated"; case .ride(let ride): "ride " + ride.id.rawValue }
        }
        static func id(_ month: Int) -> String { "month \(month)" }
    }

    var body: some View {
        let months = RideMonths(rides, calendar: .current), items = items(months), shown = shown(items)
        VStack(spacing: 0) {
            if rides.count > 8, !isSearching, let shown {
                YearStrip(months: months, shown: shown) { id in withAnimation(.settle) { top = Item.id(id) } }
            }
            if rides.isEmpty { Empty(title: "Nothing found", words: "Try a name, a month or a year.") {} }
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(items) { item in
                        switch item {
                        case .month(let month): title(RideMonths.name(month.number) + (rides.count > 8 && !isSearching ? "" : " \(String(month.year))"), month.rides)
                        case .undated(let rides): title("Without a date", rides)
                        case .ride(let ride): Button { open(ride.id) } label: {
                            let day = ride.date.formatted(.dateTime.weekday(.abbreviated).day().locale(Locale(identifier: "en_GB")))
                            if Trials.shared.rides == .pictures { RidePicture(ride: ride, day: day, stills: stills) }
                            else {
                                LineRow(line: ride.trackPreview, color: ride.activity.isOnFoot ? Look.fern : Look.rust, name: ride.name, activity: ride.activity, meters: ride.distanceMeters, climb: ride.climbMeters, side: day)
                            }
                        }
                        .buttonStyle(MenuPress())
                        }
                    }
                }
                .scrollTargetLayout().padding(.bottom, 20)
            }
            .scrollPosition(id: $top, anchor: .top).scrollDismissesKeyboard(.immediately)
        }
    }

    private func items(_ months: RideMonths) -> [Item] {
        months.months.flatMap { [.month($0)] + $0.rides.map(Item.ride) } + (months.undated.isEmpty ? [] : [.undated(months.undated)] + months.undated.map(Item.ride))
    }
    /// The month of the row at the top.
    private func shown(_ items: [Item]) -> Int? {
        var month: Int?
        for item in items {
            if case .month(let next) = item { month = next.id }
            if item.id == top { return month }
        }
        for item in items { if case .month(let first) = item { return first.id } }
        return nil
    }

    private func title(_ name: String, _ rides: [RideSummary]) -> some View {
        HStack(alignment: .firstTextBaseline) {
            Text(name).font(.look(19, .bold)).foregroundStyle(Look.ink).accessibilityAddTraits(.isHeader)
            Spacer()
            SideTotals(rides: rides)
        }
        .padding(.horizontal, Look.edge).padding(.top, 14).frame(height: 50)
    }
}

/// How far by bike and how far on foot. No number holds both.
struct SideTotals: View {
    let rides: [RideSummary]

    var body: some View {
        HStack(spacing: 14) {
            ForEach([false, true], id: \.self) { onFoot in
                let meters = rides.reduce(0) { $0 + ($1.activity.isOnFoot == onFoot ? $1.distanceMeters : 0) }
                if meters > 0 {
                    HStack(alignment: .firstTextBaseline, spacing: 3) {
                        Icon(onFoot ? .hiking : .touring, 17).alignmentGuide(.firstTextBaseline) { $0[.bottom] - 3 }.padding(.trailing, 2)
                        Text(LookNumber.grouped(meters / LengthUnits.shared.length)).font(.figures(14)).contentTransition(.numericText())
                        Text(LookNumber.lengthUnit).font(.figures(11))
                    }
                    .accessibilityElement(children: .ignore).accessibilityLabel("\(onFoot ? "On foot" : "By bike"): \(LookNumber.distance(meters))")
                }
            }
        }
        .foregroundStyle(Look.inkSoft)
    }
}

/// A year with a bar for each month: rust by bike, green on foot, and amber for the month at the top of the list.
private struct YearStrip: View {
    let months: RideMonths
    let shown: Int
    let go: (Int) -> Void
    private static let height: CGFloat = 34

    var body: some View {
        let year = shown / 12, years = months.years, index = years.firstIndex(of: year) ?? 0, bars = months.year(year)
        let most = max(1, bars.compactMap { $0.map { $0.meters(onFoot: false) + $0.meters(onFoot: true) } }.max() ?? 1)
        VStack(spacing: 4) {
            HStack(spacing: 0) {
                if years.count > 1 { step("The year before", to: index + 1 < years.count ? years[index + 1] : nil, isBack: true).padding(.leading, -13) }
                Text(String(year)).font(.figures(20)).foregroundStyle(Look.ink).contentTransition(.numericText()).accessibilityAddTraits(.isHeader)
                if years.count > 1 { step("The next year", to: index > 0 ? years[index - 1] : nil) }
                Spacer(minLength: 0)
                SideTotals(rides: bars.flatMap { $0?.rides ?? [] })
            }
            .frame(height: 40)
            HStack(alignment: .bottom, spacing: 3) {
                ForEach(0..<12, id: \.self) { number in
                    let month = bars[number], isShown = month?.id == shown
                    Button { if let month { go(month.id) } } label: {
                        VStack(spacing: 3) {
                            VStack(spacing: 0) {
                                bar(month?.meters(onFoot: true) ?? 0, of: most, isShown ? Look.amber : Look.fern)
                                bar(month?.meters(onFoot: false) ?? 0, of: most, isShown ? Look.amber : Look.rust)
                                if month == nil { Look.fill.frame(height: 3) }
                            }
                            .clipShape(RoundedRectangle(cornerRadius: 1.5)).frame(height: Self.height, alignment: .bottom)
                            Text(String(RideMonths.name(number + 1).prefix(1))).font(.look(12, isShown ? .bold : .regular)).foregroundStyle(isShown ? Look.ink : Look.inkSoft)
                        }
                        .frame(maxWidth: .infinity).contentShape(Rectangle())
                    }
                    .buttonStyle(QuietPress()).disabled(month == nil)
                    .accessibilityLabel(RideMonths.name(number + 1)).accessibilityValue("\(month?.rides.count ?? 0) rides").accessibilityAddTraits(isShown ? .isSelected : [])
                }
            }
        }
        .padding(.horizontal, Look.edge).padding(.bottom, 8)
        .overlay(alignment: .bottom) { Rectangle().fill(Look.line).frame(height: 1) }
        .animation(.arrive, value: shown)
    }
    private func bar(_ meters: Double, of most: Double, _ color: Color) -> some View { color.frame(height: meters > 0 ? max(3, Self.height * meters / most) : 0) }
    private func step(_ label: String, to year: Int?, isBack: Bool = false) -> some View {
        Button { if let first = year.flatMap({ year in months.months.first { $0.year == year } }) { go(first.id) } } label: { Icon(.chevron, 18).scaleEffect(x: isBack ? -1 : 1).frame(width: 40, height: 40).contentShape(Rectangle()) }
            .buttonStyle(QuietPress()).foregroundStyle(Look.ink).opacity(year == nil ? 0.25 : 1).disabled(year == nil).accessibilityLabel(label)
    }
}

/// A route or a ride in a list: the shape of its line, its name, and how far and how high.
struct LineRow: View {
    let line: TrackPreview?
    let color: Color
    let name: String
    let activity: RouteActivity
    let meters, climb: Double
    /// What stands at the end of the row.
    let side: String

    var body: some View {
        HStack(spacing: 12) {
            LineTile(preview: line, color: color).frame(width: 56, height: 56)
            VStack(alignment: .leading, spacing: 4) {
                Text(name).font(.look(16, .bold)).foregroundStyle(Look.ink).lineLimit(2).multilineTextAlignment(.leading)
                HStack(spacing: 10) {
                    Icon(activity.glyph, 17).foregroundStyle(Look.inkSoft)
                    Facts(meters: meters, climb: climb)
                }
            }
            Spacer(minLength: 6)
            Text(side).font(.look(14)).foregroundStyle(Look.inkSoft)
        }
        .padding(.horizontal, Look.edge).padding(.vertical, 7).frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// A ride with its map.
private struct RidePicture: View {
    let ride: RideSummary
    let day: String
    let stills: RouteStills

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            RouteStill(line: ride.trackPreview?.coordinates ?? [], look: .card, stills: stills).frame(height: 176).framed().padding(.bottom, 5)
            HStack(alignment: .firstTextBaseline) {
                Text(ride.name).font(.look(18, .bold)).foregroundStyle(Look.ink).lineLimit(2).multilineTextAlignment(.leading)
                Spacer(minLength: 12)
                Text(day).font(.look(14)).foregroundStyle(Look.inkSoft)
            }
            HStack(spacing: 10) { Icon(ride.activity.glyph, 18).foregroundStyle(Look.inkSoft); Facts(meters: ride.distanceMeters, climb: ride.climbMeters) }
        }
        .padding(.horizontal, Look.edge).padding(.vertical, 10).frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

extension TrackPreview {
    /// A small loop, for the pages that have no route yet.
    static let example = TrackPreview(points: [
        (0.86, 0), (0.84, 0.15), (0.8, 0.28), (0.82, 0.46), (0.73, 0.6), (0.6, 0.7), (0.47, 0.75), (0.38, 0.87), (0.25, 1), (0.16, 0.93), (0.07, 0.78), (0.1, 0.6),
        (0.19, 0.47), (0.24, 0.33), (0.41, 0.31), (0.55, 0.21), (0.64, 0.08), (0.75, 0.07), (0.8, 0.28),
    ].map { Point(x: $0.0, y: $0.1) }, aspectRatio: 1.15)
}

/// The shape of a line on a small tile.
struct LineTile: View {
    let preview: TrackPreview?
    let color: Color

    var body: some View {
        Canvas { context, size in
            guard let preview, preview.points.count > 1 else { return }
            let room = CGSize(width: size.width - 14, height: size.height - 14), aspect = max(0.01, preview.aspectRatio)
            let width = min(room.width, room.height * aspect), height = width / aspect
            var path = Path()
            path.addLines(preview.points.map { CGPoint(x: size.width / 2 + ($0.x - 0.5) * width, y: size.height / 2 + ($0.y - 0.5) * height) })
            context.stroke(path, with: .color(color), style: StrokeStyle(lineWidth: 2.2, lineCap: .round, lineJoin: .round))
        }
        .background { Look.tint }.framed().accessibilityHidden(true)
    }
}
#endif
