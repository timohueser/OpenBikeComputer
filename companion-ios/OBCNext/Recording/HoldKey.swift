import SwiftUI

struct HoldKey: View {
    let title: String
    let icon: String
    var destructive = false
    let commit: () -> Void
    @State private var progress = 0.0
    @State private var completed = false
    @State private var down = false
    @Environment(\.accessibilityReduceMotion) private var reduced
    @Environment(\.isEnabled) private var enabled
    @Environment(\.scenePhase) private var scene
    @AppStorage("haptics") private var haptics = true

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 8)
        Label(title, systemImage: icon)
            .font(.subheadline.bold()).lineLimit(1).minimumScaleFactor(0.7)
            .frame(maxWidth: .infinity, minHeight: 54)
            .foregroundStyle(destructive ? Ink.danger : Ink.onAmber)
            .background {
                shape.fill(destructive ? Ink.surface : Ink.amber)
                GeometryReader { geo in
                    Rectangle().fill((destructive ? Ink.danger : Ink.rust).opacity(0.24))
                        .frame(width: geo.size.width * progress)
                }.clipShape(shape)
            }
            .overlay(shape.strokeBorder(destructive ? Ink.danger.opacity(0.6) : Ink.rust))
            .background(shape.fill(destructive ? Ink.danger : Ink.rust).offset(y: down ? 0 : 2))
            .offset(y: down ? 2 : 0)
            .contentShape(shape)
            .onLongPressGesture(minimumDuration: 0.5, maximumDistance: 24) {
                guard enabled, !completed, scene == .active else { return }
                completed = true
                if haptics { UINotificationFeedbackGenerator().notificationOccurred(.success) }
                commit()
            } onPressingChanged: { pressed in
                down = pressed
                if pressed { completed = false }
                withAnimation(reduced ? nil : pressed ? .linear(duration: 0.5) : .easeOut(duration: 0.15)) {
                    progress = pressed ? 1 : 0
                }
            }
            .accessibilityAddTraits(.isButton)
            .accessibilityLabel(title)
            .accessibilityHint("Hold for half a second, or double tap with VoiceOver.")
            .accessibilityAction { if enabled { commit() } }
    }
}
