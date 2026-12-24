import OBCDomain
import OBCPlanner
import SwiftUI

/// What the map shows besides the route. The phone keeps the choice.
@MainActor @Observable
final class MapLayers {
    var hidden: Set<PlaceCategory> { didSet { store.set(hidden.map(\.rawValue), forKey: "map.hidden") } }
    var lit: Set<PlaceCategory> { didSet { store.set(lit.map(\.rawValue), forKey: "map.lit") } }
    /// The signed routes on the map: those of the activity, until the rider picks others or none.
    var network: RouteNetwork { didSet { store.set(network != .none, forKey: "map.signed") } }
    @ObservationIgnored private let store: UserDefaults

    init(store: UserDefaults = .standard) {
        self.store = store
        func kinds(_ key: String) -> Set<PlaceCategory>? {
            store.stringArray(forKey: key).map { Set($0.compactMap(PlaceCategory.init)) }
        }
        hidden = kinds("map.hidden") ?? [.rest, .toilets, .pharmacy, .lift]
        lit = kinds("map.lit") ?? []
        network = store.object(forKey: "map.signed") as? Bool == false ? .none : .cycling
    }

    /// Another activity has other signed routes.
    func follow(_ activity: RouteActivity) {
        guard network != .none else { return }
        network = switch activity { case .mtb: .mtb; case .hiking: .hiking; case .road, .gravel, .touring: .cycling }
    }

    func toggle(_ kind: PlaceCategory) {
        if hidden.remove(kind) == nil { hidden.insert(kind); lit.remove(kind) }
    }
    /// One kind is lit at a time, on every zoom of the map.
    func light(_ kind: PlaceCategory) {
        lit = lit.contains(kind) ? [] : [kind]
        hidden.remove(kind)
    }
}

extension PlaceCategory {
    /// A name that fits in a narrow panel.
    var shortTitle: String {
        switch self {
        case .hotel: "Hotels"
        case .food: "Cafés"
        case .toilets: "Toilets"
        case .station: "Trains"
        case .viewpoint: "Views"
        default: title
        }
    }
}

/// A kind of place in its round face, amber while the map lights it.
struct PlaceDisc: View {
    let kind: PlaceCategory
    let isLit: Bool

    var body: some View {
        Icon(kind, 17).foregroundStyle(isLit ? Look.onAmber : Look.ink).frame(width: 28, height: 28)
            .background { Circle().fill(isLit ? Look.amber : Look.panel).strokeBorder(isLit ? Look.onAmber : Look.line, lineWidth: isLit ? 1.5 : 1) }
    }
}

/// The kinds of places: a tap shows or hides one, its round icon lights it.
struct PlacesPanel: View {
    let layers: MapLayers

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline) {
                Text("Places").font(.look(17, .bold))
                Spacer()
                Text("The round icon lights a kind").font(.look(13)).foregroundStyle(Look.inkSoft)
            }
            .padding(.bottom, 4)
            LazyVGrid(columns: [GridItem(.flexible(), spacing: 10), GridItem(.flexible())], spacing: 0) {
                ForEach(PlaceCategory.allCases) { kind in
                    let isShown = !layers.hidden.contains(kind), isLit = layers.lit.contains(kind)
                    HStack(spacing: 0) {
                        Button { layers.toggle(kind) } label: {
                            HStack(spacing: 6) {
                                CheckBox(isOn: isShown)
                                Text(kind.shortTitle).font(.look(15)).lineLimit(1).minimumScaleFactor(0.85)
                                Spacer(minLength: 0)
                            }
                            .frame(height: 40).contentShape(Rectangle())
                        }
                        .accessibilityAddTraits(isShown ? .isSelected : [])
                        Button { layers.light(kind) } label: {
                            PlaceDisc(kind: kind, isLit: isLit).frame(width: 32, height: 40).contentShape(FingerShape())
                        }
                        .accessibilityLabel("Light \(kind.title)").accessibilityAddTraits(isLit ? .isSelected : [])
                    }
                    .buttonStyle(QuietPress())
                }
            }
        }
        .animation(.arrive, value: layers.hidden).animation(.arrive, value: layers.lit)
        .padding(12).frame(width: 308).floatPanel()
    }
}

#if os(iOS)
/// The signed routes on the map, one kind at a time. A tap on the shown one takes it away.
struct LayersPanel: View {
    let layers: MapLayers
    @Environment(\.colorScheme) private var colorScheme

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text("Signed routes").font(.look(17, .bold))
            HStack(alignment: .top, spacing: 8) { ForEach(RouteNetwork.shown, id: \.self, content: tile) }
        }
        .animation(.arrive, value: layers.network)
        .padding(12).floatPanel()
    }

    private func tile(_ network: RouteNetwork) -> some View {
        let isOn = layers.network == network, shape = RoundedRectangle(cornerRadius: Look.radius)
        return Button { layers.network = isOn ? .none : network } label: {
            VStack(spacing: 5) {
                Image(uiImage: Look.picture(of: network, dark: colorScheme == .dark)).resizable().scaledToFill().frame(width: 88, height: 60).clipShape(shape)
                    .overlay { shape.strokeBorder(isOn ? Look.ink : Look.lineStrong, lineWidth: isOn ? 2 : 1) }
                    .overlay(alignment: .topTrailing) {
                        Icon(.check, 13).foregroundStyle(Look.onAmber).frame(width: 20, height: 20)
                            .background { Circle().fill(Look.amber).strokeBorder(Look.onAmber, lineWidth: 1.5) }
                            .scaleEffect(isOn ? 1 : 0.5).opacity(isOn ? 1 : 0).offset(x: 6, y: -6)
                    }
                Text(network.title).font(.look(13, .semibold)).lineLimit(1).minimumScaleFactor(0.85).frame(width: 88)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(QuietPress()).accessibilityAddTraits(isOn ? .isSelected : [])
    }
}

#endif

private struct CheckBox: View {
    let isOn: Bool
    var body: some View {
        RoundedRectangle(cornerRadius: 3).fill(isOn ? Look.amber : Look.panel).strokeBorder(isOn ? Look.onAmber : Look.lineStrong, lineWidth: 1.5)
            .overlay { Icon(.check, 14).foregroundStyle(Look.onAmber).scaleEffect(isOn ? 1 : 0.4).opacity(isOn ? 1 : 0) }
            .frame(width: 20, height: 20)
    }
}
