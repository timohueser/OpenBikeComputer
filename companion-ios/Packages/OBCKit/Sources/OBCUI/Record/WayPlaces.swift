import Foundation
import OBCDomain
import OBCPlanner

/// The places that a rider needs, along the route or near the rider. They are found once, so they show without a signal too.
@MainActor @Observable
final class WayPlaces {
    enum Need: String, CaseIterable, Sendable {
        case resupply, food, water, sleep
        var category: PlaceCategory { switch self { case .water: .water; case .food: .food; case .resupply: .shop; case .sleep: .hotel } }
        var name: String { switch self { case .water: "Water"; case .food: "Food"; case .resupply: "Shop"; case .sleep: "Sleep" } }
        func title(onWay: Bool) -> String {
            let place = onWay ? "on the way" : "near you"
            return switch self { case .water: "Water \(place)"; case .food: "Food \(place)"; case .resupply: "Shops \(place)"; case .sleep: "Places to sleep" }
        }
    }
    /// A place, and how far it is on the way to it, in metres. Without a route it is the straight distance.
    struct Ahead: Equatable, Identifiable { let place: MapPlace; let meters: Double; var id: String { place.id } }

    private(set) var found: [Need: [MapPlace]] = [:]
    @ObservationIgnored private var isSearching = false
    /// A search had no answer, for want of a signal.
    var isPartial: Bool { !isSearching && found.count < Need.allCases.count }

    init(found: [Need: [MapPlace]] = [:]) { self.found = found }

    func forget() { found = [:] }
    func find(along route: PlannedRouteRecord, model: PlannerModel) async {
        let points = route.route.points
        guard points.count > 1 else { return }
        let line = MeasuredLine(routePoints: points), x = points.map(\.coordinate.longitude), y = points.map(\.coordinate.latitude)
        // The search reads a time with each place. It plays no part here, so the speed is even.
        let path = PlannedPath(points: points, distance: line.length, ascent: 0, seconds: line.length / 5, pointIndices: [], elapsed: line.vertices.map { $0.distance / 5 })
        await find("route", in: [x.min()!, y.min()!, x.max()!, y.max()!], here: nil, plan: .init(path: path, ends: [1]), model: model)
    }
    func find(near here: Coordinate, model: PlannerModel) async {
        await find("here", in: [here.longitude, here.latitude, here.longitude, here.latitude], here: here, plan: .init(), model: model)
    }
    private func find(_ scope: String, in box: [Double], here: Coordinate?, plan: SearchPlan, model: PlannerModel) async {
        isSearching = true
        defer { isSearching = false }
        let margin = 0.03, bounds = [box[0] - margin, box[1] - margin, box[2] + margin, box[3] + margin], words = SearchWords()
        for need in Need.allCases {
            let slots = #"{"find":{"kind":"\#(need.rawValue)"},"where":{"scope":"\#(scope)"}}"#
            guard let bar = try? await words.bar(slots: slots, days: 1),
                  let body = try? await words.body(text: "places", request: bar.request, view: bounds, here: here, plan: plan),
                  let answer = try? await model.ask(.init(body: body, bounds: bounds)), !Task.isCancelled else { continue }
            found[need] = Self.once(model.mapPlaces(answer.results ?? []))
        }
    }
    /// A petrol station with a shop can be on the map twice.
    static func once(_ places: [MapPlace]) -> [MapPlace] {
        places.reduce(into: []) { known, place in
            if !known.contains(where: { $0.name == place.name && $0.coordinate.distance(to: place.coordinate) < 50 }) { known.append(place) }
        }
    }

    /// The places of a kind that are still ahead of a rider `along` metres on `way`, the next one first. Without a way it is the nearest one.
    func ahead(_ need: Need, on way: RideWay?, along: Double, here: Coordinate?) -> [Ahead] {
        let places = found[need] ?? []
        guard let way, way.route.length > 0 else {
            guard let here else { return [] }
            return places.map { Ahead(place: $0, meters: here.distance(to: $0.coordinate)) }.sorted { $0.meters < $1.meters }
        }
        let past = way.onRoute(along) + 50
        return places.filter { $0.alongRouteMeters > past }.sorted { $0.alongRouteMeters < $1.alongRouteMeters }
            .map { Ahead(place: $0, meters: way.onWay($0.alongRouteMeters) - along) }
    }
}
