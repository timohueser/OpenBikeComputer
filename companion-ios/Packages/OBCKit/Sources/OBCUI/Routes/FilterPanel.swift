#if os(iOS)
import OBCDomain
import SwiftUI

/// All that narrows a list, in one panel. The list behind it follows at once.
struct FilterPanel: View {
    @Binding var filter: RouteFilter
    /// The kinds in the list. One alone gives no choice.
    let kinds: [RouteActivity]
    let lengths, climbs: [Double]
    /// The list has a route of several days.
    let hasDays: Bool
    /// The word of the key that closes it, such as "Show 24 routes".
    let show: String
    let close: () -> Void

    var body: some View {
        // A small phone scrolls it.
        ViewThatFits(in: .vertical) { content; ScrollView { content }.scrollBounceBehavior(.basedOnSize) }
            .floatPanel().padding(.leading, Look.edge).padding(.bottom, 12)
    }
    private var content: some View {
        let units = LengthUnits.shared
        return VStack(alignment: .leading, spacing: 18) {
            if kinds.count > 1 {
                TileRow(tiles: kinds.map { kind in .init(glyph: kind.glyph, name: kind.name, isOn: filter.activities.contains(kind)) { withAnimation(.arrive) { filter.activities.formSymmetricDifference([kind]) } } })
            }
            SpanSlider(name: "Length", values: lengths, unit: units.length, unitName: LookNumber.lengthUnit, span: $filter.length)
            SpanSlider(name: "Climb", values: climbs, unit: units.height, unitName: LookNumber.heightUnit, span: $filter.climb)
            if hasDays {
                JoinedKeys(items: RouteFilter.Days.allCases.map { days in .init(name: days.rawValue, isOn: filter.days == days) { withAnimation(.arrive) { filter.days = filter.days == days ? nil : days } } })
            }
            HStack(spacing: 8) {
                Button { withAnimation(.settle) { filter = .init() } } label: { Text("Clear").font(.look(17, .bold)).padding(.horizontal, 20).frame(height: 48) }.buttonStyle(.key()).disabled(filter.isEmpty)
                Button(action: close) { Text(show).font(.look(17, .bold)).contentTransition(.numericText()).frame(maxWidth: .infinity).frame(height: 48) }.buttonStyle(.key(.amber, ledge: 3))
            }
        }
        .padding(14)
    }
}

/// A range under small bars, which count what lies in each step. The finger moves the nearer end.
private struct SpanSlider: View {
    let name: String
    let values: [Double]
    let unit: Double
    let unitName: String
    @Binding var span: RouteFilter.Span?
    /// It stays while the slider shows, so no end moves under the finger.
    @State private var scale: SpanScale
    @State private var holdsHigh: Bool?
    private static let bars: CGFloat = 34

    init(name: String, values: [Double], unit: Double, unitName: String, span: Binding<RouteFilter.Span?>) {
        self.name = name; self.values = values; self.unit = unit; self.unitName = unitName; _span = span
        _scale = State(initialValue: SpanScale(values, unit: unit, holding: span.wrappedValue))
    }

    var body: some View {
        let ends = scale.ends(of: span), most = max(1, scale.bars.max() ?? 1)
        VStack(spacing: 6) {
            HStack(alignment: .firstTextBaseline) {
                Text(name).font(.look(17, .bold)).foregroundStyle(Look.ink)
                Spacer()
                Text(span?.words(unit: unit, name: unitName) ?? "Any").font(.look(15, span == nil ? .regular : .semibold)).foregroundStyle(span == nil ? Look.inkSoft : Look.ink)
            }
            .accessibilityHidden(true)
            GeometryReader { area in
                let step = (area.size.width - SliderKnob.width) / CGFloat(SpanScale.steps), edge = SliderKnob.width / 2
                VStack(spacing: 0) {
                    HStack(alignment: .bottom, spacing: 2) {
                        ForEach(0..<SpanScale.steps, id: \.self) { bar in
                            let count = scale.bars[bar], isIn = bar >= ends.lowerBound && bar < ends.upperBound
                            RoundedRectangle(cornerRadius: 1.5).fill(count > 0 && isIn ? Look.rust : Look.fill)
                                .frame(height: count > 0 ? max(4, Self.bars * CGFloat(count) / CGFloat(most)) : 2)
                        }
                    }
                    .frame(height: Self.bars, alignment: .bottom).padding(.horizontal, edge)
                    ZStack(alignment: .leading) {
                        Capsule().fill(Look.fill).frame(height: 4).padding(.horizontal, edge)
                        Capsule().fill(Look.rust).frame(width: step * CGFloat(ends.count - 1), height: 4).offset(x: edge + step * CGFloat(ends.lowerBound))
                        SliderKnob().offset(x: step * CGFloat(ends.lowerBound))
                        SliderKnob().offset(x: step * CGFloat(ends.upperBound))
                    }
                    .frame(height: 36)
                }
                .contentShape(Rectangle())
                .gesture(DragGesture(minimumDistance: 0).onChanged { finger in
                    let place = (finger.location.x - edge) / step
                    let isHigh = holdsHigh ?? (abs(place - CGFloat(ends.upperBound)) < abs(place - CGFloat(ends.lowerBound)))
                    holdsHigh = isHigh
                    move(isHigh, to: Int(place.rounded()))
                }.onEnded { _ in holdsHigh = nil })
            }
            .frame(height: Self.bars + 36)
        }
        .animation(.arrive, value: ends)
        .sensoryFeedback(.selection, trigger: ends)
        .accessibilityElement(children: .ignore)
        .accessibilityChildren {
            ForEach([false, true], id: \.self) { isHigh in
                Rectangle().accessibilityLabel(name + (isHigh ? ", to" : ", from")).accessibilityValue(span?.words(unit: unit, name: unitName) ?? "Any")
                    .accessibilityAdjustableAction { way in let ends = scale.ends(of: span); move(isHigh, to: (isHigh ? ends.upperBound : ends.lowerBound) + (way == .increment ? 1 : -1)) }
            }
        }
    }
    private func move(_ isHigh: Bool, to place: Int) {
        let ends = scale.ends(of: span), next = SpanScale.moved(ends, isHigh: isHigh, to: place)
        if next != ends { span = scale.span(next) }
    }
}
#endif
