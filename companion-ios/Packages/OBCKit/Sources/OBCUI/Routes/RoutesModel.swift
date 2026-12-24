#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// What the Routes page shows: the planned routes or the rides, all of them or those with the words of the rider.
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
    private(set) var order = RouteOrder.newest
    private var here: Coordinate?
    @ObservationIgnored let places = Whereabouts()

    var search: NameSearch { NameSearch(text) }
    var isSearching: Bool { isWriting || !text.isEmpty }

    func routes(_ all: [SavedRoute]) -> [SavedRoute] {
        let search = search
        return order.sort(search.isEmpty ? all : all.filter { search.fits($0.searchWords) }, here: here)
    }
    func rides(_ all: [RideSummary]) -> [RideSummary] {
        let search = search
        return search.isEmpty ? all : all.filter { search.fits($0.searchWords) }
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
    func order(_ next: RouteOrder) {
        guard next == .nearest else { return withAnimation(.settle) { order = next } }
        Task { guard let here = await places.find() else { return }; withAnimation(.settle) { self.here = here; order = next } }
    }
    /// A tap on the open tab: back to the lists, then to the whole of them.
    func home() { if !steps.isEmpty { steps = [] } else if isSearching { close() } else { showsMap = false } }
}
#endif
