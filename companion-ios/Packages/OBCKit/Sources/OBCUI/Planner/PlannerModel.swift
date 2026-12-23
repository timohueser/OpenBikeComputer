import Foundation
import Observation
import OBCDomain
import OBCPlanner

enum PlannerPreset: String, CaseIterable, Sendable {
    case balanced, lessClimbing, technical, alpine
    var title: String { self == .lessClimbing ? "Less climbing" : rawValue.capitalized }
    var preference: RoutePreference {
        switch self {
        case .balanced: .balanced; case .lessClimbing: .lessClimbing
        case .technical: .technical; case .alpine: .alpine
        }
    }
    func applies(to activity: RouteActivity) -> Bool {
        switch self {
        case .balanced: true
        case .lessClimbing: [.touring, .road, .gravel].contains(activity)
        case .technical: activity == .mtb
        case .alpine: activity == .hiking
        }
    }
}

enum PlannerPointKind: String, CaseIterable, Sendable {
    case visit, shape, marker
    var title: String { rawValue.capitalized }
}

struct PlannerPoint: Identifiable, Equatable, Sendable {
    let id: String
    var place: MapPlace
    var kind: PlannerPointKind
    /// The route turns back here on purpose, as a signed route's plan says.
    var turnaround = false
    /// A marker's leg: the ID of the route point that ends it (`legEnd` in `specs/planner-plan.md`).
    var legEnd: String?

    init(place: MapPlace, kind: PlannerPointKind = .visit, id: String? = nil) {
        self.id = id ?? place.id; self.place = place; self.kind = kind
    }
}

struct PlannerStats: Equatable, Sendable {
    let distanceMeters: Double
    let ascentMeters: Double
    let descentMeters: Double
    let seconds: Double
}

/// A leg that does not simply follow the router, or that keeps a drawn line to go back to.
struct PlannerLeg: Equatable, Sendable {
    var mode: PlanPoint.Leg
    /// The inner line of the leg, without its end points, with elevations where known.
    var drawn: [RoutePoint]?
    init(mode: PlanPoint.Leg, drawn: [RoutePoint]? = nil) { self.mode = mode; self.drawn = drawn }
}

/// Editing intent is reversible. Geometry comes from the published route service.
@MainActor @Observable
final class PlannerModel {
    struct LegID: Hashable { let from: String; let to: String }
    struct State: Equatable {
        /// The saved route that this plan is, once it is saved.
        var routeID = RouteID(UUID().uuidString)
        var points: [PlannerPoint] = []
        var markers: [PlannerPoint] = []
        var activity = RouteActivity.gravel
        var preset: PlannerPreset = .balanced
        /// The points where a day ends.
        var nights: Set<String> = []
        /// Only the legs that are not plainly routed. A leg joins two consecutive route points.
        var legs: [LegID: PlannerLeg] = [:]
        /// The finish is the start: the route returns to the first point, and there is no finish point.
        var loop = false
        /// The title of a plan from a signed route.
        var name: String?
        /// The last place for a new stop: before the finish, or at the end of a loop.
        var stopEnd: Int { loop || points.count < 2 ? points.count : points.count - 1 }
        /// The place for a new stop in the leg that ends at point `end`; the last place without one.
        func stopIndex(before end: String?) -> Int { points.dropFirst().firstIndex { $0.id == end } ?? stopEnd }
        /// The route points in ride order; a loop ends at its start again.
        var route: [PlannerPoint] { points + (loop ? points.prefix(1) : []) }
        var coordinates: [Coordinate] { route.map(\.place.coordinate) }
        var legIDs: [LegID] { zip(route, route.dropFirst()).map { LegID(from: $0.id, to: $1.id) } }
        /// Only an interior point turns back, so a loop start sends its turnaround once the start moves. A visit may turn back.
        var turnarounds: [Int] { points.indices.filter { (points[$0].turnaround || points[$0].kind == .visit) && $0 > 0 && $0 < coordinates.count - 1 } }
    }
    private(set) var state = State()
    /// The plan that `path` is the route of. After an edit both stay until the new route is there.
    private var routed = State()
    private var savedState: State?
    private var past: [State] = []
    private var future: [State] = []

    @ObservationIgnored let service: any PlannerDataSource
    private(set) var release: PlannerRelease?
    private(set) var routingRevision = 0
    private(set) var isRouting = false
    private(set) var routeError: String?
    private var path: PlannedPath?
    private(set) var geometry: [Coordinate] = []
    var profile = RouteGrade(routePoints: [])
    private(set) var routeLine = MeasuredLine(routePoints: [])
    private(set) var stats = PlannerStats(distanceMeters: 0, ascentMeters: 0, descentMeters: 0, seconds: 0)
    private(set) var surfaces: [PlannerSurfaceRun] = []
    /// How far along the line each route point is.
    private(set) var pointDistances: [String: Double] = [:]

    init(service: any PlannerDataSource) { self.service = service }

    private struct RoutingKey: Equatable {
        let coordinates: [Coordinate]
        let turnarounds: [Int]
        let activity: RouteActivity
        let preset: PlannerPreset
        /// One per leg; nil for a routed leg.
        let legs: [PlannerLeg?]
    }
    private var routingKey: RoutingKey {
        .init(coordinates: state.coordinates, turnarounds: state.turnarounds, activity: activity, preset: preset,
              legs: state.legIDs.map { state.legs[$0].flatMap { $0.mode == .routed ? nil : $0 } })
    }
    var canSave: Bool { path != nil && !isRouting && routeError == nil }
    func retryRoute() { routingRevision += 1 }

    func calculateRoute() async {
        let revision = routingRevision, key = routingKey, plan = state
        isRouting = hasRoute; routeError = nil
        defer { if revision == routingRevision { isRouting = false } }
        do {
            let selected = try await currentRelease()
            guard revision == routingRevision else { return }
            guard hasRoute else { return }
            let result = try await path(key, preference: key.preset.preference, release: selected)
            try Task.checkCancellation()
            guard revision == routingRevision else { return }
            path = result; routed = plan
            // A transfer is no ride: the line has a gap where it ends, so it adds no distance.
            let gaps = key.legs.indices.filter { key.legs[$0]?.mode == .transfer }.map { result.pointIndices[$0 + 1] }
            routeLine = MeasuredLine(coordinates: result.points.map(\.coordinate), elevations: result.points.map(\.elevationMeters),
                                     pieceStarts: gaps)
            geometry = result.points.map(\.coordinate)
            profile = RouteGrade(routePoints: result.points, line: routeLine)
            let part = stats(from: 0, to: routeLine.length)
            stats = .init(distanceMeters: part.distanceMeters, ascentMeters: result.ascent, descentMeters: part.descentMeters, seconds: result.seconds)
            surfaces = PlannerSurfaceRun.runs(result.surfaces, on: routeLine)
            pointDistances = Dictionary(zip(plan.route, result.pointIndices).map { ($0.id, routeLine.vertices[$1].distance) }, uniquingKeysWith: { a, _ in a })
        } catch is CancellationError {} catch {
            guard revision == routingRevision else { return }
            clearRoute()
            routeError = error.localizedDescription
        }
    }

    /// Consecutive routed legs are one request, so a shaping point keeps its road direction. Every other
    /// leg is its line: the drawn line, or a straight one.
    private func path(_ key: RoutingKey, preference: RoutePreference, release: PlannerRelease) async throws -> PlannedPath {
        let nodes = key.coordinates
        var path = PathBuilder()
        var leg = 0
        while leg < key.legs.count {
            if let special = key.legs[leg] {
                path.append(from: nodes[leg], to: nodes[leg + 1], inner: special.mode == .drawn ? special.drawn ?? [] : [],
                            ridden: special.mode != .transfer)
                leg += 1
                continue
            }
            var end = leg + 1
            while end < key.legs.count, key.legs[end] == nil { end += 1 }
            let turns = key.turnarounds.filter { $0 > leg && $0 < end }.map { $0 - leg }
            path.append(try await service.route(points: Array(nodes[leg...end]), turnarounds: turns, activity: key.activity,
                                                preference: preference, release: release))
            leg = end
        }
        return path.result
    }

    func positionedPlace(_ place: MapPlace) -> MapPlace {
        guard routeLine.length > 0 else { return place }
        let projection = routeLine.projection(of: place.coordinate, near: routeLine.length / 2, window: routeLine.length)
        var place = place
        place.alongRouteMeters = projection.distance; place.offRouteMeters = projection.error
        return place
    }

    func currentRelease() async throws -> PlannerRelease {
        let selected: PlannerRelease
        if let release { selected = release } else { selected = try await service.release() }
        try Task.checkCancellation()
        release = selected
        return selected
    }
    func ask(_ question: PlannerQuestion) async throws -> PlannerAnswer {
        let answer = try await service.ask(question, release: currentRelease())
        try Task.checkCancellation()
        return answer
    }
    /// The opening hours and the like of a place that was tapped on the map.
    func details(of place: MapPlace) async -> MapPlace? {
        guard !place.detailsLoaded, place.id.wholeMatch(of: /[nwrQ][1-9][0-9]*/) != nil else { return nil }
        let at = place.coordinate
        var query = PlannerSearchQuery(text: "Place", view: [at.longitude - 0.01, at.latitude - 0.01, at.longitude + 0.01, at.latitude + 0.01])
        query.source = place.id
        guard let found = try? await service.search(query, release: currentRelease()) else { return nil }
        return mapPlaces(found).first
    }
    func mapPlaces(_ places: [PlannerPlace]) -> [MapPlace] {
        let line = routeLine
        return places.map { place in
            let mappedKind = NativePlaceKind.kind(for: place.kind)
            let kind: MapPlace.Kind = place.landmark_id != nil && mappedKind == .town ? .landmark : mappedKind
            let projection = place.position.map { (distance: $0.along * 1000, error: $0.distance * 1000) }
                ?? line.projection(of: place.coordinate, near: line.length / 2, window: line.length)
            // A place without a name of its own comes with the lower-case name of its kind.
            return .init(id: place.source, name: place.name.prefix(1).uppercased() + place.name.dropFirst(), coordinate: place.coordinate, kind: kind, label: NativePlaceKind.label(of: place.kind),
                         alongRouteMeters: projection.distance, offRouteMeters: projection.error,
                         hours: place.opening_hours, note: place.city.isEmpty ? nil : place.city,
                         website: place.website, phone: place.phone, description: place.description, content: place.content, detailsLoaded: true)
        }
    }
    /// The plan for the next question of the search. Without a route it is empty.
    var searchPlan: SearchPlan {
        guard let path, hasRoute, routeLine.length > 0 else { return .init(isHiking: activity == .hiking) }
        let points = (points + markers).map { point in
            let kind = switch face(of: point) { case .start: "start"; case .finish: "finish"; case .stop: "waypoint"; case .shape: "via"; case .marker: "marker" }
            return SearchPlan.Point(id: point.id, label: point.place.name, coordinate: [point.place.coordinate.longitude, point.place.coordinate.latitude], kind: kind)
        }
        return .init(isHiking: activity == .hiking, path: path, ends: nights.compactMap { pointDistances[$0.id] }.map { $0 / routeLine.length } + [1], points: points)
    }

    private func invalidateRoute(from key: RoutingKey) {
        guard key != routingKey else { return }
        routingRevision += 1
        routeError = nil; isRouting = hasRoute
        if !hasRoute || routed.routeID != state.routeID { clearRoute() }
    }
    private func clearRoute() {
        path = nil; routeLine = MeasuredLine(routePoints: []); geometry = []; profile = RouteGrade(routePoints: [])
        stats = .init(distanceMeters: 0, ascentMeters: 0, descentMeters: 0, seconds: 0); surfaces = []; pointDistances = [:]
    }

    var points: [PlannerPoint] { state.points }
    var markers: [PlannerPoint] { state.markers }
    var start: MapPlace? { points.first?.place }
    /// A loop's finish is its start.
    var finish: MapPlace? { isLoop ? start : points.count > 1 ? points.last?.place : nil }
    var isLoop: Bool { state.loop }
    /// The start, and the finish of a plan that is not a loop. Only the other points have a kind.
    func isEndpoint(_ id: String) -> Bool { id == points.first?.id || (!isLoop && id == points.last?.id) }
    var activity: RouteActivity { state.activity }
    /// The activities whose Balanced profile the release lists. All of them while the release is unknown.
    private(set) var activities = RouteActivity.allCases
    func loadActivities() async {
        guard let release, let profiles = try? await service.profiles(release: release) else { return }
        activities = RouteActivity.allCases.filter { profiles.contains(RoutePreference.balanced.profile(for: $0)) }
    }
    var preset: PlannerPreset { state.preset }
    /// The points where a day ends, in ride order.
    var nights: [PlannerPoint] { points.filter { state.nights.contains($0.id) } }
    func isNight(_ id: String) -> Bool { state.nights.contains(id) }
    /// Another day fits in the plan.
    var canAddDay: Bool { hasRoute && dayCount < PlannerPlan.maxDays }
    var hasRoute: Bool { points.count > 1 }
    var canUndo: Bool { !past.isEmpty }
    var canRedo: Bool { !future.isEmpty }
    var dayCount: Int { nights.count + 1 }
    var routeTitle: String {
        guard let start, let finish else { return "New route" }
        if let name = state.name { return name }
        func town(_ place: MapPlace) -> String { String(place.name.trimmingPrefix("Near ")) }
        return isLoop ? "Loop from \(town(start))" : "\(town(start)) → \(town(finish))"
    }
    var routePoints: [RoutePoint] { path?.points ?? [] }
    /// The figures of a part of the line. Every known rise and fall counts, as in the figures of the whole route.
    func stats(from: Double, to: Double) -> PlannerStats {
        guard let path, to > from else { return .init(distanceMeters: 0, ascentMeters: 0, descentMeters: 0, seconds: 0) }
        let vertices = routeLine.vertices
        var up = 0.0, down = 0.0, seconds = 0.0
        for index in routeLine.index(at: from)..<max(routeLine.index(at: from), vertices.count - 1) {
            let a = vertices[index].distance, b = vertices[index + 1].distance
            guard a < to else { break }
            guard b > from, b > a else { continue }
            let share = (min(b, to) - max(a, from)) / (b - a)
            seconds += (path.elapsed[index + 1] - path.elapsed[index]) * share
            guard let low = path.points[index].elevationMeters, let high = path.points[index + 1].elevationMeters else { continue }
            if high > low { up += (high - low) * share } else { down += (low - high) * share }
        }
        return .init(distanceMeters: to - from, ascentMeters: up, descentMeters: down, seconds: seconds)
    }
    /// The line between two distances, in metres.
    func line(from: Double, to: Double) -> [Coordinate] {
        guard geometry.count > 1 else { return geometry }
        return Array(geometry[routeLine.index(at: from)...min(routeLine.index(at: to) + 1, geometry.count - 1)])
    }
    /// The stretches of the line on `surface`.
    func lines(on surface: RouteSurface) -> [[Coordinate]] {
        surfaces.filter { $0.surface == surface }.map { Array(geometry[$0.edges.lowerBound...$0.edges.upperBound]) }
    }
    /// The legs of the line in ride order: the mode of each and its range in ``routePoints``.
    private var legRanges: [(mode: PlanPoint.Leg, from: Int, to: Int)] {
        guard let path, path.pointIndices.count == routed.route.count else { return [] }
        return routed.legIDs.enumerated().map { leg, id in
            (routed.legs[id]?.mode ?? .routed, path.pointIndices[leg], path.pointIndices[leg + 1])
        }
    }

    /// Each day's ridden figures: a day ends at a night, the last at the finish. A transfer is a gap
    /// in ``routeLine``, so it adds none.
    var dayStats: [PlannerStats] {
        let legs = legRanges
        guard let path, !state.nights.isEmpty, !legs.isEmpty else { return [stats] }
        let vertices = routeLine.vertices
        var days: [PlannerStats] = [], day = (distance: 0.0, ascent: 0.0, descent: 0.0, seconds: 0.0)
        for (index, leg) in legs.enumerated() {
            let a = vertices[leg.from].distance, b = vertices[leg.to].distance
            day.distance += b - a; day.ascent += routeLine.climb(from: a, to: b); day.descent += routeLine.descent(from: a, to: b)
            day.seconds += path.elapsed[leg.to] - path.elapsed[leg.from]
            if index == legs.count - 1 || state.nights.contains(routed.route[index + 1].id) {
                days.append(.init(distanceMeters: day.distance, ascentMeters: day.ascent, descentMeters: day.descent, seconds: max(0, day.seconds)))
                day = (0, 0, 0, 0)
            }
        }
        return days
    }

    /// Where each day starts and ends. A day that starts with a transfer starts where the
    /// transfer reaches.
    var dayPlaces: [(from: MapPlace, to: MapPlace)] {
        let route = state.route, legs = state.legIDs
        guard route.count > 1 else { return [] }
        var days: [(from: MapPlace, to: MapPlace)] = [], from = 0
        for index in 1..<route.count where index == route.count - 1 || state.nights.contains(route[index].id) {
            let start = state.legs[legs[from]]?.mode == .transfer && from + 1 < index ? from + 1 : from
            days.append((route[start].place, route[index].place))
            from = index
        }
        return days
    }

    func exportRoute(name: String) -> ImportedRoute {
        // Stops and markers are the route's waypoints, placed along the line as an import places them.
        let places = (points.filter { !isEndpoint($0.id) && $0.kind == .visit } + markers).map(\.place)
        let waypoints = Waypoint.placed(places.map {
            Waypoint(index: 0, name: $0.name, note: $0.note, distanceAlongMeters: 0, coordinate: $0.coordinate,
                     category: WaypointCategory(placeKind: $0.kind.rawValue))
        }, along: routePoints)
        let title = name.trimmingCharacters(in: .whitespacesAndNewlines)
        return ImportedRoute(name: title.isEmpty ? routeTitle : title,
                             creator: "OpenBikeComputer", points: routePoints, waypoints: waypoints)
    }

    /// The plan behind the line, in the `specs/planner-plan.md` shape. Nights take the IDs `night-N`.
    func exportPlan() -> PlannerPlan {
        let route = state.route, nightIDs = nights.map(\.id)
        func id(_ point: PlannerPoint) -> String {
            if let night = nightIDs.firstIndex(of: point.id) { return "night-\(night + 1)" }
            return point.id.hasPrefix("night-") ? UUID().uuidString : point.id
        }
        let ids = Dictionary((points + markers).map { ($0.id, id($0)) }, uniquingKeysWith: { a, _ in a })
        // The leg into each point; in a loop the start's leg is the closing leg.
        let legs = Dictionary(state.legIDs.compactMap { leg in state.legs[leg].map { (leg.to, $0) } }, uniquingKeysWith: { a, _ in a })
        let planned = points.enumerated().map { index, point in
            let kind: PlanPoint.Kind = index == 0 ? .start : isEndpoint(point.id) ? .finish
                : nightIDs.contains(point.id) ? .night : point.kind == .shape ? .via : .waypoint
            let leg = legs[point.id]
            return PlanPoint(id: ids[point.id]!, label: point.place.name, coordinate: point.place.coordinate, kind: kind,
                             night: nightIDs.firstIndex(of: point.id).map { $0 + 1 },
                             placeKind: point.place.kind == .town ? nil : point.place.kind.rawValue,
                             leg: leg.flatMap { $0.mode == .routed ? nil : $0.mode }, drawn: leg?.drawn, turnaround: point.turnaround,
                             note: point.place.note)
        } + markers.map { PlanPoint(id: ids[$0.id]!, label: $0.place.name, coordinate: $0.place.coordinate, kind: .marker,
                                    placeKind: $0.place.kind == .town ? nil : $0.place.kind.rawValue, note: $0.place.note,
                                    legEnd: $0.legEnd.flatMap { ids[$0] }) }
        return PlannerPlan(points: planned, mode: nightIDs.isEmpty ? .route : .trip, name: state.name, bike: activity.rawValue, preset: preset.title,
                           loop: isLoop, routeOrder: route.dropFirst().dropLast().map { ids[$0.id]! })
    }

    /// An empty plan with the same activity.
    func newRoute() {
        guard !points.isEmpty || !markers.isEmpty else { return }
        edit { $0 = State(activity: $0.activity) }
    }
    var routeID: RouteID { state.routeID }
    /// The library holds this plan as it is.
    var isSaved: Bool { state == savedState }
    func markSaved() { savedState = state }
    /// Opens a saved route, or a draft that is not saved, in place of the plan. Undo brings the plan back.
    func open(_ plan: PlannerPlan, as id: RouteID, saved: Bool = true) {
        edit { $0 = Self.state(plan); $0.routeID = id }
        if saved { markSaved() }
    }
    func rename(_ name: String) { edit { $0.name = name } }
    /// Opens the plan of the last run without an undo step.
    func restore(_ plan: PlannerPlan, as id: RouteID, saved: Bool) {
        state = Self.state(plan); state.routeID = id
        if saved { markSaved() }
        routingRevision += 1; isRouting = hasRoute
    }
    func setStart(_ place: MapPlace) {
        edit { if $0.points.isEmpty { $0.points.append(Self.newPoint(place, in: $0)) } else { $0.points[0].place = place } }
    }
    /// In a loop, a new finish opens the loop: the route ends there instead of at the start.
    func setFinish(_ place: MapPlace) {
        edit {
            if $0.points.count < 2 || $0.loop {
                $0.loop = false
                $0.points.append(Self.newPoint(place, in: $0))
            }
            else { $0.points[$0.points.count - 1].place = place }
        }
    }
    /// A new line through `places`, for the same rider.
    func setRoute(through places: [MapPlace]) {
        edit { next in
            next = State(routeID: next.routeID, activity: next.activity, preset: next.preset)
            for place in places { next.points.append(Self.newPoint(place, in: next)) }
        }
    }
    func setActivity(_ activity: RouteActivity) {
        edit {
            $0.activity = activity
            if !$0.preset.applies(to: activity) { $0.preset = .balanced }
        }
    }
    func setPreset(_ preset: PlannerPreset) { edit { $0.preset = preset } }
    /// Ends a day at route point `id`, or takes its night away. A night is a stop; `name` names a
    /// shaping point that becomes one.
    func setNight(id: String, _ isNight: Bool, name: String? = nil) {
        guard !isNight || canAddDay || state.nights.contains(id) else { return }
        edit { next in
            guard let index = next.points.firstIndex(where: { $0.id == id }) else { return }
            guard isNight else { next.nights.remove(id); return }
            if next.points[index].kind == .shape, let name {
                let place = next.points[index].place
                next.points[index].place = .init(id: place.id, name: name, coordinate: place.coordinate)
            }
            next.points[index].kind = .visit
            next.nights.insert(id)
        }
    }

    /// Ends a day at `place`: the route point there, or a new stop in its place in ride order.
    func endDay(at place: MapPlace) {
        guard canAddDay else { return }
        if let point = points.first(where: { $0.place.id == place.id }) { setNight(id: point.id, true); return }
        let end = legEnd(near: place.coordinate)
        edit { next in
            let marker = next.markers.first { $0.place.id == place.id }
            let point = marker.map { PlannerPoint(place: place, id: $0.id) } ?? Self.newPoint(place, in: next)
            next.markers.removeAll { $0.id == point.id }
            next.points.insert(point, at: next.stopIndex(before: end))
            next.nights.insert(point.id)
        }
    }

    /// Makes the plan one day again.
    func clearNights() { edit { $0.nights = [] } }

    /// The route point that ends the leg nearest `coordinate` on the planned line; nil without a line.
    private func legEnd(near coordinate: Coordinate) -> String? {
        let legs = legRanges
        guard !legs.isEmpty, routeLine.length > 0 else { return nil }
        let along = routeLine.projection(of: coordinate, near: routeLine.length / 2, window: routeLine.length).distance
        let vertices = routeLine.vertices
        return routed.route[(legs.firstIndex { vertices[$0.to].distance > along } ?? legs.count - 1) + 1].id
    }

    /// Moves route point `id` to `coordinate`, as a drag on the map does. A moved place is a map
    /// point, or `name`; a moved shaping point stays one. Only the legs at the point plan again.
    func movePoint(id: String, to coordinate: Coordinate, name: String? = nil) {
        guard let point = points.first(where: { $0.id == id }), point.place.coordinate != coordinate else { return }
        let label = point.kind == .shape ? Self.shapeName : name ?? Self.mapPointName
        edit { next in
            guard let index = next.points.firstIndex(where: { $0.id == id }) else { return }
            next.points[index].place = .init(id: UUID().uuidString, name: label, coordinate: coordinate,
                                             kind: point.place.kind, note: point.place.note)
        }
    }

    /// Where a stop at `coordinate` joins the points: behind those that the line passes earlier; nil without a line.
    /// A point that is not routed yet counts by its nearest place on the line.
    private func stopIndex(near coordinate: Coordinate) -> Int? {
        guard routeLine.length > 0 else { return nil }
        func along(_ coordinate: Coordinate) -> Double {
            routeLine.projection(of: coordinate, near: routeLine.length / 2, window: routeLine.length).distance
        }
        let distance = along(coordinate)
        return points.indices.dropFirst().first { (pointDistances[points[$0].id] ?? along(points[$0].place.coordinate)) > distance } ?? state.stopEnd
    }

    /// A route point joins the leg it is nearest to.
    func addPoint(_ place: MapPlace, kind: PlannerPointKind = .visit) {
        guard !(points + markers).contains(where: { $0.place.id == place.id }) else { return }
        let end = legEnd(near: place.coordinate), index = stopIndex(near: place.coordinate)
        edit {
            var point = Self.newPoint(place, kind: kind, in: $0)
            if kind == .marker { point.legEnd = end; $0.markers.append(point) }
            else { $0.points.insert(point, at: index ?? $0.stopEnd) }
        }
    }
    func renamePoint(id: String, to name: String) {
        edit { next in
            if let index = next.points.firstIndex(where: { $0.id == id }) { next.points[index].place.name = name }
            if let index = next.markers.firstIndex(where: { $0.id == id }) { next.markers[index].place.name = name }
        }
    }
    /// The route ends at point `id`; the points after it go.
    func finish(at id: String) {
        guard let index = points.firstIndex(where: { $0.id == id }), index > 0 else { return }
        edit { next in
            next.loop = false
            next.points.removeLast(next.points.count - index - 1)
            next.points[index].kind = .visit
        }
    }
    func removePoint(id: String) {
        edit { $0.points.removeAll { $0.id == id }; $0.markers.removeAll { $0.id == id } }
    }
    /// A route point that becomes a marker belongs to the leg it joins, which ends at the next route point.
    /// `name` names a shaping point that becomes a place.
    func setPointKind(id: String, kind: PlannerPointKind, name: String? = nil) {
        guard var point = (points + markers).first(where: { $0.id == id }), point.kind != kind else { return }
        if point.kind == .shape, let name { point.place.name = name }
        point.kind = kind
        let position = stopIndex(near: point.place.coordinate)
        edit { next in
            if let index = next.points.firstIndex(where: { $0.id == id }) {
                let route = next.route
                point.legEnd = kind == .marker && index + 1 < route.count ? route[index + 1].id : nil
                if kind == .marker { next.points.remove(at: index); next.markers.append(point) }
                else { next.points[index] = point }
            } else {
                let index = position ?? next.stopIndex(before: point.legEnd)
                point.legEnd = nil
                next.markers.removeAll { $0.id == id }
                next.points.insert(point, at: index)
            }
        }
    }
    /// The start of a loop stays first.
    func movePoint(fromOffsets offsets: IndexSet, toOffset destination: Int) {
        let first = isLoop ? 1 : 0
        guard !offsets.isEmpty, offsets.allSatisfy({ (first..<points.count).contains($0) }), (first...points.count).contains(destination) else { return }
        edit { next in
            let moved = offsets.map { next.points[$0] }
            next.points = next.points.enumerated().filter { !offsets.contains($0.offset) }.map(\.element)
            next.points.insert(contentsOf: moved, at: destination - offsets.filter { $0 < destination }.count)
        }
    }
    /// Moves point `id` to the place right after point `previous`, or to the start without one.
    func movePoint(id: String, after previous: String?) {
        guard let from = points.firstIndex(where: { $0.id == id }) else { return }
        let to = previous.flatMap { previous in points.firstIndex { $0.id == previous } }.map { $0 + 1 } ?? 0
        movePoint(fromOffsets: [from], toOffset: to)
    }
    /// "Back to start": the finish becomes the last stop, and the route returns to the start.
    func closeLoop() {
        guard hasRoute, !isLoop else { return }
        edit { $0.loop = true; $0.points[$0.points.count - 1].kind = .visit }
    }

    /// The last stop of a loop becomes the finish.
    func openLoop() { edit { $0.loop = false; $0.points[$0.points.count - 1].kind = .visit } }

    /// The editor state of a plan. A pass point has no kind of its own here: it is a shaping point.
    private static func state(_ plan: PlannerPlan) -> State {
        let route = plan.routePoints
        var state = State()
        state.points = route.map { planned in
            let kind = MapPlace.Kind(rawValue: planned.placeKind ?? "") ?? planned.placeKind.map(NativePlaceKind.kind(for:)) ?? .town
            var point = PlannerPoint(place: .init(id: planned.id, name: planned.label, coordinate: planned.coordinate, kind: kind,
                                                         note: planned.note),
                                            kind: [.via, .pass].contains(planned.kind) ? .shape : .visit)
            point.turnaround = planned.turnaround == true
            return point
        }
        state.markers = plan.markers.map {
            var marker = PlannerPoint(place: .init(id: $0.id, name: $0.label, coordinate: $0.coordinate,
                                                          kind: MapPlace.Kind(rawValue: $0.placeKind ?? "") ?? .town, note: $0.note),
                                             kind: .marker)
            marker.legEnd = $0.legEnd
            return marker
        }
        state.nights = Set(route.filter { $0.kind == .night }.map(\.id))
        state.loop = plan.isLoop && route.count > 1
        state.name = plan.name
        state.activity = plan.bike.flatMap(RouteActivity.init(rawValue:)) ?? .gravel
        // A plan can hold a preset that its activity does not have (`specs/planner-plan.md`).
        state.preset = PlannerPreset.allCases.first { $0.title == plan.preset && $0.applies(to: state.activity) } ?? .balanced
        let ends = route + (state.loop ? route.prefix(1) : [])
        for (from, to) in zip(ends, ends.dropFirst()) where (to.leg ?? .routed) != .routed || to.drawn != nil {
            state.legs[LegID(from: from.id, to: to.id)] = .init(mode: to.leg ?? .routed, drawn: to.drawn)
        }
        dropTransfersInsideDays(&state)
        return state
    }

    func undo() {
        guard let previous = past.popLast() else { return }
        let key = routingKey
        future.append(state); state = previous
        invalidateRoute(from: key)
    }
    func redo() {
        guard let next = future.popLast() else { return }
        let key = routingKey
        past.append(state); state = next
        invalidateRoute(from: key)
    }
    func reverse() {
        guard hasRoute else { return }
        edit {
            // A marker's leg now ends at the point that started it; a loop's start ends the closing leg.
            let route = $0.route.map(\.id)
            for index in $0.markers.indices {
                if let end = route.dropFirst().lastIndex(of: $0.markers[index].legEnd ?? "") { $0.markers[index].legEnd = route[end - 1] }
            }
            $0.points = $0.loop ? Array($0.points.prefix(1) + $0.points.dropFirst().reversed()) : $0.points.reversed()
            $0.legs = Dictionary(uniqueKeysWithValues: $0.legs.map { id, leg in
                (LegID(from: id.to, to: id.from), PlannerLeg(mode: leg.mode, drawn: leg.drawn?.reversed()))
            })
        }
    }

    func edit(_ change: (inout State) -> Void) {
        var next = state; change(&next)
        // A loop needs a point to ride to before it returns.
        // A plan with fewer than two points is no longer the signed route it was named after.
        if next.points.count < 2 { next.loop = false; next.name = nil }
        let stops = next.points.dropFirst().prefix(max(0, next.stopEnd - 1))
        next.nights = next.nights.filter { id in stops.contains { $0.id == id && $0.kind == .visit } }
        // A leg keeps its line only while it joins the same two points at the same places. A moved
        // straight or transfer leg stays one; a moved drawn leg is routed.
        let moved = Set(next.points.filter { point in
            state.points.contains { $0.id == point.id && $0.place.coordinate != point.place.coordinate }
        }.map(\.id))
        let joined = Set(next.legIDs)
        next.legs = next.legs.reduce(into: [:]) { legs, entry in
            guard joined.contains(entry.key) else { return }
            guard moved.contains(entry.key.from) || moved.contains(entry.key.to) else { legs[entry.key] = entry.value; return }
            if entry.value.mode == .straight || entry.value.mode == .transfer { legs[entry.key] = .init(mode: entry.value.mode) }
        }
        Self.dropTransfersInsideDays(&next)
        guard next != state else { return }
        let key = routingKey
        past.append(state); state = next; future.removeAll()
        invalidateRoute(from: key)
    }
    /// A transfer runs only between days, from a night: inside a day it is routed.
    private static func dropTransfersInsideDays(_ state: inout State) {
        for (id, leg) in state.legs where leg.mode == .transfer && !state.nights.contains(id.from) {
            state.legs[id] = leg.drawn.map { .init(mode: .routed, drawn: $0) }
        }
    }
    static let shapeName = "Shaping point", mapPointName = "Map point"
    private static func newPoint(_ place: MapPlace, kind: PlannerPointKind = .visit, in state: State) -> PlannerPoint {
        let id = (state.points + state.markers).contains { $0.id == place.id } ? UUID().uuidString : place.id
        return .init(place: place, kind: kind, id: id)
    }
}
