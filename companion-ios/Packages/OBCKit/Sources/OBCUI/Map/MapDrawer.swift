#if os(iOS)
import SwiftUI

/// A drawer over the foot of a map. A finger moves it between its heights.
struct MapDrawer<Content: View>: View {
    let position: DrawerPosition
    let heights: DrawerHeights
    /// The finger let go, and the drawer comes to rest here.
    let rest: (DrawerPosition) -> Void
    /// Gets how far the finger has moved the drawer.
    @ViewBuilder let content: (CGFloat) -> Content
    @GestureState(resetTransaction: Transaction(animation: .settle)) private var drag: CGFloat = 0

    var body: some View {
        let shape = UnevenRoundedRectangle(topLeadingRadius: 16, topTrailingRadius: 16)
        VStack(spacing: 0) {
            Capsule().fill(Look.lineStrong).frame(width: 38, height: 5)
                .frame(maxWidth: .infinity).frame(height: DrawerHeights.grip)
                .accessibilityElement().accessibilityLabel("Drawer").accessibilityAdjustableAction(step)
            content(drag)
        }
        .frame(height: max(0, heights.height(from: position, drag: drag)), alignment: .top)
        .clipShape(shape)
        .background { shape.fill(Look.parchment).shadow(color: .black.opacity(0.16), radius: 11, y: -4) }
        .contentShape(shape)
        .gesture(pull)
    }

    private var pull: some Gesture {
        DragGesture(minimumDistance: 6, coordinateSpace: .global)
            .updating($drag) { value, drag, _ in drag = -value.translation.height }
            .onEnded { value in
                let next = heights.position(from: position, drag: -value.translation.height, predicted: -value.predictedEndTranslation.height)
                withAnimation(.settle) { rest(next) }
            }
    }
    private func step(_ direction: AccessibilityAdjustmentDirection) {
        let all = heights.positions, index = (all.firstIndex(of: position) ?? 0) + (direction == .increment ? 1 : -1)
        if all.indices.contains(index) { withAnimation(.settle) { rest(all[index]) } }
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
