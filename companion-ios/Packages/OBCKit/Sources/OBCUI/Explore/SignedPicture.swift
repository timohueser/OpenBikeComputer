#if os(iOS)
import OBCDomain
import SwiftUI

/// The picture of a signed route from the air. A route without one shows its line on the map.
struct SignedPicture: View {
    private static let width = UIScreen.main.bounds.width
    /// Two cards in the width, one card, and the picture of a page with room for the clock of the phone and for the name.
    static let card = RouteStill.card
    static let wide = CGSize(width: width - 2 * Look.edge, height: ((width - 2 * Look.edge) / 1.5).rounded())
    static let page = CGSize(width: width, height: (width / 1.5).rounded() + 120)
    /// The map on a page whose route has no picture. The line needs room between the keys and the name.
    static let map = CGSize(width: width, height: width.rounded())

    let route: Int
    /// The name that stands over the map of a page.
    var name = ""
    let size: CGSize
    /// The place of the marker in the profile of a page.
    var mark: Coordinate?
    let covers: RouteCovers
    let stills: RouteStills
    @State private var image: UIImage?
    @State private var line: [Coordinate]?
    @State private var places: (line: [Coordinate], cover: CoverLine)?

    var body: some View {
        ZStack {
            Look.tint
            if let image = image ?? covers.shown(route, size) {
                Image(uiImage: image).resizable().scaledToFill().transition(.opacity)
                    .preference(key: MarkedPlace.self, value: mark.flatMap { places?.cover.place(of: $0, on: places?.line ?? [], in: size) })
            } else if let line {
                if size == Self.card { CardStill(pieces: [line], stills: stills) }
                else if size == Self.map { RideCover(pieces: [line], name: name, mark: mark, stills: stills) }
                else { RouteStill(line: line, look: .card, stills: stills) }
            } else if let small = covers.shown(route, Self.card) ?? covers.shown(route, Self.wide) {
                // The small one stands in until the large one is there.
                Image(uiImage: small).resizable().scaledToFill()
            }
        }
        .frame(width: size.width, height: size.height).clipped()
        .task(id: route) { if size == Self.page { places = await covers.places(of: route) } }
        .task(id: route) {
            guard covers.shown(route, size) == nil else { return }
            if let found = await covers.picture(of: route, size: size) { withAnimation(.arrive) { image = found } }
            else if !Task.isCancelled { line = await covers.line(route) }
        }
        .accessibilityHidden(true)
    }
}

private struct Framed: ViewModifier {
    func body(content: Content) -> some View {
        content.clipShape(RoundedRectangle(cornerRadius: Look.radius)).overlay { RoundedRectangle(cornerRadius: Look.radius).strokeBorder(Look.line) }
    }
}
extension View {
    /// The edge of a picture on a page.
    func framed() -> some View { modifier(Framed()) }
}

/// A signed route in a list: its picture, its name, how far and how high it goes, and its grade.
struct SignedCardView: View {
    let card: SignedCard
    let covers: RouteCovers
    let stills: RouteStills

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            SignedPicture(route: card.route, size: SignedPicture.card, covers: covers, stills: stills).framed().padding(.bottom, 3)
            CardName(name: card.name)
            HStack(spacing: 0) {
                Facts(meters: card.meters, climb: card.ascent)
                Spacer(minLength: 4)
                if let grade = card.grade { Text(grade).font(.figures(13)).foregroundStyle(Look.inkSoft).accessibilityLabel("Grade \(grade)") }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// A long trail in a list, on the map.
struct TrailCardView: View {
    let trail: TrailCard
    let stills: RouteStills

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            CardStill(pieces: trail.pieces, stills: stills).framed().padding(.bottom, 3)
            CardName(name: trail.listName)
            Facts(meters: trail.meters, climb: trail.ascent)
        }
        .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

extension TrailCard {
    var pieces: [[Coordinate]] { line.map { $0.map(Coordinate.init) } }
}
#endif
