import SwiftUI

/// Tabs that stand for the title of a page, as in the web planner: words, the open one in ink with a bar under it.
/// Joined keys set a value; tabs change what the page shows.
struct TitleTabs<Value: Hashable>: View {
    struct Tab { let value: Value; let name: String; let count: Int }
    let tabs: [Tab]
    @Binding var open: Value
    @Namespace private var bar

    var body: some View {
        HStack(spacing: 22) {
            ForEach(tabs, id: \.value) { tab in
                let isOpen = tab.value == open
                Button { withAnimation(.arrive) { open = tab.value } } label: {
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text(tab.name).font(.look(21, .bold)).foregroundStyle(isOpen ? Look.ink : Look.inkFaint)
                        if tab.count > 0 { Text(tab.count.formatted()).font(.figures(14)).foregroundStyle(isOpen ? Look.inkSoft : Look.inkFaint).contentTransition(.numericText()) }
                    }
                    .lineLimit(1).frame(height: 44)
                    .overlay(alignment: .bottom) { if isOpen { Rectangle().fill(Look.ink).frame(height: 3).matchedGeometryEffect(id: "bar", in: bar) } }
                    .contentShape(Rectangle())
                }
                .buttonStyle(QuietPress()).accessibilityAddTraits(isOpen ? [.isHeader, .isSelected] : [])
            }
        }
    }
}
