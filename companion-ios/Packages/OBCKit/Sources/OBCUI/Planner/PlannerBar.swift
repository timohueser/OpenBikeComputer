#if os(iOS)
import SwiftUI

/// The bar of the planner: search and save. While the rider searches, the field takes the whole bar.
struct PlannerBar: View {
    let session: PlannerSession
    @Binding var isMenuOpen: Bool
    @Environment(DeviceSession.self) private var device
    @FocusState private var isWriting: Bool

    var body: some View {
        let search = session.search
        HStack(spacing: 10) {
            if let ride = session.ride, !search.isOn {
                fieldKey(.back, "Back to the ride") { ride(nil) }.foregroundStyle(Look.cream).padding(.leading, -11).padding(.trailing, -10)
            }
            HStack(spacing: 0) {
                if search.isListing { fieldKey(.back, "Back") { search.leaveList(); if !search.isOn { session.closeSearch() } } }
                else { Icon(.search, 20).frame(width: 44) }
                ZStack(alignment: .leading) {
                    if search.text.isEmpty {
                        Text(search.isListing ? "Ask, such as “\(hint)”" : "Search").opacity(search.isListing ? 0.7 : 0.85)
                            .transition(.identity).transaction { $0.animation = nil }
                    }
                    if search.isListing {
                        TextField("", text: Bindable(search).text).focused($isWriting).submitLabel(.search).autocorrectionDisabled()
                            .tint(Look.amber).selectsAll().onSubmit(submit).accessibilityLabel("Find a place or ask about the route")
                    } else { Text(search.text) }
                }
                .font(.look(17)).lineLimit(1)
                Spacer(minLength: 0)
                if search.stage == .map { fieldKey(.close, "Close the search") { session.closeSearch() } }
                else if search.isListing, !search.text.isEmpty {
                    fieldKey(.close, "Clear") { search.text = ""; isWriting = true }.opacity(0.8)
                    Button(action: submit) { Icon(.arrow, 20).frame(width: 36, height: 34) }
                        .buttonStyle(KeyStyle(tone: .amber, isOnBar: true)).padding(.trailing, 5).padding(.bottom, 2).accessibilityLabel("Search")
                        .transition(.scale(scale: 0.7).combined(with: .opacity).animation(.arrive))
                }
            }
            .foregroundStyle(Look.cream)
            .frame(height: 46)
            .background(Look.rustDeep, in: RoundedRectangle(cornerRadius: Look.radius))
            .contentShape(Rectangle())
            .onTapGesture { if search.stage != .list(.find) { withAnimation(.settle) { session.openSearch() } } }
            .accessibilityElement(children: .contain).accessibilityIdentifier("planner.search")
            .animation(.arrive, value: search.text.isEmpty)

            if !search.isOn {
                Group { if session.ride == nil { saveKeys } else { rideKey } }.transition(.move(edge: .trailing).combined(with: .opacity))
            }
        }
        .padding(.horizontal, Look.edge).padding(.bottom, 5).frame(height: PageBar.height)
        .background(Look.rust.ignoresSafeArea(edges: .top))
        .onChange(of: search.stage) { _, stage in
            isMenuOpen = false
            isWriting = stage == .list(.find)
        }
    }

    private var hint: String { session.model.hasRoute ? "climbs over 300 m" : "campsites near me" }
    private func submit() { withAnimation(.settle) { session.search.submit() } }
    private func fieldKey(_ glyph: Glyph, _ label: String, action: @escaping () -> Void) -> some View {
        Button { withAnimation(.settle) { action() } } label: { Icon(glyph, 19).frame(width: 44, height: 46).contentShape(Rectangle()) }
            .buttonStyle(QuietPress()).accessibilityLabel(label).transition(.opacity)
    }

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
