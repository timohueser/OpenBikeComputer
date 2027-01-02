#if os(iOS)
import OBCPlanner
import SwiftUI

/// What the search found, in the place of the drawer's content: its number while it is folded, and the list under it.
struct SearchResults: View {
    let session: PlannerSession
    private static let head: CGFloat = 56
    static let folded = PlannerDrawer.grip + head
    /// Half a row under three rows says that the list goes on.
    static let half = folded + 1 + 3.5 * PlaceRow.height

    var body: some View {
        let search = session.search
        VStack(spacing: 0) {
            head.padding(.horizontal, Look.edge).frame(height: Self.head, alignment: .top)
            Rectangle().fill(Look.line).frame(height: 1)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(search.found?.rows ?? []) { row in
                        PlaceRow(session: session, row: row) { withAnimation(.settle) { session.open(row.place) } }
                        Rectangle().fill(Look.fill).frame(height: 1)
                    }
                    ForEach(search.found?.stretches ?? [], id: \.from, content: stretch)
                    if let note = search.found?.note { Text(note).font(.look(14)).foregroundStyle(Look.inkSoft).padding(.vertical, 12) }
                }
                .padding(.horizontal, Look.edge).padding(.bottom, 12)
            }
            .scrollBounceBehavior(.basedOnSize)
            .opacity(search.isBusy ? 0.45 : 1)
        }
        .animation(.arrive, value: search.found).animation(.arrive, value: search.isBusy)
    }

    private var head: some View {
        let search = session.search, found = search.found, hasList = found?.rows.isEmpty == false || found?.stretches.isEmpty == false
        func turn() { withAnimation(.settle) { session.drawer = session.drawer == .folded ? .half : .folded } }
        return HStack(spacing: 10) {
            Button(action: turn) {
                VStack(alignment: .leading, spacing: 1) {
                    Text(search.failure == nil ? found?.title ?? "Searching" : "No answer").font(.look(18, .bold)).foregroundStyle(Look.ink).contentTransition(.opacity)
                    if let line = search.failure ?? found?.note ?? found?.area {
                        // As many whole sentences as there is room for. The full note is under the list.
                        let sentences = line.split(separator: ". ").map { $0.hasSuffix(".") ? String($0.dropLast()) : String($0) }
                        ViewThatFits(in: .horizontal) {
                            ForEach(Array((1...max(1, min(3, sentences.count))).reversed()), id: \.self) { Text(sentences.prefix($0).joined(separator: ". ")) }
                        }
                        .font(.look(14)).foregroundStyle(Look.inkSoft)
                    }
                }
                .lineLimit(1).minimumScaleFactor(0.8)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading).contentShape(Rectangle())
            }
            .buttonStyle(QuietPress()).disabled(!hasList)
            if let change = found?.change {
                key("Apply", .amber) { withAnimation(.settle) { session.apply(change) } }
            } else if search.failure != nil {
                key("Try again", .plain) { search.again() }
            } else if hasList {
                let isFolded = session.drawer == .folded
                Button(action: turn) {
                    HStack(spacing: 7) { Icon(isFolded ? .list : .map, 20); Text(isFolded ? "List" : "Map") }.font(.look(16, .semibold)).frame(width: 88, height: 42)
                }
                .buttonStyle(.key()).transition(.opacity)
            }
        }
        .frame(height: 44)
    }
    private func key(_ name: String, _ tone: KeyStyle.Tone, action: @escaping () -> Void) -> some View {
        Button(action: action) { Text(name).font(.look(16, .bold)).padding(.horizontal, 16).frame(height: 42) }
            .buttonStyle(.key(tone)).fixedSize().transition(.opacity)
    }

    private func facts(of stretch: PlannerAnswer.Stretch) -> String {
        [LookNumber.along(stretch.from * 1000...max(stretch.from, stretch.to) * 1000),
         stretch.ascent.map { "\(LookNumber.height($0)) \(LookNumber.heightUnit) of climb" }, stretch.gradient.map { "\(Int(abs($0).rounded())) % on average" }]
            .compactMap { $0 }.joined(separator: " · ")
    }
    private func stretch(_ stretch: PlannerAnswer.Stretch) -> some View {
        let isOn = session.search.stretch == stretch
        return Button { withAnimation(.settle) { session.show(stretch: isOn ? nil : stretch) } } label: {
            VStack(alignment: .leading, spacing: 1) {
                Text(stretch.label.prefix(1).uppercased() + stretch.label.dropFirst()).font(.look(17, isOn ? .bold : .regular)).foregroundStyle(Look.ink)
                Text(facts(of: stretch)).font(.look(14)).foregroundStyle(Look.inkSoft)
            }
            .lineLimit(1).frame(maxWidth: .infinity, alignment: .leading).frame(height: PlaceRow.height)
            .overlay(alignment: .bottom) { Rectangle().fill(Look.fill).frame(height: 1) }
            .contentShape(Rectangle())
        }
        .buttonStyle(QuietPress()).accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

/// A place of a list. The key at its end takes it into the plan.
struct PlaceRow: View {
    let session: PlannerSession
    let row: PlannerSearch.Found.Row
    let open: () -> Void
    static let height: CGFloat = 58

    var body: some View {
        let model = session.model, place = row.place, goes = !model.hasRoute || session.search.bar.act == "route"
        HStack(spacing: 10) {
            Button(action: open) {
                HStack(spacing: 12) {
                    Icon(place, 21).foregroundStyle(Look.inkSoft).frame(width: 24)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(place.name).font(.look(17)).foregroundStyle(Look.ink)
                        Text(row.detail).font(.look(14)).foregroundStyle(Look.inkSoft)
                    }
                    .lineLimit(1)
                    Spacer(minLength: 0)
                }
                .frame(height: Self.height).contentShape(Rectangle())
            }
            .buttonStyle(QuietPress())
            if let point = (model.points + model.markers).first(where: { $0.place.id == place.id }) {
                PointBadge(face: model.face(of: point)).frame(width: 58).transition(.scale(scale: 0.6).combined(with: .opacity))
            } else if !session.search.isListing || !session.search.completes {
                Button { withAnimation(.settle) { session.use(place) } } label: { Text(goes ? "Go" : "Add").font(.look(15, .bold)).frame(width: 58, height: 38) }
                    .buttonStyle(.key()).accessibilityLabel(goes ? "Go to \(place.name)" : "Add \(place.name) as a stop")
            }
        }
    }
}
#endif
