#if os(iOS)
import OBCDomain
import OBCTransport
import SwiftUI

/// The settings of the app, and the way to the device.
struct SettingsPage: View {
    private enum Inner { case device, maps, tryOuts, licences }

    let planner: PlannerSession
    let stills: RouteStills
    let open: (SavedRoute) -> Void
    let close: () -> Void
    @Environment(DeviceSession.self) private var device
    @Environment(OfflineMaps.self) private var maps
    @State private var inner: Inner?

    var body: some View {
        ZStack {
            VStack(spacing: 0) {
                PageBar(title: "Settings", back: close)
                ScrollView {
                    VStack(alignment: .leading, spacing: 18) {
                        RowSheet {
                            Row { RowText(title: "Units"); UnitKeys(isMiles: LengthUnits.shared.isMiles) { LengthUnits.shared.isMiles = $0 } }
                            link(device.name ?? "Connect an OpenBikeComputer", device.name.map { _ in device.words }, .device)
                            link("Offline maps", maps.words, .maps)
                        }
                        RowSheet {
                            link("Try-outs", "Designs to choose from, for now", .tryOuts)
                            link("Licences", nil, .licences)
                        }
                        Text("Version \(Self.version) · Map data © OpenStreetMap").font(.look(14)).foregroundStyle(Look.inkSoft)
                    }
                    .padding(.horizontal, Look.edge).padding(.vertical, 16)
                }
            }
            .background { Look.parchment }.pullsBack(close)
            .offset(x: inner == nil ? 0 : -14).unread(inner != nil)
            switch inner {
            case .device: DevicePage(planner: planner, open: open, close: back).transition(.page).zIndex(1)
            case .maps: OfflineMapsPage(maps: maps, source: planner.model.service, stills: stills, close: back).transition(.page).zIndex(1)
            case .tryOuts: TryOutsPage(close: back).transition(.page).zIndex(1)
            case .licences: LicencesPage(close: back).transition(.page).zIndex(1)
            case nil: EmptyView()
            }
        }
    }

    private func link(_ title: String, _ words: String?, _ next: Inner) -> some View {
        Button { withAnimation(.page) { inner = next } } label: {
            Row { RowText(title: title, words: words); Icon(.chevron, 18).foregroundStyle(Look.inkSoft).padding(.trailing, 4) }
        }
        .buttonStyle(MenuPress())
    }
    private func back() { withAnimation(.page) { inner = nil } }
    private static let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
}
#endif
