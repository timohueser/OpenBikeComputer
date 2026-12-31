#if os(iOS)
import OBCDomain
import OBCTransport
import SwiftUI

/// The device: how to connect it, and then its settings and what goes over.
struct DevicePage: View {
    let planner: PlannerSession
    let open: (PlannedRouteRecord) -> Void
    let close: () -> Void
    @Environment(DeviceSession.self) private var device

    var body: some View {
        ZStack {
            // A pairing for a device that forgot the phone goes over the same steps as the first one.
            if let name = device.name, device.pairing.phase == .idle {
                PairedDevice(name: name, planner: planner, open: open, close: close).transition(.opacity)
            } else {
                VStack(spacing: 0) {
                    PageBar(title: "Device", back: close)
                    ScrollView { NewDevice(pairing: device.pairing) }
                }
                .background { Look.parchment }.pullsBack(close).transition(.opacity)
            }
        }
        .animation(.arrive, value: device.name == nil).animation(.arrive, value: device.pairing.phase)
        .onDisappear { device.pairing.cancel() }
    }
}

extension DeviceSession {
    /// Where the device is, in a few words.
    var words: String {
        switch connection {
        case .connected: "Connected"
        case .connecting, .disconnected: trouble == nil ? "Looking for it" : "Not connected"
        case .outOfRange: "Not nearby"
        }
    }
}

// MARK: - Before it is paired

private struct NewDevice: View {
    let pairing: PairingModel
    @Environment(\.openURL) private var openURL

    var body: some View {
        VStack(spacing: 0) {
            DeviceDrawing(scale: 0.62, screen: isBusy ? .looking : .off).padding(.top, 26).padding(.bottom, 22)
            VStack(spacing: 6) {
                Text(words.title).font(.look(24, .bold)).foregroundStyle(Look.ink)
                Text(words.text).font(.look(17)).foregroundStyle(Look.inkSoft)
            }
            .multilineTextAlignment(.center).id(words.title).transition(.opacity)
            .frame(minHeight: 104, alignment: .top).padding(.bottom, 18)
            if case .searching(let devices) = pairing.phase, !devices.isEmpty {
                RowSheet {
                    ForEach(devices) { found in
                        Button { pairing.choose(found) } label: { Row { RowText(title: found.name); Icon(.chevron, 18).foregroundStyle(Look.inkSoft).padding(.trailing, 4) } }.buttonStyle(MenuPress())
                    }
                }
                .padding(.bottom, 16)
            }
            Button(action: act) { Text(key).font(.look(19, .bold)).frame(maxWidth: .infinity).frame(height: 54) }
                .buttonStyle(.key(isBusy ? .plain : .amber, ledge: 3))
        }
        .padding(.horizontal, Look.edge).padding(.bottom, 24)
    }

    private var isBusy: Bool { switch pairing.phase { case .searching, .pairing: true; case .idle, .failed: false } }
    private var key: String {
        switch pairing.phase {
        case .idle: "Connect"
        case .searching, .pairing: "Stop"
        case .failed(.bluetoothDenied): "Open the settings"
        case .failed: "Try again"
        }
    }
    private func act() {
        switch pairing.phase {
        case .idle: pairing.start()
        case .searching, .pairing: pairing.cancel()
        case .failed(.bluetoothDenied): openURL(URL(string: UIApplication.openSettingsURLString)!); pairing.cancel()
        case .failed: pairing.start()
        }
    }

    private var words: (title: String, text: String) {
        switch pairing.phase {
        case .idle: ("Connect your OpenBikeComputer", "Turn it on and hold it near the phone.")
        case .searching(let devices): devices.isEmpty ? ("Looking for it", "Keep it on and near the phone.") : ("Which one is yours?", "More than one is near.")
        case .pairing: ("Type its code", "The device shows six digits, and the phone asks for them.")
        case .failed(.notFound): ("No device found", "Turn it on and hold it near the phone.")
        case .failed(.refused): ("It did not connect", "If the code was wrong, try again. If the device belongs to another phone, open Settings, Connections on it and hold Forget phone first.")
        case .failed(.bluetoothOff): ("Bluetooth is off", "Turn it on, then try again.")
        case .failed(.bluetoothDenied): ("Bluetooth is not allowed", "Allow it for this app in the settings of the iPhone.")
        }
    }
}

#endif
