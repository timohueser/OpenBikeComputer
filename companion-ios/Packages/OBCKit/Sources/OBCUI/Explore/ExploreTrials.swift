#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

// Two other ways into the signed routes, for the try-outs.

/// A row of cards over the map. The card in the middle is the lit line, and the map leads the row: it holds the routes in view.
struct MapCards: View {
    let cards: [SignedCard]
    let model: ExploreModel
    let stills: RouteStills
    @Binding var chosen: String?
    let showAll: () -> Void
    private static let picture = CGSize(width: SignedPicture.card.width * 0.72, height: SignedPicture.card.height * 0.72)

    var body: some View {
        if cards.isEmpty {
            HStack {
                Text("No \(ExploreModel.noun(model.kind)) here").font(.look(16, .bold)).padding(.leading, 8)
                Spacer()
                Button(action: showAll) { Text("Show all").font(.look(16, .bold)).padding(.horizontal, 16).frame(height: 44) }.buttonStyle(.key(.amber))
            }
            .padding(8).floatPanel().padding(12)
        } else {
            ScrollView(.horizontal) {
                LazyHStack(spacing: 10) {
                    ForEach(cards) { card in
                        Button { model.open(card.id) } label: { words(card) }
                            .buttonStyle(MenuPress()).clipShape(RoundedRectangle(cornerRadius: 6)).floatPanel()
                            .containerRelativeFrame(.horizontal) { width, _ in width - 44 }.id(String(card.route))
                    }
                }
                .scrollTargetLayout().padding(.vertical, 12)
            }
            .contentMargins(.horizontal, 12, for: .scrollContent)
            .scrollTargetBehavior(.viewAligned).scrollPosition(id: $chosen, anchor: .center).scrollIndicators(.hidden)
            .frame(height: Self.picture.height + 16 + 24)
        }
    }

    private func words(_ card: SignedCard) -> some View {
        HStack(spacing: 12) {
            SignedPicture(route: card.route, size: SignedPicture.card, covers: model.covers, stills: stills).scaleEffect(0.72).frame(width: Self.picture.width, height: Self.picture.height)
                .clipShape(RoundedRectangle(cornerRadius: 3))
            VStack(alignment: .leading, spacing: 4) {
                Text(card.name).font(.look(16, .bold)).lineLimit(2).multilineTextAlignment(.leading)
                Facts(meters: card.meters, climb: card.ascent)
                if let grade = card.grade { Text(grade).font(.figures(13)).foregroundStyle(Look.inkSoft).accessibilityLabel("Grade \(grade)") }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(8)
    }
}

/// One route after the other, as in a slide viewer: a large picture, its name, and the keys that turn to the next one.
struct ExploreDeck: View {
    let model: ExploreModel
    let library: Library
    let stills: RouteStills
    @State private var shown: String?
    /// The heights of the open slide and of the next one.
    @State private var heights: [Int: MeasuredLine] = [:]
    private static let end = "end"
    private static let picture = CGSize(width: SignedPicture.wide.width, height: (SignedPicture.wide.width / 1.4).rounded())

    var body: some View {
        let deck = model.start?.deck ?? [], ids = deck.map { String($0.route) } + [Self.end], index = shown.flatMap(ids.firstIndex) ?? 0
        VStack(spacing: 0) {
            ScrollView(.horizontal) {
                LazyHStack(spacing: 0) {
                    ForEach(deck) { card in
                        Button { model.open(card.id) } label: { slide(card) }.buttonStyle(TapPress()).containerRelativeFrame([.horizontal, .vertical]).id(String(card.route))
                    }
                    Empty(title: "These were the ones for today") {
                        Button { model.showAll() } label: { Text("All \(ExploreModel.count(model.start?.count ?? 0, model.kind))").font(.look(17, .bold)).padding(.horizontal, 22).frame(height: 48) }.buttonStyle(.key())
                    }
                    .containerRelativeFrame([.horizontal, .vertical]).id(Self.end)
                }
                .scrollTargetLayout()
            }
            .scrollTargetBehavior(.paging).scrollPosition(id: $shown).scrollIndicators(.hidden)
            HStack(spacing: 10) {
                turn("Back", to: index > 0 ? ids[index - 1] : nil, isBack: true)
                Button { if index < deck.count { model.open(deck[index].id) } } label: { Text("Open").font(.look(18, .bold)).frame(maxWidth: .infinity).frame(height: 58) }
                    .buttonStyle(.key(.amber, ledge: 3)).disabled(index >= deck.count)
                turn("Next", to: index + 1 < ids.count ? ids[index + 1] : nil)
            }
            .padding(.horizontal, Look.edge).padding(.bottom, 16)
        }
        .onChange(of: model.kind) { shown = nil }
        .task(id: index) {
            for card in deck.dropFirst(max(0, index - 1)).prefix(3) where heights[card.route] == nil {
                guard let page = await model.read(card.id) else { continue }
                let line = MeasuredLine(coordinates: page.coordinates, elevations: page.heights)
                withAnimation(.arrive) { heights[card.route] = line }
            }
        }
    }

    private func turn(_ label: String, to id: String?, isBack: Bool = false) -> some View {
        Button { withAnimation(.settle) { shown = id } } label: { Icon(.chevron, 24).scaleEffect(x: isBack ? -1 : 1).frame(width: 74, height: 58) }
            .buttonStyle(.key(ledge: 3)).disabled(id == nil).accessibilityLabel(label)
    }
    private func slide(_ card: SignedCard) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            SignedPicture(route: card.route, size: Self.picture, covers: model.covers, stills: stills).framed().padding(.bottom, 14)
            Text(card.name).font(.look(26, .bold)).tracking(-0.4).lineLimit(2).minimumScaleFactor(0.8).multilineTextAlignment(.leading)
            Text([card.tag, card.isFree == true ? "usually free of snow now" : nil].compactMap { $0 }.joined(separator: " · ")).font(.look(16)).foregroundStyle(Look.inkSoft).padding(.top, 2)
            FigureRow(figures: [
                Figure(value: LookNumber.length(card.meters), unit: LookNumber.lengthUnit, name: "Distance"),
                Figure(value: LookNumber.height(card.ascent), unit: LookNumber.heightUnit, name: "Ascent", mark: .up),
            ] + (card.seconds.map { [Figure(value: LookNumber.time($0), unit: "h", name: "Time")] } ?? []) + (card.grade.map { [Figure(value: $0, name: "Grade")] } ?? []))
            .padding(.top, 14)
            Group {
                if let line = heights[card.route], line.hasElevation { RouteProfile(line: line, surfaces: [], lit: nil, from: 0, to: line.length, strip: 0).transition(.opacity) } else { Color.clear }
            }
            .frame(minHeight: 60, maxHeight: 150).padding(.top, 12)
            Spacer(minLength: 0)
        }
        .foregroundStyle(Look.ink).padding(.horizontal, Look.edge).padding(.bottom, 12)
    }
}
#endif
