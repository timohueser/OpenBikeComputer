#if os(iOS)
import SwiftUI

/// Designs side by side, until one of each is chosen. "Try-outs" in Settings switches them.
@MainActor @Observable final class Trials {
    static let shared = Trials()

    enum Explore: String, CaseIterable { case pictures, map, one }
    enum Rides: String, CaseIterable { case rows, pictures }
    enum Planned: String, CaseIterable { case cards, rows }
    /// What the app is filled with. The rider's own files stay as they are.
    enum Filling: String, CaseIterable { case mine, new, few, many }

    var explore: Explore { didSet { keep(explore, "explore") } }
    var rides: Rides { didSet { keep(rides, "rides") } }
    var planned: Planned { didSet { keep(planned, "planned") } }
    var filling: Filling { didSet { keep(filling, "filling") } }
    /// The samples are on their way.
    var isFilling = false

    private init() {
        func read<Value: RawRepresentable>(_ key: String, _ first: Value) -> Value where Value.RawValue == String {
            UserDefaults.standard.string(forKey: "trials." + key).flatMap { Value(rawValue: $0) } ?? first
        }
        explore = read("explore", .pictures); rides = read("rides", .rows); planned = read("planned", .cards); filling = read("filling", .mine)
    }
    private func keep(_ value: some RawRepresentable<String>, _ key: String) { UserDefaults.standard.set(value.rawValue, forKey: "trials." + key) }
}

/// The switches of the designs, and what the app is filled with.
struct TryOutsPage: View {
    let close: () -> Void
    @Bindable private var trials = Trials.shared

    init(close: @escaping () -> Void) { self.close = close }

    var body: some View {
        VStack(spacing: 0) {
            PageBar(title: "Try-outs", back: close)
            ScrollView {
                VStack(alignment: .leading, spacing: 28) {
                    group("Fill the app with", trials.isFilling ? "One moment …" : "Your own routes and rides stay safe. What you save meanwhile goes to them too.",
                          [("My data", .mine), ("Nothing", .new), ("A few", .few), ("Hundreds", .many)], $trials.filling)
                    group("Explore", "Shelves of pictures, the map with a row of cards, or one suggestion after the other.",
                          [("Pictures", .pictures), ("Map", .map), ("One by one", .one)], $trials.explore)
                    group("Planned routes", "Two in the width with their map, or a list.", [("Cards", .cards), ("List", .rows)], $trials.planned)
                    group("Recorded rides", "A list, or each ride with its map.", [("List", .rows), ("Pictures", .pictures)], $trials.rides)
                }
                .padding(.horizontal, Look.edge).padding(.vertical, 20)
            }
        }
        .background { Look.parchment }.pullsBack(close)
    }

    private func group<Value: Equatable>(_ title: String, _ words: String, _ items: [(name: String, value: Value)], _ value: Binding<Value>) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title).font(.look(19, .bold)).foregroundStyle(Look.ink).accessibilityAddTraits(.isHeader)
            Text(words).font(.look(15)).foregroundStyle(Look.inkSoft).fixedSize(horizontal: false, vertical: true)
            JoinedKeys(items: items.map { item in .init(name: item.name, isOn: value.wrappedValue == item.value) { withAnimation(.arrive) { value.wrappedValue = item.value } } }, height: 44)
                .padding(.top, 8)
        }
    }
}
#endif
