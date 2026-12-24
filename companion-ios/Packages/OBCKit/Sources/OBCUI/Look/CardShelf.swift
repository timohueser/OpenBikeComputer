#if os(iOS)
import SwiftUI

/// The title of a part of a page. With `open` it leads to all of the part.
struct PartTitle: View {
    let title: String
    /// What stands before the chevron, such as "All 39".
    var all: String?
    var open: (() -> Void)?

    var body: some View {
        if let open {
            Button(action: open) {
                HStack(spacing: 5) {
                    name
                    Spacer(minLength: 8)
                    if let all { Text(all).font(.look(15, .semibold)).foregroundStyle(Look.inkSoft) }
                    Icon(.chevron, 16).foregroundStyle(Look.inkSoft)
                }
                .frame(height: 44).contentShape(Rectangle())
            }
            .buttonStyle(QuietPress())
        } else { name.frame(maxWidth: .infinity, minHeight: 44, alignment: .leading) }
    }
    private var name: some View { Text(title).font(.look(19, .bold)).foregroundStyle(Look.ink).lineLimit(1).accessibilityAddTraits(.isHeader) }
}

/// Cards in a row, two in the width. The space between them is that at the edge, so no third one peeks in.
struct CardShelf<Item: Identifiable, Card: View>: View {
    /// The height of the lines under a picture, and of one line more.
    @ScaledMetric(relativeTo: .body) private var words = 44.0
    @ScaledMetric(relativeTo: .body) private var line = 18.0
    let items: [Item]
    let name: KeyPath<Item, String>
    /// One card alone takes the whole width.
    var fills = false
    @ViewBuilder let card: (Item) -> Card

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            LazyHStack(alignment: .top, spacing: Look.edge) {
                ForEach(items) { card($0).containerRelativeFrame(.horizontal, count: fills ? min(items.count, 2) : 2, spacing: Look.edge) }
            }
            .scrollTargetLayout()
        }
        .contentMargins(.horizontal, Look.edge, for: .scrollContent)
        .scrollTargetBehavior(.viewAligned).scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        .frame(height: RouteStill.card.height + 6 + words + (items.contains { CardName.wraps($0[keyPath: name]) } ? line : 0))
    }
}

/// The name under a picture. It takes a second line rather than lose its end.
struct CardName: View {
    let name: String
    var body: some View {
        Text(name).font(.look(15, .bold)).foregroundStyle(Look.ink).lineLimit(2).multilineTextAlignment(.leading).fixedSize(horizontal: false, vertical: true)
    }
    /// Two cards in the width.
    static let columns = [GridItem(spacing: Look.edge, alignment: .top), GridItem(alignment: .top)]
    static func wraps(_ name: String) -> Bool { (name as NSString).size(withAttributes: [.font: Look.wordFont(15, .bold)]).width > RouteStill.card.width }
}

/// Joined keys of the same width, of which one or none is on.
struct JoinedKeys: View {
    struct Item { let name: String; var icon: String?; var glyph: Glyph?; let isOn: Bool; let action: () -> Void }
    let items: [Item]
    var height: CGFloat = 44
    var font = Font.look(16, .semibold)

    var body: some View {
        HStack(spacing: -1) {
            ForEach(Array(items.enumerated()), id: \.offset) { index, item in
                Button(action: item.action) {
                    HStack(spacing: 7) {
                        if let glyph = item.glyph { Icon(glyph, 22) } else if let icon = item.icon { Icon(named: icon, 20) }
                        Text(item.name).font(font).lineLimit(1).minimumScaleFactor(0.75)
                    }
                    .padding(.horizontal, 4).frame(maxWidth: .infinity).frame(height: height)
                }
                .buttonStyle(.key(.plain, items.count == 1 ? .alone : index == 0 ? .leading : index == items.count - 1 ? .trailing : .middle, isOn: item.isOn))
                .accessibilityAddTraits(item.isOn ? .isSelected : [])
            }
        }
    }
}
#endif
