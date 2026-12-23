#if os(iOS)
import OBCDomain
import OBCTransport
import SwiftUI

/// The latest ride large, then the year and the planned routes. Each part comes with its first ride or route, so the first start shows
/// one picture and one question.
struct HomePage: View {
    /// A page that lies over Home.
    enum Detail: Equatable { case ride(RideID), statistics(onFoot: Bool), settings, device }

    let planner: PlannerSession
    let stills: RouteStills
    @Binding var detail: Detail?
    let openPlanner: () -> Void
    @Environment(DeviceSession.self) private var device
    /// Nil until the library is read.
    @State private var routes: [PlannedRouteRecord]?
    @State private var rides: [RideSummary] = []
    @State private var latest: (ride: RideSummary, line: [Coordinate])?
    /// The height of the picture, which stays in its place when the page of the ride opens.
    @State private var cover: CGFloat = 340

    var body: some View {
        ZStack {
            if let routes { home(routes).offset(x: detail == nil || isRide ? 0 : -14).accessibilityElement(children: detail == nil ? .contain : .ignore).accessibilityHidden(detail != nil) }
            switch detail {
            case .ride(let id):
                if let ride = rides.first(where: { $0.id == id }), let latest {
                    RidePage(ride: ride, line: latest.line, library: planner.library, stills: stills, height: cover,
                             mark: { mark(ride, $0) }, again: { planner.open($0, for: ride.activity); openPlanner() }, close: close)
                        .transition(.opacity).zIndex(1)
                }
            case .statistics(let onFoot): StatisticsPage(rides: rides, onFoot: onFoot, close: close).transition(.page).zIndex(1)
            case .settings: SettingsPage(planner: planner, stills: stills, open: open, close: close).transition(.page).zIndex(1)
            case .device: DevicePage(planner: planner, open: open, close: close).transition(.page).zIndex(1)
            case nil: EmptyView()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .animation(.arrive, value: device.connection)
        .onChange(of: planner.libraryRevision, initial: true) { withAnimation(routes == nil ? nil : .arrive) { load() } }
    }
    private var isRide: Bool { if case .ride = detail { true } else { false } }

    private func load() {
        let library = planner.library
        routes = library.plannedRoutes()
        rides = library.rideSummaries().filter { !$0.isDemo }
        latest = LastRide.of(rides, now: .now, calendar: .current).map { ($0, library.rideMapLine($0.id)?.pieces.flatMap { $0 } ?? []) }
    }

    private func home(_ routes: [PlannedRouteRecord]) -> some View {
        CoverPage(hasDrawer: !rides.isEmpty || !routes.isEmpty, tap: latest.map { latest in { show(.ride(latest.ride.id)) } }, onHeight: { cover = $0 }) {
            if let latest { RideCover(line: latest.line, stills: stills) } else { StartPicture() }
        } keys: {
            Spacer()
            if device.connection == .connected, let name = device.name {
                IconKey(glyph: .device, label: name) { show(.device) }
                    .overlay(alignment: .bottomTrailing) { Circle().fill(DeviceDrawing.green).overlay { Circle().strokeBorder(Look.key, lineWidth: 1.5) }.frame(width: 12, height: 12).padding(6).allowsHitTesting(false) }
                    .padding(.trailing, 8)
                    .transition(.opacity)
            }
            IconKey(glyph: .gear, label: "Settings") { show(.settings) }
        } words: {
            if let ride = latest?.ride {
                Text("Last \(ride.activity.isOnFoot ? "hike" : "ride") · \(LastRide.ago(ride.date, now: .now, calendar: .current))").font(.look(16)).opacity(0.9)
                Text(ride.name).font(.look(32, .bold)).tracking(-0.6).lineLimit(2).multilineTextAlignment(.leading).minimumScaleFactor(0.8)
                CoverFigures(ride: ride).padding(.top, 6)
            } else {
                Text(rides.isEmpty ? "Where to first?" : "Where next?").font(.look(42, .bold)).tracking(-1)
                StartCaption()
                planKey.padding(.top, 14)
            }
        } drawer: {
            YearRow(rides: rides) { show(.statistics(onFoot: $0)) }
            if !routes.isEmpty {
                HStack {
                    Text("Your routes").font(.look(19, .bold)).foregroundStyle(Look.ink)
                    Spacer()
                    if latest != nil {
                        Button(action: plan) {
                            HStack(spacing: 6) { Icon(.plus, 16); Text("New route").font(.look(15, .bold)) }.padding(.horizontal, 12).frame(height: 36)
                        }
                        .buttonStyle(.key(.amber))
                    }
                }
                .frame(height: 38).padding(.horizontal, Look.edge).padding(.top, 14).padding(.bottom, 10)
                RouteCards(routes: routes, stills: stills, open: open)
            } else if latest != nil {
                planKey.padding(.horizontal, Look.edge).padding(.top, 16).padding(.bottom, 20)
            }
        }
    }

    private var planKey: some View {
        Button(action: plan) { Text("Plan a route").font(.look(19, .bold)).frame(maxWidth: .infinity).frame(height: 54) }
            // The shadow of the words is not one of the key.
            .buttonStyle(.key(.amber, ledge: 3)).compositingGroup()
    }

    private func open(_ route: PlannedRouteRecord) { planner.open(route); openPlanner() }
    private func plan() { planner.newRoute(); openPlanner() }
    private func show(_ next: Detail) { withAnimation(.page) { detail = next } }
    private func close() { withAnimation(.page) { detail = nil } }
    private func mark(_ ride: RideSummary, _ activity: RouteActivity) {
        var ride = ride
        ride.activity = activity
        planner.library.saveRideSummary(ride)
        withAnimation(.arrive) { load() }
    }
}

/// This year by bike and on foot. A side shows once it has a ride, and a tap opens its statistics.
private struct YearRow: View {
    let rides: [RideSummary]
    let open: (Bool) -> Void

    var body: some View {
        let sides = [false, true].filter { onFoot in rides.contains { $0.activity.isOnFoot == onFoot } }
        if !sides.isEmpty {
            HStack(spacing: 18) {
                ForEach(sides, id: \.self) { onFoot in
                    let year = Calendar.current.component(.year, from: .now)
                    Button { open(onFoot) } label: {
                        YearBars(year: RideStatistics(rides, onFoot: onFoot, year: year, now: .now, calendar: .current), onFoot: onFoot)
                    }
                    .buttonStyle(TapPress())
                }
            }
            .padding(.horizontal, Look.edge).padding(.top, 16).padding(.bottom, 4)
        }
    }
}

/// The distance of the year, a bar for each month with this one in amber, and the climb.
private struct YearBars: View {
    let year: RideStatistics
    let onFoot: Bool
    @State private var isUp = false
    private static let height: CGFloat = 40

    var body: some View {
        let months = year.bars.map(\.totals.distanceMeters), most = max(months.max() ?? 0, 1)
        let now = Calendar.current.component(.month, from: .now), length = LookNumber.grouped(year.totals.distanceMeters / LengthUnits.shared.length), climb = LookNumber.altitude(year.totals.climbMeters)
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline, spacing: 4) {
                Text(length).font(.figures(27)).contentTransition(.numericText())
                Text(LookNumber.lengthUnit).font(.figures(14))
                Spacer(minLength: 0)
                Icon(onFoot ? .hiking : .touring, 24)
            }
            .foregroundStyle(Look.ink)
            HStack(alignment: .bottom, spacing: 3) {
                ForEach(Array(months.enumerated()), id: \.offset) { month, meters in
                    RoundedRectangle(cornerRadius: 1.5).fill(month + 1 == now ? Look.amber : onFoot ? Look.fern : Look.rust)
                        .frame(height: isUp ? max(3, Self.height * meters / most) : 3).frame(maxWidth: .infinity)
                        .animation(.spring(response: 0.5, dampingFraction: 0.75).delay(Double(month) * 0.025), value: isUp)
                }
            }
            .frame(height: Self.height, alignment: .bottom)
            HStack(alignment: .firstTextBaseline, spacing: 5) {
                Icon(.up, 9).alignmentGuide(.firstTextBaseline) { $0[.bottom] + 1 }
                Text(climb).font(.figures(13))
            }
            .foregroundStyle(Look.inkSoft)
        }
        .contentShape(Rectangle()).onAppear { isUp = true }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(onFoot ? "Hiking" : "Cycling") this year").accessibilityValue("\(length) \(LookNumber.lengthUnit), \(climb) of climb")
        .accessibilityHint("Opens the statistics")
    }
}

/// The routes, two in the width, each on its map. The space between them is that at the edge, so no third one peeks in.
private struct RouteCards: View {
    /// The height of the two lines under a picture.
    @ScaledMetric(relativeTo: .body) private var words = 44.0
    let routes: [PlannedRouteRecord]
    let stills: RouteStills
    let open: (PlannedRouteRecord) -> Void

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            LazyHStack(alignment: .top, spacing: Look.edge) {
                ForEach(routes) { route in
                    Button { open(route) } label: { RouteCard(route: route, stills: stills) }.buttonStyle(TapPress())
                        .containerRelativeFrame(.horizontal, count: min(routes.count, 2), spacing: Look.edge)
                }
            }
            .scrollTargetLayout()
        }
        .contentMargins(.horizontal, Look.edge, for: .scrollContent)
        .scrollTargetBehavior(.viewAligned).scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        .frame(height: 114 + words)
        .padding(.bottom, 14)
    }
}

/// A saved route: its map, its name, and how far and how high it goes.
struct RouteCard: View {
    let route: PlannedRouteRecord
    let stills: RouteStills
    @Environment(DeviceSession.self) private var device

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            RouteStill(line: route.route.points.map(\.coordinate), look: .card, stills: stills)
                .frame(height: 108)
                .clipShape(RoundedRectangle(cornerRadius: Look.radius))
                .overlay { RoundedRectangle(cornerRadius: Look.radius).strokeBorder(Look.line) }
                .padding(.bottom, 3)
            Text(route.summary.name).font(.look(15, .bold)).foregroundStyle(Look.ink).lineLimit(1)
            HStack(spacing: 0) {
                Facts(meters: route.summary.distanceMeters, climb: route.summary.elevationGainMeters)
                Spacer(minLength: 4)
                if device.routes.state(of: route.id) == .onDevice {
                    Icon(.device, 16).foregroundStyle(DeviceDrawing.green).accessibilityLabel("On the device").accessibilityHidden(false).transition(.opacity)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading).contentShape(Rectangle())
        .accessibilityElement(children: .combine)
    }
}
#endif
