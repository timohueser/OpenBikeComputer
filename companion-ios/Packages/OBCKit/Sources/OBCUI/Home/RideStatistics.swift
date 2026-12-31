import Foundation
import OBCDomain

/// The totals over a time and the largest values, by bike or on foot: no total holds a ride of each.
struct RideStatistics {
    enum Measure: CaseIterable {
        case distance, climb, time, rides
    }
    /// One year, or one month from 1.
    struct Bar: Identifiable {
        let id: Int
        let totals: RideTotals
        let kinds: [RouteActivity: RideTotals]
    }
    struct Best: Equatable {
        let title: String
        let value: Double
        let name: String
        let date: Date
    }

    /// Nil for all years.
    let year: Int?
    let totals: RideTotals
    /// The 12 months of the year, or each year from the first with a ride to this one.
    let bars: [Bar]
    /// The kinds of all rides, the one with the most distance first, so a kind keeps its colour in each year.
    let order: [RouteActivity]
    let kinds: [RouteActivity: RideTotals]
    let longest, steepestDay, longestTrip: Best?

    init(_ all: [RideSummary], onFoot: Bool, year: Int?, now: Date, calendar: Calendar) {
        let rides = all.filter { !$0.isDemo && $0.activity.isOnFoot == onFoot }
        func component(_ unit: Calendar.Component, _ ride: RideSummary) -> Int { calendar.component(unit, from: ride.date) }
        func isShown(_ ride: RideSummary) -> Bool { year == nil || component(.year, ride) == year }
        let shown = rides.filter(isShown)
        self.year = year
        totals = RideTotals(shown)
        kinds = Self.kinds(shown)
        let distances = Self.kinds(rides).mapValues(\.distanceMeters)
        order = RouteActivity.allCases.filter { distances[$0] != nil }.sorted { distances[$0]! > distances[$1]! }

        let groups = Dictionary(grouping: shown) { component(year == nil ? .year : .month, $0) }
        let thisYear = calendar.component(.year, from: now)
        // A device that does not know the day gives its rides one of 1970.
        let ids = year == nil ? min(thisYear, groups.keys.filter { $0 >= 2000 }.min() ?? thisYear)...max(thisYear, groups.keys.max() ?? thisYear) : 1...12
        bars = ids.map { Bar(id: $0, totals: RideTotals(groups[$0] ?? []), kinds: Self.kinds(groups[$0] ?? [])) }

        longest = shown.max { $0.distanceMeters < $1.distanceMeters }
            .map { Best(title: onFoot ? "Longest hike" : "Longest ride", value: $0.distanceMeters, name: $0.name, date: $0.date) }
        // Of two equal days or trips the later one counts, so the answer does not depend on the order of the groups.
        steepestDay = Dictionary(grouping: shown) { calendar.startOfDay(for: $0.date) }
            .max { (RideTotals($0.value).climbMeters, $0.key) < (RideTotals($1.value).climbMeters, $1.key) }
            .flatMap { _, day in
                let climb = RideTotals(day).climbMeters, ride = day.max { $0.climbMeters < $1.climbMeters }!
                return climb > 0 ? Best(title: "Most climb in one day", value: climb, name: ride.name, date: ride.date) : nil
            }
        // A trip counts with all its rides, for the year of the first of them.
        longestTrip = Dictionary(grouping: rides.filter { $0.trip != nil }) { $0.trip!.key }.values
            .filter { Set($0.map(\.trip!.dayIndex)).count > 1 }
            .compactMap { rides in
                let first = rides.min { $0.date < $1.date }!
                return !isShown(first) ? nil : Best(title: "Longest trip", value: RideTotals(rides).distanceMeters, name: first.trip!.name.isEmpty ? first.name : first.trip!.name, date: first.date)
            }
            .max { ($0.value, $0.date) < ($1.value, $1.date) }
    }

    private static func kinds(_ rides: [RideSummary]) -> [RouteActivity: RideTotals] {
        Dictionary(grouping: rides, by: \.activity).mapValues { RideTotals($0) }
    }
}
