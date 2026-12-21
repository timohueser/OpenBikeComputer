import Foundation
import OBCDomain
import OBCPlanner

struct TrackSample: Codable, Equatable, Sendable {
    var lat: Double
    var lon: Double
    var height: Double?
    var surface: Int
    var elapsed: Double?
    var coordinate: Coordinate { .init(latitude: lat, longitude: lon) }

    init(_ coordinate: Coordinate, _ height: Double? = nil, _ surface: Int = 0, elapsed: Double? = nil) {
        lat = coordinate.latitude
        lon = coordinate.longitude
        self.height = height
        self.surface = surface
        self.elapsed = elapsed
    }
}

struct Journey: Codable, Identifiable, Equatable {
    var id = UUID().uuidString
    var title = ""
    var plan = PlannerPlan(points: [], mode: .route, bike: "gravel", routeOrder: [])
    var date = Date()
    var recorded = false
    var line: [TrackSample] = []
    var distance = 0.0
    var ascent = 0.0
    var seconds = 0.0
    var shots: [String] = []
    var companion: String?
    var example = false
    var estimated = false

    var sport: RouteActivity { RouteActivity(rawValue: plan.bike ?? "") ?? .gravel }
    var walking: Bool { sport == .hiking }
    var stops: [PlanPoint] { plan.routePoints.filter { $0.kind != .via } }
    var name: String {
        if !title.isEmpty { return title }
        guard let start = plan.routePoints.first else { return "New route" }
        if plan.routePoints.count < 2 { return "From \(start.label)" }
        return "\(start.label) → \(plan.routePoints.last?.label ?? "Finish")"
    }
    var descent: Double { max(0, ascent + (line.first?.height ?? 0) - (line.last?.height ?? 0)) }
    var highest: Double { line.compactMap(\.height).max() ?? 0 }
    var coordinates: [Coordinate] { line.isEmpty ? plan.routePoints.map(\.coordinate) : line.map(\.coordinate) }
    var speed: Double { seconds > 0 ? distance / seconds * 3.6 : 0 }

    mutating func measure() {
        distance = 0
        ascent = 0
        for (a, b) in zip(line, line.dropFirst()) {
            distance += a.coordinate.routeDistance(to: b.coordinate)
            if let h = a.height, let end = b.height { ascent += max(0, end - h) }
        }
    }

    mutating func apply(_ path: PlannedPath) {
        line = path.points.enumerated().map { i, p in
            TrackSample(p.coordinate, p.elevationMeters, Int(p.surface),
                        elapsed: path.elapsed.indices.contains(i) ? path.elapsed[i] : nil)
        }
        distance = path.distance
        ascent = path.ascent
        seconds = path.seconds
        estimated = false
    }
}

extension RouteActivity {
    var symbol: String {
        switch self {
        case .hiking: "figure.hiking"
        case .mtb: "mountain.2"
        case .touring: "backpack"
        case .road: "bicycle"
        case .gravel: "figure.outdoor.cycle"
        }
    }
    var label: String { self == .mtb ? "MTB" : rawValue.capitalized }
}

enum Examples {
    private struct Tour: Decodable {
        let key, title, sport: String
        let points: [[Int]]
        let indices: [Int]
        let stops, shots: [String]
        let distance, up, duration: Double
    }

    static func routes() throws -> [Journey] {
        let url = Bundle.main.url(forResource: "ExampleTours", withExtension: "json")!
        let tours = try JSONDecoder().decode([Tour].self, from: Data(contentsOf: url))
        return tours.enumerated().map { rank, tour in
            let line = tour.points.map { p in
                TrackSample(.init(latitude: Double(p[0]) / 1e6, longitude: Double(p[1]) / 1e6),
                            Double(p[2]) / 10, p[3])
            }
            let stops = tour.indices.enumerated().map { i, j in
                PlanPoint(id: "stop-\(i)", label: tour.stops[i], coordinate: line[j].coordinate,
                          kind: i == 0 ? .start : i == tour.indices.count - 1 ? .finish : .waypoint)
            }
            let plan = PlannerPlan(points: stops, mode: .route, bike: tour.sport,
                                   routeOrder: stops.dropFirst().dropLast().map(\.id))
            return Journey(id: "sample-" + tour.key, title: tour.title, plan: plan,
                           date: Date().addingTimeInterval(-Double(rank) * 86400),
                           line: line, distance: tour.distance, ascent: tour.up, seconds: tour.duration,
                           shots: tour.shots, companion: ["main": "Mara", "1": "Jonas", "8": "Mara"][tour.key])
        }
    }

    static func rides(_ routes: [Journey]) -> [Journey] {
        guard routes.count >= 14 else { return [] }
        let cal = Calendar.current
        let yesterday = cal.date(byAdding: .day, value: -1, to: Date())!
        let bikes = [0, 2, 4, 6, 8, 9, 10], hikes = [3, 5, 7, 11]
        return (0..<100).map { i in
            let hike = i % 5 == 1
            let group = hike ? hikes : bikes
            var ride = routes[i < 2 ? i + 12 : group[i % group.count]]
            ride.id = "ride-\(i)"
            ride.date = cal.date(byAdding: .day, value: -(i * 6 + (i % 7) * 2), to: yesterday)!
            ride.recorded = true
            ride.example = true
            ride.companion = nil
            return ride
        }
    }
}

enum Fmt {
    static func number(_ value: Double) -> String { Int(value.rounded()).formatted() }
    static func km(_ meters: Double) -> String { String(format: "%.1f km", meters / 1000) }
    static func m(_ meters: Double) -> String { number(meters) + " m" }
    static func time(_ seconds: Double) -> String {
        let n = Int(seconds)
        if n < 60 { return "\(n)s" }
        if n < 3600 { return "\(n / 60) min" }
        return "\(n / 3600)h \(n / 60 % 60)m"
    }
    static func clock(_ seconds: Double) -> String {
        let n = Int(seconds)
        return String(format: "%02d:%02d:%02d", n / 3600, n / 60 % 60, n % 60)
    }
    static func day(_ date: Date) -> String {
        if Calendar.current.isDateInToday(date) { return "Today" }
        if Calendar.current.isDateInYesterday(date) { return "Yesterday" }
        return date.formatted(.dateTime.day().month(.abbreviated))
    }
    static func pace(_ speed: Double) -> String {
        guard speed > 0.1 else { return "—" }
        let seconds = Int(3600 / speed)
        return String(format: "%d:%02d", seconds / 60, seconds % 60)
    }
}
