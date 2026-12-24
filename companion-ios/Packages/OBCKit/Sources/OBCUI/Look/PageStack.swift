#if os(iOS)
import SwiftUI

/// Pages that lie over a first one. Each comes from the right, and what is under it moves a little to the left.
struct PageStack<Step: Hashable, Root: View, Inner: View>: View {
    let steps: [Step]
    @ViewBuilder let root: Root
    @ViewBuilder let inner: (Step) -> Inner
    @Environment(\.accessibilityReduceMotion) private var isStill

    var body: some View {
        ZStack {
            level(root, isTop: steps.isEmpty)
            ForEach(Array(steps.enumerated()), id: \.element) { index, step in
                level(inner(step), isTop: index == steps.count - 1).transition(.page).zIndex(Double(index + 1))
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
    private func level(_ page: some View, isTop: Bool) -> some View {
        page.offset(x: isTop || isStill ? 0 : -14).accessibilityElement(children: isTop ? .contain : .ignore).accessibilityHidden(!isTop)
    }
}
#endif
