#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// Many routes on one map. A tap chooses the line under the finger. The page puts what it shows of them over the lower edge.
struct LinesMap<Footer: View>: View {
    let lines: [MapLine]
    var color = Look.route
    /// The colour of the others while one is chosen.
    var pale = Look.routePale
    let source: any PlannerDataSource
    @Binding var chosen: String?
    /// Where the rider is. The map starts there when a line is near.
    var here: Coordinate?
    /// A finer line for the chosen one.
    var line: MapLine?
    /// The height of what always lies over the upper and the lower edge.
    var top: CGFloat = 0
    var bottom: CGFloat = 0
    /// Other lines all come into view. Else the map stays where it shows one of them.
    var fitsAll = false
    /// The box in view, each time that the map comes to rest or gets other lines.
    var onView: (([Double]) -> Void)?
    @ViewBuilder let footer: (_ showAll: @escaping () -> Void) -> Footer
    @State private var map = PlannerMapHandle()
    @State private var fits = 0
    @State private var showsAll = false
    @Environment(\.isOnline) private var isOnline

    var body: some View {
        ZStack {
            // The map comes with the first lines, so it opens where they are.
            if fits > 0 {
                MapCanvas(coordinates: [], pins: [], selectedID: nil, cursor: nil, topInset: top, bottomInset: bottom + 10, fitRevision: fits, onSelect: { _ in }, onMapPoint: tap,
                          source: source, isOnline: isOnline, hiddenCategories: Set(PlaceCategory.allCases), onPlace: { tap($0.coordinate) },
                          strokes: strokes, focus: focus, handle: map)
            } else { Color.clear }
        }
        .overlay(alignment: .topTrailing) {
            VStack(spacing: 10) {
                VStack(spacing: -1) {
                    IconKey(glyph: .fit, label: "Show all", style: .key(.plain, .top), action: showAll)
                    PositionKey(map: map)
                }
                NorthKey(map: map)
            }
            .padding(.top, top).padding(12)
        }
        .overlay(alignment: .bottom) { footer(showAll) }
        .clipped()
        .onChange(of: lines, initial: true) {
            if !lines.contains(where: { $0.id == chosen }) { chosen = nil }
            map.onRest = tell
            guard !lines.isEmpty || fits > 0 else { return }
            let isPlaced = fits > 0, view = isPlaced && !fitsAll ? map.view(bottom: bottom) : nil
            if lines.isEmpty || view.map({ view in lines.contains { $0.crosses(view) } }) == true { tell() } else { showsAll = isPlaced; fits += 1 }
        }
        .onChange(of: bottom) { map.onRest = tell; tell() }
    }

    private func tell() { if let onView, let view = map.view(bottom: bottom) { onView(view) } }
    private func showAll() { showsAll = true; fits += 1 }
    private var focus: [Coordinate] {
        guard !showsAll, let here else { return lines.corners }
        let near = [here.longitude - 0.14, here.latitude - 0.1, here.longitude + 0.14, here.latitude + 0.1]
        return lines.contains { $0.crosses(near) } ? [Coordinate(latitude: near[1], longitude: near[0]), Coordinate(latitude: near[3], longitude: near[2])] : lines.corners
    }
    private var strokes: [MapStroke] {
        let one = line?.id == chosen ? line : lines.first { $0.id == chosen }
        let all = lines.flatMap(\.pieces).map { MapStroke(coordinates: $0, color: one == nil ? color : pale, width: 3.4, isOneOfMany: true) }
        return all + (one?.pieces ?? []).map { MapStroke(coordinates: $0, color: color) }
    }
    private func tap(_ place: Coordinate) {
        let next = lines.choice(at: place, reach: map.metersPerPoint(at: place) * 24, after: chosen)
        // A drawer with a card always has one of them.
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
