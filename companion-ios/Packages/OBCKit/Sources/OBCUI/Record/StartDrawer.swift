#if os(iOS)
import OBCDomain
import OBCTransport
import SwiftUI

/// Before the ride: how the rider goes, a route to follow, and the start.
struct StartDrawer: View {
    @Binding var activity: RouteActivity
    let route: PlannedRouteRecord?
    let hasRoutes: Bool
    let stills: RouteStills
    let obstacle: RideRecorder.Obstacle?
    let choose: () -> Void
    let start: () -> Void
    @Environment(\.openURL) private var openURL

    var body: some View {
        VStack(spacing: 18) {
            ActivityKeys(chosen: activity, planned: route?.activity) { activity = $0 }
            HStack(alignment: .bottom, spacing: 14) {
                if let obstacle {
                    Text(obstacle == .refused ? "Allow the location in Settings to record a ride." : "Turn on Precise Location in Settings to record a ride.")
                        .font(.look(17)).foregroundStyle(Look.ink).frame(maxWidth: .infinity, alignment: .leading)
                    RideKey(name: "Settings") { if let url = URL(string: UIApplication.openSettingsURLString) { openURL(url) } }
                } else {
                    if route != nil || hasRoutes {
                        Button(action: choose) { follow }.buttonStyle(.key(ledge: RideKey.ledge)).padding(.bottom, RideKey.ledge).accessibilityHint("Opens your routes")
                    }
                    RideKey(name: "Start", action: start)
                }
            }
        }
        .padding(.horizontal, Look.edge).padding(.top, 16).padding(.bottom, 12)
    }

    private var follow: some View {
        HStack(spacing: 10) {
            if let route {
                RouteStill.small(of: route, stills).frame(width: 64, height: RideKey.height - 12).clipShape(RoundedRectangle(cornerRadius: 3))
                VStack(alignment: .leading, spacing: 2) {
                    Text(route.summary.name).font(.look(16, .bold)).lineLimit(2).minimumScaleFactor(0.8).multilineTextAlignment(.leading)
                    Facts(meters: route.summary.distanceMeters, climb: route.summary.elevationGainMeters).lineLimit(1).minimumScaleFactor(0.7)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                Icon(.route, 26).padding(.leading, 8)
                Text("Follow a route").font(.look(18, .bold)).lineLimit(1).minimumScaleFactor(0.8).frame(maxWidth: .infinity, alignment: .leading)
            }
            Icon(.chevron, 16)
        }
        .padding(.leading, 6).padding(.trailing, 9).frame(height: RideKey.height)
    }
}

extension RouteStill {
    /// The picture of the card on Home, made smaller, so the map is drawn once.
    static func small(of route: PlannedRouteRecord, _ stills: RouteStills) -> some View {
        RouteStill(line: route.route.points.map(\.coordinate), look: .card, stills: stills).frame(width: 171, height: 108).scaleEffect(64 / 108)
    }
}

/// The saved routes, two in the width.
struct RoutePicker: View {
    @ScaledMetric(relativeTo: .body) private var words = 44.0
    var title = "Follow a route"
    let routes: [PlannedRouteRecord]
    let stills: RouteStills
    let isFollowing: Bool
    /// How many rows show before the rider scrolls.
    var rows = 2.0
    let pick: (PlannedRouteRecord?) -> Void
    var close: (() -> Void)?

    var body: some View {
        let row = 108 + words + 14, all = Double((routes.count + 1) / 2)
        VStack(spacing: 4) {
            HStack {
                Text(title).font(.look(20, .bold)).foregroundStyle(Look.ink).accessibilityAddTraits(.isHeader)
                Spacer()
                if isFollowing {
                    Button { pick(nil) } label: { Text("No route").font(.look(15, .bold)).padding(.horizontal, 12).frame(height: 36) }.buttonStyle(.key())
                }
                if let close { IconKey(glyph: .close, label: "Close", style: .key(.quiet), action: close).padding(.trailing, -10) }
            }
            .frame(height: 44).padding(.horizontal, Look.edge)
            ScrollView {
                LazyVGrid(columns: [GridItem(spacing: Look.edge), GridItem()], spacing: 14) {
                    ForEach(routes) { route in Button { pick(route) } label: { RouteCard(route: route, stills: stills) }.buttonStyle(TapPress()) }
                }
                .padding(.horizontal, Look.edge)
            }
            .scrollBounceBehavior(.basedOnSize).scrollIndicators(.hidden)
            // The next row shows a little, so the rider sees that there is more.
            .frame(height: (all > rows ? rows + 0.3 : all) * row)
        }
        .padding(.top, 8).padding(.bottom, 4)
    }
}
#endif
