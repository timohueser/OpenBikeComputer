import OBCDomain
import OBCPlanner

struct MapPlace: Identifiable, Equatable, Sendable {
    enum Kind: String, Sendable {
        case town, cafe, water, camping, shop, hotel, shelter, rest, food, toilets, bike, pharmacy, station, lift, viewpoint, peak, pass, landmark
        var title: String {
            switch self { case .town: "Place"; case .cafe: "Café"; case .water: "Water"; case .camping: "Camping"; case .shop: "Groceries"
            case .hotel: "Hotel or hut"; case .shelter: "Shelter"; case .rest: "Rest stop"; case .food: "Food"; case .toilets: "Toilets"
            case .bike: "Bike repair"; case .pharmacy: "Pharmacy"; case .station: "Station"; case .lift: "Cable car"; case .viewpoint: "Viewpoint"; case .peak: "Peak"; case .pass: "Pass"; case .landmark: "Landmark" }
        }
    }
    let id: String
    var name: String
    let coordinate: Coordinate
    let kind: Kind
    /// Its own kind, such as `supermarket`. The kind of the map is wider.
    let ownKind: String?
    var alongRouteMeters: Double
    var offRouteMeters: Double
    /// Opening hours in the OpenStreetMap `opening_hours` form, as the place index delivers them.
    let hours: String?
    /// One fact worth a line, such as "Drinking water".
    let note: String?
    let website: String?
    let phone: String?
    let description: String?
    let content: PlaceContent?
    let detailsLoaded: Bool

    init(id: String, name: String, coordinate: Coordinate, kind: Kind = .town, ownKind: String? = nil,
                alongRouteMeters: Double = 0, offRouteMeters: Double = 0, hours: String? = nil, note: String? = nil,
                website: String? = nil, phone: String? = nil, description: String? = nil, content: PlaceContent? = nil, detailsLoaded: Bool = false) {
        self.id = id; self.name = name; self.coordinate = coordinate; self.kind = kind; self.ownKind = ownKind
        self.alongRouteMeters = alongRouteMeters; self.offRouteMeters = offRouteMeters
        self.hours = hours; self.note = note
        self.website = website; self.phone = phone; self.description = description
        self.content = content; self.detailsLoaded = detailsLoaded
    }

    /// The name of its own kind, such as "Supermarket".
    var label: String? { ownKind.map(NativePlaceKind.label) }
    /// Its icon among `Look.placeIcons`. Nil for a place of no category.
    var icon: String? {
        [ownKind, kind.rawValue, PlaceCategory.category(for: self)?.rawValue].compactMap { $0 }.first { Look.placeIcons[$0] != nil }
    }
}
