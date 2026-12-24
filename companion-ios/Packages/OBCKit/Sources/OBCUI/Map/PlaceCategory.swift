enum RouteNetwork: String, CaseIterable {
    case none, cycling, hiking, mtb

    static let shown = [cycling, hiking, mtb]
    var title: String {
        switch self { case .none: "Off"; case .cycling: "Cycling"; case .hiking: "Hiking"; case .mtb: "Mountain bike" }
    }
}

// The ids and names match planner/search/place-kinds.json.
enum PlaceCategory: String, CaseIterable, Identifiable {
    case hotel, camp, shelter, rest, shop, food, water, toilets, bike, pharmacy, station, lift, viewpoint, peak, pass

    var id: String { rawValue }
    var title: String {
        switch self {
        case .hotel: "Hotels & huts"
        case .camp: "Campsites"
        case .shelter: "Shelters"
        case .rest: "Rest stops"
        case .shop: "Groceries"
        case .food: "Cafés & restaurants"
        case .water: "Water"
        case .toilets: "Toilets & showers"
        case .bike: "Bike repair"
        case .pharmacy: "Pharmacies"
        case .station: "Trains & ferries"
        case .lift: "Cable cars"
        case .viewpoint: "Viewpoints"
        case .peak: "Peaks"
        case .pass: "Passes"
        }
    }

    static func category(for place: MapPlace) -> Self? { place.kind.category }
}

extension MapPlace.Kind {
    var category: PlaceCategory? {
        switch self {
        case .cafe: .food
        case .camping: .camp
        default: PlaceCategory(rawValue: rawValue)
        }
    }
}
