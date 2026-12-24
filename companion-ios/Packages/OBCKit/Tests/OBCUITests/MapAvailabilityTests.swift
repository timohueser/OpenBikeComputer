import OBCTransport
import Testing
@testable import OBCUI

struct MapAvailabilityTests {
    @Test func aFailureShowsWhateverPartOfTheMapIsOpen() {
        for outside in [false, true] {
            #expect(NativeMapLoadState.failed.message(outsideRegion: outside) == "The map did not load. Tap to try again.")
            #expect(NativeMapLoadState.offline.message(outsideRegion: outside) == "This map needs a signal.")
        }
        #expect(NativeMapLoadState.ready.message(outsideRegion: false) == nil)
        #expect(NativeMapLoadState.ready.message(outsideRegion: true) == "There is no map here yet.")
    }

    @MainActor @Test func theNetworkCountsAsThereUntilTheFirstWord() async throws {
        let store = ReachabilityStore(ConstantReachability(false))
        #expect(store.isOnline)
        store.start()
        try await waitFor("reachability update") { !store.isOnline }
    }
}
