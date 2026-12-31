import SwiftUI

/// The licence texts of what is built into the app.
struct Licence: Identifiable {
    let title: String
    let url: URL?
    var id: String { title }

    static let all = [
        Self(title: "Native libraries", url: Bundle.main.url(forResource: "THIRD-PARTY", withExtension: "md")),
        Self(title: "Planner search", url: Bundle.main.url(forResource: "third-party-licenses", withExtension: "txt", subdirectory: "PlannerSearch")),
        Self(title: "TrailView", url: Bundle.main.url(forResource: "third-party-licenses", withExtension: "txt", subdirectory: "TrailView")),
        Self(title: "MapLibre", url: Bundle.module.url(forResource: "MapLibre-LICENSE", withExtension: "txt", subdirectory: "Map")),
        Self(title: "Protomaps", url: Bundle.module.url(forResource: "Protomaps-LICENSE", withExtension: "txt", subdirectory: "Map")),
    ]
}

#if os(iOS)
struct LicencesPage: View {
    let close: () -> Void
    @State private var shown: Licence?

    var body: some View {
        ZStack {
            VStack(spacing: 0) {
                PageBar(title: "Licences", back: close)
                ScrollView {
                    RowSheet {
                        ForEach(Licence.all) { licence in
                            Button { withAnimation(.page) { shown = licence } } label: {
                                Row { RowText(title: licence.title); Icon(.chevron, 18).foregroundStyle(Look.inkSoft).padding(.trailing, 4) }
                            }
                            .buttonStyle(MenuPress())
                        }
                    }
                    .padding(.horizontal, Look.edge).padding(.vertical, 16)
                }
            }
            .background { Look.parchment }.pullsBack(close)
            .offset(x: shown == nil ? 0 : -14).accessibilityHidden(shown != nil)
            if let shown {
                VStack(spacing: 0) {
                    PageBar(title: shown.title, back: back)
                    LongText(url: shown.url)
                }
                .background { Look.parchment }.pullsBack(back).transition(.page).zIndex(1)
            }
        }
    }
    private func back() { withAnimation(.page) { shown = nil } }
}

/// A long text, which UIKit lays out as the reader scrolls.
private struct LongText: UIViewRepresentable {
    let url: URL?

    func makeUIView(context: Context) -> UITextView {
        let view = UITextView()
        view.isEditable = false
        view.backgroundColor = .clear
        view.font = Look.wordFont(14); view.textColor = UIColor(Look.ink)
        view.textContainerInset = UIEdgeInsets(top: 16, left: 10, bottom: 20, right: 10)
        view.text = url.flatMap { try? String(contentsOf: $0, encoding: .utf8) }
        return view
    }
    func updateUIView(_ view: UITextView, context: Context) {}
}
#endif
