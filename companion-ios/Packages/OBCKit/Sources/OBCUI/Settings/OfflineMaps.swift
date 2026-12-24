import Foundation
import Observation
import OBCPlanner

/// The maps on this phone, and the one on its way. A download goes on whenever the app is in front, until it is done or stopped.
@MainActor @Observable final class OfflineMaps {
    enum State: Equatable { case going(OfflineStep), failed(String) }

    private(set) var maps: [OfflineMap] = []
    /// The map on its way.
    private(set) var next: OfflineMap?
    private(set) var state = State.going(.loading(part: 0))
    /// The bytes that are free on the phone.
    private(set) var free: Int64?
    @ObservationIgnored private let store: OfflineMapStore
    @ObservationIgnored private var land: OfflineCoverage?
    @ObservationIgnored private var work: Task<Void, Never>?
    @ObservationIgnored private var usesMobileData = false

    init(store: OfflineMapStore) { self.store = store }

    /// A download runs or waits. Meanwhile the other maps can not change.
    var isBusy: Bool { if next != nil, case .going = state { true } else { false } }
    var isLoading: Bool { isBusy && state != .going(.waiting) }

    /// Reads what is there, and goes on with a download that stopped with the app.
    func wake() {
        Task {
            await read()
            guard work == nil, let quote = try? await store.pending(), work == nil else { return }
            get(quote)
        }
    }

    /// The land that has maps.
    func coverage() async throws -> OfflineCoverage {
        if let land { return land }
        let answer = try await store.coverage()
        land = answer
        return answer
    }
    func quote(_ area: [Double]) async throws -> OfflineDownloadQuote { try await store.prepare(bounds: area) }

    func get(_ quote: OfflineDownloadQuote) {
        guard work == nil else { return }
        next = quote.map; state = .going(.loading(part: 0))
        // Only the newest step counts, and there are thousands.
        let (steps, feed) = AsyncStream.makeStream(of: OfflineStep.self, bufferingPolicy: .bufferingNewest(1))
        work = Task {
            let reader = Task { for await step in steps { state = .going(step) } }
            var problem: String?
            do { try await store.install(quote, allowMobileData: usesMobileData) { feed.yield($0) } }
            catch { problem = Self.words(error) }
            feed.finish()
            await reader.value
            work = nil
            // Who stopped it says how it goes on.
            guard !Task.isCancelled else { return }
            if let problem { state = .failed(problem) } else { usesMobileData = false; await read(); next = nil }
        }
    }

    func tryAgain() { wake() }
    func useMobileData() {
        usesMobileData = true
        Task { await halt(); wake() }
    }
    func stop() {
        next = nil; usesMobileData = false
        Task { await halt(); try? await store.discardPending(); await read() }
    }
    func remove(_ map: OfflineMap) {
        maps.removeAll { $0.id == map.id }
        Task { try? await store.remove(map); await read() }
    }

    private func halt() async { work?.cancel(); await work?.value }
    private func read() async {
        if let maps = try? await store.maps() { self.maps = maps }
        free = try? await store.availableBytes()
    }

    static func words(_ error: any Error) -> String {
        switch error {
        case OfflineMapFailure.notEnoughSpace(let needed, let free): "It needs \(needed.size), and \(free.size) are free."
        case OfflineMapFailure.unavailable(let words): words
        default: "It did not come through."
        }
    }
    /// What the row of the settings says.
    var words: String? {
        if let next {
            return switch state {
            case .going(.loading(let part)): "\(next.name) · \(Int(part * 100))%"
            case .going: next.name
            case .failed: "\(next.name) did not come through"
            }
        }
        guard let first = maps.first else { return nil }
        return "\(maps.count == 1 ? first.name : "\(maps.count) areas") · \(maps.reduce(0) { $0 + $1.installedBytes }.size)"
    }
}

extension Int64 {
    /// A count of bytes: "57 MB", "1.2 GB".
    var size: String {
        let mega = Double(self) / 1_000_000
        return mega < 999.5 ? "\(Int(mega.rounded(.up))) MB" : String(format: "%.1f GB", mega / 1000)
    }
}
