import SwiftUI
import OBCUI
import OBCPlanner

struct SettingsPage: View {
    @Environment(NextStore.self) private var store
    @AppStorage("appearance") private var appearance = "System"
    @AppStorage("sport") private var sport = "gravel"
    @AppStorage("haptics") private var haptics = true
    @AppStorage("demoRecord") private var demo = true
    @AppStorage("routePlaces") private var places = true
    @State private var credits = false

    var body: some View {
        VStack(spacing: 0) {
            Header("Settings", back: true)
            Form {
                Section {
                    Button { store.homePath.append(.device) } label: {
                        TitleRow(symbol: nil, title: "Bike computer",
                                 detail: store.device.connected ? "OBC-7C4A · Connected" : "Not connected")
                    }
                }
                Section("Planning") {
                    Picker("Default activity", selection: $sport) {
                        ForEach(RouteActivity.allCases, id: \.self) { Text($0.label).tag($0.rawValue) }
                    }
                    Toggle("Show places on the map", isOn: $places)
                }
                Section("Appearance & feedback") {
                    Picker("Appearance", selection: $appearance) {
                        ForEach(["System", "Light", "Dark"], id: \.self) { Text($0) }
                    }
                    Toggle("Haptic feedback", isOn: $haptics)
                }
                Section {
                    if store.examples {
                        Toggle("Simulate a ride", isOn: $demo).disabled(store.recorder.phase != .ready)
                    }
                    DisclosureGroup("Map & terrain credits", isExpanded: $credits) {
                        Text(mapCredits).font(.footnote).foregroundStyle(Ink.secondary)
                    }
                } header: { Text("OBC Next") } footer: {
                    Text(store.examples ?
                         "This preview uses sample rides and a simulated bike computer. Your saved routes and activities stay on this phone." :
                         "Routes and activities stay on this phone.")
                }
            }.scrollContentBackground(.hidden).background(Ink.page).tint(.action)
        }
    }

    var mapCredits: String {
        guard let url = Bundle.main.url(forResource: "MapCredits", withExtension: "txt") else { return "© OpenStreetMap contributors · swisstopo" }
        return (try? String(contentsOf: url, encoding: .utf8)) ?? ""
    }
}

struct DevicePage: View {
    @Environment(NextStore.self) private var store
    @AppStorage("deviceUnits") private var units = "Metric"
    @AppStorage("deviceSound") private var sound = true
    @AppStorage("deviceLight") private var light = 0.6
    @AppStorage("devicePause") private var autoPause = true
    @State private var selection: Journey?
    var body: some View {
        @Bindable var store = store
        VStack(spacing: 0) {
            Header("Bike computer", back: true)
            if store.examples {
                Form {
                    Section {
                        HStack(spacing: 18) {
                            ComputerGlyph(scale: 2).foregroundStyle(Ink.secondary)
                            VStack(alignment: .leading, spacing: 5) {
                                Text(store.device.name).font(.title2.bold())
                                Label(store.device.connected ? "Connected · 82%" : "Out of range", systemImage: "circle.fill")
                                    .font(.subheadline).foregroundStyle(store.device.connected ? Ink.open : Ink.secondary)
                            }
                        }.padding(.vertical, 9)
                        Button { store.sync() } label: {
                            Label(store.device.syncing ? "Syncing \(store.device.progress + 1) of \(store.device.total)" :
                                    store.waiting.isEmpty ? "Up to date" : "Sync \(store.waiting.count) activities", systemImage: "arrow.triangle.2.circlepath")
                                .frame(maxWidth: .infinity)
                        }
                        .buttonStyle(Key(primary: !store.waiting.isEmpty)).padding(.vertical, 4)
                        .disabled(!store.device.connected || store.device.syncing || store.waiting.isEmpty)
                    }
                    Section("On this device") {
                        DisclosureGroup("Routes") {
                            let plans = store.plans.filter { store.onDevice($0) }
                            if plans.isEmpty { Text("Send a saved route from Library.").foregroundStyle(Ink.secondary) }
                            ForEach(plans) { route in
                                Button { selection = route } label: { Label(route.name, systemImage: "trash") }
                            }
                        }
                        DisclosureGroup("Activities") {
                            ForEach(store.device.inbox) { item in
                                LabeledContent(item.name, value: store.waiting.contains(where: { $0.id == item.id }) ? "New" : "Synced")
                            }
                        }
                    }
                    Section("Device settings") {
                        Toggle("Auto-pause", isOn: $autoPause)
                        Toggle("Button sounds", isOn: $sound)
                        Picker("Units", selection: $units) {
                            Text("Metric").tag("Metric")
                            Text("Imperial").tag("Imperial")
                        }
                        Label("Backlight", systemImage: "sun.max")
                        Slider(value: $light, in: 0...1).accessibilityLabel("Backlight")
                    }.disabled(!store.device.connected)
                    Section("Preview") { Toggle("Simulate connection", isOn: $store.device.connected) }
                }
                .tint(.action).scrollContentBackground(.hidden).background(Ink.page)
                .confirmationDialog("Remove from bike computer?", isPresented: Binding(get: { selection != nil }, set: { if !$0 { selection = nil } }),
                                    presenting: selection) { route in
                    Button("Remove from device", role: .destructive) { store.removeFromDevice(route) }
                } message: { _ in Text("Your Library copy stays on this phone.") }
            } else {
                ContentUnavailableView("No bike computer", systemImage: "ipod", description: Text("Device pairing is not available in this prototype."))
            }
        }
    }
}
