#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// The drawer under the map: figures and profile or points half open, everything when it is all the way up.
struct PlannerDrawer: View {
    let session: PlannerSession
    /// The height between the bar and the tabs.
    let room: CGFloat
    /// How much of the drawer is under the keyboard.
    let covered: CGFloat

    static let grip: CGFloat = 18, figures: CGFloat = 48, folded = grip + figures, half: CGFloat = 218
    private static let profile: CGFloat = 104, surfaces: CGFloat = 38
    /// All the way up: a start, a finish and every option fit. A longer plan scrolls, so the map keeps its part.
    static let full = folded + profile + surfaces + 1 + 4 + 3 * PointList.rowHeight + 14 + PlanOptions.height + 12

    /// How much longer the facts of the open place are when they are unfolded.
    @State private var more: CGFloat = 0
    /// A key under the list changes the length of the list.
    @State private var holdsKeys = false
    @GestureState(resetTransaction: Transaction(animation: .settle)) private var drag: CGFloat = 0

    var body: some View {
        let shape = UnevenRoundedRectangle(topLeadingRadius: 16, topTrailingRadius: 16)
        VStack(spacing: 0) {
            Capsule().fill(Look.lineStrong).frame(width: 38, height: 5)
                .frame(maxWidth: .infinity).frame(height: Self.grip)
                .accessibilityElement().accessibilityLabel("Drawer").accessibilityAdjustableAction(step)
            ZStack(alignment: .top) {
                if session.showsCard { PointCard(session: session, unfolded: unfolded, scrolls: scrolls, more: $more).transition(.drawer) }
                else if session.search.stage == .map { SearchResults(session: session).transition(.drawer) }
                else if !session.model.hasRoute { BlankPlan(session: session).transition(.drawer) }
                else { route.transition(.drawer) }
            }
        }
        .frame(height: max(0, heights.height(from: position, drag: drag)), alignment: .top)
        .clipShape(shape)
        .overlay(alignment: .top) {
            if session.model.isRouting || session.search.isBusy { BusyLine().padding(.horizontal, 16).transition(.opacity.animation(.easeOut(duration: 0.15).delay(0.12))) }
        }
        .background { shape.fill(Look.parchment).shadow(color: .black.opacity(0.16), radius: 11, y: -4) }
        .contentShape(shape)
        .gesture(pull)
    }

    private var position: DrawerPosition { session.showsCard ? session.showsFacts ? .full : .half : session.drawer }
    /// `more` of the open card. A card without facts keeps the value of the last one that had some.
    private var longer: CGFloat { session.facts == nil ? 0 : more }
    private var heights: DrawerHeights {
        let room = room - (session.search.isOn ? SlotRow.height : 0) - 6
        if session.showsCard {
            // An open card only folds its facts. From there, the next pull closes it.
            let height = min(session.restingHeight, room)
            return .init(folded: session.showsFacts ? height : Self.folded, half: height, full: min(session.restingHeight + longer, room))
        }
        if session.search.isOn { return .init(folded: SearchResults.folded, half: SearchResults.half, full: min(Self.full, room)) }
        guard session.model.hasRoute else { let height = Self.grip + BlankPlan.height(hasStart: session.model.start != nil); return .init(folded: Self.folded, half: height, full: height) }
        return .init(folded: Self.folded, half: Self.half, full: min(Self.full, room))
    }

    /// How far the facts of the card are unfolded, from 0 to 1. It follows the finger.
    private var unfolded: CGFloat {
        let heights = heights, way = heights.full - heights.half
        // Without room to grow, as on a phone on its side, the arrow unfolds the facts in place.
        return way > 0 ? min(1, max(0, (heights.height(from: position, drag: drag) - heights.half) / way)) : session.showsFacts ? 1 : 0
    }
    /// The card is as high as it gets, and its facts are longer.
    private var scrolls: Bool {
        let heights = heights
        return (unfolded == 1 || heights.half == heights.full) && heights.full < session.restingHeight + longer
    }

    private var pull: some Gesture {
        DragGesture(minimumDistance: 6, coordinateSpace: .global)
            .updating($drag) { value, drag, _ in drag = -value.translation.height }
            .onEnded { value in
                let next = heights.position(from: position, drag: -value.translation.height, predicted: -value.predictedEndTranslation.height)
                withAnimation(.settle) { rest(at: next) }
            }
    }
    /// A card that goes down closes. The list that goes down lets go of its open point.
    private func rest(at next: DrawerPosition) {
        let isCard = session.showsCard
        if next == .folded { session.show(nil) }
        if !isCard { session.drawer = next } else { session.showsFacts = next == .full && longer > 0 }
    }
    private func step(_ direction: AccessibilityAdjustmentDirection) {
        let all = DrawerPosition.allCases, index = all.firstIndex(of: position)! + (direction == .increment ? 1 : -1)
        if all.indices.contains(index) { withAnimation(.settle) { rest(at: all[index]) } }
    }

    // MARK: The route

    private var isFull: Bool { session.drawer == .full }
    private var showsPoints: Bool { !isFull && session.half == .points }
    private var showsSurfaces: Bool { isFull || !showsPoints && session.litSurface != nil }
    private var profileHeight: CGFloat {
        isFull ? Self.profile : showsPoints ? 0 : Self.half - Self.grip - Self.figures - 4 - (showsSurfaces ? Self.surfaces : 0)
    }

    private var route: some View {
        VStack(spacing: 0) {
            RouteFigures(session: session).padding(.horizontal, Look.edge).frame(height: Self.figures)
            if session.model.routeError != nil {
                RouteProblem(session: session)
            } else {
                ProfileArea(session: session, strip: showsSurfaces ? 1 : 0)
                    .padding(.horizontal, Look.edge)
                    .frame(height: profileHeight)
                    .opacity(showsPoints ? 0 : 1)
                    .clipped()
                SurfaceKeys(surfaces: session.model.surfaces, window: session.shownPart, lit: Bindable(session).litSurface)
                    .frame(height: showsSurfaces ? Self.surfaces : 0).opacity(showsSurfaces ? 1 : 0).clipped()
            }
            Rectangle().fill(Look.line).frame(height: 1).opacity(isFull || showsPoints ? 1 : 0)
            ScrollViewReader { list in
                ScrollView {
                    VStack(spacing: 14) {
                        PointList(session: session) { list.scrollTo($0) }
                        if isFull || drag > 0 {
                            PlanOptions(session: session, holdsKeys: $holdsKeys).transition(.opacity)
                        }
                    }
                    .padding(.horizontal, Look.edge).padding(.top, 4).padding(.bottom, 12)
                }
                // The bar of a scroll view takes the touches beside it, where the grips are.
                .scrollBounceBehavior(.basedOnSize).scrollIndicators(.hidden)
                .growsUpwards(holdsKeys)
                // More of a long list lies under this edge.
                .overlay(alignment: .bottom) {
                    LinearGradient(colors: [Look.parchment.opacity(0), Look.parchment], startPoint: .top, endPoint: .bottom)
                        .frame(height: 12).allowsHitTesting(false)
                }
                .safeAreaPadding(.bottom, covered)
                .onChange(of: session.pointCard?.id) { _, id in
                    if let id { withAnimation(.settle) { list.scrollTo(id) } }
                }
                .onChange(of: covered) {
                    if let id = session.pointCard?.id { withAnimation(.settle) { list.scrollTo(id) } }
                }
            }
        }
    }
}

private extension View {
    /// The list gets longer at its upper end, so the keys under it stay under the finger.
    @ViewBuilder func growsUpwards(_ isOn: Bool) -> some View {
        if #available(iOS 18, *) { defaultScrollAnchor(isOn ? .bottom : .top, for: .sizeChanges) } else { self }
    }
}

extension AnyTransition {
    /// What the drawer holds changes: the new content comes up a little, the old one only goes.
    static var drawer: AnyTransition { .asymmetric(insertion: .opacity.combined(with: .offset(y: 10)).animation(.arrive), removal: .opacity.animation(.easeOut(duration: 0.08))) }
}

/// The figures of the route, or of the part that the profile shows.
private struct RouteFigures: View {
    let session: PlannerSession

    var body: some View {
        let model = session.model, part = session.window, stats = part.map { model.stats(from: $0.lowerBound, to: $0.upperBound) } ?? model.stats
        let isKnown = model.routeLine.length > 0
        FigureRow(figures: [
            Figure(value: isKnown ? LookNumber.length(stats.distanceMeters) : "–", unit: LookNumber.lengthUnit, name: part.map { LookNumber.along($0) } ?? "Distance"),
            Figure(value: isKnown ? LookNumber.height(stats.ascentMeters) : "–", unit: LookNumber.heightUnit, name: "Ascent", mark: .up),
            Figure(value: isKnown ? LookNumber.height(stats.descentMeters) : "–", unit: LookNumber.heightUnit, name: "Descent", mark: .downhill),
            Figure(value: isKnown ? LookNumber.time(stats.seconds) : "–", unit: "h", name: "Time moving"),
        ])
        // While the profile moves, the figures follow at once.
        .transaction { if part != session.markedWindow { $0.disablesAnimations = true } }
    }
}

private struct ProfileArea: View {
    let session: PlannerSession
    let strip: Double

    var body: some View {
        let model = session.model, part = session.shownPart
        if model.routeLine.length > 0 {
            RouteProfile(line: model.routeLine, surfaces: model.surfaces, lit: session.litSurface, from: part.lowerBound, to: part.upperBound, strip: strip, head: 27,
                         marker: session.marker, flag: session.marker.map(flag))
                .overlay {
                    GeometryReader { area in
                        ProfileTouch(length: model.routeLine.length, width: area.size.width, marker: Bindable(session).marker, window: Bindable(session).window) { session.markWindow() }
                            .padding(.horizontal, -ProfileTouch.margin)
                    }
                }
                .overlay(alignment: .topLeading) {
                    if !model.routeLine.hasElevation { Text("No heights here").font(.look(14)).foregroundStyle(Look.inkSoft) }
                }
        } else {
            Color.clear
        }
    }
    /// What the route is like at a place.
    private func flag(at place: Double) -> String {
        let line = session.model.routeLine, a = max(0, place - 50), b = min(line.length, place + 50)
        let grade = b > a ? (line.elevation(at: b) - line.elevation(at: a)) / (b - a) * 100 : 0
        let heights = line.hasElevation ? [LookNumber.altitude(line.elevation(at: place)), "\(grade < -0.5 ? "−" : "")\(Int(abs(grade).rounded())) %"] : []
        let surface = session.model.surfaces.first { $0.to >= place }?.surface ?? .unknown
        return ([LookNumber.distance(place)] + heights + (surface == .unknown ? [] : [surface.rawValue])).joined(separator: "  ")
    }
}

/// The router found no way, or there is no connection.
private struct RouteProblem: View {
    let session: PlannerSession

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(session.model.routeError ?? "").font(.look(16)).foregroundStyle(Look.ink).lineLimit(3)
            Button { session.model.retryRoute() } label: { Text("Try again").font(.look(16, .bold)).frame(maxWidth: .infinity).frame(height: 44) }.buttonStyle(.key())
        }
        .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, Look.edge).padding(.top, 8).padding(.bottom, 12)
    }
}

/// How the rider goes, and whether the route comes back.
struct PlanOptions: View {
    let session: PlannerSession
    /// True while a change of these keys moves the list above them.
    @Binding var holdsKeys: Bool
    static let height = ActivityKeys.height + 10 + 46

    var body: some View {
        let model = session.model, presets = PlannerPreset.allCases.filter { $0.applies(to: model.activity) }
        VStack(spacing: 10) {
            ActivityKeys(all: session.model.activities, chosen: session.model.activity, choose: session.model.setActivity)
            HStack(spacing: 10) {
                HStack(spacing: -1) {
                    word("One way", .leading, isOn: !model.isLoop) { if model.isLoop { model.openLoop() } }
                    word("Loop", .trailing, isOn: model.isLoop) { model.closeLoop() }
                }
                .frame(width: 142)
                HStack(spacing: -1) {
                    ForEach(presets, id: \.self) { preset in
                        word(preset.title, preset == presets.first ? .leading : .trailing, isOn: model.preset == preset) { model.setPreset(preset) }
                    }
                }
            }
        }
        .padding(.bottom, 2)
        // The keys move as one when the list above changes.
        .geometryGroup()
    }
    private func word(_ name: String, _ place: KeyStyle.Place, isOn: Bool, action: @escaping () -> Void) -> some View {
        Button { withAnimation(.settle) { holdsKeys = true; action() } completion: { holdsKeys = false } } label: {
            Text(name).font(.look(15, .semibold)).lineLimit(1).minimumScaleFactor(0.8).contentTransition(.opacity)
                .padding(.horizontal, 5).frame(maxWidth: .infinity).frame(height: 44)
        }
        .buttonStyle(.key(.plain, place, isOn: isOn)).accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

struct ActivityKeys: View {
    var all = RouteActivity.allCases
    let chosen: RouteActivity
    /// The one a route was planned with. It bears the sign of a route.
    var planned: RouteActivity?
    let choose: (RouteActivity) -> Void
    static let height: CGFloat = 54

    var body: some View {
        HStack(spacing: -1) {
            ForEach(Array(all.enumerated()), id: \.element) { index, activity in
                let isOn = chosen == activity
                Button { choose(activity) } label: {
                    VStack(spacing: 1) {
                        Icon(activity.glyph, 24)
                        Text(activity.shortName).font(.look(13, .semibold)).lineLimit(1).minimumScaleFactor(0.8)
                    }
                    .frame(maxWidth: .infinity).frame(height: Self.height)
                    .overlay(alignment: .topTrailing) { if planned == activity { Icon(.route, 14).foregroundStyle(Look.route).padding(5).transition(.opacity) } }
                }
                    .buttonStyle(.key(.plain, index == 0 ? .leading : index == all.count - 1 ? .trailing : .middle, isOn: isOn))
                    .accessibilityLabel(activity.name).accessibilityValue(planned == activity ? "Planned for this route" : "").accessibilityAddTraits(isOn ? .isSelected : [])
            }
        }
    }
}

extension RouteActivity {
    var glyph: Glyph {
        switch self { case .road: .road; case .gravel: .gravel; case .touring: .touring; case .mtb: .mtb; case .hiking: .hiking }
    }
    /// The name under the icon.
    var shortName: String { self == .mtb ? "Mountain" : rawValue.capitalized }
}

/// A plan without a route yet.
private struct BlankPlan: View {
    let session: PlannerSession
    static func height(hasStart: Bool) -> CGFloat { hasStart ? 122 : 178 }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text("Where do you want to go?").font(.look(20, .bold)).foregroundStyle(Look.ink)
            Text(session.model.start.map { "From \($0.name). Tap the map, or search." } ?? "Tap the map, or search for a place.")
                .font(.look(15)).foregroundStyle(Look.inkSoft).lineLimit(1).padding(.top, 2)
            if session.model.start == nil {
                Button { Task { await session.startHere() } } label: {
                    HStack(spacing: 8) { Icon(.locate, 20); Text("Start at my position").font(.look(16, .semibold)) }
                        .frame(maxWidth: .infinity).frame(height: 44)
                }
                .buttonStyle(.key()).padding(.top, 12)
            }
            ActivityKeys(all: session.model.activities, chosen: session.model.activity, choose: session.model.setActivity).padding(.top, 10)
        }
        .padding(.horizontal, Look.edge)
        .frame(height: Self.height(hasStart: session.model.start != nil), alignment: .top)
    }
}

/// A route is on its way.
private struct BusyLine: View {
    @State private var isAcross = false
    var body: some View {
        GeometryReader { area in
            Capsule().fill(Look.route).frame(width: area.size.width * 0.3)
                .offset(x: isAcross ? area.size.width : -area.size.width * 0.3)
                .animation(.easeInOut(duration: 1).repeatForever(autoreverses: false), value: isAcross)
        }
        .frame(height: 2.5).clipped()
        .onAppear { isAcross = true }
        .accessibilityElement().accessibilityLabel("Finding the way")
    }
}
#endif
