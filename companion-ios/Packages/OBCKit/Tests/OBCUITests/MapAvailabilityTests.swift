import OBCTransport
import Testing
@testable import OBCUI

struct MapAvailabilityTests {
    @Test func aFailureShowsWhateverPartOfTheMapIsOpen() {
        for outside in [false, true] {
            #expect(NativeMapLoadState.failed.message(outsideRegion: outside) == "Map unavailable. Tap to try again.")
            #expect(NativeMapLoadState.offline.message(outsideRegion: outside) == "Map needs an internet connection.")
        }
        #expect(NativeMapLoadState.ready.message(outsideRegion: false) == nil)
        #expect(NativeMapLoadState.ready.message(outsideRegion: true) == "Outside the available map region.")
    }

    @MainActor @Test func theNetworkCountsAsThereUntilTheFirstWord() async throws {
        let store = ReachabilityStore(ConstantReachability(false))
        #expect(store.isOnline)
        store.start()
        try await waitFor("reachability update") { !store.isOnline }
    }
}
