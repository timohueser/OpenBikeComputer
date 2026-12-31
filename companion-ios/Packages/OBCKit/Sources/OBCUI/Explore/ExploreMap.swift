#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// The found routes on a map. A drawer has those in view: one at a time, or all of them in a list when it is up.
struct ExploreMap: View {
    let model: ExploreModel
    let stills: RouteStills
    let source: any PlannerDataSource
    @State private var position = DrawerPosition.half
    /// The routes in view. Nil until the map shows some for the first time.
    @State private var inView: [ExploreCard]?
    @State private var chosen: String?
    /// The rider chose it. Else it is the first one of those in view.
    @State private var isPicked = false
    @State private var line: MapLine?
    @State private var isOrdering = false
    /// The row of chips over the map.
    private static let chips: CGFloat = 60
    private static let head: CGFloat = 46

    var body: some View {
        GeometryReader { page in
            let heights = heights(room: page.size.height)
            LinesMap(lines: model.found?.lines ?? [], source: source, chosen: tapped, here: model.places.here, line: line, top: Self.chips - 8, bottom: position == .folded ? heights.folded : half,
                     fitsAll: model.found?.ask.name != nil, onView: show) { showAll in
                ZStack(alignment: .bottom) {
                    if inView != nil { chips.frame(maxHeight: .infinity, alignment: .top).transition(.opacity) }
                    if inView == nil || model.stage == .failed { cover.transition(.opacity) }
                    MapDrawer(position: position, heights: heights, isBusy: inView != nil && model.stage == .loading) { position = $0 } content: { drag in
                        drawer(isUp: position == .full || drag > 0, showAll: showAll)
                    }
                }
            }
        }
        .menu($isOrdering, top: Self.chips + DrawerHeights.grip + Self.head) { close in
            MenuPanel(groups: [ExploreModel.Order.allCases.filter { $0 != .near || !model.places.isRefused }.map { order in MenuRow(name: order.name, isOn: model.found?.order == order) { Task { await model.order(order) } } }], close: close)
        }
        .onChange(of: model.found?.ask) { isPicked = false }
        .task(id: chosen) { await prepare() }
    }

    /// Over the map while it has nothing to show yet.
    private var cover: some View {
        ZStack {
            Look.parchment
            if model.stage == .failed {
                Empty(title: "This needs a signal", words: "The routes come once, and stay on the phone after that.") {
                    Button { withAnimation(.arrive) { model.retry() } } label: { Text("Try again").font(.look(17, .bold)).padding(.horizontal, 22).frame(height: 48) }.buttonStyle(.key(.amber))
                }
            } else { Turning(words: "Finding routes") }
        }
        .padding(.bottom, Self.head)
    }

    // MARK: The map

    /// A tap on a line brings the drawer up to its card.
    private var tapped: Binding<String?> { Binding { chosen } set: { chosen = $0; isPicked = $0 != nil; if isPicked, position == .folded { withAnimation(.settle) { position = .half } } } }

    /// The best of the routes in view come first, but those that are easy to see before the others.
    private func show(_ view: [Double]) {
        guard let found = model.found else { return }
        let lines = found.lines.filter { $0.crosses(view) }, known = Set(lines.map(\.id)), clear = Set(lines.filter { $0.stands(in: view) }.map(\.id))
        var next = found.cards.filter { known.contains($0.id) }
        if found.order == .match { next = next.filter { clear.contains($0.id) } + next.filter { !clear.contains($0.id) } }
        // The map tells its view again after each redraw, so only what differs is set.
        if next != inView { withAnimation(.arrive) { inView = next } }
        guard !isPicked || chosen.map(known.contains) != true else { return }
        if chosen != next.first?.id { chosen = next.first?.id }
        if isPicked { isPicked = false }
    }

    /// The fine line of the chosen route, and the pictures of the next ones.
    private func prepare() async {
        guard let cards = inView, let index = cards.firstIndex(where: { $0.id == chosen }) else { return }
        if case .route(let route) = cards[index], let points = await model.covers.line(route.route) { line = MapLine(id: cards[index].id, points: points) }
        for case .route(let next) in cards[(index + 1)...].prefix(3) where !Task.isCancelled { _ = await model.covers.picture(of: next.route, size: SignedPicture.card) }
    }

    @ViewBuilder private var chips: some View {
        if let found = model.found {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 8) {
                    if !found.isTrails { ForEach(found.choices.chosen) { choice in ChipKey(label: choice.label, icon: choice.icon, isOn: true, goes: true) { model.drop(choice) } } }
                    if model.hasTrails { ChipKey(label: "Long trails", icon: "flag", isOn: found.isTrails, goes: found.isTrails) { model.showTrails(!found.isTrails) } }
                    ForEach(found.groups) { group in
                        let isOn = !found.isTrails && found.ask.collection == group.id
                        ChipKey(label: group.title, icon: group.icon, isOn: isOn, goes: isOn) { model.show(group) }
                    }
                }
                .padding(.horizontal, Look.edge).padding(.vertical, 12)
            }
            .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        }
    }

    // MARK: The drawer

    private func heights(room: CGFloat) -> DrawerHeights {
        let folded = DrawerHeights.grip + Self.head + 10
        guard inView != nil, model.stage != .failed else { return .init(folded: folded, half: folded, full: folded) }
        return .init(folded: folded, half: half, full: room - Self.chips)
    }
    private var half: CGFloat { DrawerHeights.grip + Self.head + (isAway ? 22 : 0) + ExploreRow.height + 8 }
    /// The rider sees routes of another place, and did not ask for them.
    private var isAway: Bool { model.isOutside && model.found?.title == nil }

    private func drawer(isUp: Bool, showAll: @escaping () -> Void) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 10) {
                Text(title).font(.look(19, .bold)).foregroundStyle(Look.ink).lineLimit(1).minimumScaleFactor(0.8).contentTransition(.numericText()).accessibilityAddTraits(.isHeader)
                Spacer(minLength: 0)
                if isUp, let found = model.found, !found.isTrails, found.cards.count > 1 {
                    IconKey(glyph: .sort, label: "Order", style: .key(isOn: isOrdering), size: 40) { withAnimation(.arrive) { isOrdering.toggle() } }.accessibilityValue(found.order.name).transition(.opacity)
                }
                kinds
            }
            .padding(.horizontal, Look.edge).frame(height: Self.head, alignment: .top)
            if isAway, let area = model.area { Text("None near you yet. These are in \(area).").font(.look(15)).foregroundStyle(Look.inkSoft).lineLimit(1).minimumScaleFactor(0.8).padding(.horizontal, Look.edge).frame(height: 22, alignment: .top) }
            if let found = model.found, let inView {
                if found.cards.isEmpty { key("Show all \(model.noun())") { model.showAll() } }
                else if inView.isEmpty { key("Show \(found.cards.count == 1 ? "it" : "all \(found.cards.count)")", showAll) }
                else if isUp { list(inView, of: found, showAll: showAll).transition(.opacity) }
                else { row(inView).transition(.opacity) }
            }
        }
    }
    private var title: String {
        guard let found = model.found, let inView else { return "" }
        if found.cards.isEmpty { return found.unknown.first.map { "Nothing has “\($0)”" } ?? "Nothing fits" }
        if inView.isEmpty { return "No \(model.noun()) here" }
        return "\(inView.count) \(model.noun(inView.count))" + (inView.count < found.cards.count ? " here" : "")
    }
    private var kinds: some View {
        HStack(spacing: -1) {
            ForEach(Array(ExploreModel.kinds.enumerated()), id: \.element) { index, kind in
                let isOn = kind == model.kind
                IconKey(glyph: kind.glyph, label: kind.name, style: .key(.plain, index == 0 ? .leading : index == ExploreModel.kinds.count - 1 ? .trailing : .middle, isOn: isOn), size: 40, tint: isOn ? nil : Look.inkFaint) {
                    withAnimation(.arrive) { model.choose(kind) }
                }
                .accessibilityAddTraits(isOn ? .isSelected : [])
            }
        }
    }
    private func key(_ name: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) { Text(name).font(.look(17, .bold)).frame(maxWidth: .infinity).frame(height: 50) }.buttonStyle(.key(.amber, ledge: 3)).padding(.horizontal, Look.edge).frame(height: ExploreRow.height)
    }

    /// One card after the other. The one that shows is the lit line of the map.
    private func row(_ cards: [ExploreCard]) -> some View {
        fresh(cards) {
            ScrollView(.horizontal) {
                LazyHStack(spacing: 0) {
                    ForEach(cards) { card in button(card).containerRelativeFrame(.horizontal) }
                }
                .scrollTargetLayout()
            }
            .scrollTargetBehavior(.paging).scrollPosition(id: shown).scrollIndicators(.hidden)
        }
        .frame(height: ExploreRow.height)
    }
    /// Other cards get a new scroll view. One that lives on sets its position again and again when its cards and the chosen one change together.
    private func fresh(_ cards: [ExploreCard], @ViewBuilder _ content: () -> some View) -> some View {
        ZStack { content().id(cards.map(\.id)).transition(.identity) }
    }
    /// The same cards under each other. The first one that shows is the lit line of the map.
    private func list(_ cards: [ExploreCard], of found: ExploreModel.Found, showAll: @escaping () -> Void) -> some View {
        fresh(cards) {
            ScrollView {
                LazyVStack(spacing: 0) { ForEach(cards) { button($0) } }.scrollTargetLayout().background { DrawerEdge() }
                if cards.count < found.cards.count {
                    Button { withAnimation(.settle) { position = .half }; showAll() } label: { Text("Show all \(found.cards.count)").font(.look(17, .bold)).frame(maxWidth: .infinity).frame(height: 50) }
                        .buttonStyle(.key()).padding(.horizontal, Look.edge).padding(.top, 10)
                }
                Text("Routes © OpenStreetMap contributors").font(.look(12)).foregroundStyle(Look.inkSoft).padding(.vertical, 16)
            }
            .scrollPosition(id: shown, anchor: .top)
        }
    }
    private var shown: Binding<String?> { Binding { chosen } set: { if let next = $0, next != chosen { chosen = next; isPicked = true } } }
    private func button(_ card: ExploreCard) -> some View {
        Button { model.open(card) } label: { ExploreRow(card: card, covers: model.covers, stills: stills) }.buttonStyle(MenuPress())
    }
}

/// A route in one line: its picture, its name and its figures.
struct ExploreRow: View {
    let card: ExploreCard
    let covers: RouteCovers
    let stills: RouteStills
    static let picture: CGFloat = 82, height = picture + 16

    var body: some View {
        let size = RouteStill.card, scale = Self.picture / size.height
        HStack(spacing: 14) {
            Group {
                switch card {
                case .route(let route): SignedPicture(route: route.route, size: size, covers: covers, stills: stills)
                case .trail(let trail): CardStill(pieces: trail.pieces, stills: stills)
                }
            }
            .scaleEffect(scale).frame(width: size.width * scale, height: Self.picture).framed()
            VStack(alignment: .leading, spacing: 5) {
                Text(card.name).font(.look(17, .bold)).lineLimit(2).multilineTextAlignment(.leading)
                switch card {
                case .route(let route):
                    Facts(meters: route.meters, climb: route.ascent, seconds: route.seconds)
                    if let grade = route.grade { note(grade).accessibilityLabel("Grade \(grade)") }
                case .trail(let trail):
                    Facts(meters: trail.meters, climb: trail.ascent)
                    if let stages = trail.stages { note("\(stages) stages") }
                }
            }
            .foregroundStyle(Look.ink)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, Look.edge).frame(height: Self.height).contentShape(Rectangle()).accessibilityElement(children: .combine)
    }
    private func note(_ text: String) -> some View { Text(text).font(.figures(13)).foregroundStyle(Look.inkSoft) }
}
#endif
