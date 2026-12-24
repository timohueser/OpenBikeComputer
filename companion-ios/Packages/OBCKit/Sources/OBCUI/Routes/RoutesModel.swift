#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// What the Routes page shows: the planned routes or the rides, all of them or those that the rider looks for.
@MainActor @Observable final class RoutesModel {
    enum Part: String, CaseIterable {
        case planned, recorded
        var name: String { self == .planned ? "Planned" : "Recorded" }
    }
    /// A page over the lists.
    enum Step: Hashable { case route(RouteID), ride(RideID) }

    var part = UserDefaults.standard.string(forKey: "routes.part").flatMap(Part.init) ?? .planned { didSet { UserDefaults.standard.set(part.rawValue, forKey: "routes.part") } }
    var steps: [Step] = []
    /// The map with all lines is in the place of the list.
    var showsMap = false
    private(set) var isWriting = false
    var text = ""
    private var filters: [Part: RouteFilter] = [:]
    private(set) var order = RouteOrder.newest
    private var here: Coordinate?
    @ObservationIgnored let places = Whereabouts()

    struct Query: Equatable { let text: String; let filter: RouteFilter }
    /// What the open list shows.
    var query: Query { Query(text: text, filter: filter) }
    var search: NameSearch { NameSearch(text) }
    var isSearching: Bool { isWriting || !text.isEmpty }
    /// That of the open part.
    var filter: RouteFilter { get { filters[part] ?? .init() } set { filters[part] = newValue } }

    func routes(_ all: [SavedRoute]) -> [SavedRoute] {
        let search = search, filter = filters[.planned] ?? .init()
        return order.sort(all.filter { filter.fits($0.activity, meters: $0.meters, climb: $0.ascent, days: $0.dayCount) && (search.isEmpty || search.fits($0.searchWords)) }, here: here)
    }
    func rides(_ all: [RideSummary]) -> [RideSummary] {
        let search = search, filter = filters[.recorded] ?? .init()
        return all.filter { filter.fits($0.activity, meters: $0.distanceMeters, climb: $0.climbMeters) && (search.isEmpty || search.fits($0.searchWords)) }
    }

    func open(_ step: Step) { guard steps.last != step else { return }; isWriting = false; withAnimation(.page) { steps.append(step) } }
    func back() { withAnimation(.page) { _ = steps.popLast() } }
    /// Puts the route of a GPX file into the library and shows it.
    func add(_ file: URL, to library: Library, with service: any PlannerDataSource) async {
        guard let route = await library.add(file, with: service) else { return }
        part = .planned
        open(.route(route))
    }
    func write() { withAnimation(.settle) { isWriting = true } }
    /// The list stays with what the rider wrote.
    func submit() { withAnimation(.settle) { isWriting = false } }
    func close() { withAnimation(.settle) { isWriting = false; text = "" } }
    func showAll() { withAnimation(.settle) { isWriting = false; text = ""; filter = .init() } }
    func order(_ next: RouteOrder) {
        guard next == .nearest else { return withAnimation(.settle) { order = next } }
        Task { guard let here = await places.find() else { return }; withAnimation(.settle) { self.here = here; order = next } }
    }
    /// A tap on the open tab: back to the lists, then to the whole of them.
    func home() { if !steps.isEmpty { steps = [] } else if isSearching || !filter.isEmpty { showAll() } else { showsMap = false } }
}
#endif
