#if os(iOS)
import OBCDomain
import OBCPlanner
import OBCTransport
import SwiftUI

/// The app: five pages over one bar of tabs. All pages stay, so each is as the rider left it.
public struct Shell: View {
    enum Page: Int, CaseIterable {
        case home, planner, record, routes, explore
        var name: String { switch self { case .home: "Home"; case .planner: "Planner"; case .record: "Record"; case .routes: "Routes"; case .explore: "Explore" } }
    }

    @State private var page: Page
    @State private var homeDetail: HomePage.Detail?
    @State private var homeRoute: RouteID?
    @State private var trail: TrailOpening?
    @State private var isTrailLoading = false
    @State private var stills: RouteStills
    @State private var planner: PlannerSession
    @State private var reachability: ReachabilityStore
    @State private var recorder = RideRecorder()
    @State private var explore = ExploreModel()
    @State private var routes = RoutesModel()
    /// The planner of the way ahead during a ride. It lies over the plan of the rider, which stays as it is.
    @State private var ridePlan: PlannerSession?
    private let device: DeviceSession
    @State private var maps: OfflineMaps
    /// The ride is locked: dim, and deaf to touches.
    @State private var isLocked = false
    @Environment(\.accessibilityReduceMotion) private var isStill
    @Environment(\.scenePhase) private var scenePhase

    public init(source: any PlannerDataSource, library: any LibraryStore, maps: OfflineMapStore, device: DeviceSession, reachability: any NetworkReachability) {
        // A ride that ran when iOS closed the app waits on its page.
        var first = FileManager.default.fileExists(atPath: RideLog.phone.file.path) ? Page.record : .home
#if DEBUG
        if let page = Page.allCases.first(where: { $0.name == UserDefaults.standard.string(forKey: "page") }) { first = page }
#endif
        _page = State(initialValue: first)
        self.device = device
        _maps = State(initialValue: OfflineMaps(store: maps))
        _planner = State(initialValue: PlannerSession(source: source, library: Library(library)))
        _stills = State(initialValue: RouteStills(source: source))
        _reachability = State(initialValue: ReachabilityStore(reachability))
    }

    public var body: some View {
        VStack(spacing: 0) {
            ZStack {
                ForEach(Page.allCases, id: \.self) { item in
                    let isOpen = item == page, side: CGFloat = item.rawValue < page.rawValue ? -14 : 14
                    content(item)
                        .background { ground }
                        // A map with opacity 0 stops drawing, and what it loads meanwhile never shows. So the
                        // pages with a map stay faint, and the open page covers them.
                        .opacity(isOpen ? 1 : item == .home ? 0 : 0.01)
                        .zIndex(isOpen ? 1 : 0)
                        // A page comes from the side of its tab.
                        .offset(x: isOpen || isStill ? 0 : side)
                        .allowsHitTesting(isOpen)
                        .unread(!isOpen)
                }
            }
            .background { ground }
            .overlay(alignment: .bottom) {
                ZStack { if let words = planner.library.notice { NoticeBar(words: words, canUndo: planner.library.deleted != nil, library: planner.library).id(planner.library.revision).transition(.opacity.combined(with: .offset(y: 14))) } }
                    .animation(.settle, value: planner.library.revision)
            }
            TabBar(page: page, ride: recorder.ride, isLocked: isLocked, open: open).allowsHitTesting(!isLocked).unread(isLocked)
        }
        .background(Look.parchment.ignoresSafeArea())
        .unread(trail != nil)
        .overlay {
            if let trail { TrailViewPage(trail, isLoading: $isTrailLoading) { withAnimation(.page) { self.trail = nil } }.transition(.opacity) }
        }
        .environment(\.openTrailView) { trail in withAnimation(.page) { self.trail = trail } }
        .ignoresSafeArea(.keyboard)
        .dynamicTypeSize(...DynamicTypeSize.xxLarge)
        .environment(\.isOnline, reachability.isOnline)
        .environment(device).environment(maps)
        .task {
            reachability.start()
            maps.wake()
            device.onLibraryChange { planner.library.changed() }
            device.start()
        }
        .task(id: Trials.shared.filling) { await planner.library.fill(Trials.shared.filling) }
        .onChange(of: scenePhase) {
            device.scenePhaseChanged(to: scenePhase)
            if scenePhase == .active { maps.wake() }
        }
        .onChange(of: planner.library.revision) { device.routes.libraryChanged() }
        .onChange(of: recorder.ride == nil) { ridePlan = nil }
        .onChange(of: staysOn) { UIApplication.shared.isIdleTimerDisabled = staysOn }
        .onOpenURL { url in
            if url.isFileURL {
                // The rider comes from another app, so nothing of this one stays in the way.
                trail = nil; isLocked = false; go(.routes)
                Task { await routes.add(url, to: planner.library, with: planner.model.service) }
                return
            }
            guard PairingModel.accepts(url), !isLocked else { return }
            trail = nil; homeDetail = .device; homeRoute = nil; go(.home)
            if device.name == nil { device.pairing.start() }
        }
    }

    /// A phone on the handlebar stays on. A locked one would end a transfer, a download, and the first start of TrailView, which takes minutes.
    private var staysOn: Bool { device.isBusy || maps.isLoading || isTrailLoading || page == .record && recorder.ride?.isPaused == false }

    /// Rust behind the bar: while the page changes, both bars are half clear.
    private var ground: some View {
        VStack(spacing: 0) {
            Color.clear.frame(height: PageBar.height).background(Look.rust.ignoresSafeArea(edges: .top))
            Look.parchment
        }
    }

    /// A tap on the open tab leads back to its first page.
    private func open(_ next: Page) {
        guard next == page else { return go(next) }
        withAnimation(.page) {
            switch next {
            case .home: homeDetail = nil; homeRoute = nil
            case .explore: if explore.steps.isEmpty { explore.close() } else { explore.steps = [] }
            case .routes: routes.home()
            case .planner, .record: break
            }
        }
    }

    @ViewBuilder private func content(_ page: Page) -> some View {
        switch page {
        case .home:
            HomePage(planner: planner, stills: stills, detail: $homeDetail, route: $homeRoute, isRiding: recorder.ride != nil, go: ride, openPlanner: openPlanner, openRoutes: openRoutes)
        case .planner:
            ZStack {
                PlannerView(session: planner).unread(ridePlan != nil)
                if let ridePlan { PlannerView(session: ridePlan).id(ObjectIdentifier(ridePlan)).background { ground }.transition(.opacity) }
            }
        case .record: RecordPage(planner: planner, stills: stills, recorder: recorder, isOpen: self.page == .record, isLocked: $isLocked, plan: plan, openRoutes: openRoutes) { homeDetail = nil; homeRoute = nil; go(.home) }
        case .routes:
            RoutesPage(model: routes, planner: planner, stills: stills, isRiding: recorder.ride != nil, go: ride, openPlanner: openPlanner, openRecord: { go(.record) }, openExplore: { go(.explore) })
        case .explore: ExplorePage(model: explore, planner: planner, stills: stills, isOpen: self.page == .explore, isRiding: recorder.ride != nil, go: ride, openPlanner: openPlanner) { routes.part = .planned; routes.steps = [.route($0)]; go(.routes) }
        }
    }
    private func go(_ next: Page) { withAnimation(.page) { page = next; planner.library.forgetDeleted() } }
    private func openPlanner() { ridePlan = nil; go(.planner) }
    private func openRoutes() { routes.part = .planned; routes.steps = []; go(.routes) }
    /// Takes a route to the page that records. The ride starts there, with its own key.
    private func ride(_ route: PlannedRouteRecord) { recorder.wanted = route; go(.record) }
    private func plan(_ plan: PlannerPlan) {
        ridePlan = PlannerSession(plan, beside: planner) { route in
            if let route { recorder.follow(own: route) }
            go(.record)
            withAnimation(.page) { ridePlan = nil }
        }
        go(.planner)
    }
}

/// The tabs. The open one is a folder tab that hangs from its page, and it slides to the next one.
private struct TabBar: View {
    let page: Shell.Page
    let ride: RideRecording?
    let isLocked: Bool
    let open: (Shell.Page) -> Void
    @Namespace private var bar

    var body: some View {
        HStack(spacing: 0) {
            ForEach(Shell.Page.allCases, id: \.self) { item in
                Button { open(item) } label: {
                    Group {
                        if item == .home {
                            Image("Signpost", bundle: .module).resizable().scaledToFit().frame(width: 27, height: 27)
                                .padding(4).background(Look.parchment, in: RoundedRectangle(cornerRadius: 7))
                        } else if item == .record, let ride {
                            RideClock(ride: ride, isOpen: page == item)
                        } else {
                            ZStack {
                                // The bold name keeps its place, so nothing moves when the tab changes.
                                Text(item.name).font(.look(17, .bold)).foregroundStyle(Look.ink).opacity(page == item ? 1 : 0)
                                Text(item.name).font(.look(17)).foregroundStyle(Look.cream).opacity(page == item ? 0 : 1)
                            }
                        }
                    }
                    .opacity(isLocked && page != item ? 0.35 : 1)
                    // The signpost leaves its room to the time of a ride.
                    .frame(maxWidth: item == .home ? 58 : .infinity).frame(height: 46)
                    .background {
                        if page == item {
                            UnevenRoundedRectangle(bottomLeadingRadius: Look.radius, bottomTrailingRadius: Look.radius).fill(Look.parchment)
                                .matchedGeometryEffect(id: "tab", in: bar)
                        }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(TabPress())
                .accessibilityLabel(item.name).accessibilityAddTraits(page == item ? .isSelected : [])
                .accessibilityIdentifier("tab.\(item.name)")
            }
        }
        .padding(.horizontal, 6).padding(.bottom, 4)
        .background(Look.rust.ignoresSafeArea(edges: .bottom))
    }
}

private struct TabPress: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.opacity(configuration.isPressed ? 0.6 : 1).animation(configuration.isPressed ? .press : .arrive, value: configuration.isPressed)
    }
}

/// What was deleted, with the key that brings it back, or what went wrong with a file. It goes by itself.
private struct NoticeBar: View {
    let words: String
    let canUndo: Bool
    let library: Library
    @Environment(\.accessibilityVoiceOverEnabled) private var isRead

    var body: some View {
        HStack(spacing: 12) {
            Text(words).font(.look(16, .semibold)).foregroundStyle(Look.ink).lineLimit(2).frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
            if canUndo {
                Button { withAnimation(.settle) { library.undoDelete() } } label: { Text("Undo").font(.look(16, .bold)).padding(.horizontal, 18).frame(height: 44) }.buttonStyle(.key())
            }
        }
        .padding(.leading, 14).padding(8).floatPanel().padding(12)
        .task {
            guard (try? await Task.sleep(for: .seconds(isRead ? 60 : 8))) != nil else { return }
            withAnimation(.arrive) { library.forgetDeleted() }
        }
    }
}

/// The rust bar of a page with a name.
struct PageBar: View {
    static let height: CGFloat = 59
    let title: String
    /// Leads back to the page that opened this one.
    var back: (() -> Void)?

    var body: some View {
        HStack(spacing: 0) {
            if let back {
                Button(action: back) { Icon(.back, 22).frame(width: 44, height: 46).contentShape(Rectangle()) }
                    .buttonStyle(QuietPress()).accessibilityLabel("Back").padding(.leading, -11)
            }
            Text(title).font(.look(24, .bold)).lineLimit(1).minimumScaleFactor(0.7).accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
        }
        .foregroundStyle(Look.cream)
        .padding(.horizontal, Look.edge).padding(.bottom, 5).frame(height: Self.height)
        .background(Look.rust.ignoresSafeArea(edges: .top))
    }
}
#endif
