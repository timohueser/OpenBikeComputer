#if os(iOS)
import OBCDomain
import OBCTransport
import SwiftUI

/// One ride: its picture as on Home, the figures, the heights and what it was.
struct RidePage: View {
    let ride: RideSummary
    let line: [Coordinate]
    let library: any LibraryStore
    let stills: RouteStills
    let height: CGFloat
    let mark: (RouteActivity) -> Void
    let again: (RouteGeometry) -> Void
    let close: () -> Void
    @Environment(\.openTrailView) private var openTrailView
    @Environment(\.isOnline) private var isOnline
    @State private var heights: MeasuredLine?
    /// The ride as a route. Nil when the recording has a gap that a route would cross.
    @State private var route: RouteGeometry?

    var body: some View {
        CoverPage(height: height) {
            RideCover(line: line, stills: stills)
        } keys: {
            IconKey(glyph: .back, label: "Back", action: close)
            Spacer()
            if let heights {
                IconKey(glyph: .binoculars, label: "TrailView") { openTrailView(.init(line: heights, day: ride.date)) }.disabled(!isOnline).transition(.opacity)
            }
        } words: {
            Text(ride.date.formatted(.dateTime.weekday(.wide).day().month(.wide).locale(Locale(identifier: "en_GB")))).font(.look(16)).opacity(0.9)
            Text(ride.name).font(.look(32, .bold)).tracking(-0.6).lineLimit(2).minimumScaleFactor(0.8).accessibilityAddTraits(.isHeader)
        } drawer: {
            VStack(alignment: .leading, spacing: 0) {
                FigureRow(figures: [
                    Figure(value: LookNumber.length(ride.distanceMeters), unit: LookNumber.lengthUnit, name: "Distance"),
                    Figure(value: LookNumber.height(ride.climbMeters), unit: LookNumber.heightUnit, name: "Ascent", mark: .up),
                    Figure(value: LookNumber.height(ride.descentMeters), unit: LookNumber.heightUnit, name: "Descent", mark: .downhill),
                    Figure(value: LookNumber.time(ride.movingTime), unit: "h", name: "Time moving"),
                ])
                if let heights, heights.hasElevation {
                    RouteProfile(line: heights, surfaces: [], lit: nil, from: 0, to: heights.length, strip: 0).frame(height: 128).padding(.top, 12)
                }
                ActivityKeys(chosen: ride.activity, choose: mark).padding(.top, 16)
                if let route {
                    Button { again(route) } label: { Text("Plan it again").font(.look(18, .bold)).frame(maxWidth: .infinity).frame(height: 50) }
                        .buttonStyle(.key(.amber, ledge: 3)).padding(.top, 14)
                }
            }
            .padding(.horizontal, Look.edge).padding(.top, 18).padding(.bottom, 20)
        }
        .pullsBack(close)
        .onAppear {
            guard let points = library.ridePoints(ride.id) else { return }
            heights = MeasuredLine(ridePoints: points)
            route = Ride(summary: ride, points: points).plannedRoute()
        }
    }
}
#endif
