#if os(iOS)
import SwiftUI
import UIKit.UIGestureRecognizerSubclass

/// A large target for a tap alone: a finger that moves is a swipe, and it opens nothing. The tap of SwiftUI
/// allows a short swipe.
struct TapPress: PrimitiveButtonStyle {
    @Environment(\.isEnabled) private var isEnabled
    @State private var isPressed = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label.opacity(isPressed ? 0.7 : 1)
            // A finger that starts to scroll does not dim the target.
            .animation(isPressed ? .press.delay(0.06) : .arrive, value: isPressed)
            .overlay { if isEnabled { StillTap(isPressed: $isPressed, action: configuration.trigger) } }
    }
}

private struct StillTap: UIViewRepresentable {
    @Binding var isPressed: Bool
    let action: () -> Void

    func makeUIView(context: Context) -> UIView {
        let view = UIView()
        view.addGestureRecognizer(Recognizer())
        return view
    }
    func updateUIView(_ view: UIView, context: Context) {
        let recognizer = view.gestureRecognizers?.first as? Recognizer
        recognizer?.onPress = { isPressed = $0 }
        recognizer?.onTap = action
    }

    private final class Recognizer: UITapGestureRecognizer {
        var onPress: (Bool) -> Void = { _ in }, onTap: () -> Void = {}
        private var start = CGPoint.zero

        init() { super.init(target: nil, action: nil); addTarget(self, action: #selector(tap)) }
        @objc private func tap() { onTap() }
        override func touchesBegan(_ touches: Set<UITouch>, with event: UIEvent) {
            super.touchesBegan(touches, with: event)
            start = touches.first?.location(in: nil) ?? .zero; onPress(true)
        }
        override func touchesMoved(_ touches: Set<UITouch>, with event: UIEvent) {
            super.touchesMoved(touches, with: event)
            if isSwipe(touches) { state = .failed }
        }
        override func touchesEnded(_ touches: Set<UITouch>, with event: UIEvent) {
            if isSwipe(touches) { state = .failed } else { super.touchesEnded(touches, with: event) }
        }
        /// The recognizer's own location stays where the tap began.
        private func isSwipe(_ touches: Set<UITouch>) -> Bool {
            touches.first.map { let now = $0.location(in: nil); return hypot(now.x - start.x, now.y - start.y) > 8 } ?? false
        }
        override func reset() { super.reset(); onPress(false) }
    }
}
#endif
