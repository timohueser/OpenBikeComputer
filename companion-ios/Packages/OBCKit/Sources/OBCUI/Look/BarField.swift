#if os(iOS)
import SwiftUI

/// The search field of a rust bar. While the rider writes, it takes the whole bar.
struct BarField: View {
    /// `found` shows what was searched, with a key that ends it.
    enum Stage { case idle, writing, found }
    let stage: Stage
    @Binding var text: String
    var title = "Search"
    /// What the rider can write.
    let hint: String
    let label: String
    /// False while the list offers something that is not written.
    var takesKeys = true
    /// False where the page has its own key that starts the search.
    var hasKey = true
    let open: () -> Void
    let back: () -> Void
    let submit: () -> Void
    let close: () -> Void
    @FocusState private var isWriting: Bool

    var body: some View {
        HStack(spacing: 0) {
            if stage == .writing { key(.back, "Back", back) } else { Icon(.search, 20).frame(width: 44) }
            ZStack(alignment: .leading) {
                if text.isEmpty {
                    Text(stage == .writing ? hint : title).opacity(stage == .writing ? 0.7 : 0.85).transition(.identity).transaction { $0.animation = nil }
                        .accessibilityAddTraits(.isButton).accessibilityHidden(stage == .writing)
                }
                if stage == .writing {
                    TextField("", text: $text).focused($isWriting).submitLabel(.search).autocorrectionDisabled()
                        .tint(Look.amber).selectsAll().onSubmit(submit).accessibilityLabel(label)
                } else { Text(text).accessibilityAddTraits(.isButton) }
            }
            .font(.look(17)).lineLimit(1)
            Spacer(minLength: 0)
            if stage == .found { key(.close, "Close the search", close) }
            else if stage == .writing, !text.isEmpty {
                key(.close, "Clear") { text = ""; isWriting = true }.opacity(0.8)
                if hasKey {
                    Button(action: submit) { Icon(.arrow, 20).frame(width: 36, height: 34) }
                        .buttonStyle(KeyStyle(tone: .amber, isOnBar: true)).padding(.trailing, 5).padding(.bottom, 2).accessibilityLabel("Search")
                        .transition(.scale(scale: 0.7).combined(with: .opacity).animation(.arrive))
                }
            }
        }
        .foregroundStyle(Look.cream)
        .frame(height: 46)
        .background(Look.rustDeep, in: RoundedRectangle(cornerRadius: Look.radius))
        .contentShape(Rectangle())
        .onTapGesture { if stage != .writing || !takesKeys { open() } }
        .accessibilityElement(children: .contain)
        .animation(.arrive, value: text.isEmpty)
        .onChange(of: stage == .writing && takesKeys) { _, writes in isWriting = writes }
    }

    private func key(_ glyph: Glyph, _ label: String, _ action: @escaping () -> Void) -> some View {
        Button { withAnimation(.settle) { action() } } label: { Icon(glyph, 19).frame(width: 44, height: 46).contentShape(Rectangle()) }
            .buttonStyle(QuietPress()).accessibilityLabel(label).transition(.opacity)
    }
}
#endif
