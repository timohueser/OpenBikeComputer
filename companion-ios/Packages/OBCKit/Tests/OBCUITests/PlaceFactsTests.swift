#if DEBUG
import Foundation
import OBCDomain
import Testing
@testable import OBCUI

struct PlaceFactsTests {
    private func place(_ kind: MapPlace.Kind, hours: String? = nil, website: String? = nil, phone: String? = nil) -> MapPlace {
        MapPlace(id: "n1", name: "Place", coordinate: Coordinate(latitude: 46.9, longitude: 8.2), kind: kind, hours: hours, website: website, phone: phone)
    }

    @Test func aPlaceShowsWhatIsKnownOfIt() {
        let shop = PlaceFacts(place(.shop, hours: "Mo-Sa 08:00-19:00", website: "https://www.shop.example/kerns/", phone: "+41 41 660 00 00; +41 79 000 00 00"))
        #expect(shop.hours != nil && shop.writtenHours == nil && shop.hasMore)
        #expect(shop.contacts.map(\.text) == ["shop.example/kerns", "+41 41 660 00 00", "+41 79 000 00 00"])
        // Hours of a shape that the parser does not know stay readable.
        #expect(PlaceFacts(place(.food, hours: "by appointment")).writtenHours == "by appointment")
    }

    @Test func aPlaceWithoutDetailsHasNothingToOpen() {
        let shop = PlaceFacts(place(.shop)), water = PlaceFacts(place(.water))
        #expect(!shop.hasMore && !shop.isEmpty)
        #expect(!water.hasMore && water.isEmpty)
    }

    @Test func aPlaceIdLeadsToItsFeatureAndBack() {
        for id in ["n1", "w42", "r7", "Q90", "n12345678901"] {
            #expect(NativePlaceKind.feature(of: id).flatMap { NativePlaceKind.source(for: $0) } == id)
        }
        #expect(NativePlaceKind.feature(of: "map-46.9-8.2") == nil && NativePlaceKind.feature(of: "n0") == nil)
    }
}
#endif
