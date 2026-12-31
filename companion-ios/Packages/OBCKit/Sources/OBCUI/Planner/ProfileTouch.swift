#if os(iOS)
import SwiftUI
import UIKit

/// The touch of the profile. Two fingers zoom it, as in every scroll view of iOS: an empty one lies over the profile, and the
/// profile draws the part that it shows. One finger moves the marker while the whole route shows. On a part of the route it moves
/// that part, or the marker when it starts there. A tap puts the marker down.
struct ProfileTouch: UIViewRepresentable {
    /// The scroll view is this much wider than the profile on both sides, so a finger finds a marker at the edge.
    static let margin = Look.edge
    private static let shortest = 500.0
    let length: Double
    /// The width of the profile.
    let width: CGFloat
    /// The place of the marker in metres. Nil while there is none.
    @Binding var marker: Double?
    @Binding var window: ClosedRange<Double>?
    /// The fingers are up and the profile stands still.
    let onRest: () -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }
    func makeUIView(context: Context) -> UIScrollView {
        let scroll = Scroll(), touch = context.coordinator
        scroll.delegate = touch
        scroll.contentInsetAdjustmentBehavior = .never
        scroll.contentInset = .init(top: 0, left: Self.margin, bottom: 0, right: Self.margin)
        scroll.showsHorizontalScrollIndicator = false; scroll.showsVerticalScrollIndicator = false
        scroll.bounces = false; scroll.bouncesZoom = false; scroll.scrollsToTop = false
        scroll.addSubview(touch.content)
        let grab = touch.grab, tap = UITapGestureRecognizer(target: touch, action: #selector(Coordinator.put))
        grab.addTarget(touch, action: #selector(Coordinator.drag)); grab.maximumNumberOfTouches = 1
        for recognizer in [grab, tap] { recognizer.delegate = touch; scroll.addGestureRecognizer(recognizer) }
        scroll.panGestureRecognizer.require(toFail: grab)
        return scroll
    }
    func updateUIView(_ scroll: UIScrollView, context: Context) {
        let touch = context.coordinator, isNew = touch.parent.length != length || touch.content.bounds.width != width
        touch.parent = self
        if isNew || window != touch.shown { touch.show(window, in: scroll, isNew: isNew) }
    }

    /// A finger up or down is the drawer's.
    private final class Scroll: UIScrollView {
        override func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
            guard recognizer === panGestureRecognizer else { return super.gestureRecognizerShouldBegin(recognizer) }
            let speed = panGestureRecognizer.velocity(in: self)
            // While the profile glides, iOS asks before the finger has any speed.
            return isDecelerating || abs(speed.x) > abs(speed.y)
        }
    }

    @MainActor final class Coordinator: NSObject, UIScrollViewDelegate, UIGestureRecognizerDelegate {
        var parent: ProfileTouch
        let content = UIView(), grab = UIPanGestureRecognizer()
        /// What the scroll view shows. When the window is another one, something else has changed it.
        private(set) var shown: ClosedRange<Double>?
        private var isSetting = false
        /// Where the last finger came down, and where the marker was when the finger took it or called it.
        private var start: CGFloat = 0, held: CGFloat = 0
        init(_ parent: ProfileTouch) { self.parent = parent }

        func show(_ window: ClosedRange<Double>?, in scroll: UIScrollView, isNew: Bool) {
            isSetting = true; defer { isSetting = false }
            let length = max(parent.length, 1), part = window ?? 0...length
            if isNew {
                scroll.zoomScale = 1
                // Next to no height, so it moves only along the route.
                content.frame = CGRect(x: 0, y: 0, width: parent.width, height: 0.001)
                scroll.contentSize = content.frame.size
                scroll.maximumZoomScale = max(1, length / ProfileTouch.shortest)
            }
            scroll.zoomScale = length / max(1, part.upperBound - part.lowerBound)
            scroll.setContentOffset(CGPoint(x: x(part.lowerBound) - ProfileTouch.margin, y: 0), animated: false)
            shown = window
        }

        /// Places on the content, which is as long as the whole route.
        private func x(_ meters: Double) -> CGFloat { CGFloat(meters / max(parent.length, 1)) * content.frame.width }
        private func meters(_ x: CGFloat) -> Double { min(parent.length, max(0, Double(x / max(1, content.frame.width)) * parent.length)) }

        func viewForZooming(in scroll: UIScrollView) -> UIView? { content }
        func scrollViewDidZoom(_ scroll: UIScrollView) { follow(scroll) }
        func scrollViewDidScroll(_ scroll: UIScrollView) { follow(scroll) }
        private func follow(_ scroll: UIScrollView) {
            guard !isSetting, parent.width > 0 else { return }
            let left = min(max(0, content.frame.width - parent.width), max(0, scroll.contentOffset.x + ProfileTouch.margin))
            shown = scroll.zoomScale > 1.001 ? meters(left)...meters(left + parent.width) : nil
            if parent.window != shown { parent.window = shown }
        }
        func scrollViewDidEndZooming(_ scroll: UIScrollView, with view: UIView?, atScale scale: CGFloat) { rest(scroll) }
        func scrollViewDidEndDragging(_ scroll: UIScrollView, willDecelerate: Bool) { if !willDecelerate { rest(scroll) } }
        func scrollViewDidEndDecelerating(_ scroll: UIScrollView) { rest(scroll) }
        private func rest(_ scroll: UIScrollView) { if !scroll.isDragging, !scroll.isZooming { parent.onRest() } }

        /// A new marker stands under the finger at once. One that is there glides to it.
        @objc func put(_ tap: UITapGestureRecognizer) { withAnimation(parent.marker == nil ? nil : .arrive) { set(tap.location(in: tap.view).x) } }
        @objc func drag(_ grab: UIPanGestureRecognizer) {
            guard let scroll = grab.view as? UIScrollView else { return }
            switch grab.state {
            case .began:
                // iOS hears a drag only after some way, so the marker catches up with the finger.
                held = (isOnMarker ? x(parent.marker ?? 0) : start) + grab.location(in: scroll).x - start - grab.translation(in: scroll).x
                UISelectionFeedbackGenerator().selectionChanged(); fallthrough
            case .changed:
                // A second finger came down to zoom.
                if scroll.isZooming { grab.isEnabled = false; grab.isEnabled = true; return }
                let left = scroll.contentOffset.x + ProfileTouch.margin
                set(min(left + parent.width, max(left, held + grab.translation(in: scroll).x)))
            default: break
            }
        }
        private func set(_ x: CGFloat) { parent.marker = meters(x) }
        private var isOnMarker: Bool { parent.marker.map { abs(start - x($0)) < 26 } ?? false }

        func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
            guard recognizer === grab else { return true }
            let speed = grab.velocity(in: grab.view)
            return abs(speed.x) > abs(speed.y) && (shown == nil || isOnMarker)
        }
        func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
            recognizer === grab && other is UIPinchGestureRecognizer
        }
        /// A tap on a profile that still glides only stops it.
        func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            if recognizer === grab { start = touch.location(in: recognizer.view).x; return true }
            return (recognizer.view as? UIScrollView)?.isDecelerating != true
        }
    }
}
#endif
