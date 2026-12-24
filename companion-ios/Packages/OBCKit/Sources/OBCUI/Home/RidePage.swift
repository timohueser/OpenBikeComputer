#if os(iOS)
import OBCDomain
import OBCTransport
import SwiftUI

/// One ride: its line, the figures, the heights and what it was.
struct RidePage: View {
    let ride: RideSummary
    let planner: PlannerSession
    let stills: RouteStills
    /// The height of the picture that the rider came from. With nil the picture takes what the drawer leaves.
    var height: CGFloat?
    let openPlanner: () -> Void
    let close: () -> Void
    @Environment(\.openTrailView) private var openTrailView
    @Environment(\.isOnline) private var isOnline
    private let pieces: [[Coordinate]]
    @State private var parts: RouteParts?
    @State private var marker: Double?
    /// The ride as a route. Nil when the recording has a gap that a route would cross.
    @State private var route: RouteGeometry?
    @State private var isRead = false
    @State private var mapped: MapStart?
    @State private var isMenuOpen = false

    init(ride: RideSummary, pieces: [[Coordinate]]? = nil, planner: PlannerSession, stills: RouteStills, height: CGFloat? = nil, openPlanner: @escaping () -> Void, close: @escaping () -> Void) {
        self.ride = ride; self.planner = planner; self.stills = stills; self.height = height; self.openPlanner = openPlanner; self.close = close
        self.pieces = pieces ?? planner.library.pieces(of: ride.id)
    }

    var body: some View {
        let line = parts?.line, mark = marker.flatMap { line?.coordinate(at: $0) }
        CoverPage(height: height, marker: $marker, bar: .init(title: ride.name, back: close), peek: 46) {
            RideCover(pieces: pieces, look: height == nil ? .page : .cover, name: ride.name, mark: mark, stills: stills)
        } keys: {
            IconKey(glyph: .back, label: "Back", action: close)
            Spacer()
            IconKey(glyph: .map, label: "Map", style: .key(.plain, .leading)) { show(.all) }.disabled(parts == nil)
            IconKey(glyph: .binoculars, label: "TrailView", style: .key(.plain, .trailing)) { if let line { openTrailView(.init(line: line, place: mark, day: ride.date)) } }.disabled(line == nil || !isOnline).padding(.leading, -1)
            IconKey(glyph: .more, label: "More", style: .key(isOn: isMenuOpen)) { withAnimation(.arrive) { isMenuOpen.toggle() } }.padding(.leading, 8)
        } words: {
            HStack(spacing: 7) {
                Icon(ride.activity.glyph, 19)
                Text("\(ride.activity.name) · \(ride.date.formatted(.dateTime.weekday(.abbreviated).day().month(.wide).year().locale(Locale(identifier: "en_GB"))))").font(.look(16)).lineLimit(1).minimumScaleFactor(0.8)
            }
            .opacity(0.9)
            CoverName(name: ride.name) { change(\.name, to: $0) }
        } drawer: {
            VStack(alignment: .leading, spacing: 0) {
                FigureRow(figures: [
                    Figure(value: LookNumber.length(ride.distanceMeters), unit: LookNumber.lengthUnit, name: "Distance"),
                    Figure(value: LookNumber.height(ride.climbMeters), unit: LookNumber.heightUnit, name: "Ascent", mark: .up),
                    Figure(value: LookNumber.height(ride.descentMeters), unit: LookNumber.heightUnit, name: "Descent", mark: .downhill),
                    Figure(value: LookNumber.time(ride.movingTime), unit: "h", name: "Time moving"),
                ])
                // The room is there before the points are read, so nothing below moves.
                if !isRead || line?.hasElevation == true {
                    Group {
                        if let line { PageProfile(line: line, marker: $marker).transition(.opacity) } else { Color.clear }
                    }
                    .frame(height: 128).padding(.top, 12)
                }
                if let route {
                    Button { planner.open(route, for: ride.activity); openPlanner() } label: { Text("Plan it again").font(.look(18, .bold)).frame(maxWidth: .infinity).frame(height: 50) }
                        .buttonStyle(.key(.amber, ledge: 3)).padding(.top, 18)
                }
            }
            .padding(.horizontal, Look.edge).padding(.top, 18).padding(.bottom, 20)
        } more: {
            if let parts { RouteDetails(parts: parts) { show(.part($0)) }.transition(.opacity) }
        }
        .menu($isMenuOpen, top: 58) { closeMenu in
            let store = planner.library.store, id = ride.id, name = ride.name
            MenuPanel(groups: [RouteActivity.allCases.map { activity in MenuRow(name: activity.name, glyph: activity.glyph, isOn: activity == ride.activity) { change(\.activity, to: activity) } }, [
                MenuRow(name: "Share as GPX", glyph: .share) { GPXFile.share(name) { store.ridePoints(id).map { GPXFile.text(of: $0, name: name) } } },
                MenuRow(name: "Delete", glyph: .trash, isDanger: true) { close(); planner.library.delete(ride) },
            ]], close: closeMenu)
        }
        .pullsBack(close)
        .map($mapped, of: ride.name, parts: parts, marker: $marker, source: planner.model.service)
        .task {
            let store = planner.library.store, ride = ride
            let read = await Task.detached { store.ridePoints(ride.id).map { (RouteParts(ride, points: $0), Ride(summary: ride, points: $0).plannedRoute()) } }.value
            withAnimation(.arrive) { parts = read?.0; route = read?.1; isRead = true }
        }
    }

    private func show(_ start: MapStart) { withAnimation(.page) { mapped = start } }

    private func change<Value>(_ part: WritableKeyPath<RideSummary, Value>, to value: Value) {
        var ride = ride
        ride[keyPath: part] = value
        planner.library.save(ride)
    }
}
#endif
