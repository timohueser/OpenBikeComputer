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
    /// The page of a route, over Home or over the routes of the device.
    @Binding var route: RouteID?
    let isRiding: Bool
    /// Takes a route to the page that records.
    let go: (PlannedRouteRecord) -> Void
    let openPlanner: () -> Void
    let openRoutes: () -> Void
    @Environment(DeviceSession.self) private var device
    @State private var latest: (ride: RideSummary, pieces: [[Coordinate]])?
    /// The height of the picture, which stays in its place when the page of the ride opens.
    @State private var cover: CGFloat = 340

    var body: some View {
        ZStack {
            ZStack {
                home.offset(x: detail == nil || isRide ? 0 : -14).unread(detail != nil)
                switch detail {
                case .ride(let id):
                    if let ride = rides.first(where: { $0.id == id }) {
                        RidePage(ride: ride, planner: planner, stills: stills, height: cover, openPlanner: openPlanner, close: close).transition(.opacity).zIndex(1)
                    }
                case .statistics(let onFoot): StatisticsPage(rides: rides, onFoot: onFoot, close: close).transition(.page).zIndex(1)
                case .settings: SettingsPage(planner: planner, stills: stills, open: { open($0.id) }, close: close).transition(.page).zIndex(1)
                case .device: DevicePage(planner: planner, open: { open($0.id) }, close: close).transition(.page).zIndex(1)
                case nil: EmptyView()
                }
            }
            .offset(x: route == nil ? 0 : -14).unread(route != nil)
            if let route = routes.first(where: { $0.id == route }) {
                RoutePage(route: route, planner: planner, stills: stills, isRiding: isRiding, go: go, openPlanner: openPlanner) { open(nil) }.transition(.page).zIndex(1)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .animation(.arrive, value: device.connection)
        .animation(.arrive, value: planner.library.revision)
        .onChange(of: planner.library.revision, initial: true) { load() }
    }
    private var isRide: Bool { if case .ride = detail { true } else { false } }

    private var routes: [SavedRoute] { planner.library.routes }
    private var rides: [RideSummary] { planner.library.rides }
    private func load() { latest = LastRide.of(rides, now: .now, calendar: .current).map { ($0, planner.library.pieces(of: $0.id)) } }

    private var home: some View {
        CoverPage(hasDrawer: !rides.isEmpty || !routes.isEmpty, tap: latest.map { latest in { show(.ride(latest.ride.id)) } }, onHeight: { cover = $0 }) {
            if let latest { RideCover(pieces: latest.pieces, look: .cover, name: latest.ride.name, stills: stills) } else { StartPicture() }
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
                CoverNumbers(meters: ride.distanceMeters, climb: ride.climbMeters, seconds: ride.movingTime).padding(.top, 6)
            } else {
                Text(rides.isEmpty ? "Where to first?" : "Where next?").font(.look(42, .bold)).tracking(-1)
                StartCaption()
                planKey.padding(.top, 14)
            }
        } drawer: {
            YearRow(rides: rides) { show(.statistics(onFoot: $0)) }
            if !routes.isEmpty {
                HStack {
                    Button(action: openRoutes) {
                        HStack(spacing: 5) { Text("Your routes").font(.look(19, .bold)); Icon(.chevron, 16).foregroundStyle(Look.inkSoft) }.foregroundStyle(Look.ink).frame(height: 44).contentShape(Rectangle())
                    }
                    .buttonStyle(QuietPress()).accessibilityAddTraits(.isHeader)
                    Spacer()
                    if latest != nil {
                        Button(action: plan) {
                            HStack(spacing: 6) { Icon(.plus, 16); Text("New route").font(.look(15, .bold)) }.padding(.horizontal, 12).frame(height: 36)
                        }
                        .buttonStyle(.key(.amber))
                    }
                }
                .frame(height: 38).padding(.horizontal, Look.edge).padding(.top, 14).padding(.bottom, 10)
                // The rest is one tap away.
                CardShelf(items: Array(routes.prefix(8)), name: \.name, fills: true) { route in
                    Button { open(route.id) } label: { RouteCard(route: route, stills: stills) }.buttonStyle(TapPress())
                }
                .padding(.bottom, 14)
            } else if latest != nil {
                planKey.padding(.horizontal, Look.edge).padding(.top, 16).padding(.bottom, 20)
            }
        } more: {}
    }

    private var planKey: some View {
        Button(action: plan) { Text("Plan a route").font(.look(19, .bold)).frame(maxWidth: .infinity).frame(height: 54) }
            // The shadow of the words is not one of the key.
            .buttonStyle(.key(.amber, ledge: 3)).compositingGroup()
    }

    private func open(_ next: RouteID?) { withAnimation(.page) { route = next } }
    private func plan() { planner.newRoute(); openPlanner() }
    private func show(_ next: Detail) { withAnimation(.page) { detail = next } }
    private func close() { withAnimation(.page) { detail = nil } }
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

/// A saved route: its map, its name, and how far and how high it goes.
struct RouteCard: View {
    let route: SavedRoute
    let stills: RouteStills
    @Environment(DeviceSession.self) private var device

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            // One card alone takes the whole width.
            ViewThatFits(in: .horizontal) {
                RouteStill(pieces: route.pieces, look: .card, byDay: route.dayCount > 1, stills: stills).frame(minWidth: RouteStill.card.width * 1.5).frame(height: RouteStill.card.height)
                CardStill(route: route, stills: stills)
            }
            .framed().padding(.bottom, 3)
            CardName(name: route.name)
            HStack(spacing: 0) {
                Facts(meters: route.meters, climb: route.ascent)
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
