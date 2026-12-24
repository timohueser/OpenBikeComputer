import SwiftUI

/// Rows on one sheet, with a line between them.
struct RowSheet<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        VStack(spacing: 0) { content }
            // Each row has its line at the top, so the one of the first row goes under the edge.
            .padding(.top, -1)
            .background(Look.key)
            .clipShape(RoundedRectangle(cornerRadius: Look.radius))
            .overlay { RoundedRectangle(cornerRadius: Look.radius).strokeBorder(Look.line) }
    }
}

struct Row<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        HStack(spacing: 12) { content }
            .padding(.leading, 14).padding(.trailing, 10).padding(.vertical, 8).frame(maxWidth: .infinity, minHeight: 60, alignment: .leading)
            .overlay(alignment: .top) { Rectangle().fill(Look.line).frame(height: 1) }
            .contentShape(Rectangle())
    }
}

/// The name of a row, with a quiet line under it.
struct RowText: View {
    let title: String
    var words: String?
    var isDanger = false

    var body: some View {
        VStack(alignment: .leading, spacing: 1) {
            Text(title).font(.look(17, .semibold)).foregroundStyle(Look.ink)
            if let words { Text(words).font(.look(14)).foregroundStyle(isDanger ? Look.danger : Look.inkSoft).contentTransition(.opacity).fixedSize(horizontal: false, vertical: true) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A key with a word at the end of a row.
struct RowKey: View {
    let name: String
    var tone = KeyStyle.Tone.plain
    let action: () -> Void

    var body: some View {
        Button(action: action) { Text(name).font(.look(15, .bold)).lineLimit(1).fixedSize().padding(.horizontal, 14).frame(height: 40) }.buttonStyle(.key(tone))
    }
}

/// Takes away what a row stands for. What no other key brings back asks for a second tap.
struct RemoveKey: View {
    let label: String
    var glyph = Glyph.trash
    var asks = false
    let remove: () -> Void
    @State private var isSure = false

    var body: some View {
        ZStack {
            if isSure {
                RowKey(name: "Remove it", action: remove).transition(.opacity)
            } else {
                Button { if asks { withAnimation(.arrive) { isSure = true } } else { remove() } } label: {
                    Icon(glyph, 19).foregroundStyle(Look.inkSoft).frame(width: 40, height: 44).contentShape(Rectangle())
                }
                .buttonStyle(QuietPress()).accessibilityLabel(label)
            }
        }
        .task(id: isSure) {
            guard isSure, (try? await Task.sleep(for: .seconds(4))) != nil else { return }
            withAnimation(.arrive) { isSure = false }
        }
    }
}

/// Kilometres or miles.
struct UnitKeys: View {
    /// Nil while no one knows it.
    let isMiles: Bool?
    let set: (Bool) -> Void

    var body: some View {
        HStack(spacing: -1) {
            ForEach([false, true], id: \.self) { side in
                Button { withAnimation(.arrive) { set(side) } } label: { Text(side ? "mi" : "km").font(.look(16, .bold)).frame(width: 56, height: 40) }
                    .buttonStyle(.key(.plain, side ? .trailing : .leading, isOn: side == isMiles))
                    .accessibilityLabel(side ? "Miles" : "Kilometres").accessibilityAddTraits(side == isMiles ? .isSelected : [])
            }
        }
        .disabled(isMiles == nil)
    }
}
