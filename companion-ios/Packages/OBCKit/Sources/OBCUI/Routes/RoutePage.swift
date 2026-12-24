#if os(iOS)
import OBCDomain
import OBCPlanner
import OBCTransport
import SwiftUI

/// One planned route: where it goes, what it asks for, and what the rider can do with it.
struct RoutePage: View {
    let route: SavedRoute
    let planner: PlannerSession
    let stills: RouteStills
    /// A ride is on, so the route goes to it.
    let isRiding: Bool
    let go: (PlannedRouteRecord) -> Void
    let openPlanner: () -> Void
    let close: () -> Void
    @State private var record: PlannedRouteRecord?
    @State private var line: MeasuredLine?
    @State private var showsMap = false
    @State private var isMenuOpen = false
    @Environment(DeviceSession.self) private var device
    @Environment(\.openTrailView) private var openTrailView
    @Environment(\.isOnline) private var isOnline

    var body: some View {
        CoverPage {
            RideCover(pieces: [route.line], stills: stills)
        } keys: {
            IconKey(glyph: .back, label: "Back", action: close)
            Spacer()
            IconKey(glyph: .map, label: "Map", style: .key(.plain, .leading)) { withAnimation(.page) { showsMap = true } }.disabled(record == nil)
            IconKey(glyph: .binoculars, label: "TrailView", style: .key(.plain, .trailing)) { if let line { openTrailView(.init(line: line)) } }.disabled(line == nil || !isOnline).padding(.leading, -1)
            IconKey(glyph: .more, label: "More", style: .key(isOn: isMenuOpen)) { withAnimation(.arrive) { isMenuOpen.toggle() } }.padding(.leading, 8)
        } words: {
            HStack(spacing: 7) { Icon(route.activity.glyph, 19); Text(route.activity.name).font(.look(16)) }.opacity(0.9)
            CoverName(name: route.name) { planner.rename(route.id, to: $0) }
        } drawer: {
            VStack(alignment: .leading, spacing: 0) {
                RouteFacts(meters: route.meters, ascent: route.ascent, descent: descent, seconds: route.seconds)
                TileRow(tiles: tiles).padding(.top, 14)
                Group {
                    if let line, line.hasElevation { RouteProfile(line: line, surfaces: [], lit: nil, from: 0, to: line.length, strip: 0).transition(.opacity) }
                    else { Color.clear }
                }
                .frame(height: line?.hasElevation == false ? 0 : 128).padding(.top, 14)
            }
            .padding(.horizontal, Look.edge).padding(.top, 18).padding(.bottom, 22)
        }
        .menu($isMenuOpen, top: 58) { close in
            VStack(alignment: .leading, spacing: 0) {
                let store = planner.library.store, id = route.id
                ShareLink(item: GPXFile(name: route.name) { store.plannedRoute(id).map { GPXFile.text(of: $0.route, name: $0.summary.name) } }, preview: SharePreview(route.name)) { MenuLabel(name: "Share as GPX", glyph: .share) }
                Button { close(); self.close(); withAnimation(.settle) { planner.delete(id) } } label: { MenuLabel(name: "Delete", glyph: .trash, isDanger: true) }
            }
            .buttonStyle(MenuPress()).frame(width: 236).clipShape(RoundedRectangle(cornerRadius: 6)).floatPanel()
        }
        .pullsBack(close)
        .overlay {
            if showsMap, let record {
                RouteMap(name: route.name, pieces: [record.route.points.map(\.coordinate)], source: planner.model.service) { withAnimation(.page) { showsMap = false } }.transition(.page)
            }
        }
        .task(id: planner.library.revision) {
            let store = planner.library.store, id = route.id
            let read = await Task.detached { store.plannedRoute(id).map { ($0, MeasuredLine(routePoints: $0.route.points)) } }.value
            withAnimation(.arrive) { record = read?.0; line = read?.1 }
        }
    }

    /// From the ascent and the heights of both ends, so a loop goes as far down as up.
    private var descent: Double? {
        guard let heights = record?.route.points.lazy.compactMap(\.elevationMeters), let first = heights.first, let last = heights.last else { return nil }
        return max(0, route.ascent + first - last)
    }
    private var tiles: [TileRow.Tile] {
        [.init(glyph: isRiding ? .route : .play, name: isRiding ? "Follow" : route.activity.isOnFoot ? "Hike" : "Ride", tone: .amber) { if let record { go(record) } },
         .init(glyph: .pencil, name: "Edit") { if let record { planner.open(record); openPlanner() } }]
            + (device.name == nil || SampleLibrary.isSample(route.id.rawValue) ? [] : [send])
    }
    /// The way to the device, or what became of it.
    private var send: TileRow.Tile {
        switch device.routes.state(of: route.id) {
        case nil: .init(glyph: .device, name: "Send") { device.routes.send(route.id) }
        case .failed: .init(glyph: .device, name: "Try again", isDanger: true) { device.routes.send(route.id) }
        case .waiting: .init(glyph: .device, name: "Goes next", isOn: true) { device.routes.remove(route.id) }
        case .sending: .init(glyph: .device, name: "Sending", isOn: true) { device.routes.remove(route.id) }
        case .onDevice: .init(glyph: .check, name: "On device", isOn: true) { device.routes.remove(route.id) }
        }
    }
}
#endif
