#if os(iOS)
import OBCDomain
import OBCTransport
import SwiftUI

/// A paired device. Its screen shows what the keys below it set.
struct PairedDevice: View {
    private enum Inner { case editor, routes }

    let name: String
    let planner: PlannerSession
    let open: (PlannedRouteRecord) -> Void
    let close: () -> Void
    @Environment(DeviceSession.self) private var device
    @State private var inner: Inner?
    @State private var tab = SettingTab.stats
    /// Counts the turns of the statistics.
    @State private var turn = 0
    @State private var newName: String?

    var body: some View {
        ZStack {
            VStack(spacing: 0) {
                PageBar(title: "Device", back: close)
                head
                if device.settings != nil {
                    TileRow(tiles: SettingTab.allCases.map { tab in .init(glyph: tab.glyph, name: tab.rawValue, isOn: self.tab == tab) { withAnimation(.arrive) { self.tab = tab } } })
                        .padding(.horizontal, Look.edge).padding(.top, 10).transition(.opacity)
                }
                ScrollViewReader { page in
                    ScrollView {
                        VStack(spacing: 14) {
                            if let trouble = device.trouble { TroubleSheet(trouble: trouble).transition(.opacity) }
                            if device.rides.syncInterruption != nil { RowSheet { RideRow() }.transition(.opacity) }
                            rows.id(tab).transition(.opacity)
                            if tab == .system || device.settings == nil {
                                ForgetSheet(name: name) { withAnimation(.arrive) { page.scrollTo(ForgetSheet.id, anchor: .bottom) } }.id(ForgetSheet.id).transition(.opacity)
                            }
                        }
                        .padding(.horizontal, Look.edge).padding(.top, 14).padding(.bottom, 20)
                    }
                    .scrollBounceBehavior(.basedOnSize)
                }
            }
            .background { Look.parchment }.pullsBack(close)
            .offset(x: inner == nil ? 0 : -14).accessibilityHidden(inner != nil)
            switch inner {
            case .editor: StatsEditor(settings: settings, close: back).transition(.page).zIndex(1)
            case .routes: DeviceRoutesPage(planner: planner, open: open, close: back).transition(.page).zIndex(1)
            case nil: EmptyView()
            }
        }
        .animation(.arrive, value: device.connection).animation(.arrive, value: device.trouble).animation(.arrive, value: device.settings == nil)
        .animation(.arrive, value: device.rides.syncState).animation(.arrive, value: device.isBehind)
        .onAppear { device.refresh() }
        .task { device.firmware.start(); device.firmware.checkForUpdate() }
        .task(id: device.settings?.flip) {
            guard let flip = device.settings?.flip else { return }
            while (try? await Task.sleep(for: .seconds(flip))) != nil { withAnimation(.arrive) { turn += 1 } }
        }
    }

    private var settings: Binding<DeviceSettings> { Binding { device.settings ?? DeviceSettings() } set: { device.settings = $0 } }
    private func go(_ next: Inner) { withAnimation(.page) { inner = next } }
    private func back() { withAnimation(.page) { inner = nil } }

    @ViewBuilder private var rows: some View {
        if device.settings != nil {
            SettingRows(tab: tab, now: settings) { go(.editor) }
        } else {
            RowSheet {
                Row { RowText(title: "Settings", words: unread) }
                FirmwareRows(firmware: device.firmware)
            }
        }
    }

    /// Why the settings are not here.
    private var unread: String {
        if device.trouble?.needsUpdate == true { return "They open after the update" }
        if device.connection != .connected || device.trouble != nil { return "They open when the device is near" }
        return device.isExchanging ? "On their way" : "They need a newer firmware"
    }

    // MARK: The device and what is on it

    private var head: some View {
        HStack(alignment: .top, spacing: 14) {
            Button { go(.editor) } label: { DeviceDrawing(scale: 2 / 3, screen: screen) }
                .buttonStyle(TapPress()).disabled(tab != .stats || device.settings == nil).accessibilityLabel("Arrange the fields")
            VStack(alignment: .leading, spacing: 14) {
                state
                VStack(spacing: 10) {
                    key("Routes", device.routes.rows.isEmpty && !device.routes.isKnown ? "On the device" : "\(device.routes.rows.count) on the device") { go(.routes) }
                    key("Rides", rides, action: device.sync).disabled(!device.isReady || device.rides.syncState == .syncing)
                        .overlay(alignment: .bottom) {
                            if device.rides.syncState == .syncing, let progress = device.rides.syncProgress, progress.total > 0 { ProgressLine(part: Double(progress.done) / Double(progress.total)) }
                        }
                }
            }
            .padding(.top, 8)
        }
        .padding(.leading, 2).padding(.trailing, Look.edge).padding(.top, 14)
        // The lower part of the device stands behind the keys.
        .frame(height: 262, alignment: .top).clipped()
        .overlay(alignment: .bottom) { Rectangle().fill(Look.line).frame(height: 1) }
    }

    private var screen: DeviceDrawing.Screen {
        guard let settings = device.settings else { return device.trouble == nil ? .looking : .off }
        return .panel(tab.screen(page: turn % StatPages(settings.fields).count), settings)
    }

    private var state: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 0) {
                if newName != nil {
                    NameField(text: Binding { newName ?? "" } set: { newName = $0 }, font: .look(22, .bold), done: rename)
                } else {
                    Text(name).font(.look(22, .bold)).foregroundStyle(Look.ink).lineLimit(2).minimumScaleFactor(0.6)
                }
                RenameKey(isWriting: newName != nil, name: name) { if newName != nil { rename() } else { newName = name } }
            }
            HStack(spacing: 7) {
                let isHere = device.connection == .connected
                Circle().fill(isHere ? DeviceDrawing.green : .clear).overlay { Circle().strokeBorder(isHere ? DeviceDrawing.green : Look.inkFaint, lineWidth: 1.5) }.frame(width: 10, height: 10)
                Text(device.words).font(.look(16, .semibold)).foregroundStyle(Look.ink).contentTransition(.opacity)
            }
            Text(detail).font(.look(15)).foregroundStyle(Look.inkSoft).contentTransition(.numericText()).fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
    private var detail: String {
        if device.connection == .connected { return device.battery.map { "Battery \($0)%" } ?? " " }
        return device.isBehind ? "It gets your changes later" : " "
    }
    private func rename() {
        if let newName { device.rename(to: newName) }
        newName = nil
    }

    private func key(_ title: String, _ words: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            VStack(alignment: .leading, spacing: 0) {
                Text(title).font(.look(16, .bold))
                Text(words).font(.look(13)).foregroundStyle(Look.inkSoft).lineLimit(1).minimumScaleFactor(0.75).contentTransition(.numericText())
            }
            .padding(.horizontal, 10).frame(maxWidth: .infinity, alignment: .leading).frame(height: 50)
        }
        .buttonStyle(.key())
    }
    private var rides: String {
        let rides = device.rides
        if rides.syncState == .syncing { return rides.syncProgress.map { "\($0.done) of \($0.total)" } ?? "Looking for new ones" }
        if rides.syncInterruption != nil { return "Not all came over" }
        if let count = rides.lastSyncCount, count > 0 { return "\(count) new on the phone" }
        if rides.isUpToDate { return "All on the phone" }
        return device.connection == .connected && device.trouble == nil ? "Looking for new ones" : "Come when it is near"
    }
}
#endif
