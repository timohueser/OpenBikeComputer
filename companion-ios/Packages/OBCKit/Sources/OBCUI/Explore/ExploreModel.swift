#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// What the Explore page shows: the signed routes of a kind, and what a search finds of them.
@MainActor @Observable final class ExploreModel {
    enum Stage { case loading, ready, failed }
    /// A page over the first one.
    enum Step: Hashable { case route(SignedCard.ID), trail(Int) }
    /// The page before a search.
    struct Start: Equatable {
        var search = "", count = 0
        /// The routes of the day, the first one large.
        var picks: [SignedCard] = []
        var shelves: [ExploreShelf] = []
        var trails: [TrailCard] = []
        /// All routes of a kind that has only a few. They need no shelves.
        var few: [SignedCard] = []
        /// One after the other for the try-outs: the ones of the day, then all that have a picture. A kind without pictures has its shelves.
        var deck: [SignedCard] = []
    }
    enum Order: String, CaseIterable {
        case match, near, length, climb
        var name: String { switch self { case .match: "Best first"; case .near: "Nearest first"; case .length: "Shortest first"; case .climb: "Least climb first" } }
    }
    struct Found: Equatable {
        /// What the rider wrote, or the name of a shelf. Nil where only the choices tell it.
        var title: String?
        var ask: ExploreWords.Ask
        var order = Order.match
        var cards: [SignedCard] = []
        var choices: ExploreChoices
        /// Words of the rider that no route has.
        var unknown: [String] = []
    }
    /// What the rider asks for so far, while the page of the search is open.
    struct Draft: Equatable { var ask: ExploreWords.Ask; var title: String?; var choices: ExploreChoices; var count: Int }

    static let kinds: [RouteActivity] = [.hiking, .touring, .mtb]
    private(set) var kind = UserDefaults.standard.string(forKey: "explore.kind").flatMap(RouteActivity.init) ?? .hiking
    private(set) var stage = Stage.loading
    private(set) var start: Start?
    private(set) var found: Found?
    private(set) var draft: Draft?
    /// The rider writes. Else the page of the search shows its choices alone.
    private(set) var isWriting = false
    var text = "" { didSet { if text != oldValue, draft != nil { read() } } }
    /// What the text means so far.
    private(set) var typed: ExploreWords.Typed?
    /// The map with all lines is in the place of the pictures.
    var showsMap = false
    var steps: [Step] = []
    /// The name of the ground that has routes.
    private(set) var area: String?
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
    private func ask(_ search: String) -> ExploreWords.Ask { .init(search: search, today: Self.today, here: here) }
    private var here: [Double]? { places.here.map { [$0.longitude, $0.latitude] } }

    // MARK: The start

    func choose(_ kind: RouteActivity) {
        guard kind != self.kind else { return }
        UserDefaults.standard.set(kind.rawValue, forKey: "explore.kind")
        close()
        self.kind = kind; start = starts[kind]
        if start == nil { stage = .loading }
    }
    func retry() { stage = .loading; Task { await load() } }

    /// Reads the routes of the kind. The ones that were read before show at once.
    func load() async {
        if isMiles != LengthUnits.shared.isMiles { starts = [:]; pages = [:]; isMiles = LengthUnits.shared.isMiles }
        let kind = kind
        guard starts[kind] == nil else { start = starts[kind]; stage = .ready; return }
        do {
            let part = try await catalog.load(kind, near: places.here)
            try await words.add(part, isMiles: isMiles)
            var start = Start(search: try await words.opening(kind, today: Self.today))
            let all = ask(start.search), shelves = try await words.shelves(all)
            start.count = shelves.count
            if shelves.count > 12 {
                // The ones with a picture come first in their shelf.
                for shelf in shelves.shelves {
                    var pictured: [SignedCard] = [], plain: [SignedCard] = []
                    for card in shelf.cards { if await covers.hasPicture(card.route) { pictured.append(card) } else { plain.append(card) } }
                    start.deck += pictured
                    start.shelves.append(ExploreShelf(id: shelf.id, title: shelf.title, icon: shelf.icon, about: shelf.about, count: shelf.count, cards: pictured + plain))
                }
            } else { start.few = try await words.list(all) }
            start.trails = try await words.trails(kind)
            let picks = try await words.picks(kind, today: Self.today, here: here)
            for card in picks where start.picks.count < 8 { if await covers.hasPicture(card.route) { start.picks.append(card) } }
            // A kind with no picture from the air begins with a line on the map.
            if start.picks.isEmpty { start.picks = Array(picks.prefix(8)) }
            start.few.removeAll { $0.route == start.picks.first?.route }
            var known = Set<Int>()
            start.deck = (start.picks + start.few + (start.deck.isEmpty ? start.shelves.flatMap(\.cards) : start.deck)).filter { known.insert($0.route).inserted }
            await prepare(start)
            // A run that was stopped found no pictures.
            try Task.checkCancellation()
            starts[kind] = start
            guard kind == self.kind else { return }
            withAnimation(.arrive) {
                self.start = start; area = part.release.name; stage = .ready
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
    /// Waits for the pictures of the first screen, so the page comes whole. A slow signal does not hold it for long.
    private func prepare(_ start: Start) async {
        let first = start.shelves.first?.cards.prefix(2) ?? start.few.prefix(4)
        let wanted = start.picks.prefix(1).map { ($0.route, SignedPicture.wide) } + first.map { ($0.route, SignedPicture.card) }
        let work = Task { await withTaskGroup(of: Void.self) { group in for (route, size) in wanted { group.addTask { _ = await self.covers.picture(of: route, size: size) } } } }
        let limit = Task { try? await Task.sleep(for: .seconds(2.5)); work.cancel() }
        await work.value
        limit.cancel()
    }

    // MARK: Pages

    /// The page is read first, so it comes whole.
    func open(_ id: SignedCard.ID) {
        Task {
            guard await read(id) != nil, steps.last != .route(id) else { return }
            isWriting = false
            withAnimation(.page) { steps.append(.route(id)) }
        }
    }
    func read(_ id: SignedCard.ID) async -> SignedPage? {
        if pages[id] == nil {
            guard let page = try? await words.page(id, today: Self.today) else { return nil }
            if await covers.hasPicture(id.route) { pictured.insert(id.route) }
            pages[id] = page
        }
        return pages[id]
    }
    func open(_ trail: TrailCard) { isWriting = false; withAnimation(.page) { steps.append(.trail(trail.id)) } }
    func back() { withAnimation(.page) { _ = steps.popLast() } }
    func page(_ id: SignedCard.ID) -> SignedPage? { pages[id] }
    func trail(_ id: Int) -> TrailCard? { start?.trails.first { $0.id == id } ?? typed?.trails.first { $0.id == id } ?? starts.values.lazy.flatMap(\.trails).first { $0.id == id } }
    func trailPage(_ id: Int) async -> (TrailPage, TrailWay)? {
        guard let file = try? await catalog.trail(id), let page = try? await words.trailPage(file), let way = try? await words.way(page) else { return nil }
        return (page, way)
    }

    // MARK: A search

    /// What the map shows: the found routes, or all.
    var shown: ExploreWords.Ask? { found?.ask ?? start.map { ask($0.search) } }
    func lines(_ ask: ExploreWords.Ask) async -> [ExploreWords.Line] { (try? await words.lines(ask)) ?? [] }

    /// The page with the words and the choices. The words of the rider come back, and they are the whole search. The choices start with
    /// what is chosen already.
    func open(writing: Bool) {
        guard var ask = shown else { return }
        isWriting = writing
        guard draft == nil else { return }
        let words = writing && ask.collection == nil ? found?.title : nil, title = words == nil && ask.name == nil ? found?.title : nil
        if words != nil, let start { ask.search = start.search }
        ask.name = nil; typed = nil
        if words == nil { text = "" }
        Task {
            guard let draft = await draft(ask, title: title) else { return }
            withAnimation(.settle) { self.draft = draft }
            read()
        }
    }
    private func draft(_ ask: ExploreWords.Ask, title: String?) async -> Draft? {
        guard let choices = try? await words.choices(ask), let cards = try? await words.list(ask) else { return nil }
        return Draft(ask: ask, title: title, choices: choices, count: cards.count)
    }
    /// The shelf that the choices are in.
    var shelf: String? { draft?.ask.collection == nil ? nil : draft?.title }
    func leaveShelf() { redraft { $0.collection = nil } }
    /// A tap on a choice while the page of the search is open.
    func choose(_ choice: ExploreChoice) { redraft { $0.search = choice.search } }
    private func redraft(_ change: (inout ExploreWords.Ask) -> Void) {
        guard var ask = draft?.ask else { return }
        change(&ask); ask.name = nil
        asking?.cancel()
        asking = Task {
            // The words that the rider wrote before no longer tell the search.
            guard let next = await draft(ask, title: ask.collection == nil ? nil : draft?.title), !Task.isCancelled else { return }
            withAnimation(.arrive) { draft = next }
        }
    }
    /// A choice that completes what the rider writes.
    func complete(_ choice: ExploreChoice) { text = ""; typed = nil; choose(choice) }
    func leaveList() { withAnimation(.settle) { draft = nil }; isWriting = false; typed = nil; text = fieldText }
    func close() { asking?.cancel(); reading?.cancel(); isWriting = false; draft = nil; found = nil; typed = nil; text = "" }
    private var fieldText: String { found.map(title) ?? "" }
    /// The name of a search: the words of the rider, or what is chosen.
    private func title(_ found: Found) -> String {
        found.title ?? (found.choices.chosen.isEmpty ? "All \(Self.noun(kind))" : found.choices.chosen.map(\.label).joined(separator: ", "))
    }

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
        guard let draft else { return }
        let title = text.trimmingCharacters(in: .whitespaces)
        guard !title.isEmpty else { return run(Found(title: draft.title, ask: draft.ask, choices: draft.choices)) }
        var ask = draft.ask; ask.text = title
        Task {
            guard let typed = try? await words.typed(ask) else { return }
            // The page of the search shows what else has this name.
            guard !typed.words.isEmpty || typed.count > 0 else { isWriting = false; return }
            ask.text = nil; ask.collection = nil
            // Words that only names have find the routes of that name.
            if typed.words.isEmpty { ask.name = title; ask.search = start?.search ?? typed.search } else { ask.name = nil; ask.search = typed.search }
            run(Found(title: title, ask: ask, choices: draft.choices, unknown: typed.unknown))
        }
    }
    func show(_ shelf: ExploreShelf) { find(shelf.title, collection: shelf.id) }
    func showAll() { find(nil) }
    private func find(_ title: String?, collection: String? = nil) {
        guard let start else { return }
        var ask = ask(start.search); ask.collection = collection
        run(Found(title: title, ask: ask, choices: .none))
    }
    /// Takes a choice out of the found ones.
    func drop(_ choice: ExploreChoice) {
        guard var found else { return }
        found.ask.search = choice.search
        if found.ask.collection == nil { found.title = nil }
        run(found)
    }
    func order(_ order: Order) async {
        guard var found else { return }
        if order == .near { guard let here = await places.find() else { return }; found.ask.here = [here.longitude, here.latitude] }
        found.order = order; found.ask.sort = order == .match ? nil : order.rawValue
        run(found)
    }
    private func run(_ next: Found) {
        asking?.cancel()
        var next = next
        asking = Task {
            guard let choices = try? await words.choices(next.ask) else { return }
            next.cards = (try? await words.list(next.ask)) ?? []; next.choices = choices
            guard !Task.isCancelled else { return }
            withAnimation(.settle) { found = next; draft = nil; isWriting = false; typed = nil; text = title(next) }
        }
    }

    static func noun(_ kind: RouteActivity, count: Int = 2) -> String {
        switch kind { case .hiking: count == 1 ? "hike" : "hikes"; default: count == 1 ? "ride" : "rides" }
    }
    /// "39 hikes".
    static func count(_ count: Int, _ kind: RouteActivity) -> String { "\(count) \(noun(kind, count: count))" }
}
#endif
