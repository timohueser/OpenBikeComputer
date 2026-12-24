import Foundation
import OBCDomain

/// The rides by month, the newest first.
struct RideMonths: Equatable {
    struct Month: Identifiable, Equatable {
        /// The months since the year 0.
        let id: Int
        let rides: [RideSummary]
        var year: Int { id / 12 }
        /// 1 for January.
        var number: Int { id % 12 + 1 }
        func meters(onFoot: Bool) -> Double { rides.reduce(0) { $0 + ($1.activity.isOnFoot == onFoot ? $1.distanceMeters : 0) } }
    }
    let months: [Month]
    /// A device that does not know the day gives its rides one of 1970.
    let undated: [RideSummary]

    init(_ rides: [RideSummary], calendar: Calendar) {
        func id(_ ride: RideSummary) -> Int { let day = calendar.dateComponents([.year, .month], from: ride.date); return day.year! * 12 + day.month! - 1 }
        let groups = Dictionary(grouping: rides, by: id)
        months = groups.filter { $0.key >= 2000 * 12 }.sorted { $0.key > $1.key }.map { Month(id: $0.key, rides: $0.value.sorted { $0.date > $1.date }) }
        undated = groups.filter { $0.key < 2000 * 12 }.flatMap(\.value).sorted { $0.date > $1.date }
    }

    /// The newest first.
    var years: [Int] { months.map(\.year).reduce(into: []) { if $0.last != $1 { $0.append($1) } } }
    /// January to December. A month without a ride has none.
    func year(_ year: Int) -> [Month?] { (0..<12).map { number in months.first { $0.id == year * 12 + number } } }
}

/// What the rider writes to find one of the own routes or rides.
struct NameSearch {
    private let wanted: [String]
    init(_ text: String) { wanted = Self.words(text) }
    var isEmpty: Bool { wanted.isEmpty }
    /// Each word of the rider starts one of `text`.
    func fits(_ text: String) -> Bool {
        let known = Self.words(text)
        return wanted.allSatisfy { word in known.contains { $0.hasPrefix(word) } }
    }
    /// The place on the way that a word found, where the name of the route has not all words.
    func place(of route: SavedRoute) -> String? {
        guard !isEmpty, !fits("\(route.name) \(route.activity.searchWords)") else { return nil }
        return route.places.first { place in let known = Self.words(place); return wanted.contains { word in known.contains { $0.hasPrefix(word) } } }
    }
    private static func words(_ text: String) -> [String] {
        text.folding(options: [.caseInsensitive, .diacriticInsensitive], locale: Locale(identifier: "en_US")).split { !$0.isLetter && !$0.isNumber }.map(String.init)
    }
}

extension RouteActivity {
    /// The words that find routes and rides of this kind.
    var searchWords: String { "\(name) \(rawValue) \(isOnFoot ? "hike hiking walk" : "ride bike cycling")" }
}
extension SavedRoute { var searchWords: String { ([name, activity.searchWords] + places).joined(separator: " ") } }
extension RideSummary {
    var searchWords: String { "\(name) \(activity.searchWords) \(date.formatted(.dateTime.day().month(.wide).year().locale(Locale(identifier: "en_GB"))))" }
}

/// The order of the planned routes.
enum RouteOrder: String, CaseIterable {
    case newest, nearest, longest, climb, name
    var title: String { switch self { case .newest: "Newest first"; case .nearest: "Nearest first"; case .longest: "Longest first"; case .climb: "Most climb first"; case .name: "By name" } }

    /// With no place of the rider, the nearest are the newest.
    func sort(_ routes: [SavedRoute], here: Coordinate?) -> [SavedRoute] {
        switch self {
        case .newest: routes
        case .nearest: routes.nearest(to: here)
        case .longest: routes.sorted { $0.meters > $1.meters }
        case .climb: routes.sorted { $0.ascent > $1.ascent }
        case .name: routes.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        }
    }
}
extension RideMonths {
    /// "January" for 1.
    static func name(_ number: Int) -> String { names[number - 1] }
    private static let names = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"]
}
