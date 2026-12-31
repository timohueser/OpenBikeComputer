#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// Signed routes to look at: the map with all of them, and the search.
struct ExplorePage: View {
    let model: ExploreModel
    let planner: PlannerSession
    let stills: RouteStills
    let isOpen: Bool
    let isRiding: Bool
    /// Takes a saved route to the page that records.
    let go: (PlannedRouteRecord) -> Void
    let openPlanner: () -> Void
    /// Leads to a saved route.
    let openRoute: (RouteID) -> Void
    /// The routes are read when the rider comes here for the first time.
    @State private var wasOpen = false
    @Environment(\.isOnline) private var isOnline

    private struct Load: Hashable { let kind: RouteActivity; let isMiles, isOnline, isOpen: Bool }

    var body: some View {
        PageStack(steps: model.steps) { first } inner: { step in
            switch step {
            case .route(let id):
                if let page = model.page(id) {
                    SignedRoutePage(id: id, page: page, model: model, library: planner.library, stills: stills, source: planner.model.service, isRiding: isRiding, go: go) { planner.open($0, isSaved: false); openPlanner() }
                }
            case .trail(let id): if let trail = model.trail(id) { LongTrailPage(trail: trail, model: model, library: planner.library, stills: stills, source: planner.model.service, openRoute: openRoute) }
            }
        }
        .onChange(of: isOpen, initial: true) { if isOpen { wasOpen = true } }
        .task(id: Load(kind: model.kind, isMiles: LengthUnits.shared.isMiles, isOnline: isOnline, isOpen: wasOpen)) {
            if wasOpen { await model.load() }
        }
    }

    private var first: some View {
        VStack(spacing: 0) {
            bar.zIndex(2)
            ZStack(alignment: .top) {
                ExploreMap(model: model, stills: stills, source: planner.model.service).unread(model.draft != nil)
                if model.draft != nil { ExploreSearch(model: model).transition(.opacity.combined(with: .offset(y: -14))).zIndex(1) }
            }
            .frame(maxHeight: .infinity).clipped()
        }
        .background { Look.parchment }
    }

    private var bar: some View {
        HStack(spacing: 10) {
            BarField(stage: model.draft != nil ? .writing : model.found?.title != nil ? .found : .idle, text: Bindable(model).text, title: model.area.map { "Search \($0)" } ?? "Search",
                     hint: model.kind == .hiking ? "Such as “lake, under 10 km”" : "Such as “loop, under 30 km”", label: "Search routes", takesKeys: model.isWriting, hasKey: false,
                     open: { model.open(writing: true) }, back: model.close, submit: model.submit, close: model.showAll)
            if model.draft == nil {
                IconKey(glyph: .sliders, label: "Filter", style: KeyStyle(isOnBar: true)) { model.open(writing: false) }
                    .padding(.bottom, 2).transition(.move(edge: .trailing).combined(with: .opacity))
            }
        }
        .disabled(model.found == nil)
        .padding(.horizontal, Look.edge).padding(.bottom, 5).frame(height: PageBar.height)
        .background(Look.rust.ignoresSafeArea(edges: .top))
    }
}
#endif
