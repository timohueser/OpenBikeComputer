#if os(iOS)
import SwiftUI
import UIKit

/// A finger on a strip of bars: a tap, or a move to the side. A finger up or down scrolls the page.
struct StripTouch: UIViewRepresentable {
    /// Gets the place of the finger from the left edge. True for a tap.
    let pick: (CGFloat, Bool) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(pick) }
    func makeUIView(context: Context) -> UIView {
        let view = UIView(), touch = context.coordinator
        let pan = UIPanGestureRecognizer(target: touch, action: #selector(Coordinator.slide)), tap = UITapGestureRecognizer(target: touch, action: #selector(Coordinator.tap))
        pan.maximumNumberOfTouches = 1; pan.delegate = touch
        view.addGestureRecognizer(pan); view.addGestureRecognizer(tap)
        return view
    }
    func updateUIView(_ view: UIView, context: Context) { context.coordinator.pick = pick }

    @MainActor final class Coordinator: NSObject, UIGestureRecognizerDelegate {
        var pick: (CGFloat, Bool) -> Void
        init(_ pick: @escaping (CGFloat, Bool) -> Void) { self.pick = pick }

        @objc func tap(_ tap: UITapGestureRecognizer) { pick(tap.location(in: tap.view).x, true) }
        @objc func slide(_ pan: UIPanGestureRecognizer) { if pan.state == .began || pan.state == .changed { pick(pan.location(in: pan.view).x, false) } }
        func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
            guard let pan = recognizer as? UIPanGestureRecognizer else { return true }
            let speed = pan.velocity(in: pan.view)
            return abs(speed.x) > abs(speed.y)
        }
    }
}
#endif
