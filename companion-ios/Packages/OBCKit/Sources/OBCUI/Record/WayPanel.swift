#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// All that the rider can change of the way during a ride: a stop, the rest of the route, or another route.
struct WayPanel: View {
    let next: [(need: WayPlaces.Need, meters: Double?)]
    let hasWay: Bool
    let routes: [SavedRoute]
    let stills: RouteStills
    let isFollowing: Bool
    let open: (WayPlaces.Need) -> Void
    let changeRest: () -> Void
    let newRoute: () -> Void
    let pick: (SavedRoute?) -> Void
    let openAll: () -> Void
    let close: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            VStack(spacing: 14) {
                SheetTitle(text: hasWay ? "On the way" : "Near you", close: close).padding(.bottom, -10)
                HStack(spacing: -1) {
                    ForEach(Array(next.enumerated()), id: \.element.need) { index, item in
                        Button { open(item.need) } label: { tile(item.need, item.meters) }
                            .buttonStyle(.key(.plain, index == 0 ? .leading : index == next.count - 1 ? .trailing : .middle)).disabled(item.meters == nil)
                            .accessibilityElement(children: .ignore).accessibilityLabel(item.need.name).accessibilityAddTraits(.isButton)
                            .accessibilityValue(item.meters.map { "in \(LookNumber.distance($0))" } ?? "None")
                    }
                }
                HStack(spacing: 12) {
                    if hasWay { key("Change the rest", .pencil, changeRest) }
                    key("New route", .plus, newRoute)
                }
            }
            .padding(.horizontal, Look.edge)
            if !routes.isEmpty { RoutePicker(title: "Your routes", routes: routes, stills: stills, isFollowing: isFollowing, rows: 1, pick: pick, openAll: openAll).padding(.top, 2) }
        }
        .padding(.top, 8).padding(.bottom, routes.isEmpty ? 16 : 0)
    }

    private func tile(_ need: WayPlaces.Need, _ meters: Double?) -> some View {
        VStack(spacing: 2) {
            Icon(need.category, 24)
            Text(need.name).font(.look(14, .semibold))
            Text(meters.map(LookNumber.distance) ?? "–").font(.figures(13)).contentTransition(.numericText())
        }
        .lineLimit(1).minimumScaleFactor(0.8).frame(maxWidth: .infinity).frame(height: 76)
    }
    private func key(_ name: String, _ glyph: Glyph, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 9) { Icon(glyph, 19); Text(name).font(.look(16, .bold)).lineLimit(1).minimumScaleFactor(0.8) }
                .padding(.horizontal, 6).frame(maxWidth: .infinity).frame(height: 46)
        }
        .buttonStyle(.key())
    }
}

/// The next places of a kind. The chosen one shows on the map with the way to it.
struct StopList: View {
    static let count = 4
    let title: String
    let places: [WayPlaces.Ahead]
    let answers: [String: StopFinder.Answer]
    /// How long the way is without a stop, in metres.
    let length: Double
    @Binding var chosen: String?
    let go: (MapPlace) -> Void
    let close: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            SheetTitle(text: title, close: close).padding(.bottom, 4)
            VStack(spacing: -1) {
                ForEach(Array(places.enumerated()), id: \.element.id) { index, item in
                    let isOn = item.id == chosen
                    Button { withAnimation(.arrive) { chosen = item.id } } label: {
                        PlaceLine(place: item.place, meters: length > 0 ? item.meters : nil, extra: answers[item.id]?.way.map { $0.line.length - length }, isExtra: length > 0)
                            .padding(.horizontal, 12).frame(height: 58).contentShape(Rectangle())
                            .background { shape(index).fill(isOn ? Look.tint : Look.key) }
                            .overlay(alignment: .leading) { Look.amber.frame(width: 4).opacity(isOn ? 1 : 0) }
                            .clipShape(shape(index)).overlay { shape(index).strokeBorder(Look.line) }
                    }
                    .buttonStyle(QuietPress()).accessibilityAddTraits(isOn ? .isSelected : [])
                }
            }
            if let place = places.first(where: { $0.id == chosen })?.place { GoKey(answer: answers[place.id]) { go(place) }.padding(.top, 14) }
        }
        .padding(.horizontal, Look.edge).padding(.top, 8).padding(.bottom, 12)
    }
    private func shape(_ index: Int) -> UnevenRoundedRectangle {
        let top = index == 0 ? Look.radius : 0, low = index == places.count - 1 ? Look.radius : 0
        return UnevenRoundedRectangle(topLeadingRadius: top, bottomLeadingRadius: low, bottomTrailingRadius: low, topTrailingRadius: top)
    }
}

/// The place of a tap on the map.
struct StopCard: View {
    let place: MapPlace
    let answer: StopFinder.Answer?
    let length: Double
    let go: (MapPlace) -> Void
    let close: () -> Void

    var body: some View {
        VStack(spacing: 12) {
            HStack(spacing: 6) {
                PlaceLine(place: place, extra: answer?.way.map { $0.line.length - length }, isExtra: length > 0, size: 20)
                IconKey(glyph: .close, label: "Close", style: .key(.quiet), action: close).padding(.trailing, -10)
            }
            GoKey(answer: answer) { go(place) }
        }
        .padding(.horizontal, Look.edge).padding(.top, 14).padding(.bottom, 12)
    }
}

/// A stop that the rider is on the way to.
struct PlannedStop: View {
    let stop: RideStop
    let meters: Double
    let problem: String?
    let remove: () -> Void
    let close: () -> Void

    var body: some View {
        VStack(spacing: 12) {
            HStack(spacing: 6) {
                PlaceLine(place: stop.place, meters: meters, size: 20)
                IconKey(glyph: .close, label: "Close", style: .key(.quiet), action: close).padding(.trailing, -10)
            }
            if let problem { Text(problem).font(.look(16)).foregroundStyle(Look.inkSoft).frame(maxWidth: .infinity, alignment: .leading) }
            Button(action: remove) {
                Text("Remove the stop").font(.look(18, .bold)).frame(maxWidth: .infinity).frame(height: 54)
            }
            .buttonStyle(.key(ledge: RideKey.ledge)).padding(.bottom, RideKey.ledge)
        }
        .padding(.horizontal, Look.edge).padding(.top, 14).padding(.bottom, 12)
    }
}

private struct SheetTitle: View {
    let text: String
    let close: () -> Void
    var body: some View {
        HStack {
            Text(text).font(.look(20, .bold)).foregroundStyle(Look.ink).accessibilityAddTraits(.isHeader)
            Spacer()
            IconKey(glyph: .close, label: "Close", style: .key(.quiet), action: close).padding(.trailing, -10)
        }
    }
}

/// The way left to the next stop, with the face that the stop has on the map.
struct NextStop: View {
    let stop: RideStop
    let meters: Double
    let open: () -> Void

    var body: some View {
        let face = RoundedRectangle(cornerRadius: 5)
        Button(action: open) {
            HStack(spacing: 9) {
                Group { if let category = PlaceCategory.category(for: stop.place) { Icon(category, 17) } else { Icon(.place, 17) } }
                    .foregroundStyle(Look.onAmber).frame(width: 30, height: 30)
                    .background(Look.amber, in: face).overlay { face.strokeBorder(Look.onAmber, lineWidth: 1.5) }
                WayLength(meters: meters)
            }
            .padding(.leading, 7).padding(.trailing, 12).frame(height: 44)
        }
        .buttonStyle(.key())
        .accessibilityElement(children: .ignore).accessibilityLabel(stop.name).accessibilityAddTraits(.isButton)
        .accessibilityValue("in \(LookNumber.distance(meters))")
    }
}

/// A part of the way: in metres, and from one kilometre on in kilometres.
private struct WayLength: View {
    var sign = ""
    let meters: Double

    var body: some View {
        let meters = max(0, meters), isShort = meters < 1000
        HStack(alignment: .firstTextBaseline, spacing: 2) {
            Text(sign + (isShort ? LookNumber.height(meters) : LookNumber.length(meters))).font(.figures(18))
            Text(isShort ? LookNumber.heightUnit : LookNumber.lengthUnit).font(.figures(12))
        }
    }
}

/// A place in two lines, with what it adds to the way.
private struct PlaceLine: View {
    let place: MapPlace
    var meters: Double?
    var extra: Double?
    /// Without another way, the way to the place is the whole way.
    var isExtra = true
    var size: CGFloat = 16

    var body: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 1) {
                Text(place.name).font(.look(size, .bold)).foregroundStyle(Look.ink).lineLimit(1)
                if !note.isEmpty { Text(note).font(.look(14)).foregroundStyle(Look.inkSoft).lineLimit(1) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if let extra {
                WayLength(sign: isExtra ? "+" : "", meters: extra).foregroundStyle(Look.ink).transition(.opacity)
            }
        }
        .animation(.arrive, value: extra == nil)
        .accessibilityElement(children: .combine)
    }

    private var note: String {
        let hours: String? = switch PlaceFacts(place).hours?.state() {
        case .open(let until): until.map { "open until \($0)" } ?? "always open"
        case .closed(let opens): opens.map { "opens \($0)" } ?? "closed"
        case nil: nil
        }
        return [meters.map { "in \(LookNumber.distance($0))" } ?? place.label, hours].compactMap { $0 }.joined(separator: " · ")
    }
}

/// Takes the place into the way once the way to it is known.
private struct GoKey: View {
    let answer: StopFinder.Answer?
    let go: () -> Void

    var body: some View {
        if case .problem(let text) = answer {
            Text(text).font(.look(17)).foregroundStyle(Look.ink).frame(maxWidth: .infinity, alignment: .leading).frame(height: 60 + RideKey.ledge)
        } else {
            Button(action: go) { Text("Go there").font(.look(20, .bold)).frame(maxWidth: .infinity).frame(height: 60) }
                .buttonStyle(.key(.amber, ledge: RideKey.ledge)).padding(.bottom, RideKey.ledge).disabled(answer?.way == nil)
        }
    }
}
#endif
