#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// Signed routes to look at: a picture of the day, shelves of what fits together, and the search.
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
    /// The pictures are read when the rider comes here for the first time.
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
            ExploreBar(model: model).zIndex(2)
            ZStack(alignment: .top) {
                if model.showsMap, model.stage == .ready { ExploreMap(model: model, stills: stills, source: planner.model.service).transition(.opacity) }
                else if model.stage == .ready, model.found == nil, Trials.shared.explore != .pictures {
                    VStack(spacing: 0) {
                        ExploreKinds(model: model).padding(.horizontal, Look.edge).padding(.vertical, 12)
                        if Trials.shared.explore == .map { ExploreMap(model: model, stills: stills, source: planner.model.service, hasRow: true) }
                        else { ExploreDeck(model: model, library: planner.library, stills: stills) }
                    }
                    .transition(.opacity)
                }
                else {
                    ExploreStart(model: model, stills: stills).opacity(model.found == nil ? 1 : 0).unread(model.found != nil)
                    if model.found != nil { FoundRoutes(model: model, stills: stills).background { Look.parchment }.transition(.opacity.combined(with: .offset(y: 10))) }
                }
                if model.draft != nil { ExploreSearch(model: model, stills: stills).transition(.opacity.combined(with: .offset(y: -14))).zIndex(1) }
            }
            .frame(maxHeight: .infinity).clipped()
        }
        .background { Look.parchment }
    }
}

/// The search on the rust bar, and the key that shows the routes on a map.
private struct ExploreBar: View {
    let model: ExploreModel

    var body: some View {
        HStack(spacing: 10) {
            BarField(stage: model.draft != nil ? .writing : model.found != nil ? .found : .idle, text: Bindable(model).text, title: model.area.map { "Search \($0)" } ?? "Search", hint: hint, label: "Search routes", takesKeys: model.isWriting, hasKey: false,
                     open: { model.open(writing: true) }, back: { model.leaveList() }, submit: { model.submit() }, close: { withAnimation(.settle) { model.close() } })
            if model.draft == nil {
                IconKey(glyph: .map, label: "Map", style: KeyStyle(isOn: model.showsMap, isOnBar: true)) { withAnimation(.arrive) { model.showsMap.toggle() } }
                    .accessibilityAddTraits(model.showsMap ? .isSelected : []).padding(.bottom, 2).transition(.move(edge: .trailing).combined(with: .opacity))
            }
        }
        .disabled(model.stage != .ready)
        .padding(.horizontal, Look.edge).padding(.bottom, 5).frame(height: PageBar.height)
        .background(Look.rust.ignoresSafeArea(edges: .top))
    }
    private var hint: String { model.kind == .hiking ? "Such as “lake, under 10 km”" : "Such as “loop, under 30 km”" }
}

// MARK: The first page

private struct ExploreStart: View {
    let model: ExploreModel
    let stills: RouteStills

    var body: some View {
        ScrollViewReader { scroll in
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    ExploreKinds(model: model).padding(.horizontal, Look.edge).padding(.top, 12).padding(.bottom, 14).id("top")
                    switch model.stage {
                    case .loading: Turning(words: "Finding routes").frame(maxWidth: .infinity).frame(height: 380).transition(.opacity)
                    case .failed: failed.transition(.opacity)
                    case .ready: if let start = model.start { shelves(start).transition(.opacity) }
                    }
                }
            }
            .scrollIndicators(.hidden)
            .onChange(of: model.kind) { scroll.scrollTo("top", anchor: .top) }
        }
    }

    private var failed: some View {
        Empty(title: "This needs a signal", words: "The routes come once, and stay on the phone after that.") {
            Button { withAnimation(.arrive) { model.retry() } } label: { Text("Try again").font(.look(17, .bold)).padding(.horizontal, 22).frame(height: 48) }.buttonStyle(.key(.amber))
        }
        .frame(height: 380)
    }

    @ViewBuilder private func shelves(_ start: ExploreModel.Start) -> some View {
        if model.isOutside, let area = model.area {
            Text("None near you yet. These are in \(area).").font(.look(16)).foregroundStyle(Look.inkSoft).padding(.horizontal, Look.edge).padding(.bottom, 12)
        }
        if let pick = start.picks.first {
            Button { model.open(pick.id) } label: { DayPicture(card: pick, covers: model.covers, stills: stills) }.buttonStyle(TapPress()).padding(.horizontal, Look.edge).padding(.bottom, 8)
        }
        if !start.few.isEmpty {
            PartTitle(title: "Round trips").padding(.horizontal, Look.edge)
            SignedGrid(cards: start.few, model: model, stills: stills).padding(.bottom, 8)
        }
        ForEach(start.shelves) { shelf in
            PartTitle(title: shelf.title, all: shelf.count > 2 ? "All \(shelf.count)" : nil) { model.show(shelf) }.padding(.horizontal, Look.edge)
            CardShelf(items: shelf.cards, name: \.name) { card in
                Button { model.open(card.id) } label: { SignedCardView(card: card, covers: model.covers, stills: stills) }.buttonStyle(TapPress())
            }
            .padding(.bottom, 6)
        }
        if !start.trails.isEmpty {
            PartTitle(title: "Long trails").padding(.horizontal, Look.edge)
            CardShelf(items: start.trails, name: \.listName) { trail in
                Button { model.open(trail) } label: { TrailCardView(trail: trail, stills: stills) }.buttonStyle(TapPress())
            }
            .padding(.bottom, 6)
        }
        if start.few.isEmpty {
            Button { model.showAll() } label: { Text("All \(ExploreModel.count(start.count, model.kind))").font(.look(17, .bold)).frame(maxWidth: .infinity).frame(height: 50) }
                .buttonStyle(.key()).padding(.horizontal, Look.edge).padding(.top, 10)
        }
        Text("Routes © OpenStreetMap contributors").font(.look(12)).foregroundStyle(Look.inkSoft).frame(maxWidth: .infinity).padding(.top, 14).padding(.bottom, 20)
    }
}

/// What the rider wants to do.
private struct ExploreKinds: View {
    let model: ExploreModel

    var body: some View {
        JoinedKeys(items: ExploreModel.kinds.map { kind in
            .init(name: kind == .touring ? "Cycling" : kind == .hiking ? "Hiking" : "Mountain", glyph: kind.glyph, isOn: model.kind == kind) { withAnimation(.arrive) { model.choose(kind) } }
        }, height: 46)
    }
}

/// The large picture, with its name and its figures under it.
private struct DayPicture: View {
    let card: SignedCard
    let covers: RouteCovers
    let stills: RouteStills

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            SignedPicture(route: card.route, size: SignedPicture.wide, covers: covers, stills: stills).framed().padding(.bottom, 5)
            Text(card.name).font(.look(21, .bold)).tracking(-0.3).foregroundStyle(Look.ink).lineLimit(2).multilineTextAlignment(.leading)
            HStack(spacing: 0) {
                Facts(meters: card.meters, climb: card.ascent, seconds: card.seconds)
                Spacer(minLength: 4)
                if let grade = card.grade { Text(grade).font(.figures(13)).foregroundStyle(Look.inkSoft).accessibilityLabel("Grade \(grade)") }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}

/// Two cards in the width.
struct SignedGrid: View {
    let cards: [SignedCard]
    let model: ExploreModel
    let stills: RouteStills

    var body: some View {
        CardGrid(items: cards, name: \.name) { card in
            Button { model.open(card.id) } label: { SignedCardView(card: card, covers: model.covers, stills: stills) }.buttonStyle(TapPress())
        }
    }
}

/// The compass turns while something loads. It shows only when that takes a moment.
struct Turning: View {
    let words: String
    @State private var isLate = false
    @Environment(\.accessibilityReduceMotion) private var isStill

    var body: some View {
        VStack(spacing: 12) {
            TimelineView(.animation(paused: isStill || !isLate)) { time in
                Compass(heading: isStill ? 20 : -time.date.timeIntervalSinceReferenceDate.remainder(dividingBy: 3) * 120).frame(width: 44, height: 44).scaleEffect(1.5)
            }
            .frame(width: 66, height: 66)
            Text(words).font(.look(16)).foregroundStyle(Look.inkSoft)
        }
        .opacity(isLate ? 1 : 0)
        .task { try? await Task.sleep(for: .milliseconds(350)); withAnimation(.arrive) { isLate = true } }
    }
}

/// What a page says when it has nothing to show, and what the rider can do about it.
struct Empty<Action: View>: View {
    let title: String
    var words: String?
    /// An example of what will be here, in this colour.
    var line: Color?
    @ViewBuilder let action: Action

    var body: some View {
        VStack(spacing: 6) {
            if let line {
                // Two such pages beside each other begin at the same height.
                Spacer(minLength: 0).frame(maxHeight: 84).layoutPriority(1)
                LineTile(preview: .example, color: line).frame(width: 112, height: 112).padding(.bottom, 14)
            }
            Text(title).font(.look(22, .bold)).foregroundStyle(Look.ink).accessibilityAddTraits(.isHeader)
            if let words { Text(words).font(.look(16)).foregroundStyle(Look.inkSoft) }
            action.padding(.top, 14)
            if line != nil { Spacer(minLength: 0) }
        }
        .multilineTextAlignment(.center).padding(.horizontal, 36).frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

// MARK: The map

/// The routes of the first page or of the search as lines.
private struct ExploreMap: View {
    let model: ExploreModel
    let stills: RouteStills
    let source: any PlannerDataSource
    /// A row of cards in place of the one card.
    var hasRow = false
    @State private var inView: [SignedCard]?
    @State private var lines: [MapLine] = []
    @State private var order: [String] = []
    @State private var cards: [String: SignedCard] = [:]
    @State private var chosen: String?
    @State private var line: [Coordinate]?

    var body: some View {
        LinesMap(lines: lines, source: source, chosen: $chosen, here: model.places.here, line: line, bottom: hasRow ? 124 : 0, onView: hasRow ? { show($0) } : nil) { (showAll: @escaping () -> Void) in
            if hasRow { if let inView { MapCards(cards: inView, model: model, stills: stills, chosen: $chosen, showAll: showAll).transition(.opacity) } }
            else if let card = chosen.flatMap({ cards[$0] }) {
                LineCard { model.open(card.id) } content: {
                    SignedPicture(route: card.route, size: SignedPicture.card, covers: model.covers, stills: stills).scaleEffect(0.62).frame(width: SignedPicture.card.width * 0.62, height: SignedPicture.card.height * 0.62)
                        .clipShape(RoundedRectangle(cornerRadius: 3))
                    VStack(alignment: .leading, spacing: 4) {
                        Text(card.name).font(.look(16, .bold)).lineLimit(2).multilineTextAlignment(.leading)
                        Facts(meters: card.meters, climb: card.ascent)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .id(card.id)
            }
        }
        .task(id: model.shown) {
            guard let ask = model.shown else { return }
            let found = await model.lines(ask)
            var all = model.found?.cards ?? []
            if model.found == nil { all = (try? await model.words.list(ask)) ?? [] }
            guard !Task.isCancelled else { return }
            order = all.map { String($0.route) }
            cards = Dictionary(all.map { (String($0.route), $0) }) { first, _ in first }
            lines = found.filter { cards[String($0.id)] != nil }.map { MapLine(id: String($0.id), points: $0.line.map(Coordinate.init)) }
        }
        .task(id: chosen) { line = nil; if let route = chosen.flatMap(Int.init) { line = await model.covers.line(route) } }
    }
    /// The best of the routes in view come first.
    private func show(_ lines: [MapLine]) {
        let known = Set(lines.map(\.id)), next = order.filter(known.contains).compactMap { cards[$0] }
        guard next != inView else { return }
        withAnimation(.arrive) { inView = next }
        if chosen.map(known.contains) != true { chosen = next.first.map { String($0.route) } }
    }
}
#endif
