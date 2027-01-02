#if DEBUG
import Foundation
import OBCDomain
import Testing
@testable import OBCUI

struct PlaceFactsTests {
    private func place(_ kind: MapPlace.Kind, hours: String? = nil, website: String? = nil, phone: String? = nil, isKnown: Bool = true) -> MapPlace {
        MapPlace(id: "n1", name: "Place", coordinate: Coordinate(latitude: 46.9, longitude: 8.2), kind: kind, hours: hours, website: website, phone: phone, detailsLoaded: isKnown)
    }

    @Test func aPlaceShowsWhatIsKnownOfIt() {
        let shop = PlaceFacts(place(.shop, hours: "Mo-Sa 08:00-19:00", website: "https://www.shop.example/kerns/", phone: "+41 41 660 00 00; +41 79 000 00 00"))
        #expect(shop.hours != nil && shop.writtenHours == nil && shop.lines == 4)
        #expect(shop.contacts.map(\.text) == ["shop.example/kerns", "+41 41 660 00 00", "+41 79 000 00 00"])
        #expect(PlaceFacts(place(.food, website: "https://www.kaffeerösterei.ch")).contacts.map(\.text) == ["kaffeerösterei.ch"])
        // Hours of a shape that the parser does not know stay readable.
        #expect(PlaceFacts(place(.food, hours: "by appointment")).writtenHours == "by appointment")
    }

    @Test func onlyAPlaceWhoseHoursMatterSaysThatNoneAreListed() {
        #expect(PlaceFacts(place(.shop)).speaksOfHours && PlaceFacts(place(.shop)).lines == 1)
        #expect(PlaceFacts(place(.water)).lines == 0)
        #expect(PlaceFacts(place(.shop, isKnown: false)).lines == 0, "its details are still on the way")
        let hotel = PlaceFacts(place(.hotel, website: "https://www.hotel.example"))
        #expect(!hotel.speaksOfHours && hotel.lines == 1)
    }

    @Test func aPlaceHasTheIconOfItsOwnKindOrOfItsCategory() {
        func icon(_ kind: String) -> String? {
            MapPlace(id: kind, name: kind, coordinate: Coordinate(latitude: 46.9, longitude: 8.2), kind: NativePlaceKind.kind(for: kind), ownKind: kind).icon
        }
        #expect(["cafe", "bakery", "fast_food", "restaurant", "campsite", "supermarket", "village"].map(icon) == ["cafe", "bakery", "fast_food", "food", "camp", "shop", nil])
        let stop = RideStop(MapPlace(id: "n1", name: "Bakery", coordinate: Coordinate(latitude: 46.9, longitude: 8.2), kind: .food, ownKind: "bakery"))
        #expect(stop.place.icon == "bakery" && stop.place.kind == .food)
    }

    @Test func aPlaceIdLeadsToItsFeatureAndBack() {
        for id in ["n1", "w42", "r7", "Q90", "n12345678901"] {
            #expect(NativePlaceKind.feature(of: id).flatMap { NativePlaceKind.source(for: $0) } == id)
        }
        #expect(NativePlaceKind.feature(of: "map-46.9-8.2") == nil && NativePlaceKind.feature(of: "n0") == nil)
    }
}
#endif
