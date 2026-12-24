#if os(iOS)
import OBCDomain
import OBCPlanner
import OBCTransport
import SwiftUI

/// Records a ride with the phone: the map, and a drawer with one key that stays in its place from the start to the end.
struct RecordPage: View {
    let planner: PlannerSession
    let stills: RouteStills
    let recorder: RideRecorder
    let isOpen: Bool
    /// The phone is dim, and only the key that unlocks it answers.
    @Binding var isLocked: Bool
    /// Opens the planner for the way ahead of the rider.
    let plan: (PlannerPlan) -> Void
    let openRoutes: () -> Void
    let saved: () -> Void
    @AppStorage("record.activity") private var activity = RouteActivity.touring
    @State private var map = PlannerMapHandle()
    @State private var shot = RecordMap.Shot()
    @State private var follows = true
    @State private var turns = true
    /// The route for the next ride.
    @State private var picked: PlannedRouteRecord?
    /// What the drawer shows in place of the ride or of its start.
    private enum Sheet: Equatable { case way, places(WayPlaces.Need), place(MapPlace), stop(RideStop) }
    @State private var sheet: Sheet?
    @State private var places = WayPlaces()
    @State private var finder = StopFinder()
    @State private var finding: Task<Void, Never>?
    /// The next places of a kind, as they were when the rider asked.
    @State private var listed: [WayPlaces.Ahead] = []
    @State private var chosen: String?
    @State private var stopProblem: String?
    /// Where the ride began. The map knows the names only near the rider, so it is asked at the start.
    @State private var origin: String?
    /// The ride and its name while the rider decides what becomes of it.
    @State private var ending: (ride: RideRecording, name: String)?
    @State private var problem: String?
    @State private var drawer: CGFloat = 0
    /// The map is made when the rider comes here for the first time.
    @State private var wasOpen = false
    @Environment(\.isOnline) private var isOnline

    private enum Stage { case before, riding, paused }
    private var stage: Stage { recorder.ride.map { $0.isPaused ? .paused : .riding } ?? .before }
    private var route: PlannedRouteRecord? { stage == .before ? picked : recorder.route }

    var body: some View {
        ZStack {
            VStack(spacing: 0) {
                // The clock of the phone stands on rust, as on every page.
                Color.clear.frame(height: 0).background { Look.rust.ignoresSafeArea(edges: .top) }
                ZStack(alignment: .bottom) {
                    if wasOpen {
                        RecordMap(source: planner.model.service, isOnline: isOnline, route: line, pins: ends + pins, selected: selected,
                                  ridden: recorder.ride?.points ?? [], isRiding: stage != .before, isOpen: isOpen, isLocked: isLocked, shot: shot, bottom: max(0, drawer - 14), handle: map, follows: $follows, turns: $turns, onTap: tap)
                            .overlay { Look.parchment.opacity(stage == .paused ? 0.42 : 0).allowsHitTesting(false).animation(.arrive, value: stage) }
                    }
                    VStack(spacing: 0) {
                        if stage == .riding { RideNotice(recorder: recorder) }
                        HStack(alignment: .top) {
                            if sheet == nil, let next = stops.first {
                                NextStop(stop: next.stop, meters: next.along - along) { open(next.stop) }.transition(.opacity)
                            }
                            Spacer(minLength: 0)
                            VStack(spacing: 10) {
                                if stage == .before {
                                    IconKey(glyph: .locate, label: "My position", action: locate).transition(.opacity)
                                } else {
                                    IconKey(glyph: .travel, label: "Direction of travel up", style: .key(isOn: follows && turns), action: travel)
                                        .accessibilityAddTraits(follows && turns ? .isSelected : []).transition(.opacity)
                                    // The key that unlocks is in the drawer of the ride.
                                    if sheet != .way {
                                        IconKey(glyph: .route, label: "Change the way", action: openWay).transition(.opacity)
                                        if stage == .riding { IconKey(glyph: .lock, label: "Lock", action: { lock(true) }).transition(.opacity) }
                                    }
                                }
                                NorthKey(map: map)
                            }
                            .opacity(isLocked ? 0 : 1)
                        }
                        .padding(12)
                    }
                    .frame(maxHeight: .infinity, alignment: .top)
                    if isLocked { Color.clear.contentShape(Rectangle()).accessibilityHidden(true) }
                    drawerContent
                        .background { UnevenRoundedRectangle(topLeadingRadius: 16, topTrailingRadius: 16).fill(Look.parchment).shadow(color: .black.opacity(0.16), radius: 11, y: -4) }
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { drawer = $0 }
                }
                .clipped()
            }
            if let ending {
                RideEnd(ride: ending.ride, name: ending.name, stills: stills, problem: problem, save: save, discard: { recorder.discard(); end(); return true }) {
                    withAnimation(.page) { self.ending = nil; problem = nil }
                }
                .transition(.opacity).zIndex(1)
            }
        }
        .modifier(RideLock(isLocked: isLocked))
        .onChange(of: isOpen, initial: true) { if isOpen { wasOpen = true; aim(at: stage == .before ? picked : nil) } }
        .onChange(of: recorder.obstacle) { _, obstacle in if obstacle == nil { aim(at: stage == .before ? picked : nil) } }
        .onChange(of: planner.library.revision) { load() }
        .onAppear { recorder.restore(from: planner.library.store) }
        .onChange(of: recorder.wanted?.id, initial: true) { if let route = recorder.wanted { recorder.wanted = nil; take(route) } }
        .onChange(of: stage == .before) { _, isBefore in sheet = nil; if !isBefore { turns = true; aim(at: nil) } }
        .onChange(of: preview) { _, preview in
            if let preview, let selected { shot = .init(line: preview.part(from: along, past: selected), revision: shot.revision + 1) }
        }
        .onChange(of: recorder.ride?.points.count) {
            if origin == nil, let points = recorder.ride?.points, let first = points.first, points.count < 300 { origin = map.name(near: first.coordinate) }
        }
        .task(id: route?.route) {
            places.forget()
            if let route { await places.find(along: route, model: planner.model) }
        }
        // The eyes are on the road. The end has the haptics of its key.
        .sensoryFeedback(trigger: stage) { _, stage in stage == .before ? nil : .impact(weight: .medium) }
    }

    @ViewBuilder private var drawerContent: some View {
        if recorder.ride != nil, let sheet {
            let length = recorder.way?.line.length ?? 0
            switch sheet {
            case .way:
                let next = WayPlaces.Need.allCases.map { need in (need, ahead(need).first?.meters) }
                WayPanel(next: next, hasWay: recorder.way != nil, routes: routes.nearest(to: map.position), stills: stills, isFollowing: recorder.way != nil,
                         open: open, changeRest: planRest, newRoute: { if let rider { plan(from: rider) } }, pick: pick, openAll: openRoutes, close: close).transition(.drawer)
            case .places(let need):
                StopList(title: need.title(onWay: recorder.route != nil), places: listed, answers: finder.answers, length: length, chosen: $chosen, go: go, close: close).transition(.drawer)
            case .place(let place):
                StopCard(place: place, answer: finder.answers[place.id], length: length, go: go, close: close).transition(.drawer)
            case .stop(let stop):
                let end = stops.first { $0.stop == stop }?.along ?? along
                PlannedStop(stop: stop, meters: end - along, problem: stopProblem, remove: { remove(stop) }, close: close).transition(.drawer)
            }
        } else if sheet == .way {
            RoutePicker(routes: routes.nearest(to: map.position), stills: stills, isFollowing: route != nil, pick: pick, openAll: openRoutes, close: close).transition(.drawer)
        } else if let ride = recorder.ride {
            RidingDrawer(ride: ride, recorder: recorder, stills: stills, isLocked: isLocked, unlock: { lock(false) }, finish: finish)
                .transition(.drawer)
        } else {
            StartDrawer(activity: $activity, route: picked, hasRoutes: !routes.isEmpty, stills: stills, obstacle: recorder.obstacle,
                        choose: { withAnimation(.settle) { sheet = .way } }) { origin = nil; recorder.start(activity, along: picked) }
                .transition(.drawer)
        }
    }

    private func load() {
        let store = planner.library.store, old = picked
        picked = old.flatMap { store.plannedRoute($0.id) }
        // The planner gave the route another type.
        if let picked, picked.activity != old?.activity { activity = picked.activity }
        // The rider changed the way ahead in the planner. The record also changes when the route goes to the device.
        if let old = recorder.route, let new = store.plannedRoute(old.id), new.route != old.route { recorder.follow(new) }
    }
    private var routes: [SavedRoute] { planner.library.routes.filter { $0.line.count > 1 } }
    private func pick(_ saved: SavedRoute?) { take(saved.flatMap { planner.library.store.plannedRoute($0.id) }) }
    private func take(_ route: PlannedRouteRecord?) {
        guard stage == .before else {
            recorder.follow(route)
            return withAnimation(.settle) { sheet = nil }
        }
        withAnimation(.settle) {
            picked = route; sheet = nil
            if let route { activity = route.activity }
        }
        aim(at: route)
    }
    private func aim(at route: PlannedRouteRecord?, asks: Bool = false) { shot = .init(line: route?.route.points.map(\.coordinate), asks: asks, revision: shot.revision + 1) }
    private func lock(_ isOn: Bool) {
        if isOn, sheet != nil { close() }
        withAnimation(.page) { isLocked = isOn }
    }
    private func travel() {
        if follows, turns { map.faceNorth() } else { turns = true; aim(at: nil) }
    }
    private func locate() { recorder.checkAccess(); aim(at: nil, asks: true) }

    // MARK: The way ahead

    private var rider: StopFinder.Rider? {
        guard let ride = recorder.ride, let here = recorder.fix?.coordinate ?? map.position ?? ride.points.last?.coordinate else { return nil }
        return .init(way: recorder.way ?? .none, along: along, here: here, activity: ride.activity)
    }
    /// The way with the place that the rider looks at.
    private var preview: RideWay? {
        switch sheet { case .places, .place: selected.flatMap { finder.answers[$0]?.way }; default: nil }
    }
    private var line: [Coordinate] {
        if stage == .before { return picked?.route.points.map(\.coordinate) ?? [] }
        return (preview ?? recorder.way)?.line.vertices.map(\.coordinate) ?? []
    }
    private var selected: String? {
        switch sheet { case .places: chosen; case .place(let place): place.id; case .stop(let stop): stop.id; case .way, nil: nil }
    }
    private var along: Double { recorder.progress?.along ?? 0 }
    /// The stops that the rider has yet to reach.
    private var stops: [(stop: RideStop, along: Double)] { recorder.way?.stops.filter { $0.along > along } ?? [] }
    private var ends: [PlannerMapPin] {
        guard let points = route?.route.points, points.count > 1 else { return [] }
        let start = PlannerMapPin(id: "start", title: "Start", coordinate: points[0].coordinate, kind: .start)
        let finish = PlannerMapPin(id: "finish", title: "Finish", coordinate: points[points.count - 1].coordinate, kind: .finish)
        // A route that was planned during the ride starts in the middle of it.
        return recorder.ride?.own == nil ? [start, finish] : [finish]
    }
    private var pins: [PlannerMapPin] {
        guard stage != .before else { return [] }
        let stops = stops.map(\.stop.place)
        let places = switch sheet { case .places: listed.map(\.place); case .place(let place): [place]; default: [MapPlace]() }
        func pin(_ place: MapPlace, _ kind: PlannerMapPin.Kind) -> PlannerMapPin {
            .init(id: place.id, title: place.name, coordinate: place.coordinate, category: PlaceCategory.category(for: place), kind: kind)
        }
        return stops.map { pin($0, .detour) } + places.filter { place in !stops.contains { $0.id == place.id } }.map { pin($0, $0.label == nil ? .spot : .place) }
    }
    private func ahead(_ need: WayPlaces.Need) -> [WayPlaces.Ahead] {
        let stops = Set(recorder.way?.stops.map(\.stop.id) ?? [])
        return places.ahead(need, on: recorder.way, along: along, here: rider?.here).filter { !stops.contains($0.id) }
    }

    private func openWay() {
        withAnimation(.settle) { sheet = .way }
        Task {
            if let route = recorder.route { if places.isPartial { await places.find(along: route, model: planner.model) } }
            else if let here = rider?.here { await places.find(near: here, model: planner.model) }
        }
    }
    private func close() {
        finding?.cancel()
        if preview != nil { aim(at: nil) }
        withAnimation(.settle) { sheet = nil }
    }
    private func open(_ need: WayPlaces.Need) {
        listed = Array(ahead(need).prefix(StopList.count))
        // The first one that is not closed.
        chosen = (listed.first { PlaceFacts($0.place).hours?.state().isOpen != false } ?? listed.first)?.id
        find(listed.map(\.place))
        withAnimation(.settle) { sheet = .places(need) }
    }
    private func open(_ place: MapPlace) {
        find([place])
        withAnimation(.settle) { sheet = .place(place) }
        Task { if let known = await planner.model.details(of: place), sheet == .place(place) { withAnimation(.arrive) { sheet = .place(known) } } }
    }
    private func open(_ stop: RideStop) {
        stopProblem = nil
        withAnimation(.settle) { sheet = .stop(stop) }
    }
    private func find(_ places: [MapPlace]) {
        guard let rider else { return }
        finding?.cancel()
        finding = Task { await finder.find(places, for: rider, model: planner.model) }
    }
    private func tap(_ touched: RecordMap.Touched) {
        guard !isLocked else { return }
        switch touched {
        case .pin(let id):
            if let stop = stops.first(where: { $0.stop.id == id })?.stop { open(stop) }
            else if listed.contains(where: { $0.id == id }) { withAnimation(.arrive) { chosen = id } }
        case .place(let place): open(place)
        case .spot(let at): open(MapPlace(id: UUID().uuidString, name: map.name(near: at).map { "Near \($0)" } ?? PlannerModel.mapPointName, coordinate: at))
        }
    }

    private func go(to place: MapPlace) {
        guard let rider, let way = preview else { return }
        if way.meets(rider.way, at: rider.along) { return take(way) }
        // The rider went past the place where that way leaves the route.
        finding = Task {
            await finder.find([place], for: rider, model: planner.model)
            if !Task.isCancelled, let way = finder.answers[place.id]?.way { take(way) }
        }
    }
    private func remove(_ stop: RideStop) {
        guard let rider else { return }
        let (way, others) = rider.way.without(stop, along: rider.along)
        guard !others.isEmpty else { return take(way) }
        finding = Task {
            do { take(try await StopFinder.visit(others, on: way, for: rider, model: planner.model)) }
            catch { withAnimation(.arrive) { stopProblem = "The new way needs a connection" } }
        }
    }
    private func take(_ way: RideWay) {
        recorder.take(way)
        turns = true; aim(at: nil)
        withAnimation(.settle) { sheet = nil }
    }
    private func planRest() {
        guard let rider else { return }
        plan(from: rider, .rest(of: recorder.route, on: rider.way, along: rider.along, here: rider.here, activity: rider.activity))
    }
    private func plan(from rider: StopFinder.Rider, _ rest: PlannerPlan? = nil) {
        sheet = nil
        plan(rest ?? .from(rider.here, activity: rider.activity))
    }

    private func finish() {
        guard let ride = recorder.ride else { return }
        // A ride that went nowhere leaves nothing to save.
        guard ride.points.count > 1 else { recorder.discard(); return end() }
        let name = ride.name(route: recorder.route.flatMap { $0.summary.name.isEmpty ? nil : $0.summary.name }, from: origin, to: ride.points.last.flatMap { map.name(near: $0.coordinate) })
        withAnimation(.page) { ending = (ride, name) }
    }
    private func save(named name: String) -> Bool {
        do { try recorder.save(named: name, in: planner.library.store) } catch {
            withAnimation(.arrive) { problem = "The ride could not be saved. Make room on your phone and try again." }
            return false
        }
        planner.library.changed()
        end(); saved()
        return true
    }
    private func end() {
        withAnimation(.page) { ending = nil; picked = nil; problem = nil }
        aim(at: nil)
    }
}

/// What the rider has to know on the way. It comes down from the top edge, and on a good way it is not there.
private struct RideNotice: View {
    let recorder: RideRecorder

    var body: some View {
        TimelineView(.periodic(from: .now, by: 1)) { time in
            let words = recorder.hasSignal(time.date) ? recorder.progress?.off.map { "\(LookNumber.off($0)) the route" } : "No GPS signal"
            ZStack {
                if let words {
                    Text(words).font(.look(20, .bold)).foregroundStyle(Look.cream).padding(.bottom, 4)
                        .frame(maxWidth: .infinity, alignment: .leading).frame(height: 44).padding(.horizontal, Look.edge)
                        .background(Look.rust).transition(.move(edge: .top))
                }
            }
            .animation(.arrive, value: words)
        }
    }
}

/// Leads to the settings of the phone, where the rider allows the location.
struct SettingsKey: View {
    @Environment(\.openURL) private var openURL
    var body: some View { RideKey(name: "Settings") { if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) } } }
}

/// The key that starts the ride, stops it for a while and ends it.
struct RideKey: View {
    static let height: CGFloat = 66, ledge: CGFloat = 3
    let name: String
    var tone = KeyStyle.Tone.amber
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(name).font(.look(20, .bold)).lineLimit(1).minimumScaleFactor(0.7).contentTransition(.opacity)
                .padding(.horizontal, 8).frame(width: 106, height: Self.height)
        }
        .buttonStyle(.key(tone, ledge: Self.ledge)).padding(.bottom, Self.ledge)
    }
}
#endif
