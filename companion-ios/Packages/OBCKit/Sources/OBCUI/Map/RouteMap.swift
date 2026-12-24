#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// What a map of a route shows first: all of it, or a part, which can be one place.
enum MapStart: Equatable { case all, part(ClosedRange<Double>) }

extension View {
    /// The map of a route, as a page over this one. The marker in its profile is that of the page.
    func map(_ start: Binding<MapStart?>, of name: String, parts: RouteParts?, day: Binding<Int?> = .constant(nil), marker: Binding<Double?>, source: any PlannerDataSource) -> some View {
        unread(start.wrappedValue != nil).overlay {
            if let first = start.wrappedValue, let parts {
                RouteMap(name: name, parts: parts, start: first, day: day, marker: marker.wrappedValue, source: source) { left in
                    marker.wrappedValue = left
                    withAnimation(.page) { start.wrappedValue = nil }
                }
                .transition(.page)
            }
        }
    }
}

/// One route on a map of its own, with its heights at the foot.
private struct RouteMap: View {
    let name: String
    let parts: RouteParts
    @Binding var day: Int?
    let source: any PlannerDataSource
    /// Gets the place of the marker.
    let close: (Double?) -> Void
    @State private var marker: Double?
    /// The part that the profile shows, and the same part once the fingers are up.
    @State private var window: ClosedRange<Double>?
    @State private var marked: ClosedRange<Double>?
    @State private var lit: RouteSurface?
    /// What a fit shows in place of the route.
    @State private var focus: [Coordinate]?
    @State private var fits = 0
    @State private var drawer = DrawerPosition.half
    @State private var map = PlannerMapHandle()
    @Environment(\.isOnline) private var isOnline
    private static let figures: CGFloat = 48, profile: CGFloat = 112

    init(name: String, parts: RouteParts, start: MapStart, day: Binding<Int?>, marker: Double?, source: any PlannerDataSource, close: @escaping (Double?) -> Void) {
        self.name = name; self.parts = parts; _day = day; self.source = source; self.close = close
        guard case .part(let span) = start else { _marker = State(initialValue: marker); return }
        let line = parts.shown(day.wrappedValue).line, length = span.upperBound - span.lowerBound
        if length == 0 {
            _marker = State(initialValue: span.lowerBound)
            _focus = State(initialValue: line.lines(from: span.lowerBound - 600, to: span.lowerBound + 600).flatMap { $0 })
        } else {
            // A little of the way before and after it.
            let more = max(length * 0.08, (500 - length) / 2), window = max(0, span.lowerBound - more)...min(line.length, span.upperBound + more)
            if window.upperBound - window.lowerBound < line.length { _window = State(initialValue: window); _marked = State(initialValue: window) }
            _focus = State(initialValue: line.lines(from: window.lowerBound, to: window.upperBound).flatMap { $0 })
        }
    }

    private var shown: RouteParts { parts.shown(day) }
    private var hasDays: Bool { !parts.days.isEmpty }
    private var heights: DrawerHeights {
        let folded = DrawerHeights.grip + (hasDays ? DayTitle.height : 0) + Self.figures
        let half = folded + (shown.line.hasElevation ? 4 + Self.profile : 0) + (shown.surfaces.isEmpty ? 6 : 38)
        return .init(folded: folded, half: half, full: half)
    }

    var body: some View {
        VStack(spacing: 0) {
            PageBar(title: name) { close(marker) }
            MapCanvas(coordinates: parts.line.vertices.map(\.coordinate), pins: pins, selectedID: selected, cursor: marker.map(shown.line.coordinate),
                      bottomInset: heights[drawer], fitRevision: fits, onSelect: select, onMapPoint: { _ in marker = nil }, source: source, isOnline: isOnline,
                      onPlace: { _ in marker = nil }, strokes: strokes, focus: focus ?? (day == nil ? nil : shown.line.vertices.map(\.coordinate)), handle: map)
                .overlay(alignment: .topTrailing) {
                    VStack(spacing: 10) {
                        VStack(spacing: -1) {
                            IconKey(glyph: .fit, label: "Show all", style: .key(.plain, .top)) { focus = nil; fits += 1 }
                            PositionKey(map: map)
                        }
                        NorthKey(map: map)
                    }
                    .padding(12)
                }
                .overlay(alignment: .bottom) {
                    VStack(spacing: 10) {
                        HStack(alignment: .bottom) {
                            MapCredit(map: map)
                            Spacer()
                            if window != nil || lit != nil { wholeKey.transition(.scale(scale: 0.9, anchor: .bottomTrailing).combined(with: .opacity).animation(.arrive)) }
                        }
                        .padding(.horizontal, 12)
                        MapDrawer(position: drawer, heights: heights) { drawer = $0 } content: { _ in content }
                    }
                }
                .clipped()
        }
        .background { Look.parchment }
        .onChange(of: day) { marker = nil; showWhole(); focus = nil; fits += 1 }
        .pullsBack { close(marker) }
    }

    private var content: some View {
        VStack(spacing: 0) {
            if hasDays { DayTitle(days: parts.days, day: $day).padding(.horizontal, Look.edge) }
            RouteFacts(parts: shown, window: window).padding(.horizontal, Look.edge).frame(height: Self.figures)
                // While the profile moves, the figures follow at once.
                .transaction { if window != marked { $0.disablesAnimations = true } }
            if shown.line.hasElevation {
                LiveProfile(line: shown.line, surfaces: shown.surfaces, lit: lit, strip: shown.surfaces.isEmpty ? 0 : 1, marker: $marker, window: $window) { marked = window }
                    .padding(.horizontal, Look.edge).frame(height: Self.profile).padding(.top, 4).id(day).transition(.opacity)
            }
            if !shown.surfaces.isEmpty { SurfaceKeys(surfaces: shown.surfaces, window: window ?? 0...max(shown.line.length, 1), lit: $lit) }
        }
    }
    private var wholeKey: some View {
        Button { withAnimation(.settle) { showWhole() } } label: { HStack(spacing: 7) { Icon(.close, 17); Text(hasDays && day != nil ? "Whole day" : "Whole route") }.font(.look(16, .semibold)).padding(.horizontal, 14).frame(height: 44) }.buttonStyle(.key())
    }
    private func showWhole() { window = nil; marked = nil; lit = nil }

    // MARK: The map

    /// The line, a day in its colour. While a part is chosen, the rest is quiet.
    private var strokes: [MapStroke] {
        let bright: [[Coordinate]], color = day.map(Look.day) ?? Look.route
        if let lit { bright = shown.surfaces.filter { $0.surface == lit }.flatMap { shown.line.lines(from: $0.from, to: $0.to) } }
        else if let marked { bright = shown.line.lines(from: marked.lowerBound, to: marked.upperBound) }
        else if day != nil { bright = shown.line.lines }
        else if hasDays { return parts.days.enumerated().flatMap { index, day in day.line.lines.map { MapStroke(coordinates: $0, color: Look.day(index)) } } }
        else { return parts.line.lines.map { MapStroke(coordinates: $0, color: Look.route) } }
        return parts.line.lines.map { MapStroke(coordinates: $0, color: Look.routeOff) } + bright.map { MapStroke(coordinates: $0, color: color, isCased: false) }
    }

    private var pins: [PlannerMapPin] {
        // The ends of a chosen day have pins of their own.
        let nights = parts.days.indices.dropLast().filter { night in day.map { night != $0 && night + 1 != $0 } ?? true }
        let ends = nights.compactMap { index in parts.days[index].line.vertices.last.map { PlannerMapPin(id: "night \(index)", title: "Day \(index + 1) ends", coordinate: $0.coordinate, kind: .night(index + 1)) } }
        guard shown.stops.isEmpty else {
            return ends + shown.stops.map { stop in
                var pin = PlannerMapPin(id: "stop \(stop.id)", title: stop.name, coordinate: stop.coordinate)
                switch stop.face {
                case .start: pin.kind = .start
                case .finish: pin.kind = .finish
                case .stop(let number), .night(let number): pin.kind = .stop; pin.number = number
                case .shape, .marker: pin.kind = .marker
                }
                return pin
            }
            // The start of a loop lies over its finish.
            .reversed()
        }
        guard let first = shown.line.vertices.first?.coordinate, let last = shown.line.vertices.last?.coordinate else { return ends }
        let start = PlannerMapPin(id: "start", title: "Start", coordinate: first, kind: .start)
        return ends + (first.distance(to: last) < 200 ? [start] : [start, PlannerMapPin(id: "finish", title: "Finish", coordinate: last, kind: .finish)])
    }
    /// The pin under the marker.
    private var selected: String? { marker.flatMap { at in shown.stops.first { abs($0.along - at) < 1 }.map { "stop \($0.id)" } } }
    private func select(_ id: String) {
        let part = id.split(separator: " ")
        guard part.count == 2, let index = Int(part[1]) else { return }
        withAnimation(.settle) { if part[0] == "night" { day = index } else if let stop = shown.stops.first(where: { $0.id == index }) { marker = stop.along } }
    }
}
#endif
