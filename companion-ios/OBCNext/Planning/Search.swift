import SwiftUI
import OBCDomain
import OBCUI

struct PlannerSearch: View {
    @Environment(NextStore.self) private var store
    let journey: Journey
    @Binding var text: String
    @Binding var results: [PlannerPreviewPlace]
    let choose: (PlannerPreviewPlace) -> Void
    @State private var waiting = false
    @State private var failed = false

    private struct Spot: Decodable {
        let lat, lon: Double
        let name, kind, city: String
    }
    private static let kinds: [String: PlannerPreviewPlace.Kind] = [
        "drinking_water": .water, "cafe": .cafe, "supermarket": .shop, "camp_site": .camping, "campsite": .camping
    ]
    private static let local: [Spot] = {
        guard let url = Bundle.main.url(forResource: "Places", withExtension: "json"),
              let data = try? Data(contentsOf: url) else { return [] }
        return (try? JSONDecoder().decode([Spot].self, from: data)) ?? []
    }()

    private func detail(_ spot: PlannerPreviewPlace) -> String {
        var parts = [spot.kind.title]
        if let note = spot.note, note.localizedCaseInsensitiveCompare(spot.name) != .orderedSame {
            parts.append(note)
        }
        if spot.alongRouteMeters > 0 {
            parts.append(Fmt.km(spot.alongRouteMeters) + " along route")
        } else if let origin = journey.stops.first {
            parts.append(Fmt.km(origin.coordinate.routeDistance(to: spot.coordinate)) + " from start")
        }
        return parts.joined(separator: " · ")
    }

    private func distinct(_ places: [PlannerPreviewPlace]) -> [PlannerPreviewPlace] {
        var matches: [PlannerPreviewPlace] = []
        for place in places {
            if matches.contains(where: {
                $0.id == place.id || ($0.name == place.name && $0.kind == place.kind &&
                    $0.coordinate.routeDistance(to: place.coordinate) < (place.kind == .town ? 1500 : 40))
            }) { continue }
            matches.append(place)
            if matches.count == 12 { break }
        }
        return matches
    }

    var body: some View {
        VStack(spacing: 0) {
            if results.isEmpty && !waiting && text.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack {
                        ForEach(["Cafés", "Water", "Camping", "Groceries"], id: \.self) { kind in
                            Button { text = kind + (journey.line.count > 1 ? " along my route" : "") } label: {
                                Text(kind).padding(.horizontal, 12)
                            }.buttonStyle(Key(height: 42))
                        }
                    }.padding(.horizontal, 14).padding(.vertical, 8)
                }
            } else if results.isEmpty {
                HStack {
                    if waiting { ProgressView() }
                    Text(waiting ? "Searching…" : failed ? "Search offline · no local matches" : "No results")
                        .foregroundStyle(Ink.secondary).font(.subheadline)
                }.frame(height: 57)
            } else {
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(Array(results.enumerated()), id: \.element.id) { index, spot in
                            Button { choose(spot) } label: {
                                TitleRow(symbol: spot.kind.symbol, title: spot.name, detail: detail(spot))
                                    .lineLimit(1)
                            }.accessibilityIdentifier("search.result.\(index)")
                            Divider()
                        }
                    }.padding(.horizontal, 16)
                }.frame(height: min(147, CGFloat(results.count) * 55))
            }
        }
        .background(Ink.surface)
        .task(id: text) {
            let query = text.trimmingCharacters(in: .whitespacesAndNewlines)
            waiting = !query.isEmpty
            failed = false
            guard !query.isEmpty else { results = []; return }
            do {
                try await Task.sleep(for: .milliseconds(260))
                results = distinct(localResults(query))
                let remote = try await DayMap.search(query, along: journey.coordinates, distance: journey.distance)
                try Task.checkCancellation()
                if !remote.isEmpty { results = distinct(remote) }
            } catch {
                guard !Task.isCancelled else { return }
                failed = true
            }
            waiting = false
        }
    }

    private func localResults(_ query: String) -> [PlannerPreviewPlace] {
        let term = query.folding(options: [.diacriticInsensitive,.caseInsensitive], locale: .current)
        let names = ["water":"drinking_water","cafe":"cafe","camp":"camp_site","grocer":"supermarket"]
        let kind = names.first { term.contains($0.key) }?.value
        let matches = Self.local.filter { p in
            if let kind { return p.kind == kind || (kind == "camp_site" && p.kind == "campsite") }
            return p.name.localizedCaseInsensitiveContains(query)
        }
        var seen = Set<String>()
        let stops = (journey.stops + store.samples.flatMap(\.stops)).filter {
            $0.label.localizedCaseInsensitiveContains(query) && seen.insert($0.label).inserted
        }
        return stops.map { .init(id: "found-" + $0.label, name: $0.label, coordinate: $0.coordinate) }
            + matches.prefix(12).enumerated().map { n,p in
                .init(id: "local-\(n)", name: p.name, coordinate: .init(latitude: p.lat, longitude: p.lon),
                      kind: Self.kinds[p.kind] ?? .town, note: p.city)
            }
    }
}

struct PlacesPanel: View {
    @Binding var categories: Set<String>
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        NavigationStack {
            List {
                ForEach(DayMap.placeGroups, id: \.id) { group in
                    Button {
                        if !categories.insert(group.id).inserted { categories.remove(group.id) }
                    } label: {
                        HStack {
                            Text(group.label)
                            Spacer()
                            if categories.contains(group.id) { Image(systemName: "checkmark") }
                        }
                    }
                }
            }
            .navigationTitle("Places").navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(categories.isEmpty ? "All" : "None") { categories = categories.isEmpty ? Set(DayMap.placeGroups.map(\.id)) : [] }
                }
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
        }.presentationDetents([.medium, .large])
    }
}
