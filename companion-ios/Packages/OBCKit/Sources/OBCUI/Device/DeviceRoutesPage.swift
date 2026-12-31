#if os(iOS)
import OBCDomain
import OBCTransport
import SwiftUI

/// The routes on the device and on their way there.
struct DeviceRoutesPage: View {
    let planner: PlannerSession
    let open: (PlannedRouteRecord) -> Void
    let close: () -> Void
    @Environment(DeviceSession.self) private var device
    @State private var records: [RouteID: PlannedRouteRecord] = [:]

    var body: some View {
        VStack(spacing: 0) {
            PageBar(title: "Routes on the device", back: close)
            ScrollView {
                RowSheet {
                    ForEach(device.routes.rows) { row in RouteRow(row: row, record: row.route.flatMap { records[$0] }, open: open).transition(.opacity) }
                    if device.routes.rows.isEmpty { Row { RowText(title: "No routes", words: "Send one from the planner.") } }
                }
                .padding(.horizontal, Look.edge).padding(.vertical, 16).animation(.arrive, value: device.routes.rows)
            }
        }
        .background { Look.parchment }.pullsBack(close)
        .onChange(of: planner.libraryRevision, initial: true) {
            records = Dictionary(planner.library.plannedRoutes().map { ($0.id, $0) }) { first, _ in first }
        }
    }
}

private struct RouteRow: View {
    let row: DeviceRoutes.Row
    let record: PlannedRouteRecord?
    let open: (PlannedRouteRecord) -> Void
    @Environment(DeviceSession.self) private var device
    /// The phone has no copy of this route, so its removal takes a second tap.
    @State private var isSure = false

    var body: some View {
        Row {
            Button { if let record { open(record) } } label: {
                VStack(alignment: .leading, spacing: 1) {
                    Text(row.name).font(.look(17, .semibold)).foregroundStyle(Look.ink).lineLimit(1)
                    if row.state == .onDevice, let record { Facts(meters: record.summary.distanceMeters, climb: record.summary.elevationGainMeters) }
                    else { Text(words).font(.look(14)).foregroundStyle(isFailed ? Look.danger : Look.inkSoft).contentTransition(.numericText()).fixedSize(horizontal: false, vertical: true) }
                }
                .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
            }
            .buttonStyle(QuietPress()).disabled(record == nil).accessibilityHint(record == nil ? "" : "Opens it in the planner")
            if isFailed, let id = row.route { RowKey(name: "Try again") { device.routes.send(id) } }
            if isSure {
                RowKey(name: "Remove it") { device.routes.remove(row) }.transition(.opacity)
            } else {
                Button { if row.route == nil { withAnimation(.arrive) { isSure = true } } else { device.routes.remove(row) } } label: {
                    Icon(row.state == .onDevice ? .trash : .close, 19).foregroundStyle(Look.inkSoft).frame(width: 40, height: 44).contentShape(Rectangle())
                }
                .buttonStyle(QuietPress()).accessibilityLabel(row.state == .onDevice ? "Remove \(row.name) from the device" : "Do not send \(row.name)")
            }
        }
        .overlay(alignment: .bottomLeading) { if case .sending(let part) = row.state { ProgressLine(part: part) } }
        .task(id: isSure) {
            guard isSure, (try? await Task.sleep(for: .seconds(4))) != nil else { return }
            withAnimation(.arrive) { isSure = false }
        }
    }

    private var isFailed: Bool { if case .failed = row.state { true } else { false } }
    private var words: String {
        switch row.state {
        case .waiting: device.isReady ? "Goes over next" : "Goes over when the device is near"
        case .sending(let part): "Sending · \(Int(part * 100))%"
        case .onDevice: "Only on the device"
        case .failed(.full): "There is no room. Remove a route, then try again."
        case .failed(.refused): "It did not go over."
        }
    }
}
#endif
