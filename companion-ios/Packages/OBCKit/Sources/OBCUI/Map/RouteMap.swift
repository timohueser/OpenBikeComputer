#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

extension View {
    /// The map of a route, as a page over this one. It shows the place of the marker in the profile.
    func map(_ isShown: Binding<Bool>, of name: String, pieces: @autoclosure () -> [[Coordinate]], mark: Coordinate? = nil, source: any PlannerDataSource) -> some View {
        unread(isShown.wrappedValue).overlay {
            if isShown.wrappedValue { RouteMap(name: name, pieces: pieces(), mark: mark, source: source) { withAnimation(.page) { isShown.wrappedValue = false } }.transition(.page) }
        }
    }
}

/// One route on a map of its own, to look at.
private struct RouteMap: View {
    let name: String
    /// A pause of a ride leaves a gap between two.
    let pieces: [[Coordinate]]
    let mark: Coordinate?
    let source: any PlannerDataSource
    let close: () -> Void
    @State private var map = PlannerMapHandle()
    @State private var fits = 0
    @Environment(\.isOnline) private var isOnline

    var body: some View {
        VStack(spacing: 0) {
            PageBar(title: name, back: close)
            MapCanvas(coordinates: Array(pieces.joined()), pins: ends, selectedID: nil, cursor: mark, bottomInset: 0, fitRevision: fits, onSelect: { _ in }, onMapPoint: { _ in },
                      source: source, isOnline: isOnline, strokes: pieces.map { MapStroke(coordinates: $0, color: Look.route) }, handle: map)
                .overlay(alignment: .topTrailing) {
                    VStack(spacing: 10) {
                        VStack(spacing: -1) {
                            IconKey(glyph: .fit, label: "Show all", style: .key(.plain, .top)) { fits += 1 }
                            PositionKey(map: map)
                        }
                        NorthKey(map: map)
                    }
                    .padding(12)
                }
                .clipped()
        }
        .background { Look.parchment }
    }
    private var ends: [PlannerMapPin] {
        guard let first = pieces.first?.first, let last = pieces.last?.last else { return [] }
        let start = PlannerMapPin(id: "start", title: "Start", coordinate: first, kind: .start)
        return first.distance(to: last) < 200 ? [start] : [start, PlannerMapPin(id: "finish", title: "Finish", coordinate: last, kind: .finish)]
    }
}
#endif
