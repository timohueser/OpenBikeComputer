import SwiftUI
import OBCTransport
import OBCPlanner

/// Says whether the phone has a network path.
@MainActor
@Observable
final class ReachabilityStore {
    private(set) var isOnline: Bool

    private let reachability: any NetworkReachability
    @ObservationIgnored private var watch: Task<Void, Never>?

    /// `initiallyOnline` is the value shown until the first path update lands. It is
    /// optimistic by default so the map does not flash its notice on a cold launch.
    init(_ reachability: any NetworkReachability, initiallyOnline: Bool = true) {
        self.reachability = reachability
        self.isOnline = initiallyOnline
    }

    /// Start watching. Idempotent; call it from `.task`.
    func start() {
        guard watch == nil else { return }
        watch = Task { [weak self, reachability] in
            for await online in reachability.updates {
                self?.isOnline = online
            }
        }
    }

    deinit { watch?.cancel() }
}

private struct IsOnlineKey: EnvironmentKey { static let defaultValue = true }

extension EnvironmentValues {
    var isOnline: Bool {
        get { self[IsOnlineKey.self] }
        set { self[IsOnlineKey.self] = newValue }
    }
}

/// Loading failures take precedence over geographic coverage.
enum NativeMapLoadState: Equatable {
    case loading, ready, offline, failed
    func message(outsideRegion: Bool) -> String? {
        switch self {
        case .loading: "Loading map…"
        case .offline: "Map needs an internet connection."
        case .failed: "Map unavailable. Tap to try again."
        case .ready: outsideRegion ? "Outside the available map region." : nil
        }
    }
}
