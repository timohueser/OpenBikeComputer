import Foundation
import OBCPlanner
import Testing
@testable import OBCUI

@MainActor @Suite(.serialized)
struct LengthUnitsTests {
    @Test func theRegionDecidesUntilTheRiderDoes() throws {
        let name = "units-\(UUID())", store = try #require(UserDefaults(suiteName: name))
        defer { store.removePersistentDomain(forName: name) }
        #expect(!LengthUnits(store: store, region: .metric).isMiles)
        #expect(LengthUnits(store: store, region: .uk).isMiles)
        LengthUnits(store: store, region: .us).isMiles = false
        #expect(!LengthUnits(store: store, region: .us).isMiles)
    }

    @Test func eachNumberFollowsTheUnits() {
        let units = LengthUnits.shared, old = units.isMiles
        defer { units.isMiles = old }
        func numbers() -> [String] {
            [LookNumber.distance(41_600), LookNumber.distance(99_960), LookNumber.along(0...12_340), LookNumber.off(240), LookNumber.off(2_400),
             LookNumber.height(1_234), LookNumber.altitude(1_234), LookNumber.tenths(LookNumber.speed(5)), LookNumber.speedUnit]
        }
        units.isMiles = false
        #expect(numbers() == ["41.6 km", "100 km", "km 0.0–12.3", "240 m off", "2.4 km off", "1,230", "1,234 m", "18.0", "km/h"])
        units.isMiles = true
        #expect(numbers() == ["25.8 mi", "62.1 mi", "mi 0.0–7.7", "790 ft off", "1.5 mi off", "4,050", "4,049 ft", "11.2", "mph"])
    }
}
