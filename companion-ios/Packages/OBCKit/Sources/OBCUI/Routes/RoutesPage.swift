#if os(iOS)
import OBCDomain
import OBCPlanner
import OBCTransport
import SwiftUI
import UniformTypeIdentifiers

/// What the rider planned, and what the rider recorded.
struct RoutesPage: View {
    let model: RoutesModel
    let planner: PlannerSession
    let stills: RouteStills
    let isRiding: Bool
    /// Takes a route to the page that records.
    let go: (PlannedRouteRecord) -> Void
    let openPlanner: () -> Void
    let openRecord: () -> Void
    let openExplore: () -> Void
    @State private var isOrdering = false
    @State private var isAdding = false
    @State private var isChoosingFile = false

    private var library: Library { planner.library }

    var body: some View {
        PageStack(steps: model.steps) { first } inner: { step in
            switch step {
            case .route(let id):
                if let route = library.routes.first(where: { $0.id == id }) {
                    RoutePage(route: route, planner: planner, stills: stills, isRiding: isRiding, go: go, openPlanner: openPlanner, close: model.back)
                }
            case .ride(let id):
                if let ride = library.rides.first(where: { $0.id == id }) { RidePage(ride: ride, planner: planner, stills: stills, openPlanner: openPlanner, close: model.back) }
            }
        }
    }

    /// A search shows how much it found on each side.
    private func name(_ part: RoutesModel.Part) -> String {
        model.search.isEmpty ? part.name : "\(part.name) · \(part == .planned ? model.routes(library.routes).count : model.rides(library.rides).count)"
    }
    private var isPlanned: Bool { model.part == .planned }
    private var total: Int { isPlanned ? library.routes.count : library.rides.count }

    private var first: some View {
        VStack(spacing: 0) {
            bar.zIndex(2)
            JoinedKeys(items: RoutesModel.Part.allCases.map { part in .init(name: name(part), isOn: model.part == part) { withAnimation(.arrive) { model.part = part } } }, height: 44)
                .padding(.horizontal, Look.edge).padding(.top, 12).padding(.bottom, 10)
            Group {
                if total == 0 { empty }
                else if model.showsMap { RoutesMap(model: model, library: library, source: planner.model.service) }
                else if isPlanned { planned } else { RecordedRides(rides: model.rides(library.rides), isSearching: !model.search.isEmpty, library: library, stills: stills) { model.open(.ride($0)) } }
            }
            .frame(maxHeight: .infinity).id(model.part).transition(.opacity)
        }
        .background { Look.parchment }
        .menu($isOrdering, top: PageBar.height + 66 + 44) { close in
            MenuPanel(groups: [RouteOrder.allCases.filter { $0 != .nearest || !model.places.isRefused }.map { order in MenuRow(name: order.title, isOn: model.order == order) { model.order(order) } }], close: close)
        }
        .menu($isAdding, top: PageBar.height) { close in
            MenuPanel(groups: [[MenuRow(name: "Plan a route", glyph: .route, action: plan), MenuRow(name: "Open a GPX file", glyph: .file) { isChoosingFile = true }]], close: close)
        }
        .fileImporter(isPresented: $isChoosingFile, allowedContentTypes: [UTType(filenameExtension: "gpx"), .xml].compactMap { $0 }) { chosen in
            guard case .success(let file) = chosen else { return }
            Task { await model.add(file, to: library, with: planner.model.service) }
        }
    }

    // MARK: The bar

    /// A short list needs no search.
    private var bar: some View {
        HStack(spacing: 10) {
            if library.routes.count > 8 || library.rides.count > 8 || model.isSearching {
                BarField(stage: model.isWriting ? .writing : model.text.isEmpty ? .idle : .found, text: Bindable(model).text, hint: isPlanned ? "Name of a route" : "Name, month or year", label: "Search \(model.part.name.lowercased())", hasKey: false,
                         open: model.write, back: model.close, submit: model.submit, close: model.close)
            } else {
                Text("Routes").font(.look(24, .bold)).foregroundStyle(Look.cream).accessibilityAddTraits(.isHeader)
                Spacer(minLength: 0)
            }
            if !model.isWriting, total > 0 {
                HStack(spacing: 8) {
                    IconKey(glyph: .map, label: "Map", style: KeyStyle(isOn: model.showsMap, isOnBar: true)) { withAnimation(.arrive) { model.showsMap.toggle() } }
                        .accessibilityAddTraits(model.showsMap ? .isSelected : [])
                    if isPlanned { IconKey(glyph: .plus, label: "New route", style: KeyStyle(tone: .amber, isOn: isAdding, isOnBar: true)) { withAnimation(.arrive) { isAdding.toggle() } }.transition(.scale(scale: 0.8).combined(with: .opacity)) }
                }
                .padding(.bottom, 2).transition(.move(edge: .trailing).combined(with: .opacity))
            }
        }
        .padding(.horizontal, Look.edge).padding(.bottom, 5).frame(height: PageBar.height)
        .background(Look.rust.ignoresSafeArea(edges: .top))
    }
    private func plan() { planner.newRoute(); openPlanner() }

    // MARK: The planned routes

    @ViewBuilder private var planned: some View {
        let routes = model.routes(library.routes)
        VStack(spacing: 0) {
            if total > 8 {
                HStack {
                    Text("\(routes.count) \(routes.count == 1 ? "route" : "routes")").font(.look(19, .bold)).foregroundStyle(Look.ink).contentTransition(.numericText()).accessibilityAddTraits(.isHeader)
                    Spacer()
                    Button { withAnimation(.arrive) { isOrdering.toggle() } } label: {
                        HStack(spacing: 6) { Text(model.order.title).font(.look(15, .semibold)); Icon(.down, 15).foregroundStyle(Look.inkSoft) }.padding(.horizontal, 12).frame(height: 40)
                    }
                    .buttonStyle(.key(isOn: isOrdering)).accessibilityLabel("Order").accessibilityValue(model.order.title)
                }
                .padding(.horizontal, Look.edge).padding(.bottom, 10)
            }
            if routes.isEmpty { nothing } else {
                ScrollView {
                    if Trials.shared.planned == .rows {
                        LazyVStack(spacing: 0) {
                            ForEach(routes) { route in
                                Button { model.open(.route(route.id)) } label: {
                                    LineRow(line: .normalizing(route.line), color: Look.route, name: route.name, activity: route.activity, meters: route.meters, climb: route.ascent, side: route.seconds.map { LookNumber.time($0) + " h" } ?? "")
                                }
                                .buttonStyle(MenuPress())
                            }
                        }
                        .padding(.bottom, 20)
                    } else {
                        LazyVGrid(columns: CardName.columns, spacing: 16) {
                            ForEach(routes) { route in Button { model.open(.route(route.id)) } label: { RouteCard(route: route, stills: stills) }.buttonStyle(TapPress()) }
                        }
                        .padding(.horizontal, Look.edge).padding(.top, 2).padding(.bottom, 20)
                    }
                }
                .scrollDismissesKeyboard(.immediately).id(model.order)
            }
        }
    }
    private var nothing: some View {
        Empty(title: "Nothing found") { Button(action: model.close) { Text("Show all").font(.look(17, .bold)).padding(.horizontal, 22).frame(height: 48) }.buttonStyle(.key()) }
    }

    // MARK: The first time

    @ViewBuilder private var empty: some View {
        if isPlanned {
            Empty(title: "No routes yet", words: "Plan one, or save one from Explore.", line: Look.route) {
                VStack(spacing: 12) {
                    wide("Plan a route", .amber, plan)
                    wide("Explore", .plain, openExplore)
                    Button { isChoosingFile = true } label: { Text("Open a GPX file").font(.look(16, .semibold)).underline().frame(height: 44).contentShape(Rectangle()) }.buttonStyle(QuietPress()).foregroundStyle(Look.ink)
                }
            }
        } else {
            Empty(title: "No rides yet", words: "Your phone records them, or your OpenBikeComputer.", line: Look.rust) { wide("Record a ride", .amber, openRecord) }
        }
    }
    private func wide(_ name: String, _ tone: KeyStyle.Tone, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { Text(name).font(.look(18, .bold)).frame(maxWidth: .infinity).frame(height: 50) }.buttonStyle(.key(tone, ledge: tone == .amber ? 3 : 2)).frame(maxWidth: 260)
    }
}

/// All routes or all rides on one map.
private struct RoutesMap: View {
    let model: RoutesModel
    let library: Library
    let source: any PlannerDataSource
    @State private var chosen: String?
    @State private var lines: [MapLine] = []

    var body: some View {
        let isPlanned = model.part == .planned
        LinesMap(lines: lines, color: isPlanned ? Look.route : Look.rust, source: source, chosen: $chosen, here: model.places.here) { _ in
            if let id = chosen {
                LineCard { model.open(isPlanned ? .route(RouteID(id)) : .ride(RideID(id))) } content: {
                    if isPlanned, let route = library.routes.first(where: { $0.id.rawValue == id }) { words(route.name, route.activity, route.meters, route.ascent) }
                    else if let ride = library.rides.first(where: { $0.id.rawValue == id }) { words(ride.name, ride.activity, ride.distanceMeters, ride.climbMeters, ride.date) }
                }
                .id(id)
            }
        }
        .task(id: Shown(text: model.text, revision: library.revision)) {
            lines = isPlanned ? model.routes(library.routes).map { MapLine(id: $0.id.rawValue, points: $0.line) }
                : model.rides(library.rides).map { MapLine(id: $0.id.rawValue, points: $0.trackPreview?.coordinates ?? []) }
        }
    }
    private struct Shown: Hashable { let text: String; let revision: Int }

    private func words(_ name: String, _ activity: RouteActivity, _ meters: Double, _ climb: Double, _ date: Date? = nil) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(name).font(.look(17, .bold)).lineLimit(2).multilineTextAlignment(.leading)
            HStack(spacing: 10) {
                Icon(activity.glyph, 18)
                Facts(meters: meters, climb: climb)
                if let date { Spacer(minLength: 0); Text(date.formatted(.dateTime.day().month(.abbreviated).year().locale(Locale(identifier: "en_GB")))).font(.look(14)).foregroundStyle(Look.inkSoft) }
            }
        }
        .padding(.leading, 6).padding(.vertical, 4).frame(maxWidth: .infinity, alignment: .leading)
    }
}
#endif
