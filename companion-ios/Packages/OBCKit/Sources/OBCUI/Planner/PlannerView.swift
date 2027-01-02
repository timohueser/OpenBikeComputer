#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// The planner: the bar, the map with its keys, and the drawer.
struct PlannerView: View {
    let session: PlannerSession
    private enum Panel { case places, layers, menu }
    @State private var panel: Panel?
    /// How far the keyboard reaches over the bottom edge of this page.
    @State private var keyboard: CGFloat = 0
    @State private var bottomEdge: CGFloat = 0
    @Environment(\.isOnline) private var isOnline

    var body: some View {
        VStack(spacing: 0) {
            PlannerBar(session: session, isMenuOpen: Binding { panel == .menu } set: { panel = $0 ? .menu : nil })
                .zIndex(1)
            GeometryReader { area in
                ZStack(alignment: .bottom) {
                    ZStack(alignment: .bottom) {
                        PlanMap(session: session) { panel = nil }
                        // On a phone on its side, the map keys are higher than the map. They give way, not the drawer.
                        // The drawer slides over the map keys. An open panel lies beside them, the menu over them.
                        mapKeys.frame(minHeight: 0, maxHeight: .infinity, alignment: .top).frame(maxWidth: .infinity, alignment: .trailing).zIndex(panel == nil ? 0 : 1)
                        if session.search.isViewOld { viewKey.padding(.top, 14 + top).frame(maxHeight: .infinity, alignment: .top).transition(.panel(.top)) }
                        let lift = lift(in: area.size.height)
                        VStack(spacing: 0) {
                            lowKeys.fadesOut(session.isUp || lift > 0).padding(.bottom, 10)
                            PlannerDrawer(session: session, room: area.size.height, covered: isRenamingPoint ? keyboard - lift : 0)
                            Look.parchment.frame(height: lift)
                        }
                        .frame(height: area.size.height, alignment: .bottom)
                        if let panel { panelLayer(panel).zIndex(panel == .menu ? 2 : 0) }
                    }
                    .accessibilityHidden(session.search.isListing)
                    if case .list(let slot) = session.search.stage {
                        SearchPage(session: session, slot: slot).safeAreaPadding(.bottom, keyboard).padding(.top, SlotRow.height)
                            .transition(.opacity.combined(with: .offset(y: -18)).animation(.arrive)).zIndex(1)
                    }
                    if session.search.isOn {
                        SlotRow(search: session.search).geometryGroup().frame(maxHeight: .infinity, alignment: .top).transition(.offset(y: -SlotRow.height)).zIndex(2)
                    }
                }
                .frame(width: area.size.width, height: area.size.height)
                .clipped()
            }
        }
        .task(id: session.model.routingRevision) { await session.calculate() }
        .task(id: session.model.release?.id) { await session.model.loadActivities() }
        .onChange(of: session.model.activity, initial: true) { _, activity in withAnimation(.arrive) { session.layers.follow(activity) } }
        .onChange(of: panel) { session.rename() }
        .onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).maxY } action: { bottomEdge = $0 }
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillChangeFrameNotification)) { note in
            guard let frame = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
            withAnimation(.settle) { keyboard = max(0, bottomEdge - frame.minY) }
        }
    }

    private var isRenamingPoint: Bool { if case .point = session.renaming { true } else { false } }
    /// The drawer goes up with the keyboard as far as there is room, so the name stays in sight.
    private func lift(in room: CGFloat) -> CGFloat {
        guard isRenamingPoint else { return 0 }
        let height = session.drawer == .full ? min(PlannerDrawer.full, room - 6) : session.restingHeight
        return max(0, min(keyboard, room - 6 - height))
    }

    private var mapKeys: some View {
        VStack(spacing: 10) {
            VStack(spacing: -1) {
                placesKey
                IconKey(glyph: .layers, label: "Layers", style: .key(.plain, .centre, isOn: panel == .layers)) { toggle(.layers) }
                IconKey(glyph: .binoculars, label: "TrailView", style: .key(.plain, .bottom, isOn: session.isAiming)) {
                    withAnimation(.arrive) { panel = nil; session.show(nil); session.isAiming.toggle() }
                }
                .disabled(!isOnline)
            }
            VStack(spacing: -1) {
                IconKey(glyph: .fit, label: "Show the whole route", style: .key(.plain, .top)) { session.fit() }
                    .disabled(!session.model.hasRoute)
                IconKey(glyph: .locate, label: "My position", style: .key(.plain, .bottom)) { session.map.locate() }
            }
            .fadesOut(session.isUp)
            NorthKey(map: session.map).fadesOut(session.isUp)
        }
        .padding(.top, 12 + top).padding(.trailing, 12)
    }
    /// The key shows the highlighted kind, as the map does.
    private var placesKey: some View {
        let lit = session.layers.lit
        return Button { toggle(.places) } label: {
            ZStack {
                if let lit { PlaceDisc(kind: lit).id(lit).transition(.scale(scale: 0.6).combined(with: .opacity)) }
                else { Icon(.place, 21).transition(.opacity) }
            }
            .frame(width: 44, height: 44)
        }
        .buttonStyle(.key(.plain, .top, isOn: panel == .places)).animation(.arrive, value: lit)
        .accessibilityLabel("Highlight places").accessibilityValue(lit?.title ?? "")
    }
    /// The slots of the search cover this much of the map.
    private var top: CGFloat { session.search.isOn ? SlotRow.height : 0 }

    /// The view that was searched is not the one that shows any more.
    private var viewKey: some View {
        Button { withAnimation(.settle) { session.search.again() } } label: {
            HStack(spacing: 7) { Icon(.search, 17); Text("Search here").font(.look(15, .semibold)) }.padding(.horizontal, 14).frame(height: 38)
        }
        .buttonStyle(.key())
    }

    private var lowKeys: some View {
        let model = session.model
        return HStack(alignment: .bottom, spacing: 8) {
            HStack(spacing: -1) {
                IconKey(glyph: .undo, label: "Undo", style: .key(.plain, .leading)) { withAnimation(.settle) { model.undo() } }.disabled(!model.canUndo)
                IconKey(glyph: .redo, label: "Redo", style: .key(.plain, .trailing)) { withAnimation(.settle) { model.redo() } }.disabled(!model.canRedo)
            }
            Button { session.map.showCredits() } label: {
                Text("© OpenStreetMap").font(.look(11)).foregroundStyle(Look.ink.opacity(0.7))
                    .padding(.horizontal, 4).padding(.vertical, 1).background(Look.parchment.opacity(0.75), in: RoundedRectangle(cornerRadius: 3))
                    .frame(height: 24).contentShape(Rectangle())
            }
            .buttonStyle(QuietPress())
            Spacer(minLength: 0)
            if let look { lookKey(look).transition(.scale(scale: 0.9, anchor: .bottomTrailing).combined(with: .opacity).animation(.arrive)) }
        }
        .padding(.horizontal, 12)
        .overlay(alignment: .top) {
            if let note = session.isAiming ? "Tap the map where you want to look around" : session.note {
                Text(note).font(.look(15, .semibold)).foregroundStyle(Look.ink).multilineTextAlignment(.center)
                    .padding(.horizontal, 14).padding(.vertical, 10).floatPanel()
                    .fixedSize(horizontal: false, vertical: true).frame(maxWidth: 300).offset(y: -56)
                    .transition(.opacity.combined(with: .offset(y: 8)))
            }
        }
        .animation(.arrive, value: session.note).animation(.arrive, value: session.isAiming)
    }

    /// What the key over the drawer brings: the other content of the half-open drawer, or the whole route again.
    private enum LookKey { case points, profile, whole }
    private var look: LookKey? {
        guard session.model.hasRoute, session.drawer == .half, !session.showsCard, !session.search.isOn else { return nil }
        return session.looksCloser ? .whole : session.half == .profile ? .points : .profile
    }
    private func lookKey(_ look: LookKey) -> some View {
        Button {
            withAnimation(.settle) {
                switch look {
                case .points: session.half = .points
                case .profile: session.half = .profile; session.show(nil)
                case .whole: session.showWhole()
                }
            }
        } label: {
            HStack(spacing: 7) {
                switch look {
                case .points: Icon(.points, 20); Text("Points")
                case .profile: RidgeMark(line: session.model.routeLine).frame(width: 26, height: 18); Text("Profile")
                case .whole: Icon(.close, 17); Text("All")
                }
            }
            .font(.look(16, .semibold)).frame(width: 106, height: 44)
        }
        .buttonStyle(.key())
    }

    private func toggle(_ next: Panel) { withAnimation(.arrive) { panel = panel == next ? nil : next; session.isAiming = false } }

    /// The open panel, and a ground under it that closes it.
    private func panelLayer(_ panel: Panel) -> some View {
        Color.clear.contentShape(Rectangle())
            .onTapGesture { withAnimation(.arrive) { self.panel = nil } }
            .overlay(alignment: .topTrailing) {
                Group {
                    switch panel {
                    case .places: PlacesPanel(layers: session.layers).padding(.trailing, 64).padding(.bottom, 12).transition(.panel(.topTrailing))
                    case .layers: LayersPanel(layers: session.layers).padding(.top, 43).padding(.trailing, 64).transition(.panel(.topTrailing))
                    case .menu: PlanMenu(session: session) { withAnimation(.arrive) { self.panel = nil } }.padding(.trailing, Look.edge).padding(.top, -4).transition(.panel(.topTrailing))
                    }
                }
                .padding(.top, 12 + (panel == .menu ? 0 : top))
            }
    }
}

private extension View {
    /// Gone for the eye, the finger and VoiceOver, with its place kept.
    func fadesOut(_ isGone: Bool) -> some View { opacity(isGone ? 0 : 1).accessibilityHidden(isGone) }
}

/// The small shape of the heights of the route.
private struct RidgeMark: View {
    let line: MeasuredLine
    var body: some View {
        Canvas { context, size in
            let heights = line.elevationProfile(count: 30)
            guard let low = heights.min(), let high = heights.max() else { return }
            let span = max(200, high - low)
            var ridge = Path()
            ridge.addLines(heights.enumerated().map { CGPoint(x: CGFloat($0) / 29 * size.width, y: size.height - 2 - CGFloat(($1 - low) / span) * (size.height - 5)) })
            var ground = ridge
            ground.addLine(to: CGPoint(x: size.width, y: size.height)); ground.addLine(to: CGPoint(x: 0, y: size.height)); ground.closeSubpath()
            context.fill(ground, with: .color(Look.route.opacity(0.2)))
            context.stroke(ridge, with: .color(Look.route), style: StrokeStyle(lineWidth: 2, lineJoin: .round))
        }
        .accessibilityHidden(true)
    }
}

/// The map of the plan. It is a view of its own, so a finger on the marker moves only its mark.
private struct PlanMap: View {
    let session: PlannerSession
    let onTouch: () -> Void
    @Environment(\.isOnline) private var isOnline
    @Environment(\.openTrailView) private var openTrailView

    var body: some View {
        let model = session.model, layers = session.layers
        MapCanvas(
            coordinates: model.geometry, pins: pins, selectedID: selectedID,
            cursor: session.marker.flatMap { model.routeLine.length > 0 ? model.routeLine.coordinate(at: $0) : nil },
            topInset: session.search.isOn ? SlotRow.height : 0, bottomInset: session.restingHeight, fitRevision: session.fitRevision,
            onSelect: select,
            onMapPoint: { coordinate in
                onTouch(); session.marker = nil
                if !look(at: coordinate) { withAnimation(.settle) { session.tapMap(coordinate) } }
            },
            onDrag: { id, coordinate in session.drag(id, to: coordinate) },
            network: layers.network,
            source: model.service, isOnline: isOnline, highlighted: layers.lit,
            onPlace: { place in session.marker = nil; if !look(at: place.coordinate) { withAnimation(.settle) { session.show(.place(place)) } } },
            strokes: strokes, focus: session.focus, handle: session.map)
    }

    private var pins: [PlannerMapPin] {
        let model = session.model
        var pins = model.points.map { point -> PlannerMapPin in
            var pin = PlannerMapPin(id: point.id, title: point.place.name, coordinate: point.place.coordinate, isDraggable: true)
            switch model.face(of: point) {
            case .start: pin.kind = .start
            case .finish: pin.kind = .finish
            case .stop(let number): pin.kind = .stop; pin.number = number
            case .shape, .marker: pin.kind = .shape
            }
            return pin
        }
        pins += model.markers.map { .init(id: $0.id, title: $0.place.name, coordinate: $0.place.coordinate, kind: .marker) }
        var places = session.search.found.map { $0.change?.places ?? $0.rows.map(\.place) } ?? []
        if case .place(let place) = session.card, !places.contains(where: { $0.id == place.id }) { places.append(place) }
        let known = Set(pins.map(\.id))
        pins += places.filter { !known.contains($0.id) }
            .map { .init(id: $0.id, title: $0.name, coordinate: $0.coordinate, icon: $0.icon, kind: .place) }
        if case .spot(let place) = session.card { pins.append(.init(id: place.id, title: place.name, coordinate: place.coordinate, kind: .spot)) }
        return pins
    }
    private var selectedID: String? {
        switch session.card {
        case .point(let id): id
        case .place(let place), .spot(let place): place.id
        case nil: nil
        }
    }
    /// The tap after the binoculars opens TrailView, whatever it hits.
    private func look(at coordinate: Coordinate) -> Bool {
        guard session.isAiming else { return false }
        session.isAiming = false
        openTrailView(.init(line: session.model.routeLine, place: coordinate, metersPerPoint: session.map.metersPerPoint(at: coordinate)))
        return true
    }
    private func select(_ id: String) {
        onTouch(); session.marker = nil
        if let pin = pins.first(where: { $0.id == id }), look(at: pin.coordinate) { return }
        withAnimation(.settle) {
            if (session.model.points + session.model.markers).contains(where: { $0.id == id }) { session.show(.point(id)) }
            else if let row = session.search.found?.rows.first(where: { $0.id == id }) { session.show(.place(row.place)) }
        }
    }

    /// The whole line, or a quiet line with the chosen surface or part in the colour of the route.
    private var strokes: [MapStroke]? {
        let model = session.model
        let bright: [[Coordinate]]
        if let stretches = session.search.stretch.map({ [$0] }) ?? session.search.found?.stretches, !stretches.isEmpty {
            bright = stretches.map { model.line(from: $0.from * 1000, to: $0.to * 1000) }
        } else if let surface = session.litSurface { bright = model.lines(on: surface) }
        else if let part = session.markedWindow {
            bright = [model.line(from: part.lowerBound, to: part.upperBound)]
        } else { return nil }
        return [MapStroke(coordinates: model.geometry, color: Look.routeOff)]
            + bright.map { MapStroke(coordinates: $0, color: Look.route, isCased: false) }
    }
}
#endif
