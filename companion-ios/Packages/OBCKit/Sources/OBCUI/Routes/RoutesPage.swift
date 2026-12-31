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
    @State private var isFiltering = false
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

    private var isPlanned: Bool { model.part == .planned }
    private var total: Int { isPlanned ? library.routes.count : library.rides.count }
    /// A handful fits on the screen.
    private var isLong: Bool { total > 3 }

    private var first: some View {
        let routes = model.routes(library.routes), rides = model.rides(library.rides)
        return VStack(spacing: 0) {
            bar.zIndex(2)
            HStack(spacing: -1) {
                // A search shows how much it found on each side.
                ViewThatFits(in: .horizontal) { tabs(routes.count, rides.count); tabs(0, 0) }
                Spacer(minLength: 8)
                if isLong {
                    let hasOrder = isPlanned && !model.showsMap
                    IconKey(glyph: .sliders, label: "Filter", style: .key(.plain, hasOrder ? .leading : .alone, isOn: isFiltering), size: 40) { withAnimation(.arrive) { isFiltering.toggle() } }
                    if hasOrder { IconKey(glyph: .sort, label: "Order", style: .key(.plain, .trailing, isOn: isOrdering), size: 40) { withAnimation(.arrive) { isOrdering.toggle() } }.accessibilityValue(model.order.title) }
                }
            }
            .padding(.horizontal, Look.edge).padding(.top, 8).padding(.bottom, model.filter.isEmpty ? 14 : 10)
            if !model.filter.isEmpty { FilterChips(filter: Bindable(model).filter).padding(.bottom, 12).transition(.opacity) }
            Group {
                if total == 0 { empty }
                else if model.showsMap { RoutesMap(model: model, library: library, source: planner.model.service) }
                else if (isPlanned ? routes.count : rides.count) == 0 { nothing }
                else if isPlanned { planned(routes) }
                else { RecordedRides(rides: rides, query: model.query, isSearching: !model.search.isEmpty) { model.open(.ride($0)) } }
            }
            .frame(maxHeight: .infinity).id(model.part).transition(.opacity)
        }
        .background { Look.parchment }
        .menu($isFiltering, top: PageBar.height + 58) { close in
            let word = isPlanned ? "route" : "ride", count = isPlanned ? routes.count : rides.count, kinds = Set(isPlanned ? library.routes.map(\.activity) : library.rides.map(\.activity))
            FilterPanel(filter: Bindable(model).filter, kinds: RouteActivity.allCases.filter(kinds.contains), lengths: isPlanned ? library.routes.map(\.meters) : library.rides.map(\.distanceMeters),
                        climbs: isPlanned ? library.routes.map(\.ascent) : library.rides.map(\.climbMeters), hasDays: isPlanned && library.routes.contains { $0.dayCount > 1 },
                        show: count == 0 ? "Nothing fits" : "Show \(count.formatted()) \(word)\(count == 1 ? "" : "s")", close: close)
        }
        .menu($isOrdering, top: PageBar.height + 58) { close in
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
    private func tabs(_ routes: Int, _ rides: Int) -> some View {
        TitleTabs(tabs: RoutesModel.Part.allCases.map { .init(value: $0, name: $0.name, count: $0 == .planned ? routes : rides) }, open: Bindable(model).part)
    }

    // MARK: The bar

    private var bar: some View {
        HStack(spacing: 10) {
            if library.routes.isEmpty, library.rides.isEmpty {
                Text("Routes").font(.look(24, .bold)).foregroundStyle(Look.cream).accessibilityAddTraits(.isHeader)
                Spacer(minLength: 0)
            } else {
                BarField(stage: model.isWriting ? .writing : model.text.isEmpty ? .idle : .found, text: Bindable(model).text, title: isPlanned ? "Search routes" : "Search rides",
                         hint: isPlanned ? "Name or place" : "Name, month or year", label: "Search \(model.part.name.lowercased())", hasKey: false,
                         open: model.write, back: model.close, submit: model.submit, close: model.close)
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

    private func planned(_ routes: [SavedRoute]) -> some View {
        ScrollViewReader { reader in
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(routes) { route in
                        Button { model.open(.route(route.id)) } label: { SavedRow(route: route, place: model.search.place(of: route)) }.buttonStyle(MenuPress())
                    }
                }
                .padding(.bottom, 20)
            }
            // Another query is another list, so it shows its first row. A list keeps the row that it shows.
            .onChange(of: model.query) { if let first = routes.first { reader.scrollTo(first.id, anchor: .top) } }
        }
        .scrollDismissesKeyboard(.immediately).id(model.order)
    }
    private var nothing: some View {
        let isFiltered = !model.filter.isEmpty
        return Empty(title: isFiltered ? "Nothing fits" : "Nothing found", words: isFiltered || isPlanned ? nil : "Try a name, a month or a year.") {
            Button(action: model.showAll) { Text("Show all").font(.look(17, .bold)).padding(.horizontal, 22).frame(height: 48) }.buttonStyle(.key())
        }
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

/// What narrows the list. A tap takes one of them away.
private struct FilterChips: View {
    @Binding var filter: RouteFilter

    var body: some View {
        let units = LengthUnits.shared
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(RouteActivity.allCases.filter(filter.activities.contains), id: \.self) { kind in chip(kind.name, kind.glyph.rawValue) { $0.activities.remove(kind) } }
                if let length = filter.length { chip(length.words(unit: units.length, name: LookNumber.lengthUnit)) { $0.length = nil } }
                if let climb = filter.climb { chip(climb.words(unit: units.height, name: LookNumber.heightUnit), "ascent") { $0.climb = nil } }
                if let days = filter.days { chip(days == .many ? "5 or more days" : days.rawValue) { $0.days = nil } }
            }
            .padding(.horizontal, Look.edge).padding(.bottom, 2)
        }
        .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
    }
    private func chip(_ name: String, _ icon: String? = nil, _ drop: @escaping (inout RouteFilter) -> Void) -> some View {
        ChipKey(label: name, icon: icon, isOn: true, goes: true) { withAnimation(.settle) { drop(&filter) } }.transition(.opacity.combined(with: .scale(scale: 0.9)))
    }
}

/// A planned route in the list.
private struct SavedRow: View {
    let route: SavedRoute
    /// The place on its way that the search found.
    let place: String?
    @Environment(DeviceSession.self) private var device

    var body: some View {
        LineRow(line: .normalizing(route.line), days: route.days, color: Look.route, name: route.name, activity: route.activity, meters: route.meters, climb: route.ascent, place: place,
                isOnDevice: device.routes.state(of: route.id) == .onDevice, side: route.dayCount > 1 ? "\(route.dayCount) days" : route.seconds.map { LookNumber.time($0) + " h" } ?? "")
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
        LinesMap(lines: lines, color: isPlanned ? Look.route : Look.rust, pale: isPlanned ? Look.routePale : Look.rustPale, source: source, chosen: $chosen, here: model.places.here) { _ in
            if let id = chosen {
                LineCard { model.open(isPlanned ? .route(RouteID(id)) : .ride(RideID(id))) } content: {
                    if isPlanned, let route = library.routes.first(where: { $0.id.rawValue == id }) { words(route.name, route.activity, route.meters, route.ascent) }
                    else if let ride = library.rides.first(where: { $0.id.rawValue == id }) { words(ride.name, ride.activity, ride.distanceMeters, ride.climbMeters, ride.date) }
                }
                .id(id)
            }
        }
        .task(id: Shown(query: model.query, revision: library.revision)) {
            lines = isPlanned ? model.routes(library.routes).map { MapLine(id: $0.id.rawValue, points: $0.line) }
                : model.rides(library.rides).map { MapLine(id: $0.id.rawValue, points: $0.trackPreview?.coordinates ?? []) }
        }
    }
    private struct Shown: Equatable { let query: RoutesModel.Query; let revision: Int }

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
