#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// What the Explore page shows: the signed routes of a kind on a map, and what a search leaves of them.
@MainActor @Observable final class ExploreModel {
    enum Stage { case loading, ready, failed }
    /// A page over the map.
    enum Step: Hashable { case route(SignedCard.ID), trail(Int) }
    enum Order: String, CaseIterable {
        case match, near, length, climb
        var name: String { switch self { case .match: "Best first"; case .near: "Nearest first"; case .length: "Shortest first"; case .climb: "Least climb first" } }
    }
    /// What the rider asked for, and what it found.
    struct Found: Equatable {
        /// What the rider wrote. Nil where the chips over the map tell it.
        var title: String?
        var ask: ExploreWords.Ask
        /// The long trails are in the place of the routes.
        var isTrails = false
        var order = Order.match
        var choices = ExploreChoices.none
        var groups: [ExploreGroup] = []
        var cards: [ExploreCard] = []
        var lines: [MapLine] = []
        /// Words of the rider that no route has.
        var unknown: [String] = []
    }
    /// What the rider asks for so far, while the page of the search is open.
    struct Draft: Equatable { var ask: ExploreWords.Ask; var group: ExploreGroup?; var choices: ExploreChoices; var count: Int }
    /// All that a kind has.
    private struct Start { var found: Found; var trails: [TrailCard] }

    static let kinds: [RouteActivity] = [.hiking, .touring, .mtb]
    private(set) var kind = UserDefaults.standard.string(forKey: "explore.kind").flatMap(RouteActivity.init) ?? .hiking
    private(set) var stage = Stage.loading
    /// Nil until the routes of the kind are read.
    private(set) var found: Found?
    private(set) var draft: Draft?
    /// The rider writes. Else the page of the search shows its choices alone.
    private(set) var isWriting = false
    var text = "" { didSet { if text != oldValue, draft != nil { read() } } }
    /// What the text means so far.
    private(set) var typed: ExploreWords.Typed?
    var steps: [Step] = []
    /// The name of the ground that has routes.
    private(set) var area: String?
    /// The rider is somewhere else.
    private(set) var isOutside = false

    let covers: RouteCovers
    let places = Whereabouts()
    @ObservationIgnored let words = ExploreWords()
    @ObservationIgnored private let catalog = RouteCatalog()
    @ObservationIgnored private var starts: [RouteActivity: Start] = [:]
    @ObservationIgnored private var pages: [SignedCard.ID: SignedPage] = [:]
    /// The routes of the pages that have a picture from the air.
    @ObservationIgnored private(set) var pictured: Set<Int> = []
    @ObservationIgnored private var isMiles = false
    @ObservationIgnored private var reading: Task<Void, Never>?
    @ObservationIgnored private var asking: Task<Void, Never>?

    init() { covers = RouteCovers(words: words) }

    static var today: String { Date.now.formatted(.iso8601.year().month().day()) }
    private var here: [Double]? { places.here.map { [$0.longitude, $0.latitude] } }

    // MARK: The routes of a kind

    func choose(_ kind: RouteActivity) {
        guard kind != self.kind else { return }
        UserDefaults.standard.set(kind.rawValue, forKey: "explore.kind")
        asking?.cancel(); leaveSearch(); text = ""
        self.kind = kind; found = starts[kind]?.found
        if found == nil { stage = .loading }
    }
    func retry() { stage = .loading; Task { await load() } }

    /// Reads the routes of the kind. The ones that were read before show at once.
    func load() async {
        if isMiles != LengthUnits.shared.isMiles { starts = [:]; pages = [:]; found = nil; isMiles = LengthUnits.shared.isMiles }
        let kind = kind, today = Self.today
        if let start = starts[kind] { found = found ?? start.found; stage = .ready; return }
        do {
            let part = try await catalog.load(kind, near: places.here)
            try await words.add(part, isMiles: isMiles)
            let trails = try await words.trails(kind)
            var found = try await read(Found(ask: .init(search: try await words.opening(kind, today: today), today: today, here: here)))
            // Those of the day come first, with their pictures.
            var day: [String] = []
            for card in try await words.picks(kind, today: today, here: here) where day.count < 12 { if await covers.hasPicture(card.route) { day.append(ExploreCard.route(card).id) } }
            found.cards = day.compactMap { id in found.cards.first { $0.id == id } } + found.cards.filter { !day.contains($0.id) }
            // A run that was stopped found no pictures.
            try Task.checkCancellation()
            starts[kind] = Start(found: found, trails: trails)
            guard kind == self.kind else { return }
            withAnimation(.arrive) {
                self.found = found; area = part.release.name; stage = .ready
                isOutside = places.here.map { here in
                    let bounds = part.release.bounds
                    return here.longitude < bounds[0] || here.latitude < bounds[1] || here.longitude > bounds[2] || here.latitude > bounds[3]
                } ?? false
            }
        } catch {
            guard !Task.isCancelled, kind == self.kind else { return }
            withAnimation(.arrive) { stage = .failed }
        }
    }

    // MARK: Pages

    func open(_ card: ExploreCard) { switch card { case .route(let route): open(route.id); case .trail(let trail): open(trail) } }
    /// The page is read first, so it comes whole.
    func open(_ id: SignedCard.ID) {
        Task {
            guard await read(id) != nil, steps.last != .route(id) else { return }
            isWriting = false
            withAnimation(.page) { steps.append(.route(id)) }
        }
    }
    func open(_ trail: TrailCard) { isWriting = false; withAnimation(.page) { steps.append(.trail(trail.id)) } }
    private func read(_ id: SignedCard.ID) async -> SignedPage? {
        if pages[id] == nil {
            guard let page = try? await words.page(id, today: Self.today) else { return nil }
            if await covers.hasPicture(id.route) { pictured.insert(id.route) }
            pages[id] = page
        }
        return pages[id]
    }
    func back() { withAnimation(.page) { _ = steps.popLast() } }
    func page(_ id: SignedCard.ID) -> SignedPage? { pages[id] }
    func trail(_ id: Int) -> TrailCard? { starts.values.lazy.flatMap(\.trails).first { $0.id == id } }
    func trailPage(_ id: Int) async -> (TrailPage, TrailWay)? {
        guard let file = try? await catalog.trail(id), let page = try? await words.trailPage(file), let way = try? await words.way(page) else { return nil }
        return (page, way)
    }

    // MARK: What the map shows

    var hasTrails: Bool { found != nil && starts[kind]?.trails.isEmpty == false }
    func showAll() { if let start = starts[kind] { show(start.found) } }
    func showTrails(_ isOn: Bool) {
        guard isOn, var next = starts[kind]?.found else { return showAll() }
        next.isTrails = true
        show(next)
    }
    /// A second tap on the same group leaves it.
    func show(_ group: ExploreGroup) { change { $0.isTrails = false; $0.ask.collection = $0.ask.collection == group.id ? nil : group.id } }
    /// Takes a choice away. The words of the rider no longer tell the search then.
    func drop(_ choice: ExploreChoice) { change { $0.title = nil; $0.unknown = []; $0.ask.search = choice.search } }
    func order(_ order: Order) async {
        let here = order == .near ? await places.find() : places.here
        guard order != .near || here != nil else { return }
        change { $0.order = order; $0.ask.here = here.map { [$0.longitude, $0.latitude] }; $0.ask.sort = order == .match ? nil : order.rawValue }
    }
    private func change(_ edit: (inout Found) -> Void) {
        guard var next = found else { return }
        edit(&next); show(next)
    }
    private func show(_ next: Found) {
        asking?.cancel()
        asking = Task {
            guard let next = try? await read(next), !Task.isCancelled else { return }
            withAnimation(.settle) { found = next; leaveSearch(); text = next.title ?? "" }
        }
    }
    /// Finds what `next` asks for.
    private func read(_ next: Found) async throws -> Found {
        var next = next, all = next.ask
        all.collection = nil
        next.groups = try await words.groups(all)
        if next.isTrails {
            let trails = try await words.trails(kind)
            next.cards = trails.map(ExploreCard.trail)
            next.lines = trails.map { MapLine(id: ExploreCard.trail($0).id, pieces: $0.pieces) }
        } else {
            next.choices = try await words.choices(next.ask)
            next.cards = try await words.list(next.ask).map(ExploreCard.route)
            next.lines = try await words.lines(next.ask).map { MapLine(id: String($0.id), points: $0.line.map(Coordinate.init)) }
        }
        return next
    }

    // MARK: The page of the search

    /// The words of the rider come back, and they are the whole search. The choices start with what is chosen already.
    func open(writing: Bool) {
        guard let found, let start = starts[kind]?.found else { return }
        isWriting = writing
        guard draft == nil else { return }
        let isWritten = writing && found.title != nil
        var ask = isWritten || found.ask.name != nil ? start.ask : found.ask
        if isWritten { ask.collection = nil } else { text = "" }
        typed = nil
        Task {
            guard let draft = await draft(ask) else { return }
            withAnimation(.settle) { self.draft = draft }
            read()
        }
    }
    private func draft(_ ask: ExploreWords.Ask) async -> Draft? {
        guard let choices = try? await words.choices(ask), let cards = try? await words.list(ask) else { return nil }
        return Draft(ask: ask, group: found?.groups.first { $0.id == ask.collection }, choices: choices, count: cards.count)
    }
    func leaveGroup() { redraft { $0.collection = nil } }
    /// A tap on a choice while the page of the search is open.
    func choose(_ choice: ExploreChoice) { redraft { $0.search = choice.search } }
    private func redraft(_ change: (inout ExploreWords.Ask) -> Void) {
        guard var ask = draft?.ask else { return }
        change(&ask)
        asking?.cancel()
        asking = Task {
            guard let next = await draft(ask), !Task.isCancelled else { return }
            withAnimation(.arrive) { draft = next }
        }
    }
    /// A choice that completes what the rider writes.
    func complete(_ choice: ExploreChoice) { text = ""; typed = nil; choose(choice) }
    /// Leaves the page of the search. What the map shows stays.
    func close() { asking?.cancel(); withAnimation(.settle) { leaveSearch() }; text = found?.title ?? "" }
    private func leaveSearch() { reading?.cancel(); draft = nil; isWriting = false; typed = nil }

    private func read() {
        reading?.cancel()
        guard var ask = draft?.ask, !text.trimmingCharacters(in: .whitespaces).isEmpty else { typed = nil; return }
        ask.text = text
        reading = Task {
            do { try await Task.sleep(for: .milliseconds(70)) } catch { return }
            if let next = try? await words.typed(ask), !Task.isCancelled { typed = next }
        }
    }
    /// Shows the routes that the words and the choices find.
    func submit() {
        guard let draft, let start = starts[kind]?.found else { return }
        let title = text.trimmingCharacters(in: .whitespaces)
        guard !title.isEmpty else { return show(Found(ask: draft.ask, order: found?.order ?? .match)) }
        var ask = draft.ask; ask.text = title
        Task {
            guard let typed = try? await words.typed(ask) else { return }
            // The page of the search shows what else has this name.
            guard !typed.words.isEmpty || typed.count > 0 else { isWriting = false; return }
            ask.text = nil; ask.collection = nil; ask.search = typed.search
            // Words that only names have find the routes of that name.
            if typed.words.isEmpty { ask.name = title; ask.search = start.ask.search }
            show(Found(title: title, ask: ask, order: found?.order ?? .match, unknown: typed.unknown))
        }
    }

    /// "hikes", "rides" or "trails".
    func noun(_ count: Int = 2) -> String { (found?.isTrails == true ? "trail" : kind == .hiking ? "hike" : "ride") + (count == 1 ? "" : "s") }
}
#endif
