#if os(iOS)
import SwiftUI

/// A drawer over the foot of a map. A finger moves it between its heights.
struct MapDrawer<Content: View>: View {
    let position: DrawerPosition
    let heights: DrawerHeights
    /// Something is on its way.
    var isBusy = false
    /// The finger let go, and the drawer comes to rest here.
    let rest: (DrawerPosition) -> Void
    /// Gets how far the finger has moved the drawer.
    @ViewBuilder let content: (CGFloat) -> Content
    @GestureState(resetTransaction: Transaction(animation: .settle)) private var pulled: CGFloat = 0
    @State private var list = DrawerPull()

    var body: some View {
        let shape = UnevenRoundedRectangle(topLeadingRadius: 16, topTrailingRadius: 16), drag = pulled + list.drag
        VStack(spacing: 0) {
            Capsule().fill(Look.lineStrong).frame(width: 38, height: 5)
                .frame(maxWidth: .infinity).frame(height: DrawerHeights.grip)
                .accessibilityElement().accessibilityLabel("Drawer").accessibilityAdjustableAction(step)
            content(drag).environment(list)
        }
        .frame(height: max(0, heights.height(from: position, drag: drag)), alignment: .top)
        .clipShape(shape)
        .background { shape.fill(Look.parchment).shadow(color: .black.opacity(0.16), radius: 11, y: -4) }
        .contentShape(shape)
        .gesture(pull)
        .onChange(of: position, initial: true) { list.end = { drag, predicted in settle(drag, predicted) } }
        .overlay(alignment: .top) { if isBusy { BusyLine().padding(.horizontal, 16).transition(.opacity.animation(.easeOut(duration: 0.15).delay(0.12))) } }
    }

    private var pull: some Gesture {
        DragGesture(minimumDistance: 6, coordinateSpace: .global)
            .updating($pulled) { value, pulled, _ in pulled = -value.translation.height }
            .onEnded { value in settle(-value.translation.height, -value.predictedEndTranslation.height) }
    }
    private func settle(_ drag: CGFloat, _ predicted: CGFloat) {
        let next = heights.position(from: position, drag: drag, predicted: predicted)
        withAnimation(.settle) { list.drag = 0; rest(next) }
    }
    private func step(_ direction: AccessibilityAdjustmentDirection) {
        let all = heights.positions, index = (all.firstIndex(of: position) ?? 0) + (direction == .increment ? 1 : -1)
        if all.indices.contains(index) { withAnimation(.settle) { rest(all[index]) } }
    }
}

/// Takes a drawer along when a list in it is at its upper end and the finger goes on.
@MainActor @Observable private final class DrawerPull {
    var drag: CGFloat = 0
    @ObservationIgnored var end: (_ drag: CGFloat, _ predicted: CGFloat) -> Void = { _, _ in }
}

/// Stands behind what a list of a drawer scrolls.
struct DrawerEdge: UIViewRepresentable {
    @Environment(DrawerPull.self) private var pull

    func makeUIView(context: Context) -> Finder { Finder(pull: pull) }
    func updateUIView(_ view: Finder, context: Context) {}

    final class Finder: UIView {
        private let pull: DrawerPull
        private weak var list: UIScrollView?
        /// Where the finger was when the list came to its end.
        private var start: CGFloat?

        fileprivate init(pull: DrawerPull) { self.pull = pull; super.init(frame: .zero); isUserInteractionEnabled = false }
        required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

        override func didMoveToWindow() {
            super.didMoveToWindow()
            var view = superview
            while let next = view, !(next is UIScrollView) { view = next.superview }
            guard let found = view as? UIScrollView, found !== list else { return }
            list = found
            found.panGestureRecognizer.addTarget(self, action: #selector(panned))
        }
        @objc private func panned(_ pan: UIPanGestureRecognizer) {
            guard let list else { return }
            let at = pan.translation(in: nil).y
            switch pan.state {
            case .changed:
                if start == nil, list.contentOffset.y <= 0, pan.velocity(in: nil).y > 0 { start = at; list.bounces = false }
                guard let start else { return }
                pull.drag = min(0, start - at)
                // The finger went back, so the list scrolls again.
                if at < start { self.start = nil; list.bounces = true } else { list.contentOffset.y = 0 }
            case .ended, .cancelled, .failed:
                guard let start else { return }
                self.start = nil; list.bounces = true
                pull.end(start - at, start - at - pan.velocity(in: nil).y * 0.25)
            default: break
            }
        }
    }
}

private struct BusyLine: View {
    @State private var isAcross = false
    var body: some View {
        GeometryReader { area in
            Capsule().fill(Look.route).frame(width: area.size.width * 0.3)
                .offset(x: isAcross ? area.size.width : -area.size.width * 0.3)
                .animation(.easeInOut(duration: 1).repeatForever(autoreverses: false), value: isAcross)
        }
        .frame(height: 2.5).clipped()
        .onAppear { isAcross = true }
        .accessibilityElement().accessibilityLabel("One moment")
    }
}

/// Whose map it is. A tap shows all sources.
struct MapCredit: View {
    let map: PlannerMapHandle

    var body: some View {
        Button { map.showCredits() } label: {
            Text("© OpenStreetMap").font(.look(11)).foregroundStyle(Look.ink.opacity(0.7))
                .padding(.horizontal, 4).padding(.vertical, 1).background(Look.parchment.opacity(0.75), in: RoundedRectangle(cornerRadius: 3))
                .frame(height: 24).contentShape(FingerShape(isWide: false))
        }
        .buttonStyle(QuietPress())
    }
}
#endif
