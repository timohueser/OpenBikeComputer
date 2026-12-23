#if os(iOS)
import SwiftUI

/// Dims the phone of a locked ride. A touch brings the light back for a few seconds.
struct RideLock: ViewModifier {
    let isLocked: Bool
    @GestureState private var isTouched = false
    @State private var light = PhoneLight()
    @Environment(\.scenePhase) private var phase

    private struct Moment: Equatable { let isLocked, isTouched: Bool }

    func body(content: Content) -> some View {
        content
            .contentShape(Rectangle())
            .simultaneousGesture(DragGesture(minimumDistance: 0).updating($isTouched) { _, isTouched, _ in isTouched = true }, including: isLocked ? .all : .subviews)
            // A wet sleeve does not close the app.
            .defersSystemGestures(on: isLocked ? .all : [])
            .persistentSystemOverlays(isLocked ? .hidden : .automatic)
            .task(id: Moment(isLocked: isLocked && phase == .active, isTouched: isTouched)) {
                light.restore()
                guard isLocked, phase == .active, !isTouched, (try? await Task.sleep(for: .seconds(4))) != nil else { return }
                await light.dim()
            }
    }
}

/// The brightness of the phone. iOS keeps what an app sets, so the rider's own value comes back.
@MainActor private final class PhoneLight {
    private var own: CGFloat?

    func dim() async {
        let screen = UIScreen.main, own = screen.brightness
        self.own = own
        for step in 1...20 {
            screen.brightness = own * (1 - 0.6 * CGFloat(step) / 20)
            guard (try? await Task.sleep(for: .milliseconds(25))) != nil else { return }
        }
    }
    func restore() {
        if let own { UIScreen.main.brightness = own }
        own = nil
    }
}
#endif
