#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// A long trail: its line on the map, the heights of all of it, and its stages.
struct LongTrailPage: View {
    let trail: TrailCard
    let model: ExploreModel
    let stills: RouteStills
    let source: any PlannerDataSource
    @State private var page: TrailPage?
    /// They have no places on the map.
    @State private var heights = MeasuredLine(coordinates: [])
    @State private var marker: Double?
    @State private var isMissing = false
    @State private var showsMap = false
    /// The fine lines of the stages.
    @State private var lines: [[Coordinate]] = []

    var body: some View {
        CoverPage(height: SignedPicture.map.height - 50, marker: $marker, bar: .init(title: trail.name) { model.back() }) {
            RideCover(pieces: trail.pieces, name: trail.name, stills: stills)
        } keys: {
            IconKey(glyph: .back, label: "Back") { model.back() }
            Spacer()
            IconKey(glyph: .map, label: "Map") { withAnimation(.page) { showsMap = true } }.disabled(lines.isEmpty)
        } words: {
            Text(page?.kind ?? "Long trail").font(.look(17)).opacity(0.9).contentTransition(.opacity)
            Text(trail.name).font(.look(30, .bold)).tracking(-0.6).lineLimit(2).minimumScaleFactor(0.75).accessibilityAddTraits(.isHeader)
        } drawer: {
            VStack(alignment: .leading, spacing: 0) {
                FigureRow(figures: figures).padding(.horizontal, Look.edge)
                if let page {
                    Group {
                        if heights.hasElevation {
                            PageProfile(line: heights, marker: $marker).frame(height: RouteProfile.height(of: heights)).padding(.top, 12).padding(.horizontal, Look.edge)
                        }
                        if let text = page.description { Text(text).font(.look(16)).foregroundStyle(Look.ink).fixedSize(horizontal: false, vertical: true).padding(.top, 12).padding(.horizontal, Look.edge) }
                        if page.stages.count > 1 { stages(page) }
                        Text(page.credit).font(.look(12)).foregroundStyle(Look.inkSoft).padding(.horizontal, Look.edge).padding(.top, 16)
                    }
                    .transition(.opacity)
                } else if isMissing {
                    Text("Its stages need a signal.").font(.look(16)).foregroundStyle(Look.inkSoft).padding(Look.edge).padding(.top, 8)
                }
            }
            .padding(.top, 18).padding(.bottom, 22)
        }
        .pullsBack { model.back() }
        .map($showsMap, of: trail.name, pieces: lines, source: source)
        .task {
            let read = await model.trailPage(trail.id)
            withAnimation(.arrive) {
                page = read; isMissing = read == nil
                if let read {
                    let step = read.meters / Double(max(1, read.heights.count - 1)), nowhere = Coordinate(latitude: 0, longitude: 0)
                    heights = MeasuredLine(coordinates: read.heights.map { _ in nowhere }, elevations: read.heights) { _, _ in step }
                }
            }
            var found: [[Coordinate]] = []
            for stage in read?.stages ?? [] where !stage.isMissing { if let line = await model.covers.line(stage.id) { found.append(line) } }
            lines = found.isEmpty ? trail.pieces : found
        }
    }

    private var figures: [Figure] {
        var figures = [Figure(value: LookNumber.length(trail.meters), unit: LookNumber.lengthUnit, name: "Distance"),
                       Figure(value: LookNumber.height(trail.ascent), unit: LookNumber.heightUnit, name: "Ascent", mark: .up)]
        if let page, let held = page.held { figures.append(Figure(value: held, name: "Stages")) }
        return figures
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
