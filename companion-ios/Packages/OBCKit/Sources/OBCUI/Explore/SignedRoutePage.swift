#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// One signed route: how it looks, what it asks for, and the keys that take it along.
struct SignedRoutePage: View {
    let id: SignedCard.ID
    let page: SignedPage
    let model: ExploreModel
    let library: Library
    let stills: RouteStills
    let source: any PlannerDataSource
    /// A ride is on, so the route goes to it.
    let isRiding: Bool
    let go: (PlannedRouteRecord) -> Void
    let edit: (PlannedRouteRecord) -> Void
    @State private var line: MeasuredLine
    @State private var marker: Double?
    @State private var showsMap = false
    @Environment(\.openTrailView) private var openTrailView
    @Environment(\.isOnline) private var isOnline

    init(id: SignedCard.ID, page: SignedPage, model: ExploreModel, library: Library, stills: RouteStills, source: any PlannerDataSource, isRiding: Bool, go: @escaping (PlannedRouteRecord) -> Void, edit: @escaping (PlannedRouteRecord) -> Void) {
        self.id = id; self.page = page; self.model = model; self.library = library; self.stills = stills; self.source = source; self.isRiding = isRiding; self.go = go; self.edit = edit
        _line = State(initialValue: MeasuredLine(coordinates: page.coordinates, elevations: page.heights))
    }

    /// The route in the library, whatever the rider made of it.
    private var saved: RouteID { RouteID("signed-\(page.id)-\(id.shape ?? "way")") }
    private var isSaved: Bool { library.routes.contains { $0.id == saved } }

    var body: some View {
        let size = model.pictured.contains(page.id) ? SignedPicture.page : SignedPicture.map, mark = marker.map(line.coordinate)
        CoverPage(whole: size.height, marker: $marker, bar: .init(title: page.name) { model.back() }) {
            SignedPicture(route: page.id, name: page.name, size: size, mark: mark, covers: model.covers, stills: stills)
                // The words stand under the picture, on its mirror image.
                .overlay { if size == SignedPicture.page { LinearGradient(stops: [.init(color: .clear, location: 0.62), .init(color: .black.opacity(0.55), location: 0.8)], startPoint: .top, endPoint: .bottom) } }
        } keys: {
            IconKey(glyph: .back, label: "Back") { model.back() }
            Spacer()
            IconKey(glyph: .map, label: "Map", style: .key(.plain, .leading)) { withAnimation(.page) { showsMap = true } }
            IconKey(glyph: .binoculars, label: "TrailView", style: .key(.plain, .trailing)) { openTrailView(.init(line: line, place: mark)) }.disabled(!isOnline).padding(.leading, -1)
        } words: {
            CreditCaption(words: "\(page.tag) · \(page.kind)", credits: ([page.credit] + model.covers.credits).joined(separator: " · "))
            Text(page.name).font(.look(30, .bold)).tracking(-0.6).lineLimit(2).minimumScaleFactor(0.75).accessibilityAddTraits(.isHeader)
        } drawer: {
            VStack(alignment: .leading, spacing: 0) {
                RouteFacts(meters: page.meters, ascent: page.ascent, descent: page.descent, seconds: page.seconds)
                TileRow(tiles: [
                    .init(glyph: .bookmark, name: isSaved ? "Saved" : "Save", tone: isSaved ? .plain : .amber, isOn: isSaved, action: save),
                    .init(glyph: .play, name: isRiding ? "Follow" : page.bike.isOnFoot ? "Hike" : "Ride", tone: isSaved ? .amber : .plain) { go(keep()) },
                    .init(glyph: .route, name: "Edit") { edit(library.store.plannedRoute(saved) ?? page.record(id: saved)) },
                ], isJoined: false)
                .padding(.top, 14)
                if line.hasElevation {
                    PageProfile(line: line, marker: $marker).frame(height: RouteProfile.height(of: line)).padding(.top, 14)
                }
                facts.padding(.top, 14)
            }
            .padding(.horizontal, Look.edge).padding(.top, 18).padding(.bottom, 22)
        }
        .pullsBack { model.back() }
        .map($showsMap, of: page.name, pieces: [page.coordinates], mark: mark, source: source)
    }

    private var facts: some View {
        VStack(alignment: .leading, spacing: 11) {
            if let trail = page.trail, let card = model.trail(trail.id) {
                Button { model.open(card) } label: {
                    HStack(spacing: 10) { Icon(.flag, 20).frame(width: 24); Text(page.part ?? trail.name).font(.look(16, .semibold)); Spacer(minLength: 0); Icon(.chevron, 16).foregroundStyle(Look.inkSoft) }
                        .frame(minHeight: 32).contentShape(Rectangle())
                }
                .buttonStyle(QuietPress())
            }
            ForEach(page.facts, id: \.text) { fact($0.icon, $0.text, isWarning: page.isSnowy && $0.icon == "snow") }
            if let about = page.gradeAbout, let grade = page.grade { fact("hiking", "\(grade) \(about[0]). \(about[1])") }
            if let text = page.description { Text(text).font(.look(16)).fixedSize(horizontal: false, vertical: true).padding(.top, 6) }
            if let site = page.website.flatMap(URL.init(string:)) {
                Link(destination: site) { HStack(spacing: 10) { Icon(.globe, 20).frame(width: 24); Text(site.host() ?? "Website").font(.look(16)).underline() }.frame(minHeight: 32) }
            }
        }
        .foregroundStyle(Look.ink)
    }
    private func fact(_ icon: String, _ text: String, isWarning: Bool = false) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Icon(named: icon, 20).frame(width: 24).alignmentGuide(.firstTextBaseline) { $0[.bottom] - 4 }
            Text(text).font(.look(16, isWarning ? .bold : .regular)).fixedSize(horizontal: false, vertical: true)
        }
        .foregroundStyle(isWarning ? Look.danger : Look.ink)
    }

    private func save() { withAnimation(.arrive) { if isSaved { library.delete(saved, words: "Removed from your routes") } else { _ = keep() } } }
    /// The route goes to the library before a ride along it.
    private func keep() -> PlannedRouteRecord {
        if let known = library.store.plannedRoute(saved) { return known }
        let record = page.record(id: saved)
        library.save(record)
        return record
    }
}

/// How far, how high and how long.
struct RouteFacts: View {
    let meters: Double
    /// Nil while the line is not read, or without heights.
    let ascent, descent: Double?
    let seconds: Double?

    var body: some View {
        FigureRow(figures: [
            Figure(value: LookNumber.length(meters), unit: LookNumber.lengthUnit, name: "Distance"),
            Figure(value: ascent.map(LookNumber.height) ?? "–", unit: LookNumber.heightUnit, name: "Ascent", mark: .up),
            Figure(value: descent.map(LookNumber.height) ?? "–", unit: LookNumber.heightUnit, name: "Descent", mark: .downhill),
        ] + (seconds.map { [Figure(value: LookNumber.time($0), unit: "h", name: "Time")] } ?? []))
    }
}
#endif
