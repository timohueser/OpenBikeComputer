import Testing
import Foundation
import OBCDomain
import OBCMock
import OBCTransport
@testable import OBCUI

/// The in-flight transfer ledger, and the claim of `RideSyncCoordinator` while a batch syncs. The
/// background drain waits on the ledger, so the claim and release discipline is the "no dropped transfer" guarantee.
@MainActor
struct TransferActivityTests {

    // MARK: The ledger itself

    @Test func idleWaitReturnsImmediately() async {
        let activity = TransferActivity()
        #expect(!activity.isActive)
        await activity.waitUntilIdle()  // must not hang
    }

    @Test func waitResumesWhenTheLastClaimEnds() async {
        let activity = TransferActivity()
        let first = activity.begin()
        let second = activity.begin()

        let resumed = Flag()
        activity.end(first)
        let waiter = Task {
            await activity.waitUntilIdle()
            resumed.value = true
        }

        let stayedParked = await neverHolds({ resumed.value }, for: .milliseconds(50))
        #expect(stayedParked, "one claim still open — the drain keeps waiting")
        #expect(!resumed.value, "one claim still open — the drain keeps waiting")

        activity.end(second)
        await waiter.value
        #expect(resumed.value)
        #expect(!activity.isActive)
    }

    @Test func endIsIdempotentPerToken() async {
        let activity = TransferActivity()
        let claimed = activity.begin()
        let held = activity.begin()
        activity.end(claimed)
        activity.end(claimed)  // a raced double-release must not free `held`'s claim
        #expect(activity.isActive)
        activity.end(held)
        #expect(!activity.isActive)
    }

    @Test func canceledWaiterResumesWithoutTheLedgerDraining() async {
        let activity = TransferActivity()
        let token = activity.begin()
        let waiter = Task { await activity.waitUntilIdle() }
        waiter.cancel()
        await waiter.value  // must resume promptly despite the open claim
        #expect(activity.isActive)
        activity.end(token)
    }

    // MARK: The sync coordinator's claim

    @Test func syncClaimsWhileSyncingAndReleasesOnDone() async throws {
        let control = MockControl(scenario: .happyPath)
        control.latency = .zero
        control.throughputBytesPerSec = 200_000_000
        let activity = TransferActivity()
        let coordinator = RideSyncCoordinator(
            transport: MockTransport(control: control),
            library: InMemoryLibraryStore(),
            // Sticky holds: the ledger must release on the `.done` transition, not win a timer race.
            timing: RideSyncCoordinator.Timing(
                syncDoneHold: .seconds(300), syncedLineHold: .seconds(300)),
            activity: activity
        )
        #expect(!activity.isActive)

        coordinator.sync()
        try await waitFor("claim while syncing") { activity.isActive }

        try await waitFor("batch done") { coordinator.syncState == .done }
        #expect(!activity.isActive, "the `.done` hold is UI pacing, not an in-flight transfer")
    }
}

/// A main-actor flag a free-running waiter task can raise; a captured local `var` cannot cross
/// into a `Task` under Swift 6.
@MainActor
private final class Flag {
    var value = false
}
