#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// A long trail: its line on the map, the heights of all of it, and its stages.
struct LongTrailPage: View {
    let trail: TrailCard
    let model: ExploreModel
    let library: Library
    let stills: RouteStills
    let source: any PlannerDataSource
    /// Leads to a saved route.
    let openRoute: (RouteID) -> Void
    @State private var page: TrailPage?
    @State private var way: TrailWay?
    @State private var parts: RouteParts?
    @State private var marker: Double?
    @State private var isMissing = false
    @State private var mapped: MapStart?

    /// The trail in the library, whatever the rider made of it.
    private var saved: RouteID { RouteID("trail-\(trail.id)") }
    private var isSaved: Bool { library.routes.contains { $0.id == saved } }

    var body: some View {
        let mark = marker.flatMap { parts?.line.coordinate(at: $0) }
        CoverPage(height: SignedPicture.map.height - 50, marker: $marker, bar: .init(title: trail.name) { model.back() }) {
            RideCover(pieces: trail.pieces, name: trail.name, mark: mark, stills: stills)
        } keys: {
            IconKey(glyph: .back, label: "Back") { model.back() }
            Spacer()
            IconKey(glyph: .map, label: "Map") { withAnimation(.page) { mapped = .all } }.disabled(parts == nil)
        } words: {
            Text(page?.kind ?? "Long trail").font(.look(17)).opacity(0.9).contentTransition(.opacity)
            Text(trail.name).font(.look(30, .bold)).tracking(-0.6).lineLimit(2).minimumScaleFactor(0.75).accessibilityAddTraits(.isHeader)
        } drawer: {
            VStack(alignment: .leading, spacing: 0) {
                FigureRow(figures: figures)
                if let way, !way.longest.isEmpty { TileRow(tiles: tiles(way), isJoined: false).padding(.top, 14).transition(.opacity) }
                if let parts, parts.line.hasElevation {
                    PageProfile(line: parts.line, marker: $marker).frame(height: RouteProfile.height(of: parts.line)).padding(.top, 14).transition(.opacity)
                }
                if isMissing { Text("Its stages need a signal.").font(.look(16)).foregroundStyle(Look.inkSoft).padding(.top, 16) }
            }
            .padding(.horizontal, Look.edge).padding(.top, 18).padding(.bottom, 10)
        } more: {
            if let page {
                VStack(alignment: .leading, spacing: 0) {
                    if let text = page.description { Text(text).font(.look(16)).foregroundStyle(Look.ink).fixedSize(horizontal: false, vertical: true).padding(.horizontal, Look.edge).padding(.top, 6) }
                    if page.stages.count > 1 { stages(page) }
                    Text(page.credit).font(.look(12)).foregroundStyle(Look.inkSoft).padding(.horizontal, Look.edge).padding(.top, 16)
                }
                .padding(.bottom, 22).transition(.opacity)
            }
        }
        .pullsBack { model.back() }
        .map($mapped, of: trail.name, parts: parts, marker: $marker, source: source)
        .task {
            let read = await model.trailPage(trail.id)
            let parts = await Task.detached { read.flatMap { page, way in way.groups.isEmpty ? nil : RouteParts(line: way.line, meters: page.meters, ascent: page.ascent, descent: page.descent, seconds: page.seconds, surfaces: [], stops: [], climbs: []) } }.value
            withAnimation(.arrive) { page = read?.0; way = read?.1; self.parts = parts; isMissing = read == nil }
        }
    }

    private var figures: [Figure] {
        var figures = [Figure(value: LookNumber.length(trail.meters), unit: LookNumber.lengthUnit, name: "Distance"),
                       Figure(value: LookNumber.height(trail.ascent), unit: LookNumber.heightUnit, name: "Ascent", mark: .up)]
        if let page, let held = page.held { figures.append(Figure(value: held, name: "Stages")) }
        return figures
    }

    /// It saves the longest part that has no gap: a route needs a line for each of its days.
    private func tiles(_ way: TrailWay) -> [TileRow.Tile] {
        let numbers = way.numbers.map { " " + $0 } ?? ""
        return isSaved ? [.init(glyph: .bookmark, name: "Saved", isOn: true) { withAnimation(.arrive) { library.delete(saved, words: "Removed from your routes") } },
                          .init(glyph: .route, name: "Open", tone: .amber) { openRoute(saved) }]
            : [.init(glyph: .bookmark, name: "Save" + (way.longest.count > 1 && !numbers.isEmpty ? " stages" : "") + numbers, tone: .amber) {
                guard let record = PlannedRouteRecord(way.longest, name: trail.name + numbers, bike: way.bike, id: saved) else { return }
                withAnimation(.arrive) { library.save(record) }
            }]
    }

    private func stages(_ page: TrailPage) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Stages").font(.look(19, .bold)).foregroundStyle(Look.ink).frame(height: 44).padding(.horizontal, Look.edge).padding(.top, 8).accessibilityAddTraits(.isHeader)
            LazyVStack(spacing: 0) {
                ForEach(Array(page.stages.enumerated()), id: \.offset) { _, stage in
                    Button { model.open(SignedCard.ID(route: stage.id)) } label: { row(stage) }.buttonStyle(MenuPress()).disabled(stage.isMissing)
                }
            }
        }
    }
    private func row(_ stage: TrailPage.Stage) -> some View {
        HStack(spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(stage.name ?? trail.name).font(.look(16, .semibold)).lineLimit(1)
                if let meters = stage.meters, !stage.isMissing { Facts(meters: meters, climb: stage.ascent ?? 0) } else { Text("Not in the map data").font(.look(14)).foregroundStyle(Look.inkSoft) }
            }
            Spacer(minLength: 0)
            if !stage.isMissing { Icon(.chevron, 16).foregroundStyle(Look.inkSoft) }
        }
        .padding(.horizontal, Look.edge).frame(minHeight: 58).contentShape(Rectangle())
        .overlay(alignment: .top) { Rectangle().fill(Look.fill).frame(height: 1) }
    }
}
#endif
