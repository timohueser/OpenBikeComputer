#if os(iOS)
import OBCDomain
import SwiftUI

/// The rides in numbers: each year, or the months of one year. A tap on a year opens its months.
struct StatisticsPage: View {
    let rides: [RideSummary]
    @State var onFoot: Bool
    let close: () -> Void
    @State private var measure = RideStatistics.Measure.distance
    @State private var year: Int? = Calendar.current.component(.year, from: .now)
    /// The bar that the rider tapped.
    @State private var lit: Int?
    @Namespace private var marks

    var body: some View {
        let statistics = RideStatistics(rides, onFoot: onFoot, year: year, now: .now, calendar: .current)
        VStack(spacing: 0) {
            PageBar(title: "Statistics", back: close)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    scope
                    if Set(rides.map(\.activity.isOnFoot)).count > 1 { sides.padding(.top, 8).padding(.bottom, 6) }
                    numbers(statistics.totals)
                    Bars(statistics: statistics, measure: measure, lit: lit, tap: tap)
                    if statistics.order.count > 1 { KindTable(statistics: statistics).padding(.top, 14) }
                    BestValues(statistics: statistics).padding(.top, 14)
                }
                .padding(.horizontal, Look.edge).padding(.vertical, 12)
            }
        }
        .background(Look.parchment.ignoresSafeArea())
        .pullsBack(close)
    }

    private var sides: some View {
        HStack(spacing: -1) {
            ForEach([false, true], id: \.self) { side in
                Button { withAnimation(.settle) { onFoot = side; lit = nil } } label: {
                    HStack(spacing: 8) { Icon(side ? .hiking : .touring, 22); Text(side ? "Hiking" : "Cycling").font(.look(16, .semibold)) }
                        .frame(maxWidth: .infinity).frame(height: 44)
                }
                .buttonStyle(.key(.plain, side ? .trailing : .leading, isOn: side == onFoot)).accessibilityAddTraits(side == onFoot ? .isSelected : [])
            }
        }
    }

    private var scope: some View {
        HStack(spacing: 12) {
            Text(year.map(String.init) ?? "All years").font(year == nil ? .look(24, .bold) : .figures(24)).foregroundStyle(Look.ink).contentTransition(.numericText())
            if year != nil {
                Button { show(nil) } label: {
                    HStack(spacing: 6) { Icon(.back, 16); Text("All years").font(.look(15, .semibold)) }.padding(.horizontal, 12).frame(height: 36)
                }
                .buttonStyle(.key()).transition(.opacity)
            }
        }
        .frame(height: 44)
    }

    private func numbers(_ totals: RideTotals) -> some View {
        HStack(spacing: 0) {
            ForEach(RideStatistics.Measure.allCases, id: \.self) { item in
                if item != .distance { Spacer(minLength: 8) }
                Button { withAnimation(.settle) { measure = item } } label: {
                    Figure(value: LookNumber.grouped(item.value(totals)), unit: item.unit, name: item == .rides && onFoot ? "Hikes" : item.name, size: 20)
                        .opacity(item == measure ? 1 : 0.72)
                        .padding(.vertical, 8)
                        .overlay(alignment: .bottom) {
                            if item == measure { Rectangle().fill(Look.ink).frame(height: 3).matchedGeometryEffect(id: "measure", in: marks) }
                        }
                        .contentShape(Rectangle())
                }
                .buttonStyle(QuietPress()).accessibilityAddTraits(item == measure ? .isSelected : [])
            }
        }
        .padding(.top, 4).padding(.bottom, 12)
    }

    private func tap(_ bar: Int) { if year == nil { show(bar) } else { withAnimation(.arrive) { lit = bar } } }
    private func show(_ next: Int?) { withAnimation(.settle) { year = next; lit = nil } }
}

@MainActor private extension RideStatistics.Measure {
    func value(_ totals: RideTotals) -> Double {
        switch self {
        case .distance: totals.distanceMeters / LengthUnits.shared.length
        case .climb: totals.climbMeters / LengthUnits.shared.height
        case .time: totals.movingTime / 3600
        case .rides: Double(totals.rideCount)
        }
    }
    var name: String { switch self { case .distance: "Distance"; case .climb: "Climb"; case .time: "Time"; case .rides: "Rides" } }
    var unit: String { switch self { case .distance: LookNumber.lengthUnit; case .climb: LookNumber.heightUnit; case .time: "h"; case .rides: "" } }
}

/// A bar for each year or month, in the colours of the kinds.
private struct Bars: View {
    let statistics: RideStatistics
    let measure: RideStatistics.Measure
    let lit: Int?
    let tap: (Int) -> Void
    private static let height: CGFloat = 150

    var body: some View {
        let top = max(1, statistics.bars.map { measure.value($0.totals) }.max() ?? 1)
        let lead = lit ?? statistics.bars.max { measure.value($0.totals) < measure.value($1.totals) }?.id
        HStack(alignment: .bottom, spacing: 0) {
            ForEach(statistics.bars) { bar in
                let value = measure.value(bar.totals), isLead = bar.id == lead && value > 0
                Button { tap(bar.id) } label: {
                    VStack(spacing: 2) {
                        // Twelve long numbers do not fit side by side, so only one shows.
                        if value > 0, isLead || statistics.year == nil || top < 1000 {
                            Text(LookNumber.grouped(value)).font(.figures(12)).fixedSize().frame(width: 0).contentTransition(.numericText())
                        }
                        VStack(spacing: 1) {
                            ForEach(statistics.order.reversed(), id: \.self) { kind in
                                if let part = bar.kinds[kind].map(measure.value), part > 0 {
                                    (kind.isOnFoot ? Look.fern : Look.kinds[statistics.order.firstIndex(of: kind)!]).frame(height: max(1, part / top * Self.height))
                                }
                            }
                        }
                        .frame(maxWidth: 44).clipShape(UnevenRoundedRectangle(topLeadingRadius: 3, topTrailingRadius: 3))
                        .padding(.horizontal, statistics.year == nil ? 10 : 5)
                        Rectangle().fill(Look.lineStrong).frame(height: 1).padding(.top, -2)
                        Text(name(bar.id)).font(.look(12, isLead ? .bold : .regular)).lineLimit(1).fixedSize().frame(width: 0)
                    }
                    .foregroundStyle(isLead ? Look.ink : Look.inkSoft)
                    .frame(maxWidth: .infinity, minHeight: Self.height + 40, alignment: .bottom).contentShape(Rectangle())
                }
                .buttonStyle(QuietPress()).disabled(value == 0)
                .accessibilityLabel("\(name(bar.id)): \(LookNumber.grouped(value)) \(measure.unit)")
            }
        }
    }

    private func name(_ id: Int) -> String {
        statistics.year == nil ? String(id) : ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][id - 1]
    }
}

private struct KindTable: View {
    let statistics: RideStatistics

    var body: some View {
        Grid(alignment: .trailing, horizontalSpacing: 18, verticalSpacing: 9) {
            GridRow {
                Color.clear.frame(height: 1).gridColumnAlignment(.leading)
                ForEach([LookNumber.lengthUnit, "\(LookNumber.heightUnit) up", "rides"], id: \.self) { Text($0).font(.look(13)).foregroundStyle(Look.inkSoft) }
            }
            ForEach(Array(statistics.order.enumerated()), id: \.element) { index, kind in
                let totals = statistics.kinds[kind]
                GridRow {
                    HStack(spacing: 8) {
                        RoundedRectangle(cornerRadius: 2).fill(Look.kinds[index]).frame(width: 11, height: 11)
                        Text(kind.name).font(.look(15, .semibold))
                        Spacer(minLength: 0)
                    }
                    ForEach([RideStatistics.Measure.distance, .climb, .rides], id: \.self) { measure in
                        Text(totals.map { LookNumber.grouped(measure.value($0)) } ?? "–").font(.figures(14)).contentTransition(.numericText())
                    }
                }
                .foregroundStyle(Look.ink).opacity(totals == nil ? 0.55 : 1)
            }
        }
    }
}

private struct BestValues: View {
    let statistics: RideStatistics

    var body: some View {
        let best = [(statistics.longest, true), (statistics.steepestDay, false), (statistics.longestTrip, true)].compactMap { item, isDistance in item.map { ($0, isDistance) } }
        LazyVGrid(columns: [GridItem(.flexible(), spacing: 16, alignment: .topLeading), GridItem(.flexible(), alignment: .topLeading)], alignment: .leading, spacing: 14) {
            ForEach(best, id: \.0.title) { item, isDistance in
                VStack(alignment: .leading, spacing: 1) {
                    Text(item.title).foregroundStyle(Look.inkSoft)
                    Text(isDistance ? LookNumber.distance(item.value) : LookNumber.altitude(item.value)).font(.figures(18)).foregroundStyle(Look.ink)
                    Text(item.name).foregroundStyle(Look.inkSoft)
                    Text(item.date.formatted(.dateTime.day().month(.abbreviated).year().locale(Locale(identifier: "en_GB")))).foregroundStyle(Look.inkSoft)
                }
                .font(.look(13)).lineLimit(1).accessibilityElement(children: .combine)
            }
        }
        .padding(.top, 14)
        .overlay(alignment: .top) { Rectangle().fill(Look.line).frame(height: 1) }
    }
}
#endif
