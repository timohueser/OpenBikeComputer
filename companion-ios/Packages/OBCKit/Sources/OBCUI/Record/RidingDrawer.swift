#if os(iOS)
import OBCDomain
import SwiftUI

/// During the ride: six figures, and the heights beside the key.
struct RidingDrawer: View {
    private static let row: CGFloat = 84
    let ride: RideRecording
    let recorder: RideRecorder
    let stills: RouteStills
    let isLocked: Bool
    let unlock: () -> Void
    let finish: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            // In a tunnel the last speed is no longer the speed.
            TimelineView(.periodic(from: .now, by: 5)) { time in
                FigureGrid(figures: [
                    .speed(ride.isPaused ? 0 : recorder.hasSignal(time.date) ? recorder.fix?.speed : nil), .distance(ride), .height(ride.ascent, "Ascent"),
                    .average(ride), .moving(ride), recorder.progress.map { .height($0.climbLeft, "Ascent to go") } ?? .height(ride.descent, "Descent"),
                ])
            }
            .transaction { $0.disablesAnimations = isLocked }
            HStack(alignment: .bottom, spacing: 14) {
                if ride.isPaused {
                    RideKey(name: "Finish", tone: .plain, action: finish)
                    Text(recorder.obstacle?.words ?? "Paused").font(recorder.obstacle == nil ? .look(20, .bold) : .look(15)).foregroundStyle(Look.ink).minimumScaleFactor(0.8)
                        .frame(maxWidth: .infinity).frame(height: RideKey.height).padding(.bottom, RideKey.ledge)
                } else {
                    way.frame(maxWidth: .infinity, alignment: .leading)
                }
                if isLocked {
                    HoldKey(name: "Unlock") { unlock(); return true }.frame(width: 128).padding(.bottom, RideKey.ledge)
                } else if ride.isPaused, recorder.obstacle != nil {
                    SettingsKey()
                } else {
                    RideKey(name: ride.isPaused ? "Resume" : "Pause", action: ride.isPaused ? recorder.resume : recorder.pause)
                }
            }
            // The figures stay where they are when the ride stops.
            .frame(height: Self.row, alignment: .bottom).padding(.top, 14)
        }
        .padding(.horizontal, Look.edge).padding(.top, 18).padding(.bottom, 12)
    }

    /// The heights of the route, or of the ride so far once there are some.
    @ViewBuilder private var way: some View {
        let line = recorder.progress?.line ?? ride.line
        if line.hasElevation, line.length > 200 {
            RouteProfile(line: line, surfaces: [], lit: nil, from: 0, to: line.length, strip: 0, marker: recorder.progress?.along, isRidden: true)
                .frame(height: Self.row)
        } else if let route = recorder.route {
            card(route.summary.name) { CardStill(pieces: [route.saved.line], stills: stills, height: 64) }
        } else {
            card(ride.activity.name) { Icon(ride.activity.glyph, 30) }
        }
    }
    private func card(_ name: String, @ViewBuilder picture: () -> some View) -> some View {
        HStack(spacing: 13) {
            ZStack { Look.tint; picture() }.frame(width: 96, height: RideKey.height).clipShape(RoundedRectangle(cornerRadius: Look.radius))
            Text(name).font(.look(18, .bold)).foregroundStyle(Look.ink).lineLimit(2).minimumScaleFactor(0.85)
        }
        .padding(.bottom, RideKey.ledge)
    }
}
#endif
