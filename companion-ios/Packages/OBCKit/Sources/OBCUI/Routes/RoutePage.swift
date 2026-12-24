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
    @State private var parts: RouteParts?
    /// The chosen day of a route of several. Nil for all of them.
    @State private var day: Int?
    @State private var marker: Double?
    @State private var mapped: MapStart?
    /// The ground can still come.
    @State private var isAsking = true
    @State private var returns = 0
    @State private var isMenuOpen = false
    @Environment(DeviceSession.self) private var device
    @Environment(\.openTrailView) private var openTrailView
    @Environment(\.isOnline) private var isOnline

    private var hasDays: Bool { route.dayCount > 1 }

    var body: some View {
        let shown = parts?.shown(day), line = shown?.line, mark = marker.flatMap { line?.coordinate(at: $0) }
        CoverPage(least: hasDays ? 262 : 340, marker: $marker, bar: .init(title: route.name, back: close), peek: 46, returns: returns) {
            RideCover(pieces: route.pieces, name: route.name, mark: mark, byDay: hasDays, lit: day.flatMap { day in line.map { .init(day: day, line: $0.vertices.map(\.coordinate)) } }, stills: stills)
        } keys: {
            IconKey(glyph: .back, label: "Back", action: close)
            Spacer()
            IconKey(glyph: .map, label: "Map", style: .key(.plain, .leading)) { show(.all) }.disabled(parts == nil)
            IconKey(glyph: .binoculars, label: "TrailView", style: .key(.plain, .trailing)) { if let line { openTrailView(.init(line: line, place: mark)) } }.disabled(line == nil || !isOnline).padding(.leading, -1)
            IconKey(glyph: .more, label: "More", style: .key(isOn: isMenuOpen)) { withAnimation(.arrive) { isMenuOpen.toggle() } }.padding(.leading, 8)
        } words: {
            Group {
                if let day, let shown {
                    HStack(spacing: 7) { Icon(route.activity.glyph, 19); Text(route.name).font(.look(16)).lineLimit(1) }.opacity(0.9)
                    Text(shown.from.flatMap { from in shown.to.map { "\(from) \(Icon(.arrow, 21).inText) \($0)" } } ?? "Day \(day + 1)")
                        .font(.look(26, .bold)).tracking(-0.4).lineLimit(1).minimumScaleFactor(0.6).frame(height: 44, alignment: .leading).accessibilityAddTraits(.isHeader)
                } else {
                    HStack(spacing: 7) { Icon(route.activity.glyph, 19); Text(route.activity.name).font(.look(16)) }.opacity(0.9)
                    CoverName(name: route.name) { planner.rename(route.id, to: $0) }
                }
            }
            .id(day).transition(.opacity)
        } drawer: {
            VStack(alignment: .leading, spacing: 0) {
                if hasDays {
                    Group { if let parts { DayStrip(days: parts.days, day: $day).transition(.opacity) } else { Color.clear } }.frame(height: DayStrip.height).padding(.top, -8).padding(.bottom, 14)
                }
                RouteFacts(meters: shown?.meters ?? route.meters, ascent: shown.map(\.ascent) ?? route.ascent, descent: shown?.descent, seconds: shown.map(\.seconds) ?? route.seconds)
                TileRow(tiles: tiles, isJoined: false).padding(.top, 14)
                // The room is there before the heights and the ground are read, so nothing below moves.
                Group {
                    if let shown, shown.line.hasElevation {
                        PageProfile(line: shown.line, surfaces: shown.surfaces, marker: $marker).frame(height: Self.profile + (shown.surfaces.isEmpty ? 0 : PageProfile.ground)).id(day).transition(.opacity)
                    } else { Color.clear }
                }
                .frame(height: line?.hasElevation == false ? 0 : Self.profile + (isAsking || shown?.surfaces.isEmpty == false ? PageProfile.ground : 0), alignment: .top).padding(.top, 14)
            }
            .padding(.horizontal, Look.edge).padding(.top, 18).padding(.bottom, 4)
        } more: {
            if let parts { RouteDetails(parts: parts, day: day) { next in withAnimation(.arrive) { day = next }; returns += 1 } show: { show(.part($0)) }.id(day).transition(.opacity) }
        }
        .menu($isMenuOpen, top: 58) { close in
            let store = planner.library.store, id = route.id
            MenuPanel(groups: [[
                MenuRow(name: "Share as GPX", glyph: .share) { GPXFile.share(route.name) { store.plannedRoute(id).map { GPXFile.text(of: $0.route, name: $0.summary.name) } } },
                MenuRow(name: "Delete", glyph: .trash, isDanger: true) { self.close(); planner.delete(id) },
            ]], close: close)
        }
        .pullsBack(close)
        .map($mapped, of: route.name, parts: parts, day: $day, marker: $marker, source: planner.model.service)
        .onChange(of: day) { marker = nil }
        .task(id: planner.library.revision) {
            let store = planner.library.store, id = route.id
            let read = await Task.detached { store.plannedRoute(id).map { ($0, RouteParts($0)) } }.value
            let asks = isOnline && read.map { planner.library.canFindGround(of: $0.0) } == true
            withAnimation(.arrive) { record = read?.0; parts = read?.1; isAsking = asks; if let day, read?.1.days.indices.contains(day) != true { self.day = nil } }
            guard asks, let record else { return }
            await planner.library.findGround(of: record, with: planner.model.service)
            // With the ground, this starts again and reads it.
            guard !Task.isCancelled else { return }
            withAnimation(.settle) { isAsking = false }
        }
    }
    private static let profile: CGFloat = 124

    private func show(_ start: MapStart) { withAnimation(.page) { mapped = start } }
    private var tiles: [TileRow.Tile] {
        [.init(glyph: .play, name: (isRiding ? "Follow" : route.activity.isOnFoot ? "Hike" : "Ride") + (day.map { " day \($0 + 1)" } ?? ""), tone: .amber) { if let record, let part = day.map(record.day) ?? record { go(part) } },
         .init(glyph: .route, name: "Edit") { if let record { planner.open(record); openPlanner() } }]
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
