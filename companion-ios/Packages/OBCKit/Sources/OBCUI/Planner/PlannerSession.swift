#if os(iOS)
import OBCDomain
import OBCPlanner
import OBCTransport
import SwiftUI

/// What the planner screen shows of its plan. It lives as long as the app, so a plan stays while the rider looks at other pages.
@MainActor @Observable
final class PlannerSession {
    /// What the half-open drawer shows under the figures.
    enum Half { case profile, points }
    /// What a tap opened: a place on the map, a mapped place, or a point of the plan.
    enum Card: Equatable {
        case spot(MapPlace), place(MapPlace), point(String)
    }

    let model: PlannerModel
    let search: PlannerSearch
    let map = PlannerMapHandle()
    let layers = MapLayers()
    @ObservationIgnored let library: Library
    @ObservationIgnored private let draft: PlannerDraft?
    @ObservationIgnored private var draftTask: Task<Void, Never>?
    /// Takes the plan into the ride that is being recorded, or nil when the rider leaves it. Such a plan does not go to the library.
    @ObservationIgnored let ride: ((PlannedRouteRecord?) -> Void)?

    var drawer = DrawerPosition.half
    var half = Half.profile
    private(set) var card: Card?
    /// What is known of the place of the open card. Nil for a plain point of the map.
    private(set) var facts: PlaceFacts?
    /// The card is pulled up, so all the facts show.
    var showsFacts = false
    /// The place of the marker on the line, in metres. A finger on the profile calls it, and a tap on the map sends it away.
    var marker: Double?
    /// The part of the line that the profile shows. Nil for the whole line.
    var window: ClosedRange<Double>?
    /// The same part once the fingers are up: the map draws only this one.
    private(set) var markedWindow: ClosedRange<Double>?
    var litSurface: RouteSurface?
    /// Where the drawer goes back to after the search, and after a card that lifted it.
    @ObservationIgnored private var drawerBeforeSearch: DrawerPosition?
    @ObservationIgnored private var drawerBeforeCard: DrawerPosition?
    /// What the rider gives a new name, in the place of the old one.
    enum Named: Equatable { case route, point(String) }
    private(set) var renaming: Named?
    var newName = ""
    private(set) var fitRevision = 0
    /// What a fit shows in place of the route.
    private(set) var focus: [Coordinate]?
    private(set) var note: String?
    /// The next tap on the map opens TrailView there.
    var isAiming = false
    @ObservationIgnored private var noteTask: Task<Void, Never>?
    /// The next route is a new one, so the map shows all of it.
    @ObservationIgnored private var fitsNextRoute = true
    /// The rider saved while the route was on its way.
    @ObservationIgnored private var savesNextRoute = false

    convenience init(source: any PlannerDataSource, library: Library) {
        let draft = PlannerDraft()
        self.init(source: source, library: library, draft: draft, ride: nil)
        if let draft = draft.read() { model.restore(draft.plan, as: draft.id, saved: draft.isSaved) }
    }
    convenience init(_ plan: PlannerPlan, beside planner: PlannerSession, ride: @escaping (PlannedRouteRecord?) -> Void) {
        self.init(source: planner.model.service, library: planner.library, draft: nil, ride: ride)
        model.restore(plan, as: RouteID(UUID().uuidString), saved: false)
    }
    private init(source: any PlannerDataSource, library: Library, draft: PlannerDraft?, ride: ((PlannedRouteRecord?) -> Void)?) {
        model = PlannerModel(service: source)
        search = PlannerSearch(model: model)
        self.library = library; self.draft = draft; self.ride = ride
        search.surroundings = { [map] in .init(view: map.view(bottom: PlannerDrawer.folded), here: map.position) }
        search.locate = { [weak self] in await self?.position() != nil }
        search.onFound = { [weak self] in self?.showFound() }
        map.onMove = { [weak self] in withAnimation(.arrive) { self?.search.viewMoved() } }
        model.nameNear = { [map] in map.name(near: $0).map { "Near \($0)" } }
        model.onEdit = { [weak self] in self?.keepDraft() }
    }
    /// Edits within this time are written once.
    private func keepDraft() {
        guard let draft else { return }
        draftTask?.cancel()
        draftTask = Task { [weak self] in
            do { try await Task.sleep(for: .milliseconds(250)) } catch { return }
            if let self { draft.write(model) }
        }
    }

    // MARK: The route

    /// Edits within this time make one request.
    func calculate() async {
        do { try await Task.sleep(for: .milliseconds(60)) } catch { return }
        await model.calculateRoute()
        guard !model.isRouting else { return }
        if window.map({ $0.upperBound > model.routeLine.length }) ?? false { showWhole() }
        if marker.map({ $0 > model.routeLine.length }) ?? false { marker = nil }
        if let litSurface, !model.surfaces.contains(where: { $0.surface == litSurface }) { self.litSurface = nil }
        if fitsNextRoute, model.canSave { fitsNextRoute = false; fit() }
        if savesNextRoute { save() }
        if model.canSave { search.routeChanged() }
    }

    func fit() { focus = nil; fitRevision += 1 }
    func markWindow() { markedWindow = window }
    /// The profile and the map show the whole route in all its colours again.
    func showWhole() { window = nil; markedWindow = nil; litSurface = nil }
    /// The part of the line that the profile shows, in metres.
    var shownPart: ClosedRange<Double> { window ?? 0...max(model.routeLine.length, 1) }
    /// How much of the map the drawer covers when it rests, all the way up left out.
    var restingHeight: CGFloat {
        showsCard ? PlannerDrawer.grip + PointCard.height(facts) : drawer == .folded ? PlannerDrawer.folded
            : search.isOn ? SearchResults.half : PlannerDrawer.half
    }
    /// The drawer covers most of the map.
    var isUp: Bool { showsCard ? showsFacts : drawer == .full }
    var looksCloser: Bool { window != nil || litSurface != nil }

    func newRoute() { model.newRoute(); reset(); map.leaveUnmapped() }

    /// A route that is not in the library opens as a plan to save.
    func open(_ record: PlannedRouteRecord, isSaved: Bool = true) {
        guard record.id != model.routeID else { return }
        guard var plan = record.plan ?? PlannerPlan.keptLine(record.route.points, waypoints: record.route.waypoints) else { return }
        plan.name = record.summary.name
        if record.plan == nil { plan.bike = RouteActivity(record.bikeType).rawValue }
        model.open(plan, as: record.id, saved: isSaved)
        reset()
    }

    /// The line of a ride as a plan of its own, which is not saved yet.
    func open(_ route: RouteGeometry, for activity: RouteActivity) {
        guard var plan = PlannerPlan.keptLine(route.points) else { return }
        plan.name = route.name
        plan.bike = activity.rawValue
        model.open(plan, as: RouteID(UUID().uuidString), saved: false)
        reset()
    }

    private func reset() {
        card = nil; facts = nil; showsFacts = false; marker = nil; renaming = nil; isAiming = false; savesNextRoute = false; showWhole(); search.close()
        half = .profile; drawer = .half; drawerBeforeSearch = nil; drawerBeforeCard = nil; fitsNextRoute = true
    }

    func save() {
        savesNextRoute = model.isRouting
        guard model.canSave else { return }
        if let ride { return ride(model.record()) }
        library.store.savePlan(model)
        model.markSaved()
        library.changed()
    }

    /// Gives a saved route another name, also where it is the open plan.
    func rename(_ route: RouteID, to name: String) {
        if var record = library.store.plannedRoute(route) {
            record.summary.name = name; record.plan?.name = name
            library.save(record)
        }
        guard route == model.routeID else { return }
        let wasSaved = model.isSaved
        model.rename(name)
        if wasSaved { model.markSaved() }
    }
    /// The open plan stays, and can be saved again.
    func delete(_ route: RouteID) {
        library.delete(route)
        if route == model.routeID { model.markUnsaved() }
    }

    /// Saves the plan and hands it to the device, which gets it now or at its next visit.
    func send(to device: DeviceSession) {
        if !model.isSaved { save() }
        guard model.isSaved, let name = device.name else { return }
        device.routes.send(model.routeID)
        say(device.isReady ? "Goes to \(name) now" : "Goes to \(name) when it is near")
    }

    /// The plan goes on as a copy, which is not saved yet.
    func copy() {
        var plan = model.exportPlan()
        plan.name = "\(model.routeTitle) copy"
        model.open(plan, as: RouteID(UUID().uuidString), saved: false)
    }

    // MARK: Points

    var pointCard: PlannerPoint? {
        guard case .point(let id) = card else { return nil }
        return (model.points + model.markers).first { $0.id == id }
    }
    /// The list shows its open point itself, so no card covers it.
    var showsCard: Bool {
        guard let card else { return false }
        if case .point = card, pointCard == nil { return false }
        if case .point = card, model.hasRoute, !search.isOn, drawer == .full || drawer == .half && half == .points { return false }
        return drawer != .full
    }

    func show(_ card: Card?) {
        rename()
        self.card = card
        facts = nil; showsFacts = false
        if card == nil, let before = drawerBeforeCard { drawer = before; drawerBeforeCard = nil }
        let place: MapPlace
        switch card {
        case nil: return
        case .spot: return liftDrawer(from: [.folded, .full])
        case .point:
            liftDrawer(from: [.folded])
            guard let point = pointCard?.place else { return }
            place = point
        case .place(let mapped): liftDrawer(from: [.folded, .full]); place = mapped
        }
        func know(_ place: MapPlace) { let known = PlaceFacts(place); facts = known.isEmpty ? nil : known }
        know(place)
        Task {
            guard let known = await model.details(of: place), self.card == card else { return }
            withAnimation(.settle) { know(known) }
        }
    }
    /// A card stands half open. The drawer goes back when it closes.
    private func liftDrawer(from positions: [DrawerPosition]) {
        guard positions.contains(drawer) else { return }
        drawerBeforeCard = drawer; drawer = .half
    }

    // MARK: Search

    /// The drawer makes room for what the search finds.
    func openSearch(_ slot: PlannerSearch.Slot = .find) {
        show(nil)
        if !search.isOn { drawerBeforeSearch = drawer }
        drawer = .folded
        search.open(slot)
    }
    func closeSearch() {
        show(nil)
        search.close()
        if let before = drawerBeforeSearch { drawer = before; drawerBeforeSearch = nil }
    }
    /// The map goes to what was found. For places of a kind in this view, it moves only when none of them shows.
    private func showFound() {
        guard let found = search.found else { return }
        let places = found.change?.places ?? found.rows.map(\.place)
        withAnimation(.settle) {
            if let first = places.first, found.change == nil, places.count == 1 || isTheTown(first) { open(first) }
            else if !found.stretches.isEmpty { fit() }
            else if !places.isEmpty, found.change != nil || search.bar.isName || !search.bar.usesView || !places.contains(where: { map.shows($0.coordinate, bottom: PlannerDrawer.folded) }) {
                focus = places.map(\.coordinate); fitRevision += 1
            }
        }
    }
    /// The rider wrote the whole name of a town, so the other places with that name matter less.
    private func isTheTown(_ place: MapPlace) -> Bool {
        place.kind == .town && place.name.compare(search.text.trimmingCharacters(in: .whitespaces), options: [.caseInsensitive, .diacriticInsensitive]) == .orderedSame
    }
    func open(_ place: MapPlace) {
        show(.place(place))
        map.show(place.coordinate, bottom: restingHeight)
    }
    func show(stretch: PlannerAnswer.Stretch?) {
        search.stretch = stretch
        focus = stretch.map { model.line(from: $0.from * 1000, to: $0.to * 1000) }
        fitRevision += 1
    }
    /// Opens the place of a suggestion.
    func pick(_ row: PlannerSearch.Found.Row) async {
        guard let place = await search.pick(row) else { return }
        withAnimation(.settle) { closeSearch(); open(place) }
    }
    /// The first place of a plan starts it, the second one is where it goes. Another stop leaves the other places on the map.
    func use(_ place: MapPlace) {
        guard model.start != nil else {
            closeSearch(); start(at: place)
            return map.overlook(place.coordinate, bottom: restingHeight)
        }
        if model.hasRoute, search.bar.act != "route" { return add(place, as: .visit) }
        closeSearch(); finish(at: place)
        map.show(place.coordinate, bottom: restingHeight)
    }
    func apply(_ change: PlannerSearch.Change) {
        closeSearch()
        model.asOne {
            for step in change.steps {
                switch step {
                case .route(let places): model.setRoute(through: places); fitsNextRoute = true
                case .add(let place): add(place, as: .visit)
                case .remove(let id): model.removePoint(id: id)
                case .reverse: model.reverse()
                }
            }
        }
    }

    // MARK: Taps on the map

    /// Marks the place of a tap. Nothing is planned before the rider chooses what it is.
    func tapMap(_ coordinate: Coordinate) {
        let name = map.name(near: coordinate).map { "Near \($0)" } ?? PlannerModel.mapPointName
        show(.spot(.init(id: UUID().uuidString, name: name, coordinate: coordinate)))
    }

    func add(_ place: MapPlace, as kind: PlannerPointKind) {
        model.addPoint(kind == .shape ? .init(id: place.id, name: PlannerModel.shapeName, coordinate: place.coordinate) : place, kind: kind)
        show(nil)
    }
    func start(at place: MapPlace) { model.setStart(place); show(nil); fitsNextRoute = !model.hasRoute }
    func finish(at place: MapPlace) { let isFirst = !model.hasRoute; model.setFinish(place); show(nil); fitsNextRoute = isFirst }

    func drag(_ id: String, to coordinate: Coordinate) {
        model.movePoint(id: id, to: coordinate, name: map.name(near: coordinate).map { "Near \($0)" })
    }
    func setKind(of point: PlannerPoint, to kind: PlannerPointKind) {
        model.setPointKind(id: point.id, kind: kind, name: map.name(near: point.place.coordinate).map { "Near \($0)" })
    }
    func startRenaming(_ named: Named) {
        rename()
        switch named {
        case .route: newName = model.routeTitle
        case .point(let id): newName = (model.points + model.markers).first { $0.id == id }?.place.name ?? ""
        }
        renaming = named
    }
    /// Takes the new name. An empty one leaves the old name.
    func rename() {
        let name = newName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let named = renaming else { return }
        renaming = nil
        guard !name.isEmpty else { return }
        switch named {
        case .route: model.rename(name)
        case .point(let id): model.renamePoint(id: id, to: name)
        }
    }

    /// The rider's position. The map asks for the permission, and then the first position takes a moment.
    private func position() async -> Coordinate? {
        if let here = map.position { return here }
        map.locate()
        var waits = 0
        while waits < 50, !map.isRefused, !Task.isCancelled {
            if let here = map.position { return here }
            try? await Task.sleep(for: .milliseconds(200))
            if !map.isAsking { waits += 1 }
        }
        return nil
    }
    func startHere() async {
        map.locate()
        if let here = await position() { start(at: .init(id: UUID().uuidString, name: map.name(near: here) ?? "My position", coordinate: here)) }
        else { say(map.isRefused ? "Allow the location in Settings, or tap the map." : "No position yet. Tap the map to choose the start.") }
    }

    /// A word for the rider that goes by itself.
    func say(_ text: String) {
        note = text
        noteTask?.cancel()
        noteTask = Task { try? await Task.sleep(for: .seconds(4)); if !Task.isCancelled { note = nil } }
    }
}

/// The plan on the screen, kept over a restart of the app.
@MainActor private struct PlannerDraft {
    struct Content: Codable { let id: String; let plan: PlannerPlan; let isSaved: Bool }
    private static let key = "planner.draft"

    func read() -> (id: RouteID, plan: PlannerPlan, isSaved: Bool)? {
        UserDefaults.standard.data(forKey: Self.key).flatMap { try? JSONDecoder().decode(Content.self, from: $0) }
            .map { (RouteID($0.id), $0.plan, $0.isSaved) }
    }
    func write(_ model: PlannerModel) {
        let content = Content(id: model.routeID.rawValue, plan: model.exportPlan(), isSaved: model.isSaved)
        UserDefaults.standard.set(model.points.isEmpty ? nil : try? JSONEncoder().encode(content), forKey: Self.key)
    }
}
#endif
