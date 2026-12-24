import Foundation
import OBCPlanner

enum NativePlaceKind {
    static func source(for identifier: Any?) -> String? {
        guard let identifier else { return nil }
        let text = String(describing: identifier)
        if text.range(of: #"^[nwrQ][1-9][0-9]*$"#, options: .regularExpression) != nil { return text }
        guard let value = UInt64(text) else { return nil }
        let type = value >> 44, identity = value & ((1 << 44) - 1)
        guard (1...4).contains(type), identity > 0 else { return nil }
        return "\(["n", "w", "r", "Q"][Int(type) - 1])\(identity)"
    }
    /// The number of a place in the tiles of the map. Nil for a point that is no mapped place.
    static func feature(of source: String) -> UInt64? {
        guard let type = "nwrQ".firstIndex(of: source.first ?? " "), let identity = UInt64(source.dropFirst()), identity > 0, identity < 1 << 44 else { return nil }
        return UInt64("nwrQ".distance(from: "nwrQ".startIndex, to: type) + 1) << 44 | identity
    }
    struct Entry: Decodable { let category: String; let label: String }
    /// The place kinds of the map categories (planner/search/place-kinds.json).
    static let entries: [String: Entry] = resource("poi-kinds") ?? [:]
    /// The search query language (planner/search/query/contract.json).
    struct Contract: Decodable {
        struct Kind: Decodable { let category: String? }
        let kinds: [String: Kind]
        let data: [String: String]
        let categories: [String: [String]]
    }
    static let contract: Contract? = resource("contract")
    private static func resource<T: Decodable>(_ name: String) -> T? {
        guard let url = Bundle.module.url(forResource: name, withExtension: "json", subdirectory: "Map"),
              let data = try? Data(contentsOf: url) else { return nil }
        return try? JSONDecoder().decode(T.self, from: data)
    }
    /// The map category of a basemap kind or a search-data kind; the map's own category wins, as in the web planner.
    static func category(of kind: String) -> String {
        if let category = entries[kind]?.category { return category }
        if let owner = contract?.data[kind], let category = contract?.kinds[owner]?.category { return category }
        return kind
    }
    /// Its name, such as "Supermarket".
    static func label(of kind: String) -> String {
        entries[kind]?.label ?? kind.prefix(1).uppercased() + kind.dropFirst().replacingOccurrences(of: "_", with: " ")
    }
    static func kind(for value: String) -> MapPlace.Kind {
        if value == "cafe" { return .cafe }
        let name = category(of: value)
        return MapPlace.Kind(rawValue: name == "camp" ? "camping" : name) ?? .town
    }
    /// The query kinds of the map categories; a query kind takes the map category of the same basemap kind.
    static func searchKinds(in categories: Set<String>) -> [String] {
        Set(contract?.categories.values.flatMap { $0 } ?? []).filter { kind in
            (entries[kind]?.category ?? contract?.kinds[kind]?.category).map { categories.contains($0) } ?? false
        }.sorted()
    }
    nonisolated static func geoJSON(_ places: [PlannerPlace]) throws -> Data {
        let features: [[String: Any]] = places.map { place in
            ["type": "Feature", "id": place.source,
             "geometry": ["type": "Point", "coordinates": [place.lon, place.lat]],
             "properties": ["kind": place.kind, "category": category(of: place.kind), "name": place.name,
                            "opening_hours": place.opening_hours ?? "", "website": place.website ?? "",
                            "phone": place.phone ?? "", "description": place.description ?? ""]]
        }
        return try JSONSerialization.data(withJSONObject: ["type": "FeatureCollection", "features": features])
    }
    static func kinds(in categories: Set<String>) -> [String] {
        entries.filter { categories.contains($0.value.category) }.map(\.key).sorted()
    }
}
