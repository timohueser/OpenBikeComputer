#if os(iOS)
import SwiftUI

/// A row of a menu: what a tap does, or one of several choices.
struct MenuRow: Identifiable {
    let name: String
    var glyph: Glyph?
    /// The chosen one has a check.
    var isOn: Bool?
    var isDanger = false
    let action: () -> Void
    var id: String { name }
}

/// A menu that grows out of its key. Lines stand between its groups.
struct MenuPanel: View {
    let groups: [[MenuRow]]
    let close: () -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(groups.enumerated()), id: \.offset) { index, rows in
                if index > 0 { Rectangle().fill(Look.line).frame(height: 1) }
                ForEach(rows) { row in
                    Button { close(); withAnimation(.settle) { row.action() } } label: { MenuLabel(name: row.name, glyph: row.glyph, isOn: row.isOn, isDanger: row.isDanger) }
                        .accessibilityAddTraits(row.isOn == true ? .isSelected : [])
                }
            }
        }
        .buttonStyle(MenuPress())
        .frame(width: 236).clipShape(RoundedRectangle(cornerRadius: 6)).floatPanel()
    }
}

struct MenuLabel: View {
    let name: String
    var glyph: Glyph?
    var isOn: Bool?
    var isDanger = false

    var body: some View {
        HStack(spacing: 12) {
            if let glyph { Icon(glyph, 19).foregroundStyle(isDanger ? Look.danger : Look.ink) }
            Text(name).font(.look(17, isOn == true ? .bold : .regular)).foregroundStyle(isDanger ? Look.danger : Look.ink).lineLimit(1)
            Spacer(minLength: 0)
            if isOn == true { Icon(.check, 18) }
        }
        .padding(.horizontal, 14).frame(height: 48).contentShape(Rectangle())
    }
}

extension View {
    /// Puts a menu over the page, `top` points under its upper edge. A tap beside it closes it.
    func menu(_ isOpen: Binding<Bool>, top: CGFloat, @ViewBuilder panel: @escaping (_ close: @escaping () -> Void) -> some View) -> some View {
        overlay(alignment: .topTrailing) {
            let close = { withAnimation(.arrive) { isOpen.wrappedValue = false } }
            if isOpen.wrappedValue {
                ZStack(alignment: .topTrailing) {
                    Color.clear.contentShape(Rectangle()).onTapGesture(perform: close).accessibilityHidden(true)
                    panel(close).padding(.top, top).padding(.trailing, Look.edge).transition(.panel(.topTrailing))
                }
                .transition(.identity)
            }
        }
    }
}
#endif
