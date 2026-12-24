import Foundation
import OBCPlanner
import Testing
@testable import OBCUI

struct OfflineMapsTests {
    @Test func aSizeIsRoundedUp() {
        #expect([1, 56_500_000, 312_100_000, 999_000_000, 1_240_000_000].map(\Int64.size) == ["1 MB", "57 MB", "313 MB", "999 MB", "1.2 GB"])
    }

    @MainActor @Test func aFailureSaysWhatHelps() {
        #expect(OfflineMaps.words(OfflineMapFailure.notEnoughSpace(required: 331_000_000, available: 88_000_000)) == "It needs 331 MB, and 88 MB are free.")
        #expect(OfflineMaps.words(URLError(.networkConnectionLost)) == "It did not come through.")
    }
}
