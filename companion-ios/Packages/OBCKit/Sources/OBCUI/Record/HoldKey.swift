#if os(iOS)
import SwiftUI

/// A key that acts only after a hold, as on the device: it fills under the finger, and empties again when the finger leaves early.
struct HoldKey: View {
    private static let seconds = 0.8
    private static let red = Color(day: 0xDB6243, tent: 0xB5482C)
    let name: String
    /// Something is lost, so the key fills red.
    var loses = false
    /// False when it did not work. The key empties then.
    let action: () -> Bool
    @State private var isDown = false
    @State private var isDone = false

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: Look.radius), part = isDown || isDone ? 1.0 : 0
        HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 0) {
                Text(name).font(.look(19, .bold))
                Text("Hold").font(.look(14))
            }
            Spacer(minLength: 0)
            Wedge(part: part).frame(width: 17, height: 17).padding(4).overlay { Circle().strokeBorder(lineWidth: 2) }
        }
        .foregroundStyle(Look.ink)
        .padding(.horizontal, 12).frame(height: RideKey.height)
        .background { Look.fill.overlay { (loses ? Self.red : Look.amber).scaleEffect(x: part, anchor: .leading) } }
        .clipShape(shape).overlay { shape.strokeBorder(Look.ink, lineWidth: 1.5) }
        .animation(part == 1 ? .linear(duration: Self.seconds) : .easeOut(duration: 0.2), value: part)
        .contentShape(Rectangle())
        // The gesture only follows the finger. Its own clock starts before the fill, so the key would act before it is full.
        .onLongPressGesture(minimumDuration: .infinity, maximumDistance: 60) {} onPressingChanged: { isDown = $0 }
        .task(id: isDown) {
            guard isDown, (try? await Task.sleep(for: .seconds(Self.seconds))) != nil else { return }
            isDone = action()
        }
        .sensoryFeedback(trigger: isDone) { _, isDone in isDone ? loses ? .warning : .success : nil }
        .accessibilityElement(children: .ignore).accessibilityLabel(name).accessibilityAddTraits(.isButton)
        .accessibilityAction { isDone = action() }
    }
}

/// The hold as the dial of the device shows it. At rest it is a quarter, so it reads as a dial.
private struct Wedge: Shape {
    var part: Double
    var animatableData: Double { get { part } set { part = newValue } }

    func path(in rect: CGRect) -> Path {
        let middle = CGPoint(x: rect.midX, y: rect.midY)
        return Path {
            $0.move(to: middle)
            $0.addArc(center: middle, radius: rect.width / 2, startAngle: .degrees(-90), endAngle: .degrees(-90 + 360 * max(0.25, part)), clockwise: false)
        }
    }
}
#endif
