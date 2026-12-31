#if os(iOS)
import SwiftUI

/// Joined keys of which one is down.
struct ChoiceKeys<Value: Hashable>: View {
    let all: [Value]
    @Binding var chosen: Value
    var size: CGFloat = 16
    let name: (Value) -> String

    var body: some View {
        HStack(spacing: -1) {
            ForEach(Array(all.enumerated()), id: \.element) { index, value in
                Button { withAnimation(.arrive) { chosen = value } } label: {
                    Text(name(value)).font(.look(size, .bold)).lineLimit(1).minimumScaleFactor(0.8).padding(.horizontal, 4).frame(maxWidth: .infinity).frame(height: 42)
                }
                .buttonStyle(.key(.plain, index == 0 ? .leading : index == all.count - 1 ? .trailing : .middle, isOn: value == chosen))
                .accessibilityAddTraits(value == chosen ? .isSelected : [])
            }
        }
    }
}

/// A switch with a square knob, as on the device.
struct SwitchKey: View {
    let name: String
    @Binding var isOn: Bool

    var body: some View {
        Button { withAnimation(.arrive) { isOn.toggle() } } label: {
            RoundedRectangle(cornerRadius: Look.radius).fill(isOn ? Look.amber : Look.fill)
                .overlay { RoundedRectangle(cornerRadius: Look.radius).strokeBorder(isOn ? Look.amberDeep : Look.lineStrong) }
                .overlay(alignment: isOn ? .trailing : .leading) {
                    RoundedRectangle(cornerRadius: 3).fill(Look.key).overlay { RoundedRectangle(cornerRadius: 3).strokeBorder(isOn ? Look.amberDeep : Look.lineStrong) }.frame(width: 26, height: 24).padding(3)
                }
                .frame(width: 58, height: 30).frame(height: 44).contentShape(Rectangle())
        }
        .buttonStyle(QuietPress()).accessibilityLabel(name).accessibilityValue(isOn ? "On" : "Off")
    }
}

/// A number between two keys. Below the first number is no number, where that has a meaning.
struct StepKeys: View {
    let name: String
    let steps: [Int]
    @Binding var value: Int?
    /// What the first tap gives where there is no number yet. Without it the number cannot go.
    var first: Int?
    let words: (Int) -> String

    init(name: String, steps: [Int], value: Binding<Int?>, first: Int, words: @escaping (Int) -> String) {
        self.name = name; self.steps = steps; _value = value; self.first = first; self.words = words
    }
    init(name: String, steps: [Int], value: Binding<Int>, words: @escaping (Int) -> String) {
        self.name = name; self.steps = steps; self.words = words
        _value = Binding { value.wrappedValue } set: { if let new = $0 { value.wrappedValue = new } }
    }

    var body: some View {
        Group {
            if let value {
                HStack(spacing: -1) {
                    key(.minus, "Less", .leading) { move(-1) }.disabled(first == nil && value <= steps[0])
                    Text(words(value)).font(.look(16, .bold)).foregroundStyle(Look.ink).contentTransition(.numericText(value: Double(value))).lineLimit(1).minimumScaleFactor(0.8)
                        .frame(width: 68, height: 40).background(Look.key).overlay { Rectangle().strokeBorder(Look.line) }
                    key(.plus, "More", .trailing) { move(1) }.disabled(value >= steps.last!)
                }
            } else {
                RowKey(name: "Set") { withAnimation(.arrive) { value = first } }
            }
        }
        .transition(.opacity)
        .accessibilityElement(children: .contain).accessibilityLabel(name)
    }

    private enum Sign: String { case minus = "M6 12h12", plus = "M6 12h12M12 6v12" }
    private func key(_ sign: Sign, _ label: String, _ place: KeyStyle.Place, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Path(SVGPath.path(sign.rawValue)).stroke(style: StrokeStyle(lineWidth: 2, lineCap: .round)).frame(width: 24, height: 24).frame(width: 42, height: 40)
        }
        .buttonStyle(.key(.plain, place)).buttonRepeatBehavior(.enabled).accessibilityLabel("\(label), \(name)")
    }
    private func move(_ by: Int) {
        guard let value, let index = steps.firstIndex(where: { $0 >= value }) else { return }
        withAnimation(.press) { self.value = index + by < 0 ? nil : steps[min(steps.count - 1, index + by)] }
    }
}

/// Five bars that a finger fills.
struct LevelBars: View {
    let name: String
    @Binding var level: Int
    private let bars = 5

    var body: some View {
        HStack(alignment: .bottom, spacing: 6) {
            ForEach(0..<bars, id: \.self) { bar in
                RoundedRectangle(cornerRadius: 3).fill(bar <= level ? Look.amber : Look.fill)
                    .overlay { RoundedRectangle(cornerRadius: 3).strokeBorder(bar <= level ? Look.amberDeep : Look.lineStrong) }
                    .frame(width: 26, height: 14 + CGFloat(bar) * 5)
            }
        }
        .frame(height: 44).contentShape(Rectangle())
        .gesture(DragGesture(minimumDistance: 0).onChanged { finger in
            let new = min(bars - 1, max(0, Int(finger.location.x / 32)))
            if new != level { withAnimation(.press) { level = new } }
        })
        .sensoryFeedback(.selection, trigger: level)
        .accessibilityElement().accessibilityLabel(name).accessibilityValue("\(level + 1) of \(bars)")
        .accessibilityAdjustableAction { level = min(bars - 1, max(0, level + ($0 == .increment ? 1 : -1))) }
    }
}

/// A key with a small light: lit while the thing is shown.
struct LightKey<Sign: View>: View {
    let name: String
    let isOn: Bool
    let toggle: () -> Void
    @ViewBuilder let sign: Sign

    var body: some View {
        Button { withAnimation(.arrive) { toggle() } } label: {
            VStack(spacing: 3) {
                sign.frame(height: 22)
                Text(name).font(.look(13, .semibold)).lineLimit(1).minimumScaleFactor(0.75)
            }
            .foregroundStyle(isOn ? Look.ink : Look.inkFaint).padding(.horizontal, 3)
            .frame(maxWidth: .infinity).frame(height: 58)
            .overlay(alignment: .topTrailing) {
                RoundedRectangle(cornerRadius: 1.5).fill(isOn ? Look.amber : Look.fill).overlay { RoundedRectangle(cornerRadius: 1.5).strokeBorder(isOn ? Look.amberDeep : Look.lineStrong, lineWidth: 0.75) }
                    .frame(width: 8, height: 8).padding(6)
            }
        }
        .buttonStyle(.key(.plain, isOn: !isOn)).accessibilityLabel(name).accessibilityAddTraits(isOn ? .isSelected : [])
    }
}
#endif
