#if DEBUG
import OBCMock
#endif
import OBCPlanner
import OBCTransport
import OBCUI
import SwiftUI

/// The composition root: it makes the stores and the planner, and hands them to the shell.
@main
struct OBCCompanionApp: App {
    private static let library = FileLibraryStore.standard()
    private static let offlineMaps = OfflineMapStore(root: URL.applicationSupportDirectory.appending(path: "OfflineMaps"),
                                                     routing: RoutingInstaller())
    private static let planner = LocalFirstPlanner(store: offlineMaps) {
        try await OfflinePlanner.open(map: $0, directory: $1, routing: $2)
    }

    private static let device = makeDevice()

    init() { MapTilesProtocol.install() }

    @MainActor private static func makeDevice() -> DeviceSession {
        #if DEBUG
        // The simulator has no Bluetooth: `-device happyPath` puts a pretend device near the phone.
        if let scenario = UserDefaults.standard.string(forKey: "device").flatMap(Scenario.init) {
            let control = MockControl(scenario: scenario)
            return DeviceSession(transport: MockTransport(control: control), bonds: MockBondStore(control: control), library: library, updates: UpdateChecker())
        }
        #endif
        return DeviceSession(transport: BLETransport(), bonds: UserDefaultsBondStore(), library: library, updates: UpdateChecker())
    }

    var body: some Scene {
        WindowGroup {
            Shell(source: Self.planner, library: Self.library, maps: Self.offlineMaps, device: Self.device, reachability: PathMonitorReachability())
        }
    }
}
