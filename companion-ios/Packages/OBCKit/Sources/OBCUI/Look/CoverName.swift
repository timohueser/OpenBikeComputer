#if os(iOS)
import SwiftUI

/// The name over a picture. The pencil beside it changes it in its place.
struct CoverName: View {
    let name: String
    var size: CGFloat = 30
    /// The new name counts with each letter, for a page that another key ends.
    var isLive = false
    /// An empty name leaves the old one.
    let rename: (String) -> Void
    @State private var draft = ""
    @State private var isNaming = false
    @FocusState private var isWriting: Bool

    var body: some View {
        if isNaming {
            HStack(spacing: 4) {
                TextField("Name", text: $draft).font(.look(size, .bold)).tint(Look.amber).focused($isWriting).submitLabel(.done).autocorrectionDisabled()
                    .padding(.horizontal, 8).frame(height: 46)
                    .background(.black.opacity(0.45), in: RoundedRectangle(cornerRadius: Look.radius))
                    .overlay { RoundedRectangle(cornerRadius: Look.radius).strokeBorder(.white, lineWidth: 1.5) }
                    .selectsAll().onAppear { isWriting = true }
                    .onChange(of: isWriting) { if !isWriting { done() } }
                    .onChange(of: draft) { if isLive { take() } }
                Button(action: done) { Icon(.check, 20).frame(width: 44, height: 46).contentShape(Rectangle()) }.buttonStyle(QuietPress()).accessibilityLabel("Done")
            }
        } else {
            Button { draft = name; withAnimation(.arrive) { isNaming = true } } label: {
                ViewThatFits(in: .vertical) {
                    // The pencil follows the last word.
                    Text("\(name)\u{A0}\u{A0}\(Icon(.pencil, 20).inText)").fixedSize(horizontal: false, vertical: true)
                    HStack(alignment: .lastTextBaseline, spacing: 10) {
                        Text(name).lineLimit(2).minimumScaleFactor(0.75)
                        Icon(.pencil, 20).alignmentGuide(.lastTextBaseline) { $0[.bottom] }
                    }
                }
                .font(.look(size, .bold)).tracking(-0.5).multilineTextAlignment(.leading).frame(maxHeight: size * 2.6).contentShape(Rectangle())
            }
            .buttonStyle(QuietPress()).accessibilityLabel(name).accessibilityHint("Renames it").accessibilityAddTraits(.isHeader)
        }
    }

    private func take() {
        let new = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        if !new.isEmpty, new != name { rename(new) }
    }
    private func done() {
        guard isNaming else { return }
        take()
        withAnimation(.arrive) { isNaming = false }
    }
}
#endif
