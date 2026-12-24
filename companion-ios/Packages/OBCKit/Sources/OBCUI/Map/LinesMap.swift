#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// Many routes on one map. A tap chooses the line under the finger. The page puts what it shows of the chosen one over the lower edge.
struct LinesMap<Footer: View>: View {
    let lines: [MapLine]
    var color = Look.route
    let source: any PlannerDataSource
    @Binding var chosen: String?
    /// Where the rider is. The map starts there when a line is near.
    var here: Coordinate?
    /// A finer line for the chosen one.
    var line: [Coordinate]?
    /// The height of what always lies over the lower edge.
    var bottom: CGFloat = 0
    /// The lines in view, each time that the map comes to rest.
    var onView: (([MapLine]) -> Void)?
    @ViewBuilder let footer: (_ showAll: @escaping () -> Void) -> Footer
    @State private var map = PlannerMapHandle()
    @State private var fits = 0
    @State private var showsAll = false
    @Environment(\.isOnline) private var isOnline

    var body: some View {
        MapCanvas(coordinates: [], pins: [], selectedID: nil, cursor: nil, bottomInset: bottom + 10, fitRevision: fits, onSelect: { _ in }, onMapPoint: tap,
                  source: source, isOnline: isOnline, hiddenCategories: Set(PlaceCategory.allCases), onPlace: { tap($0.coordinate) },
                  strokes: strokes, focus: focus, handle: map)
            .overlay(alignment: .topTrailing) {
                VStack(spacing: 10) {
                    VStack(spacing: -1) {
                        IconKey(glyph: .fit, label: "Show all", style: .key(.plain, .top), action: showAll)
                        IconKey(glyph: .locate, label: "My position", style: .key(.plain, .bottom)) { map.locate() }
                    }
                    NorthKey(map: map)
                }
                .padding(12)
            }
            .overlay(alignment: .bottom) { footer(showAll) }
            .clipped()
            .onChange(of: lines, initial: true) {
                guard !lines.isEmpty else { return }
                chosen = nil; showsAll = false; fits += 1
                if let onView { map.onRest = { if let view = map.view(bottom: bottom) { onView(lines.filter { $0.crosses(view) }) } } }
            }
    }

    private func showAll() { showsAll = true; fits += 1 }
    private var focus: [Coordinate] {
        guard !showsAll, let here else { return lines.corners }
        let near = [here.longitude - 0.2, here.latitude - 0.14, here.longitude + 0.2, here.latitude + 0.14]
        return lines.contains { $0.crosses(near) } ? [Coordinate(latitude: near[1], longitude: near[0]), Coordinate(latitude: near[3], longitude: near[2])] : lines.corners
    }
    private var strokes: [MapStroke] {
        let all = lines.map { MapStroke(coordinates: $0.points, color: chosen == nil ? color : Look.routeOff, width: 3.4, isOneOfMany: true) }
        guard let chosen, let points = line ?? lines.first(where: { $0.id == chosen })?.points else { return all }
        return all + [MapStroke(coordinates: points, color: color)]
    }
    private func tap(_ place: Coordinate) {
        let next = lines.choice(at: place, reach: map.metersPerPoint(at: place) * 24, after: chosen)
        // A row of cards always has one in its middle.
        if next != nil || onView == nil { withAnimation(.settle) { chosen = next } }
    }
}

/// What a map shows of the chosen line. A tap opens it.
struct LineCard<Content: View>: View {
    let open: () -> Void
    @ViewBuilder let content: Content

    var body: some View {
        Button(action: open) {
            HStack(spacing: 12) { content; Icon(.chevron, 18).foregroundStyle(Look.inkSoft).padding(.trailing, 4) }.padding(8).frame(maxWidth: .infinity, alignment: .leading)
        }
        .buttonStyle(MenuPress()).clipShape(RoundedRectangle(cornerRadius: 6)).floatPanel()
        .padding(12).transition(.opacity.combined(with: .offset(y: 14)))
    }
}
#endif
