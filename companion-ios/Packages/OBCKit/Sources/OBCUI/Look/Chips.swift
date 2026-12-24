import SwiftUI

/// A choice in a word, as a key. It is as wide as its word.
struct ChipKey: View {
    let label: String
    var icon: String?
    var isOn = false
    /// A chosen one that a tap takes away.
    var goes = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                if let icon { Icon(named: icon, 17) }
                Text(label).font(.look(15, .semibold)).lineLimit(1)
                if goes { Icon(.close, 13).foregroundStyle(Look.inkSoft) }
            }
            .padding(.horizontal, 12).frame(height: 38)
        }
        .buttonStyle(.key(isOn: isOn)).accessibilityAddTraits(isOn ? .isSelected : []).accessibilityHint(goes ? "Takes it away" : "")
    }
}

/// Lays its views out in lines, as words.
struct WrapLayout: Layout {
    let spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout Void) -> CGSize {
        CGSize(width: proposal.width ?? 0, height: places(subviews, width: proposal.width ?? .infinity).height)
    }
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout Void) {
        for (view, point) in zip(subviews, places(subviews, width: bounds.width).points) {
            view.place(at: CGPoint(x: bounds.minX + point.x, y: bounds.minY + point.y), proposal: .unspecified)
        }
    }
    private func places(_ subviews: Subviews, width: CGFloat) -> (points: [CGPoint], height: CGFloat) {
        var points: [CGPoint] = [], x: CGFloat = 0, y: CGFloat = 0, line: CGFloat = 0
        for size in subviews.map({ $0.sizeThatFits(.unspecified) }) {
            if x > 0, x + size.width > width { x = 0; y += line + spacing; line = 0 }
            points.append(CGPoint(x: x, y: y))
            x += size.width + spacing; line = max(line, size.height)
        }
        return (points, y + line)
    }
}
