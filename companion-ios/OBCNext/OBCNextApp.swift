import SwiftUI
import OBCUI

@main
struct OBCNextApp: App {
    @State private var store: NextStore
    init() {
        OnlineTilesProtocol.install()
        #if DEBUG
        let args = ProcessInfo.processInfo.arguments
        let transient = args.contains("-Transient")
            ? UserDefaults.standard.string(forKey: "Transient").flatMap(UUID.init(uuidString:)) ?? UUID()
            : nil
        _store = State(initialValue: NextStore(examples: args.contains("-OBCExamples"), transient: transient))
        #else
        _store = State(initialValue: NextStore(examples: false))
        #endif
    }

    var body: some Scene {
        WindowGroup {
            NextShell(store: store).environment(store).tint(Ink.tint)
        }
    }
}

struct NextShell: View {
    @Bindable var store: NextStore
    @State private var opened: Set<NextTab> = [.home]
    @Environment(\.accessibilityReduceMotion) private var reduce
    @AppStorage("appearance") private var appearance = "System"
    private var expanded: Bool {
        store.tab == .planner && store.plannerExpanded || store.tab == .record && store.recorder.locked
    }

    var body: some View {
        VStack(spacing: 0) {
            ZStack {
                ForEach(NextTab.allCases, id: \.self) { tab in
                    if opened.contains(tab) || store.tab == tab {
                        page(tab).frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                            .opacity(tab == store.tab ? 1 : 0).allowsHitTesting(store.tab == tab)
                            .accessibilityHidden(store.tab != tab)
                    }
                }
            }
            .animation(reduce ? nil : .easeOut(duration: 0.14), value: store.tab)
            .onChange(of: store.tab) { _, value in opened.insert(value) }
            if !expanded { BottomBar() }
        }
        .foregroundStyle(Ink.ink).background(Ink.surface2.ignoresSafeArea())
        .preferredColorScheme(appearance == "System" ? nil : appearance == "Dark" ? .dark : .light)
        .buttonStyle(Touch())
        .overlay(alignment: .bottom) {
            if let message = store.message {
                Text(message).font(.subheadline.bold()).padding(.horizontal, 16).padding(.vertical, 11)
                    .foregroundStyle(Ink.surface).background(Ink.ink, in: Capsule())
                    .padding(.bottom, 72).allowsHitTesting(false)
                    .task(id: message) {
                        try? await Task.sleep(for: .seconds(1.7))
                        if !Task.isCancelled { store.message = nil }
                    }
            }
        }
        .alert("OBC Next", isPresented: Binding(get: { store.error != nil }, set: { if !$0 { store.error = nil } })) {
            Button("OK") { store.error = nil }
        } message: { Text(store.error ?? "") }
        .confirmationDialog("Keep changes to \(store.working.name)?", isPresented: Binding(
            get: { store.pending != nil }, set: { if !$0 { store.pending = nil } }
        ), titleVisibility: .visible, presenting: store.pending) { route in
            Button("Save and switch") { if store.save(store.working.name) { store.open(route) } }
                .disabled(store.routing)
            Button("Discard changes", role: .destructive) { store.open(route) }
            Button("Cancel", role: .cancel) {}
        }
    }

    @ViewBuilder func page(_ tab: NextTab) -> some View {
        switch tab {
        case .home: stack($store.homePath) { Home() }
        case .library: stack($store.libraryPath) { LibraryPage() }
        case .explore: stack($store.explorePath) { ExplorePage() }
        case .planner: PlannerPage()
        case .record: RecordPage()
        }
    }

    func stack<Content: View>(_ path: Binding<[Page]>, @ViewBuilder content: () -> Content) -> some View {
        NavigationStack(path: path) {
            content().toolbar(.hidden, for: .navigationBar)
                .navigationDestination(for: Page.self) { page in
                    Group {
                        switch page {
                        case .settings: SettingsPage()
                        case .device: DevicePage()
                        case .stats(let walk): StatisticsPage(walk: walk)
                        case .journey(let id):
                            if let route = store.journey(id) { JourneyPage(journey: route) }
                            else { Header("Route unavailable", back: true); Spacer() }
                        }
                    }
                    .toolbar(.hidden, for: .navigationBar)
                    .background(Ink.surface2.ignoresSafeArea())
                }
        }
    }
}

struct BottomBar: View {
    @Environment(NextStore.self) private var store
    var body: some View {
        HStack(spacing: 0) {
            ForEach(NextTab.allCases, id: \.self) { tab in
                let selected = store.tab == tab
                let record = tab == .record
                Button {
                    UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
                    store.switchTab(tab)
                } label: {
                    VStack(spacing: 3) {
                        if record { recordSymbol }
                        else {
                            Image(systemName: tab.symbol).font(.system(size: 20, weight: selected ? .semibold : .regular))
                                .frame(height: 24)
                        }
                        if record && store.recorder.phase == .running && !selected {
                            TimelineView(.periodic(from: .now, by: 1)) { _ in
                                Text(Fmt.clock(store.recorder.elapsed)).monospacedDigit()
                            }
                        } else { Text(record ? store.recorder.tabTitle : tab.rawValue) }
                    }
                    .lineLimit(1).minimumScaleFactor(0.7)
                    .font(.caption.weight(selected ? .bold : .semibold))
                    .foregroundStyle(record ? Ink.danger : selected ? Color.action : Ink.secondary)
                    .frame(maxWidth: .infinity, minHeight: 57)
                    .overlay(alignment: .top) {
                        if selected { Rectangle().fill(record ? Ink.danger : Ink.amber).frame(width: 54, height: 3) }
                    }
                }
                .accessibilityLabel(tab.rawValue)
                .accessibilityIdentifier("tab." + tab.rawValue)
                .accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
        .padding(.horizontal, 4)
        .background(Ink.page.ignoresSafeArea(edges: .bottom))
        .overlay(alignment: .top) { Divider() }
    }

    var recordSymbol: some View {
        let active = store.recorder.phase == .running
        return ZStack {
            RoundedRectangle(cornerRadius: 7).fill(active ? Ink.danger : Ink.amber.opacity(0.17))
                .overlay(RoundedRectangle(cornerRadius: 7).strokeBorder(Ink.danger.opacity(0.84)))
            if store.recorder.paused { Image(systemName: "pause.fill") }
            else { Circle().fill(active ? .white : Ink.danger).frame(width: 12, height: 12) }
        }.frame(width: 34, height: 23)
    }
}
