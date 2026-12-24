#if os(iOS)
import Foundation
import OBCDomain
import OBCPlanner
import OBCTransport

/// Routes and rides made of the signed routes of the catalogue, for the try-outs. The rider's own files stay as they are, and
/// what the rider makes meanwhile goes to them too.
final class SampleLibrary: LibraryStore {
    private let own: any LibraryStore
    private let samples = InMemoryLibraryStore()
    private static let mark = "sample-"
    static func isSample(_ id: String) -> Bool { id.hasPrefix(mark) }

    init(own: any LibraryStore) { self.own = own }

    func savedRoutes() -> [SavedRoute] { samples.savedRoutes() }
    func plannedRoute(_ id: RouteID) -> PlannedRouteRecord? { samples.plannedRoute(id) }
    func savePlannedRoute(_ record: PlannedRouteRecord) { samples.savePlannedRoute(record); if !Self.isSample(record.id.rawValue) { own.savePlannedRoute(record) } }
    func deletePlannedRoute(_ id: RouteID) { samples.deletePlannedRoute(id); if !Self.isSample(id.rawValue) { own.deletePlannedRoute(id) } }
    func rideSummaries() -> [RideSummary] { samples.rideSummaries() }
    func ridePoints(_ id: RideID) -> [RidePoint]? { samples.ridePoints(id) }
    func saveRide(_ ride: Ride) throws { samples.saveRide(ride); if !Self.isSample(ride.id.rawValue) { try own.saveRide(ride) } }
    func archiveRide(_ ride: Ride) throws -> RideArchiveReceipt? { samples.saveRide(ride); return try own.archiveRide(ride) }
    func archivedRideSource(_ id: RideID) -> RideSource? { own.archivedRideSource(id) }
    func archivedRideReceipt(_ id: RideID) -> RideArchiveReceipt? { own.archivedRideReceipt(id) }
    func saveRideSummary(_ summary: RideSummary) { samples.saveRideSummary(summary); if !Self.isSample(summary.id.rawValue) { own.saveRideSummary(summary) } }
    func syncedRideIDs() -> Set<RideID> { own.syncedRideIDs() }
    func deletedRideIDs() -> Set<RideID> { samples.deletedRideIDs() }
    func markRideDeleted(_ id: RideID) { samples.markRideDeleted(id); if !Self.isSample(id.rawValue) { own.markRideDeleted(id) } }
    func unmarkRideDeleted(_ id: RideID) { samples.unmarkRideDeleted(id); if !Self.isSample(id.rawValue) { own.unmarkRideDeleted(id) } }
    func purgeDeletedRides() { samples.purgeDeletedRides() }

    // MARK: The samples

    /// The same samples each time, so two designs show the same.
    private struct Dice: RandomNumberGenerator {
        var state: UInt64 = 20_261
        mutating func next() -> UInt64 { state = state &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407; return state ^ (state >> 29) }
    }

    /// Fills the library with `routes` planned routes and `rides` rides over `days` days, and with routes along a long trail:
    /// one for each count of days.
    func fill(routes: Int, rides: Int, days: Double, trails: [Int]) async throws {
        var dice = Dice(), pages: [RouteActivity: [SignedPage]] = [:]
        let words = ExploreWords(), catalog = RouteCatalog(), today = await ExploreModel.today
        let kinds = [(RouteActivity.hiking, 90), (.touring, 10), (.mtb, 40)]
        for (kind, most) in kinds {
            try await words.add(await catalog.load(kind, near: nil), isMiles: false)
            let cards = try await words.list(.init(search: try await words.opening(kind, today: today), today: today)).shuffled(using: &dice)
            for card in cards.prefix(min(most, routes + rides)) { if let page = try await words.page(card.id, today: today) { pages[kind, default: []].append(page) } }
        }
        func pick() -> (SignedPage, RouteActivity)? {
            let roll = Int.random(in: 0..<10, using: &dice), kind: RouteActivity = roll < 3 ? .hiking : roll < 5 ? .touring : .mtb
            guard let page = pages[kind]?.randomElement(using: &dice) else { return nil }
            return (page, kind == .hiking ? .hiking : kind == .touring ? .touring : [.mtb, .gravel, .gravel, .touring, .road].randomElement(using: &dice)!)
        }
        for (index, page) in kinds.flatMap({ pages[$0.0] ?? [] }).shuffled(using: &dice).prefix(routes).enumerated() {
            samples.savePlannedRoute(page.record(id: RouteID("\(Self.mark)\(index)"), addedAt: .now.addingTimeInterval(-Double.random(in: 0..<days, using: &dice) * 86_400)))
        }
        try await words.add(await catalog.load(.hiking, near: nil), isMiles: false)
        var ways: [TrailWay] = []
        for trail in try await words.trails(.hiking).prefix(8) {
            if let file = try? await catalog.trail(trail.id), let page = try await words.trailPage(file) { ways.append(try await words.way(page)) }
        }
        ways.sort { $0.longest.count > $1.longest.count }
        for (index, count) in trails.enumerated() {
            guard let way = ways.first(where: { $0.longest.count >= count && $0.longest.count < 2 * count }) ?? ways.first else { continue }
            // The longest one goes there and back.
            let parts = way.longest, stages = count > parts.count ? parts + parts.reversed().map(\.back) : Array(parts.prefix(count))
            guard let record = PlannedRouteRecord(stages, name: way.name + (count > parts.count ? ", there and back" : ""), bike: way.bike, id: RouteID("\(Self.mark)trail-\(index)"),
                                                  addedAt: .now.addingTimeInterval(-Double(index + 1) * 40_000)) else { continue }
            samples.savePlannedRoute(record)
        }
        for index in 0..<rides {
            guard let (page, activity) = pick() else { continue }
            var date = Date.now
            // Most rides are in summer.
            repeat { date = .now.addingTimeInterval(-Double.random(in: 1..<days, using: &dice) * 86_400) }
            while days > 200 && Double.random(in: 0..<1, using: &dice) > 0.55 - 0.45 * cos(2 * .pi * (Double(Calendar.current.ordinality(of: .day, in: .year, for: date)!) - 15) / 365)
            samples.saveRide(Self.ride(on: page, activity, at: Calendar.current.startOfDay(for: date).addingTimeInterval(Double.random(in: 7..<16, using: &dice) * 3600), id: RideID("\(Self.mark)\(index)")))
        }
    }

    private static func ride(on page: SignedPage, _ activity: RouteActivity, at start: Date, id: RideID) -> Ride {
        let line = page.coordinates, speed = activity.isOnFoot ? 1.1 : activity == .road ? 6.4 : 4.3
        var along = 0.0
        let points = line.indices.map { index in
            if index > 0 { along += line[index - 1].distance(to: line[index]) }
            return RidePoint(timestamp: start.addingTimeInterval(along / speed), coordinate: line[index], elevationMeters: index < page.heights.count ? page.heights[index] : nil)
        }
        return Ride(summary: RideSummary(id: id, name: page.name, date: start, distanceMeters: page.meters, movingTime: page.meters / speed, averageSpeedMps: speed,
                                         climbMeters: page.ascent, descentMeters: page.descent, trackPreview: .normalizing(line), activity: activity), points: points)
    }
}

extension Library {
    /// Shows the rider's own routes and rides, or samples in their place.
    func fill(_ filling: Trials.Filling) async {
        guard filling != .mine else { return show(nil) }
        let samples = SampleLibrary(own: own)
        Trials.shared.isFilling = true
        switch filling {
        case .mine, .new: break
        case .few: try? await samples.fill(routes: 2, rides: 5, days: 40, trails: [3])
        case .many: try? await samples.fill(routes: 129, rides: 640, days: 1900, trails: [3, 8, 16])
        }
        guard !Task.isCancelled else { return }
        Trials.shared.isFilling = false
        show(samples)
    }
}
#endif
