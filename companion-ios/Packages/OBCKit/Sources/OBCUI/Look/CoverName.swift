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
        // The pencil stands beside the last line.
        HStack(alignment: .lastTextBaseline, spacing: 4) {
            if isNaming {
                TextField("Name", text: $draft).font(.look(size, .bold)).tint(Look.amber).focused($isWriting).submitLabel(.done).autocorrectionDisabled()
                    .padding(.horizontal, 8).frame(height: 46)
                    .background(.black.opacity(0.45), in: RoundedRectangle(cornerRadius: Look.radius))
                    .overlay { RoundedRectangle(cornerRadius: Look.radius).strokeBorder(.white, lineWidth: 1.5) }
                    .selectsAll().onAppear { isWriting = true }
                    .onChange(of: isWriting) { if !isWriting { done() } }
                    .onChange(of: draft) { if isLive { take() } }
            } else {
                Text(name).font(.look(size, .bold)).tracking(-0.5).lineLimit(2).minimumScaleFactor(0.75).multilineTextAlignment(.leading).accessibilityAddTraits(.isHeader)
            }
            Button { if isNaming { done() } else { draft = name; withAnimation(.arrive) { isNaming = true } } } label: {
                Icon(isNaming ? .check : .pencil, 20).frame(width: 44, height: 46).contentShape(Rectangle()).alignmentGuide(.lastTextBaseline) { $0[VerticalAlignment.center] + size * 0.35 }
            }
            .buttonStyle(QuietPress()).accessibilityLabel(isNaming ? "Done" : "Rename")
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
