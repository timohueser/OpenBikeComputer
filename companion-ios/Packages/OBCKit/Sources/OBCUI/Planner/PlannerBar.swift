#if os(iOS)
import SwiftUI

/// The bar of the planner: search and save. While the rider searches, the field takes the whole bar.
struct PlannerBar: View {
    let session: PlannerSession
    @Binding var isMenuOpen: Bool
    @Environment(DeviceSession.self) private var device

    var body: some View {
        let search = session.search
        HStack(spacing: 10) {
            if let ride = session.ride, !search.isOn {
                Button { withAnimation(.settle) { ride(nil) } } label: { Icon(.back, 19).frame(width: 44, height: 46).contentShape(Rectangle()) }
                    .buttonStyle(QuietPress()).accessibilityLabel("Back to the ride").foregroundStyle(Look.cream).padding(.leading, -11).padding(.trailing, -10).transition(.opacity)
            }
            BarField(stage: search.isListing ? .writing : search.stage == .map ? .found : .idle, text: Bindable(search).text, hint: "Ask, such as “\(hint)”",
                     label: "Find a place or ask about the route", takesKeys: search.stage == .list(.find),
                     open: { withAnimation(.settle) { session.openSearch() } }, back: { search.leaveList(); if !search.isOn { session.closeSearch() } },
                     submit: { withAnimation(.settle) { search.submit() } }, close: { session.closeSearch() })
                .accessibilityIdentifier("planner.search")

            if !search.isOn {
                Group { if session.ride == nil { saveKeys } else { rideKey } }.transition(.move(edge: .trailing).combined(with: .opacity))
            }
        }
        .padding(.horizontal, Look.edge).padding(.bottom, 5).frame(height: PageBar.height)
        .background(Look.rust.ignoresSafeArea(edges: .top))
        .onChange(of: search.stage) { isMenuOpen = false }
    }

    private var hint: String { session.model.hasRoute ? "climbs over 300 m" : "campsites near me" }

    /// Takes the plan into the ride.
    private var rideKey: some View {
        Button { session.save() } label: { Text("Ride").font(.look(17, .bold)).frame(width: 123, height: 44) }
            .buttonStyle(KeyStyle(tone: .amber, isOnBar: true))
            .disabled(!session.model.hasRoute || session.model.routeError != nil)
            .accessibilityIdentifier("planner.ride")
    }
    private var saveKeys: some View {
        // A saved route has one more step for a rider with a device.
        let model = session.model, sends = model.isSaved && device.name != nil && device.routes.state(of: model.routeID) == nil
        return HStack(spacing: -1) {
            Button { if sends { session.send(to: device) } else { session.save() } } label: {
                Text(sends ? "Send" : model.isSaved ? "Saved" : "Save").font(.look(17, .bold)).contentTransition(.opacity).frame(width: 82, height: 44)
            }
            .buttonStyle(KeyStyle(tone: .amber, place: .leading, isOnBar: true))
            .disabled(!model.hasRoute || model.routeError != nil || model.isSaved && !sends)
            .accessibilityHint(sends ? "Sends the route to the device" : "")
            .accessibilityIdentifier("planner.save")
            Button { withAnimation(.arrive) { isMenuOpen.toggle() } } label: { Icon(.down, 18).rotationEffect(.degrees(isMenuOpen ? 180 : 0)).frame(width: 42, height: 44) }
                .buttonStyle(KeyStyle(tone: .amber, place: .trailing, isOnBar: true))
                .accessibilityLabel("More")
        }
        .animation(.arrive, value: model.isSaved).animation(.arrive, value: sends)
        .onChange(of: device.routes.state(of: model.routeID)) { old, new in
            guard case .sending = old, let name = device.name else { return }
            switch new {
            case .onDevice: session.say("It is on \(name)")
            case .failed(.full): session.say("There is no room on \(name)")
            case .failed(.refused): session.say("It did not go over")
            case .waiting, .sending, nil: break
            }
        }
    }
}

/// What else can be done with the plan. It comes out of the key beside Save.
struct PlanMenu: View {
    let session: PlannerSession
    let close: () -> Void
    @Environment(DeviceSession.self) private var device

    var body: some View {
        let model = session.model
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 0) {
                if session.renaming == .route {
                    NameField(session: session, font: .look(17, .bold))
                } else {
                    Button { session.startRenaming(.route) } label: {
                        Text(model.routeTitle).font(.look(17, .bold)).lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
                            .frame(maxHeight: .infinity).contentShape(Rectangle())
                    }
                    .accessibilityHidden(true)
                }
                RenameKey(session: session, named: .route, name: model.routeTitle)
            }
            .padding(.leading, 14).padding(.trailing, 4).frame(height: 50)
            .disabled(!model.hasRoute)
            Rectangle().fill(Look.line).frame(height: 1)
            if device.name != nil {
                switch device.routes.state(of: model.routeID) {
                case nil, .failed: row("Send to the device", .device, isOn: model.isSaved || model.canSave) { session.send(to: device) }
                case .waiting, .sending: row("Do not send", .device, isOn: true) { device.routes.remove(model.routeID) }
                case .onDevice: row("Remove from the device", .device, isOn: true) { device.routes.remove(model.routeID) }
                }
            }
            row("New route", .plus, isOn: !model.points.isEmpty) { session.newRoute() }
            row("Go on with a copy", .route, isOn: model.isSaved) { session.copy() }
            row("Turn the route around", .sync, isOn: model.hasRoute) { model.reverse() }
        }
        .buttonStyle(MenuPress())
        .frame(width: 262).clipShape(RoundedRectangle(cornerRadius: 6)).floatPanel()
    }

    private func row(_ name: String, _ glyph: Glyph, isOn: Bool, action: @escaping () -> Void) -> some View {
        Button { close(); withAnimation(.settle) { action() } } label: {
            HStack(spacing: 12) { Icon(glyph, 19); Text(name).font(.look(17)); Spacer(minLength: 0) }
                .padding(.horizontal, 14).frame(height: 48).contentShape(Rectangle())
        }
        .disabled(!isOn)
    }
}

/// A row of a menu: the pressed one has a ground.
struct MenuPress: ButtonStyle {
    @Environment(\.isEnabled) private var isEnabled
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.foregroundStyle(isEnabled ? Look.ink : Look.keyOff)
            .background(Look.tint.opacity(configuration.isPressed ? 1 : 0))
            .animation(configuration.isPressed ? .press : .arrive, value: configuration.isPressed)
    }
}
#endif
