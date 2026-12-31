#if os(iOS)
import OBCDomain
import SwiftUI

/// The picture of a signed route from the air. A route without one shows its line on the map.
struct SignedPicture: View {
    private static let width = UIScreen.main.bounds.width
    static let card = RouteStill.card
    /// With room for the clock of the phone and for the name.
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
                if size == Self.card { CardStill(pieces: [line], stills: stills) } else { RideCover(pieces: [line], name: name, mark: mark, stills: stills) }
            } else if let small = covers.shown(route, Self.card) {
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

extension TrailCard {
    var pieces: [[Coordinate]] { line.map { $0.map(Coordinate.init) } }
}
#endif
