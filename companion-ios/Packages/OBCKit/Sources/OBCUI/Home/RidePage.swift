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
    @State private var heights: MeasuredLine?
    /// The ride as a route. Nil when the recording has a gap that a route would cross.
    @State private var route: RouteGeometry?
    @State private var isRead = false
    @State private var showsMap = false
    @State private var isMenuOpen = false

    init(ride: RideSummary, pieces: [[Coordinate]]? = nil, planner: PlannerSession, stills: RouteStills, height: CGFloat? = nil, openPlanner: @escaping () -> Void, close: @escaping () -> Void) {
        self.ride = ride; self.planner = planner; self.stills = stills; self.height = height; self.openPlanner = openPlanner; self.close = close
        self.pieces = pieces ?? planner.library.pieces(of: ride.id)
    }

    var body: some View {
        CoverPage(height: height) {
            RideCover(pieces: pieces, look: height == nil ? .page : .cover, stills: stills)
        } keys: {
            IconKey(glyph: .back, label: "Back", action: close)
            Spacer()
            IconKey(glyph: .map, label: "Map", style: .key(.plain, .leading)) { withAnimation(.page) { showsMap = true } }.disabled(pieces.isEmpty)
            IconKey(glyph: .binoculars, label: "TrailView", style: .key(.plain, .trailing)) { if let heights { openTrailView(.init(line: heights, day: ride.date)) } }.disabled(heights == nil || !isOnline).padding(.leading, -1)
            IconKey(glyph: .more, label: "More", style: .key(isOn: isMenuOpen)) { withAnimation(.arrive) { isMenuOpen.toggle() } }.padding(.leading, 8)
        } words: {
            Text(ride.date.formatted(.dateTime.weekday(.wide).day().month(.wide).year().locale(Locale(identifier: "en_GB")))).font(.look(16)).opacity(0.9)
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
                if !isRead || heights?.hasElevation == true {
                    Group {
                        if let heights { RouteProfile(line: heights, surfaces: [], lit: nil, from: 0, to: heights.length, strip: 0).transition(.opacity) } else { Color.clear }
                    }
                    .frame(height: 128).padding(.top, 12)
                }
                ActivityKeys(chosen: ride.activity) { change(\.activity, to: $0) }.padding(.top, 16)
                if let route {
                    Button { planner.open(route, for: ride.activity); openPlanner() } label: { Text("Plan it again").font(.look(18, .bold)).frame(maxWidth: .infinity).frame(height: 50) }
                        .buttonStyle(.key(.amber, ledge: 3)).padding(.top, 14)
                }
            }
            .padding(.horizontal, Look.edge).padding(.top, 18).padding(.bottom, 20)
        }
        .menu($isMenuOpen, top: 58) { closeMenu in
            VStack(alignment: .leading, spacing: 0) {
                let store = planner.library.store, id = ride.id, name = ride.name
                ShareLink(item: GPXFile(name: name) { store.ridePoints(id).map { GPXFile.text(of: $0, name: name) } }, preview: SharePreview(name)) { MenuLabel(name: "Share as GPX", glyph: .share) }
                Button { closeMenu(); close(); withAnimation(.settle) { planner.library.delete(ride) } } label: { MenuLabel(name: "Delete", glyph: .trash, isDanger: true) }
            }
            .buttonStyle(MenuPress()).frame(width: 236).clipShape(RoundedRectangle(cornerRadius: 6)).floatPanel()
        }
        .pullsBack(close)
        .overlay {
            if showsMap { RouteMap(name: ride.name, pieces: pieces, source: planner.model.service) { withAnimation(.page) { showsMap = false } }.transition(.page) }
        }
        .task {
            let store = planner.library.store, ride = ride
            let read = await Task.detached { store.ridePoints(ride.id).map { (MeasuredLine(ridePoints: $0), Ride(summary: ride, points: $0).plannedRoute()) } }.value
            withAnimation(.arrive) { heights = read?.0; route = read?.1; isRead = true }
        }
    }

    private func change<Value>(_ part: WritableKeyPath<RideSummary, Value>, to value: Value) {
        var ride = ride
        ride[keyPath: part] = value
        planner.library.save(ride)
    }
}
#endif
