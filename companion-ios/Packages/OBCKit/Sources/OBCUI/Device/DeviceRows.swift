#if os(iOS)
import OBCDomain
import OBCTransport
import SwiftUI

/// Why nothing goes over, and what helps.
struct TroubleSheet: View {
    let trouble: DeviceSession.Trouble
    @Environment(DeviceSession.self) private var device
    @Environment(\.openURL) private var openURL

    var body: some View {
        RowSheet {
            Row {
                Icon(.warning, 22).foregroundStyle(Look.danger)
                switch trouble {
                case .bluetoothOff: RowText(title: "Bluetooth is off", words: "Turn it on to reach the device.")
                case .bluetoothDenied:
                    RowText(title: "Bluetooth is not allowed", words: "Allow it in the settings of the iPhone.")
                    RowKey(name: "Open") { openURL(URL(string: UIApplication.openSettingsURLString)!) }
                case .unpaired:
                    RowText(title: "It no longer knows this phone", words: "Pair it again to send routes and get rides.")
                    RowKey(name: "Pair", tone: .amber) { device.pairing.start() }
                case .oldFirmware: RowText(title: "The device needs an update", words: "Connect it to a computer and update it on openbikecomputer.com.")
                case .oldApp: RowText(title: "This app needs an update", words: "The device is newer than the app.")
                }
            }
        }
    }
}

/// The rides come at each visit. The key asks for those that were recorded since.
struct RideRow: View {
    @Environment(DeviceSession.self) private var device

    var body: some View {
        let rides = device.rides, progress = rides.syncProgress
        Row {
            RowText(title: "Rides", words: words, isDanger: rides.syncState != .syncing && rides.syncInterruption?.isDanger == true)
            if device.isReady { RowKey(name: rides.syncInterruption == nil ? "Sync" : "Try again", action: device.sync).disabled(rides.syncState == .syncing).transition(.opacity) }
        }
        .overlay(alignment: .bottomLeading) { if rides.syncState == .syncing, let progress, progress.total > 0 { ProgressLine(part: Double(progress.done) / Double(progress.total)) } }
    }

    private var words: String {
        let rides = device.rides
        if rides.syncState == .syncing { return rides.syncProgress.map { "\($0.done) of \($0.total)" } ?? "Looking for new ones" }
        if let stop = rides.syncInterruption { return stop.words }
        if let count = rides.lastSyncCount, count > 0 { return count == 1 ? "1 new ride is on this phone" : "\(count) new rides are on this phone" }
        if rides.isUpToDate { return "All are on this phone" }
        if device.trouble?.needsUpdate == true { return "They come over after the update" }
        return device.connection == .connected && device.trouble == nil ? "Looking for new ones" : "They come over when the device is near"
    }
}

/// How much of a transfer is done, along the lower edge of its row.
struct ProgressLine: View {
    let part: Double
    var body: some View {
        GeometryReader { area in Rectangle().fill(Look.amber).frame(width: area.size.width * min(1, max(0, part))).animation(.linear(duration: 0.15), value: part) }
            .frame(height: 3).accessibilityHidden(true)
    }
}

/// The version on the device, and a newer one on its way there. The device asks before it installs.
struct FirmwareRows: View {
    let firmware: FirmwareUpdateModel
    @Environment(DeviceSession.self) private var device

    var body: some View {
        let state = state
        Row {
            RowText(title: "Firmware \(firmware.runningVersion ?? "")", words: state.words, isDanger: state.isDanger)
            if let key = state.key { RowKey(name: key.name, tone: key.tone, action: key.action).transition(.opacity) }
        }
        .overlay(alignment: .bottomLeading) { if firmware.phase == .transferring { ProgressLine(part: firmware.fraction) } }
        .animation(.arrive, value: firmware.phase).animation(.arrive, value: firmware.checkState).animation(.arrive, value: firmware.downloadState)
    }

    private struct Key { let name: String; var tone = KeyStyle.Tone.plain; let action: () -> Void }
    private struct Shown { var words: String?; var isDanger = false; var key: Key? }

    private var state: Shown {
        if device.trouble?.needsUpdate == true { return Shown() }
        let next = firmware.latestVersionLine
        switch firmware.phase {
        case .transferring: return Shown(words: "Sending \(firmware.stagedVersionLine) · \(firmware.percentLine)", key: Key(name: "Stop", action: firmware.cancel))
        case .interrupted: return Shown(words: "The device went away. The update goes on when it is back.", key: Key(name: "Stop", action: firmware.cancel))
        case .awaitingConfirm: return Shown(words: "\(firmware.awaitingTitle). \(firmware.awaitingMessage)", key: firmware.canSend ? Key(name: "Send again", action: firmware.send) : nil)
        case .done where firmware.updateStatus != .available: return Shown(words: "The update is done")
        case .failed: return Shown(words: firmware.failureMessage, isDanger: true, key: firmware.canSend ? Key(name: "Try again", action: firmware.send) : nil)
        case .staged: return Shown(words: "\(firmware.stagedVersionLine) is ready to go over.", key: firmware.canSend ? Key(name: "Send", tone: .amber, action: firmware.send) : nil)
        case .idle, .done: break
        }
        switch firmware.downloadState {
        case .downloading: return Shown(words: "Getting \(next)")
        case .failed(let problem): return Shown(words: problem, isDanger: true, key: Key(name: "Try again", action: firmware.downloadUpdate))
        case .idle: break
        }
        if firmware.canDownloadUpdate { return Shown(words: "\(next) is out", key: device.isReady ? Key(name: "Update", tone: .amber, action: firmware.downloadUpdate) : nil) }
        switch firmware.checkState {
        case .checking: return Shown(words: "Looking for an update")
        case .failed(let problem): return Shown(words: problem, key: Key(name: "Try again") { firmware.checkForUpdate(manual: true) })
        case .idle: break
        }
        guard firmware.hasUpdateAnswer else { return Shown(words: "The version shows when the device is near") }
        if firmware.developmentBuild { return Shown(words: "A test version, which gets no updates") }
        return Shown(words: firmware.lastCheckedAt == nil ? nil : "Up to date")
    }
}

struct ForgetSheet: View {
    static let id = "forget"
    let name: String
    let asked: () -> Void
    @Environment(DeviceSession.self) private var device
    @State private var isAsking = false

    var body: some View {
        RowSheet {
            if isAsking {
                Row {
                    VStack(alignment: .leading, spacing: 12) {
                        RowText(title: "Forget \(name)?", words: device.connection == .connected ? "Your routes and rides stay on this phone. To use it again, pair it again."
                            : "Your routes and rides stay on this phone. The device is not near, so hold Forget phone in its Settings, Connections too.")
                        HStack(spacing: 12) {
                            wide("Keep it", Look.ink) { withAnimation(.arrive) { isAsking = false } }
                            wide("Forget it", Look.danger) { withAnimation(.arrive) { device.forget() } }
                        }
                    }
                    .padding(.vertical, 6).padding(.trailing, 4)
                }
            } else {
                Button { withAnimation(.arrive) { isAsking = true } completion: { asked() } } label: { Row { Text("Forget this device").font(.look(17, .semibold)).foregroundStyle(Look.danger) } }.buttonStyle(MenuPress())
            }
        }
    }
    private func wide(_ name: String, _ color: Color, action: @escaping () -> Void) -> some View {
        Button(action: action) { Text(name).font(.look(16, .bold)).foregroundStyle(color).frame(maxWidth: .infinity).frame(height: 44) }.buttonStyle(.key())
    }
}
#endif
