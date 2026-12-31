import Foundation
import OBCDomain
import Testing

struct RideLibraryTests {
    @Test func demoDoesNotCountInTotals() {
        func ride(_ name: String, isDemo: Bool) -> RideSummary {
            RideSummary(id: RideID(name), name: name, date: .now, distanceMeters: 10_000, movingTime: 3600, climbMeters: 100, isDemo: isDemo)
        }
        let totals = RideTotals([ride("Grimsel Pass", isDemo: true), ride("mine", isDemo: false), ride("yours", isDemo: false)])
        #expect(totals.rideCount == 2 && totals.distanceMeters == 20_000 && totals.movingTime == 7200 && totals.climbMeters == 200)
    }
}
