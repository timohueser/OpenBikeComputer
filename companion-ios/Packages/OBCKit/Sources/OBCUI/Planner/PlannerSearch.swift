import Foundation
import OBCDomain
import OBCPlanner

/// The search of the planner: a text field, the slots Find, Where and When, and what was found. It follows the web planner: a
/// sentence fills the slots, each slot keeps its value until another one comes, and every change of a slot searches again.
@MainActor @Observable
final class PlannerSearch {
    enum Slot: String, CaseIterable { case find, `where`, when }
    /// While the rider writes or chooses, a list lies over the map. Then the map shows what was found.
    enum Stage: Equatable { case off, list(Slot), map }
    /// What the search knows of the map and of the rider.
    struct Surroundings { var view: [Double]?; var here: Coordinate? }

    struct Found: Equatable {
        struct Row: Equatable, Identifiable {
            let place: MapPlace
            /// Its kind, and where it is.
            let detail: String
            var id: String { place.id }
        }
        var rows: [Row] = []
        /// The service knows more places than it sent.
        var hasMore = false
        var stretches: [PlannerAnswer.Stretch] = []
        var change: Change?
        /// The part of the map or of the route that was searched.
        var area: String?
        var note: String?
        var title: String {
            if let change { return change.name }
            if !stretches.isEmpty { return stretches.count == 1 ? "1 stretch" : "\(stretches.count) stretches" }
            return rows.isEmpty ? "Nothing found" : rows.count == 1 ? "1 place" : "\(rows.count)\(hasMore ? "+" : "") places"
        }
    }
    /// A change of the plan that a sentence asks for. The rider applies it.
    struct Change: Equatable {
        enum Step: Equatable { case route([MapPlace]), add(MapPlace), remove(String), reverse }
        let name: String
        let steps: [Step]
        var places: [MapPlace] {
            steps.flatMap { step -> [MapPlace] in switch step { case .route(let places): places; case .add(let place): [place]; case .remove, .reverse: [] } }
        }
    }

    private(set) var stage = Stage.off
    var text = "" { didSet { if text != oldValue { suggest() } } }
    private(set) var suggestions: [Found.Row] = []
    private(set) var isSuggesting = false
    /// The suggestions end a sentence. They are not what the rider looks for.
    private(set) var completes = false
    private(set) var bar = SearchBar()
    /// What the list offers. It stays as it is while the list goes away.
    private(set) var choices = SearchBar.Choices()
    private(set) var found: Found?
    private(set) var isBusy = false
    private(set) var failure: String?
    /// The rider moved the map since the search looked at it.
    private(set) var isViewOld = false
    /// The one stretch that the map shows. Nil for all.
    var stretch: PlannerAnswer.Stretch?

    @ObservationIgnored var surroundings: () -> Surroundings = { .init() }
    /// Finds the position of the rider, and may ask for it.
    @ObservationIgnored var locate: () async -> Bool = { false }
    @ObservationIgnored var onFound: () -> Void = {}
    @ObservationIgnored private let model: PlannerModel
    @ObservationIgnored private let words = SearchWords()
    @ObservationIgnored private let pause: Duration
    @ObservationIgnored private var slots = SearchWords.noSlots
    /// The last text that was searched.
    @ObservationIgnored private var asked = ""
    @ObservationIgnored private var suggested: [String: PlannerPlace] = [:]
    @ObservationIgnored private(set) var task: Task<Void, Never>?
    @ObservationIgnored private(set) var suggestTask: Task<Void, Never>?

    init(model: PlannerModel, pause: Duration = .milliseconds(180)) { self.model = model; self.pause = pause }

    var isOn: Bool { stage != .off }
    /// The list offers the kinds while there is no text, and after a sentence that has filled the slots.
    var offersKinds: Bool { text.trimmingCharacters(in: .whitespaces).isEmpty || text == asked && !bar.isName }
    var isListing: Bool { if case .list = stage { true } else { false } }
    private var days: Int { model.hasRoute ? model.dayCount : 0 }
    var examples: [String] {
        if !model.hasRoute { return ["campsites near me", "bakery open on Sunday", "from Luzern to Engelberg"] }
        return [model.dayCount > 1 ? "drinking water in the middle of day 1" : "drinking water in the last 20 km", "climbs over 300 m", "route to the next supermarket"]
    }

    // MARK: The steps of the rider

    func open(_ slot: Slot = .find) {
        choices = bar.choices
        stage = .list(slot)
        if slot == .find, !offersKinds { suggest() }
        Task {
            guard let next = try? await words.bar(slots: slots, days: days) else { return }
            bar = next; choices = next.choices
        }
    }
    /// Leaves the list: back to what was found, or out of the search.
    func leaveList() { if found == nil, !isBusy { close() } else { stage = .map } }
    func close() {
        task?.cancel(); suggestTask?.cancel()
        stage = .off; text = ""; slots = SearchWords.noSlots; bar = SearchBar()
        suggestions = []; found = nil; stretch = nil; failure = nil; isBusy = false; isSuggesting = false; isViewOld = false
    }

    /// The search key: reads the text, and the map shows what it means.
    func submit() {
        let text = text.trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty else { return }
        ask {
            guard let slots = try await $0.words.read(text, slots: $0.slots) else { return try await $0.find(text) }
            try await $0.fill(slots)
            // An area or a time alone waits for what to find.
            if $0.bar.request == nil { $0.text = ""; $0.open() } else { try await $0.find() }
        }
    }
    func submit(_ example: String) { text = example; submit() }

    func choose(_ choice: SearchBar.Choice) {
        guard !choice.isOn else { leaveList(); return }
        text = ""
        ask {
            try await $0.fill(choice.slots)
            if $0.bar.request == nil { $0.found = nil; $0.open() } else { try await $0.find() }
        }
    }

    /// A suggestion ends a text such as "water near Sar" and searches. Otherwise it is the place that the rider looks for.
    func pick(_ row: Found.Row) async -> MapPlace? {
        guard let place = suggested[row.id] else { return row.place }
        guard let done = try? await words.complete(text, slots: slots, with: place) else { return row.place }
        text = done.text
        ask { try await $0.fill(done.slots); try await $0.find() }
        return nil
    }

    func again() { if found?.change != nil || bar.request == nil { submit() } else { ask { try await $0.find() } } }
    /// The rider moved the map. A search of the view waits for the key that repeats it.
    func viewMoved() { if stage == .map, found != nil, bar.request != nil, bar.usesView { isViewOld = true } }
    /// The places along the route are other ones now.
    func routeChanged() { if stage == .map, bar.request != nil, bar.usesRoute { ask(isQuiet: true) { try await $0.find() } } }

    // MARK: The search

    private func ask(isQuiet: Bool = false, _ work: @escaping @MainActor (PlannerSearch) async throws -> Void) {
        task?.cancel(); suggestTask?.cancel()
        stage = .map; asked = text; isBusy = true; isSuggesting = false; failure = nil; isViewOld = false; stretch = nil
        task = Task {
            do {
                try await work(self)
                try Task.checkCancellation()
                if !isQuiet, stage == .map { onFound() }
            } catch {
                guard !Task.isCancelled else { return }
                failure = (error as? Refusal)?.text ?? "The search did not come through. Check your signal and try again."
                found = nil
            }
            isBusy = false
        }
    }
    private struct Refusal: Error { let text: String }

    private func fill(_ next: String) async throws {
        slots = next
        bar = try await words.bar(slots: next, days: days)
        try Task.checkCancellation()
    }

    /// Finds what the slots say, or what `sentence` says, which then fills them.
    private func find(_ sentence: String? = nil) async throws {
        var answer = try await answer(sentence), notice = answer.notice
        if let sentence {
            let took = try await words.took(sentence, slots: slots, answer: answer.text, days: days)
            if took.isUnknown == true { throw Refusal(text: "The app does not know this about the route yet.") }
            notice = took.notice
            try await fill(took.slots ?? SearchWords.noSlots)
            if took.again == true { answer = try await self.answer(nil) }
        }
        found = found(answer, notice: notice)
    }

    private func answer(_ sentence: String?) async throws -> PlannerAnswer {
        for isLocated in [false, true] {
            let release = try await model.currentRelease(), at = surroundings(), view = at.view ?? release.bounds
            let body = try await words.body(text: sentence ?? "places", request: sentence == nil ? bar.request : nil, view: view, here: at.here, plan: model.searchPlan)
            let answer = try await model.ask(.init(body: body, bounds: bar.usesRoute && sentence == nil ? routeBounds : view, isSentence: sentence != nil))
            if answer.code != "location" || isLocated { return answer }
            guard await locate() else { break }
        }
        throw Refusal(text: "Allow the location in Settings to search near you.")
    }
    /// The route with the land beside it.
    private var routeBounds: [Double] {
        let line = model.geometry, x = line.map(\.longitude), y = line.map(\.latitude), margin = 0.03
        return [(x.min() ?? 0) - margin, (y.min() ?? 0) - margin, (x.max() ?? 0) + margin, (y.max() ?? 0) + margin]
    }

    private func found(_ answer: PlannerAnswer, notice: String?) -> Found {
        let note = [notice, answer.note].compactMap { $0 }.first { !$0.isEmpty }
        var found = Found(hasMore: answer.hasMore ?? false, stretches: answer.stretches ?? [], area: bar.isName || answer.type == .change ? nil : answer.area, note: note)
        found.rows = zip(answer.results ?? [], model.mapPlaces(answer.results ?? [])).map { .init(place: $1, detail: detail($0)) }
        guard answer.type == .change, let changes = answer.changes else { return found }
        let steps = changes.compactMap(step)
        if steps.count == changes.count { found.change = Change(name: answer.description ?? "Change the plan", steps: steps); found.note = model.hasRoute ? "Undo brings your route back" : nil }
        else { found.note = "The app cannot do this with the plan yet." }
        return found
    }
    private func step(_ change: PlannerAnswer.Change) -> Change.Step? {
        func place(_ point: PlannerAnswer.Point) -> MapPlace? {
            guard point.coordinate.count == 2 else { return nil }
            return MapPlace(id: point.source ?? UUID().uuidString, name: point.label, coordinate: .init(latitude: point.coordinate[1], longitude: point.coordinate[0]),
                            kind: point.kind.map(NativePlaceKind.kind) ?? .town)
        }
        switch change.op {
        case "route": let places = (change.points ?? []).compactMap(place); return places.count > 1 ? .route(places) : nil
        case "add_point": return change.point.flatMap(place).map { .add($0) }
        case "remove_point": return change.id.map { .remove($0) }
        case "reverse": return .reverse
        default: return nil
        }
    }

    /// Its kind, then the place on the route, the distance, or the town.
    private func detail(_ place: PlannerPlace) -> String {
        // A place without a name of its own has the name of its kind.
        let label = NativePlaceKind.label(of: place.kind), kind = label.caseInsensitiveCompare(place.name) == .orderedSame ? nil : label
        if let at = place.position {
            let off = at.distance * 1000
            return Self.line([kind, LookNumber.along(at.along * 1000), off < 60 ? nil : LookNumber.off(off)])
        }
        let distance = bar.usesView ? nil : place.distance.map { LookNumber.distance($0 * 1000) }
        return Self.line([kind, distance] + Self.locality(of: place))
    }
    private static func line(_ parts: [String?]) -> String { parts.compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · ") }
    /// The town, the region and the country, each one once.
    private static func locality(of place: PlannerPlace) -> [String?] {
        var seen: Set = [place.name.lowercased()]
        return [place.city, place.region, place.country?.uppercased()].map { name in
            guard let name, seen.insert(name.lowercased()).inserted else { return nil }
            return name
        }
    }

    // MARK: Suggestions

    /// The last suggestions stay until the next ones are there.
    private func suggest() {
        suggestTask?.cancel()
        guard isListing, !text.trimmingCharacters(in: .whitespaces).isEmpty else { suggestions = []; isSuggesting = false; return }
        let text = text
        isSuggesting = true
        suggestTask = Task {
            do {
                try await Task.sleep(for: pause)
                let release = try await model.currentRelease(), view = surroundings().view ?? release.bounds
                var places: [PlannerPlace] = []
                let suggestion = try await words.suggestion(for: text, view: view)
                if let suggestion { places = try await model.ask(.init(body: Data(suggestion.body.utf8), bounds: view)).results ?? [] }
                try Task.checkCancellation()
                completes = suggestion?.isPart == true
                suggested = Dictionary(places.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
                suggestions = zip(places, model.mapPlaces(places)).map { place, mapped in
                    .init(place: mapped, detail: Self.line([NativePlaceKind.label(of: place.kind), place.postcode] + Self.locality(of: place)))
                }
            } catch {
                guard !Task.isCancelled else { return }
                suggestions = []
            }
            isSuggesting = false
        }
    }
}
