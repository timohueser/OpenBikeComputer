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

    var body: some View {
        VStack(spacing: 18) {
            ActivityKeys(chosen: activity, planned: route?.activity) { activity = $0 }
            HStack(alignment: .bottom, spacing: 14) {
                if let obstacle {
                    Text(obstacle.words).font(.look(17)).foregroundStyle(Look.ink).frame(maxWidth: .infinity, alignment: .leading)
                    SettingsKey()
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
                CardStill(pieces: [route.saved.line], stills: stills, height: 64).frame(width: 64, height: RideKey.height - 12).clipShape(RoundedRectangle(cornerRadius: 3))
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

/// The saved routes, two in the width.
struct RoutePicker: View {
    @ScaledMetric(relativeTo: .body) private var words = 44.0
    var title = "Follow a route"
    let routes: [SavedRoute]
    let stills: RouteStills
    let isFollowing: Bool
    /// How many rows show before the rider scrolls.
    var rows = 2.0
    let pick: (SavedRoute?) -> Void
    /// Opens the page with all of them, where the rider can search.
    let openAll: () -> Void
    var close: (() -> Void)?

    var body: some View {
        let row = RouteStill.card.height + words + 16, all = Double((routes.count + 1) / 2)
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
                let isLong = routes.count > 10
                VStack(spacing: 16) {
                    LazyVGrid(columns: CardName.columns, spacing: 16) {
                        ForEach(isLong ? Array(routes.prefix(8)) : routes) { route in Button { pick(route) } label: { RouteCard(route: route, stills: stills) }.buttonStyle(TapPress()) }
                    }
                    if isLong { Button(action: openAll) { Text("All \(routes.count) routes").font(.look(17, .bold)).frame(maxWidth: .infinity).frame(height: 50) }.buttonStyle(.key()) }
                }
                .padding(.horizontal, Look.edge).padding(.bottom, isLong ? 12 : 0)
            }
            .scrollBounceBehavior(.basedOnSize).scrollIndicators(.hidden)
            // The next row shows a little, so the rider sees that there is more.
            .frame(height: (all > rows ? rows + 0.3 : all) * row)
        }
        .padding(.top, 8).padding(.bottom, 4)
    }
}
#endif
