#if os(iOS)
import OBCDomain
import SwiftUI

/// Which day of a route shows, with keys to the days beside it.
struct DayTitle: View {
    let days: [RouteParts]
    /// Nil for all of them.
    @Binding var day: Int?
    static let height: CGFloat = 40

    var body: some View {
        HStack(spacing: 0) {
            if let day {
                HStack(spacing: 0) {
                    step("The day before", to: day - 1, isBack: true).padding(.leading, -13)
                    title("Day \(day + 1)")
                    step("The next day", to: day + 1)
                }
                .transition(.opacity)
                Spacer(minLength: 0)
                Button { choose(nil) } label: { Text("All days").font(.look(15, .semibold)).padding(.horizontal, 12).frame(height: 34) }
                    .buttonStyle(.key()).transition(.opacity)
            } else {
                title("\(days.count) days").transition(.opacity)
                Spacer(minLength: 0)
                Text("\(LookNumber.distance(days.reduce(0) { $0 + $1.meters } / Double(max(1, days.count)))) a day").font(.look(15)).foregroundStyle(Look.inkSoft).transition(.opacity)
            }
        }
        .frame(height: Self.height).sensoryFeedback(.selection, trigger: day)
    }

    private func choose(_ next: Int?) { withAnimation(.arrive) { day = next } }
    private func title(_ text: String) -> some View { Text(text).font(.look(20, .bold)).monospacedDigit().foregroundStyle(Look.ink).contentTransition(.numericText()).accessibilityAddTraits(.isHeader) }
    private func step(_ label: String, to next: Int, isBack: Bool = false) -> some View {
        let isThere = days.indices.contains(next)
        return Button { choose(next) } label: { Icon(.chevron, 18).scaleEffect(x: isBack ? -1 : 1).frame(width: 40, height: 40).contentShape(Rectangle()) }
            .buttonStyle(QuietPress()).foregroundStyle(Look.ink).opacity(isThere ? 1 : 0.25).disabled(!isThere).accessibilityLabel(label)
    }
}

/// The days of a route as bars in their colours, as high as they take. A finger along them goes from day to day.
struct DayStrip: View {
    let days: [RouteParts]
    /// Nil for all of them.
    @Binding var day: Int?
    private static let bar: CGFloat = 38
    static let height = DayTitle.height + 6 + bar + 18

    var body: some View {
        VStack(spacing: 6) {
            DayTitle(days: days, day: $day)
            GeometryReader { area in
                let bars = Bars(count: days.count, width: area.size.width), most = max(1, days.map(weight).max() ?? 1)
                ZStack(alignment: .topLeading) {
                    ForEach(days.indices, id: \.self) { index in
                        let isOn = day == index, height = max(4, Self.bar * weight(days[index]) / most)
                        RoundedRectangle(cornerRadius: min(2, bars.bar / 3)).fill(Look.day(index)).opacity(day == nil || isOn ? 1 : 0.3)
                            .frame(width: bars.bar, height: height).offset(x: bars.x(index), y: Self.bar - height)
                        if isOn || bars.isNamed(index, chosen: day) {
                            Text("\(index + 1)").font(.look(12, isOn ? .bold : .regular)).foregroundStyle(isOn ? Look.ink : Look.inkSoft)
                                .fixedSize().frame(width: 0).offset(x: bars.x(index) + bars.bar / 2, y: Self.bar + 2)
                        }
                    }
                }
                // The offsets give the stack no size of its own.
                .frame(width: area.size.width, height: area.size.height, alignment: .topLeading)
                .overlay { StripTouch { x, isTap in let next = bars.index(at: x); if next != day { choose(next) } else if isTap { choose(nil) } }.padding(.horizontal, -Look.edge / 2) }
            }
            .frame(height: Self.bar + 18)
            .accessibilityElement(children: .ignore)
            .accessibilityLabel("Days").accessibilityValue(day.map { "Day \($0 + 1) of \(days.count)" } ?? "All \(days.count) days")
            .accessibilityAdjustableAction { way in choose(min(days.count - 1, max(0, way == .increment ? (day ?? -1) + 1 : (day ?? 1) - 1))) }
        }
        .animation(.arrive, value: day)
    }

    private func choose(_ next: Int?) { withAnimation(.arrive) { day = next } }
    /// The hours of a day, or its way where they are not known.
    private func weight(_ day: RouteParts) -> Double { days.allSatisfy { $0.seconds != nil } ? day.seconds ?? 0 : day.meters }

    /// Where the bars stand. A long route has a gap after each week.
    private struct Bars {
        let count: Int
        let bar: CGFloat
        private let gap, week: CGFloat

        init(count: Int, width: CGFloat) {
            self.count = count
            gap = count > 40 ? 1 : count > 10 ? 2 : 4
            week = RouteParts.hasWeeks(count) ? 2 * gap : 0
            bar = max(1, (width - gap * CGFloat(count - 1) - week * CGFloat((count - 1) / 7)) / CGFloat(max(1, count)))
        }
        func x(_ index: Int) -> CGFloat { CGFloat(index) * (bar + gap) + CGFloat(index / 7) * week }
        func index(at x: CGFloat) -> Int { (0..<count).last { self.x($0) - (gap + ($0 % 7 == 0 ? week : 0)) / 2 <= x - Look.edge / 2 } ?? 0 }
        /// Each day has its number where there is room. Else the first of each week has one, away from that of the chosen day.
        func isNamed(_ index: Int, chosen: Int?) -> Bool {
            if bar + gap >= (count > 9 ? 17 : 10) { return true }
            let every = (1...20).first { x(7 * $0) >= 22 } ?? 1
            return index % (7 * every) == 0 && (chosen.map { abs(x($0) - x(index)) > 20 } ?? true)
        }
    }
}

extension RouteParts {
    /// A list of this many days has a title for each week.
    static func hasWeeks(_ days: Int) -> Bool { days > 10 }
}
#endif
