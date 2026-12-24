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
    @State private var trail: TrailOpening?
    @State private var isTrailLoading = false
    @State private var stills: RouteStills
    @State private var planner: PlannerSession
    @State private var reachability: ReachabilityStore
    @State private var recorder = RideRecorder()
    /// The planner of the way ahead during a ride. It lies over the plan of the rider, which stays as it is.
    @State private var ridePlan: PlannerSession?
    private let device: DeviceSession
    /// The ride is locked: dim, and deaf to touches.
    @State private var isLocked = false
    @Environment(\.accessibilityReduceMotion) private var isStill
    @Environment(\.scenePhase) private var scenePhase

    public init(source: any PlannerDataSource, library: any LibraryStore, device: DeviceSession, reachability: any NetworkReachability) {
        // A ride that ran when iOS closed the app waits on its page.
        _page = State(initialValue: FileManager.default.fileExists(atPath: RideLog.phone.file.path) ? .record : .home)
        self.device = device
        _planner = State(initialValue: PlannerSession(source: source, library: library))
        _stills = State(initialValue: RouteStills(source: source))
        _reachability = State(initialValue: ReachabilityStore(reachability))
    }

    public var body: some View {
        VStack(spacing: 0) {
            ZStack {
                ForEach(Page.allCases, id: \.self) { item in
                    content(item)
                        .background { ground }
                        // A map with opacity 0 stops drawing, and what it loads meanwhile never shows. So the
                        // two pages with a map stay faint, and the open page covers them.
                        .opacity(item == page ? 1 : [.planner, .record].contains(item) ? 0.01 : 0)
                        .zIndex(item == page ? 1 : 0)
                        // A page comes from the side of its tab.
                        .offset(x: item == page || isStill ? 0 : item.rawValue < page.rawValue ? -14 : 14)
                        .allowsHitTesting(item == page)
                        .accessibilityHidden(item != page)
                }
            }
            .background { ground }
            TabBar(page: page, ride: recorder.ride, isLocked: isLocked) { if $0 == .home, page == .home { withAnimation(.page) { homeDetail = nil } }; go($0) }.allowsHitTesting(!isLocked).accessibilityHidden(isLocked)
        }
        .background(Look.parchment.ignoresSafeArea())
        .accessibilityHidden(trail != nil)
        .overlay {
            if let trail { TrailViewPage(trail, isLoading: $isTrailLoading) { withAnimation(.page) { self.trail = nil } }.transition(.opacity) }
        }
        .environment(\.openTrailView) { trail in withAnimation(.page) { self.trail = trail } }
        .ignoresSafeArea(.keyboard)
        .dynamicTypeSize(...DynamicTypeSize.xxLarge)
        .environment(\.isOnline, reachability.isOnline)
        .environment(device)
        .task {
            reachability.start()
            device.onLibraryChange { planner.libraryChanged() }
            device.start()
        }
        .onChange(of: scenePhase) { device.scenePhaseChanged(to: scenePhase) }
        .onChange(of: planner.libraryRevision) { device.routes.libraryChanged() }
        .onChange(of: recorder.ride == nil) { ridePlan = nil }
        .onChange(of: staysOn) { UIApplication.shared.isIdleTimerDisabled = staysOn }
        .onOpenURL { url in
            guard PairingModel.accepts(url), !isLocked else { return }
            trail = nil; homeDetail = .device; go(.home)
            if device.name == nil { device.pairing.start() }
        }
    }

    /// A phone on the handlebar stays on. A locked one would end a transfer, and the first start of TrailView, which takes minutes.
    private var staysOn: Bool { device.isBusy || isTrailLoading || page == .record && recorder.ride?.isPaused == false }

    /// Rust behind the bar: while the page changes, both bars are half clear.
    private var ground: some View {
        VStack(spacing: 0) {
            Color.clear.frame(height: PageBar.height).background(Look.rust.ignoresSafeArea(edges: .top))
            Look.parchment
        }
    }

    @ViewBuilder private func content(_ page: Page) -> some View {
        switch page {
        case .home: HomePage(planner: planner, stills: stills, detail: $homeDetail) { ridePlan = nil; go(.planner) }
        case .planner:
            ZStack {
                PlannerView(session: planner).accessibilityHidden(ridePlan != nil)
                if let ridePlan { PlannerView(session: ridePlan).id(ObjectIdentifier(ridePlan)).background { ground }.transition(.opacity) }
            }
        case .record: RecordPage(planner: planner, stills: stills, recorder: recorder, isOpen: self.page == .record, isLocked: $isLocked, plan: plan) { homeDetail = nil; go(.home) }
        case .routes: LaterPage(name: "Routes", text: "Your routes and your rides.")
        case .explore: LaterPage(name: "Explore", text: "Signed routes near you.")
        }
    }
    private func go(_ next: Page) { withAnimation(.page) { page = next } }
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

/// A page that is not there yet.
struct LaterPage: View {
    let name: String
    let text: String
    var back: (() -> Void)?
    var body: some View {
        VStack(spacing: 0) {
            PageBar(title: name, back: back)
            VStack(spacing: 6) {
                Text("Comes later").font(.look(20, .bold)).foregroundStyle(Look.ink)
                Text(text).font(.look(16)).foregroundStyle(Look.inkSoft).multilineTextAlignment(.center)
            }
            .padding(.horizontal, 40).frame(maxWidth: .infinity, maxHeight: .infinity)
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
            Text(title).font(.look(24, .bold)).accessibilityAddTraits(.isHeader)
            Spacer(minLength: 0)
        }
        .foregroundStyle(Look.cream)
        .padding(.horizontal, Look.edge).padding(.bottom, 5).frame(height: Self.height)
        .background(Look.rust.ignoresSafeArea(edges: .top))
    }
}
#endif
