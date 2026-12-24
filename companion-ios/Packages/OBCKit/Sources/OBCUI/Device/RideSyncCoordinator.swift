import Foundation
import Observation
import OBCDomain
import OBCTransport

/// `done` stays for a moment after a sync, then it is `idle` again.
public enum SyncState: Equatable, Sendable { case idle, syncing, done }

/// Brings the rides of the device to the phone. It saves each completed ride independently, then
/// confirms its exact durable archive on the device.
@MainActor @Observable
public final class RideSyncCoordinator {
    /// Ride-count progress for the syncing caption.
    public struct SyncProgress: Equatable, Sendable {
        public var done: Int
        public var total: Int
    }

    /// A sync that did not come to its end. What landed is already persisted; the next sync gets
    /// the rest.
    public struct SyncInterruption: Equatable, Sendable {
        public var landed: Int
        public var total: Int
        public var reason: Reason = .download

        public enum Reason: Equatable, Sendable {
            case download, archive, confirmationPending, unsupported, sourceUnavailable, refused
        }

        public var words: String {
            switch reason {
            case .download: total == 0 ? "The device did not answer" : "\(landed) of \(total) came over. The rest come at the next visit."
            case .archive: "A ride could not be saved on this phone. It is still on the device."
            case .confirmationPending: "The rides are here. The device does not show them as synced yet."
            case .unsupported: "The rides are here. The device needs an update to show them as synced."
            case .sourceUnavailable: "The rides are here. One of them changed on the device meanwhile."
            case .refused: "The rides are here. The memory card of the device is full or read-only."
            }
        }
        /// The rider has to do something about it.
        public var isDanger: Bool { reason == .archive || reason == .refused }
    }

    /// Pacing, injectable so the coordinator tests run in milliseconds.
    public struct Timing: Sendable {
        /// How long the check holds before the button returns to idle.
        public var syncDoneHold: Duration
        /// How long the "synced N new rides just now" line stays up.
        public var syncedLineHold: Duration
        /// How long a receipt that got no answer waits before its one automatic resend.
        public var confirmRetryDelay: Duration

        public init(
            syncDoneHold: Duration = .seconds(2),
            syncedLineHold: Duration = .seconds(60),
            confirmRetryDelay: Duration = .seconds(3)
        ) {
            self.syncDoneHold = syncDoneHold
            self.syncedLineHold = syncedLineHold
            self.confirmRetryDelay = confirmRetryDelay
        }
    }

    // MARK: Observable state

    public private(set) var syncState: SyncState = .idle {
        // The batch is mid-flight exactly while `.syncing`: `runSync` raises this, and every way
        // out lowers it. Mirroring the transitions here keeps the `TransferActivity` claim in
        // lock-step with the state machine's many exits. A stalled batch must not hold the
        // background grace window: waiting longer will not finish a transfer whose link is gone.
        didSet {
            guard oldValue != syncState else { return }
            if syncState == .syncing {
                if activityToken == nil { activityToken = activity?.begin() }
            } else if let token = activityToken {
                activityToken = nil
                activity?.end(token)
            }
        }
    }
    /// Non-nil while syncing, which feeds the progress caption.
    public private(set) var syncProgress: SyncProgress?
    /// Non-nil after a successful sync, which feeds the confirm line.
    public private(set) var lastSyncCount: Int?
    /// The last sync left no ride on the device that the phone does not have.
    public private(set) var isUpToDate = false
    /// Non-nil after a sync that stopped early, until the next one starts.
    public private(set) var syncInterruption: SyncInterruption?

    // MARK: Wiring

    private let transport: any DeviceLink & DeviceObjects
    private let library: any LibraryStore
    private let timing: Timing
    /// The foreground-only policy's in-flight ledger. Nil in tests.
    @ObservationIgnored private let activity: TransferActivity?
    /// This coordinator's claim while a batch is syncing.
    @ObservationIgnored private var activityToken: TransferActivity.Token?
    /// A ride just landed and was persisted.
    @ObservationIgnored public var onRideLanded: (Ride) -> Void = { _ in }
    /// What makes the next sync's "new". Re-read from the library at the start of every sync,
    /// because the store is the source of truth: a phone-side tombstone reaches the coordinator
    /// through that re-read, with no cross-object mirror pokes.
    @ObservationIgnored private var syncedRideIDs: Set<RideID> = []
    @ObservationIgnored private var syncTask: Task<Void, Never>?
    @ObservationIgnored private var syncDropWatch: Task<Void, Never>?
    /// The running or stalled download. The next sync cancels a stalled one.
    @ObservationIgnored private var activeDownload: RideDownload?

    public init(
        transport: any DeviceLink & DeviceObjects,
        library: any LibraryStore,
        timing: Timing = Timing(),
        activity: TransferActivity? = nil
    ) {
        self.transport = transport
        self.library = library
        self.timing = timing
        self.activity = activity
    }

    deinit {
        syncTask?.cancel()
        syncDropWatch?.cancel()
    }

    /// Downloads the missing rides, and confirms those that the phone has. Needs a connected device.
    public func sync() {
        guard syncState != .syncing else { return }
        syncTask?.cancel()
        syncDropWatch?.cancel()
        activeDownload?.handle.cancel()
        syncInterruption = nil
        activeDownload = nil
        isUpToDate = false
        syncState = .syncing
        syncTask = Task { await runSync() }
    }

    private func runSync() async {
        defer { if !Task.isCancelled { syncTask = nil } }
        lastSyncCount = nil
        syncedRideIDs = library.syncedRideIDs()
        do {
            let catalog = try await transport.listRides()
            try Task.checkCancellation()
            let (fresh, receipts) = await Task.detached { [library, syncedRideIDs] in Self.sort(catalog.rides, in: library, synced: syncedRideIDs) }.value
            try Task.checkCancellation()

            var confirmations = Confirmations()
            for receipt in receipts {
                confirmations.record(receipt, try await confirm(receipt))
            }
            try Task.checkCancellation()
            guard !fresh.isEmpty else {
                let confirmationFailure = try await settle(confirmations)
                syncState = .idle
                if let confirmationFailure {
                    syncInterruption = SyncInterruption(landed: 0, total: 0, reason: confirmationFailure)
                } else {
                    isUpToDate = true
                }
                return
            }

            syncProgress = SyncProgress(done: 0, total: fresh.count)
            let download = transport.downloadRides(fresh)
            activeDownload = download
            let dropWatch = Task { [weak self, transport] in
                for await state in transport.state
                where state == .outOfRange || state == .disconnected {
                    guard let self, !Task.isCancelled else { return }
                    interruptSync()
                }
            }
            syncDropWatch = dropWatch
            defer { dropWatch.cancel() }
            var landed = 0
            var batchFailed = false
            var failureReason: SyncInterruption.Reason = .download
            do {
                for try await downloaded in download.rides {
                    try Task.checkCancellation()
                    guard let summary = fresh.first(where: { $0.id == downloaded.id }),
                          downloaded.source == summary.source else { throw DeviceError.readFailed }
                    var ride = try RideObjectCodec.decode(downloaded.payload, id: downloaded.id)
                    if let source = downloaded.source {
                        guard source.matches(downloaded.id),
                              source.payloadLength == UInt64(downloaded.payload.count),
                              source.payloadCRC32 == CRC32.checksum(downloaded.payload) else {
                            throw DeviceError.crcMismatch
                        }
                        ride.summary.source = source
                    } else {
                        let decoded = ride.summary
                        ride.summary = summary
                        if ride.summary.trackPreview == nil { ride.summary.trackPreview = decoded.trackPreview }
                        ride.summary.isDemo = decoded.isDemo
                        ride.summary.descentMeters = decoded.descentMeters
                        ride.summary.avgHeartRate = decoded.avgHeartRate
                        ride.summary.maxHeartRate = decoded.maxHeartRate
                        ride.summary.avgCadence = decoded.avgCadence
                        ride.summary.avgPower = decoded.avgPower
                        ride.summary.maxPower = decoded.maxPower
                        ride.summary.energyKJ = decoded.energyKJ
                    }
                    let receipt: RideArchiveReceipt?
                    do { receipt = try library.archiveRide(ride) }
                    catch {
                        failureReason = .archive
                        throw error
                    }
                    syncedRideIDs.insert(downloaded.id)
                    onRideLanded(ride)
                    landed += 1
                    syncProgress = SyncProgress(done: landed, total: fresh.count)
                    if let receipt {
                        confirmations.record(receipt, try await confirm(receipt))
                    }
                }
            } catch {
                NSLog("OBC ride sync failed after %d rides: %@", landed, String(describing: error))
                batchFailed = true
                download.handle.cancel()
            }
            try Task.checkCancellation()
            let outcome = await download.handle.outcome
            try Task.checkCancellation()
            let confirmationFailure = try await settle(confirmations)
            syncProgress = nil
            syncInterruption = nil
            activeDownload = nil
            if batchFailed || outcome != .completed || confirmationFailure != nil {
                syncState = .idle
                syncInterruption = SyncInterruption(
                    landed: landed, total: fresh.count,
                    reason: batchFailed || outcome != .completed ? failureReason : confirmationFailure!)
                return
            }

            lastSyncCount = landed
            isUpToDate = true
            syncState = .done
            try? await Task.sleep(for: timing.syncDoneHold)
            guard !Task.isCancelled else { return }
            syncState = .idle
            try? await Task.sleep(for: timing.syncedLineHold)
            guard !Task.isCancelled else { return }
            lastSyncCount = nil
        } catch {
            guard !Task.isCancelled else { return }
            NSLog("OBC ride catalog failed: %@", String(describing: error))
            syncProgress = nil
            syncState = .idle
            syncInterruption = SyncInterruption(landed: 0, total: 0)
        }
    }

    /// The rides that the phone needs, and the receipts of those that it has. It reads the whole archive of each, so it does not run on the
    /// main actor.
    private nonisolated static func sort(_ rides: [RideSummary], in library: any LibraryStore, synced: Set<RideID>) -> (fresh: [RideSummary], receipts: [RideArchiveReceipt]) {
        let deleted = library.deletedRideIDs()
        var fresh: [RideSummary] = [], receipts: [RideArchiveReceipt] = []
        for summary in rides where !deleted.contains(summary.id) {
            if let source = summary.source {
                if let receipt = library.archivedRideReceipt(summary.id), receipt.source == source { receipts.append(receipt) }
                else if library.archivedRideSource(summary.id) != source { fresh.append(summary) }
            } else if !synced.contains(summary.id) { fresh.append(summary) }
        }
        return (fresh, receipts)
    }

    /// The receipts of one run that failed: those that got no answer, and the last refusal.
    private struct Confirmations {
        var unanswered: [RideArchiveReceipt] = []
        var refusal: SyncInterruption.Reason?

        mutating func record(_ receipt: RideArchiveReceipt, _ failure: SyncInterruption.Reason?) {
            if failure == .confirmationPending { unanswered.append(receipt) } else if let failure { refusal = failure }
        }
    }

    /// A receipt that got no answer is sent once more after a pause, because the device can be
    /// busy for a moment and a receipt is idempotent. Only a second failure reaches the banner.
    private func settle(_ confirmations: Confirmations) async throws -> SyncInterruption.Reason? {
        var failure = confirmations.refusal
        guard !confirmations.unanswered.isEmpty else { return failure }
        try await Task.sleep(for: timing.confirmRetryDelay)
        for receipt in confirmations.unanswered {
            if let again = try await confirm(receipt) { failure = failure ?? again }
        }
        return failure
    }

    private func confirm(_ receipt: RideArchiveReceipt) async throws -> SyncInterruption.Reason? {
        try Task.checkCancellation()
        do {
            let result = try await transport.confirmRideArchive(receipt)
            try Task.checkCancellation()
            switch result {
            case .confirmed: return nil
            case .sourceUnavailable: return .sourceUnavailable
            case .unsupported: return .unsupported
            case .refused: return .refused
            }
        } catch {
            try Task.checkCancellation()
            NSLog("OBC ride archive receipt got no answer: %@", String(describing: error))
            return .confirmationPending
        }
    }

    /// The link broke: freeze the counts and bring the progress caption down.
    private func interruptSync() {
        guard syncState == .syncing, activeDownload != nil else { return }
        syncState = .idle
        syncInterruption = SyncInterruption(
            landed: syncProgress?.done ?? 0,
            total: syncProgress?.total ?? 0
        )
        syncProgress = nil
    }
}
