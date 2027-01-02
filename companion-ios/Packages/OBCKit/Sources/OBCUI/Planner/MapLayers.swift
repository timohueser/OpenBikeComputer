import OBCDomain
import OBCPlanner
import SwiftUI

/// What the map shows besides the route. The phone keeps the choice.
@MainActor @Observable
final class MapLayers {
    /// The one kind of places that shows at every zoom of the map, in amber.
    var lit: PlaceCategory? { didSet { store.set(lit?.rawValue, forKey: "map.lit") } }
    /// The signed routes on the map: those of the activity, until the rider picks others or none.
    var network: RouteNetwork { didSet { store.set(network != .none, forKey: "map.signed") } }
    @ObservationIgnored private let store: UserDefaults

    init(store: UserDefaults = .standard) {
        self.store = store
        lit = store.string(forKey: "map.lit").flatMap(PlaceCategory.init)
        network = store.object(forKey: "map.signed") as? Bool == false ? .none : .cycling
    }

    /// Another activity has other signed routes.
    func follow(_ activity: RouteActivity) {
        guard network != .none else { return }
        network = switch activity { case .mtb: .mtb; case .hiking: .hiking; case .road, .gravel, .touring: .cycling }
    }
}

extension PlaceCategory {
    /// A name that fits in a narrow panel.
    var shortTitle: String {
        switch self {
        case .hotel: "Hotels"
        case .toilets: "Toilets"
        case .station: "Trains"
        case .viewpoint: "Views"
        default: title
        }
    }
}

/// The highlighted kind of places, as its places are on the map.
struct PlaceDisc: View {
    let kind: PlaceCategory

    var body: some View {
        Icon(kind, 17).foregroundStyle(Look.onAmber).frame(width: 28, height: 28)
            .background { Circle().fill(Look.amber).strokeBorder(Look.onAmber, lineWidth: 1.5) }
    }
}

/// The kinds of places, one key each. The amber one is highlighted on the map, and a second tap ends it.
struct PlacesPanel: View {
    let layers: MapLayers

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Highlight places").font(.look(17, .bold))
            // Over the map of a small phone, the slots of a search leave too little height.
            ViewThatFits(in: .vertical) { groups; ScrollView { groups }.scrollIndicators(.hidden) }
        }
        .animation(.arrive, value: layers.lit)
        .padding(12).frame(width: 290).floatPanel()
    }

    private var groups: some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach(Look.placeGroups, id: \.label) { group in
                VStack(alignment: .leading, spacing: 5) {
                    Text(group.label).font(.look(13, .semibold)).foregroundStyle(Look.inkSoft).accessibilityAddTraits(.isHeader)
                    HStack(spacing: 8) { ForEach(group.categories, content: key) }
                }
            }
        }
    }

    private func key(_ kind: PlaceCategory) -> some View {
        let isOn = layers.lit == kind
        return Button { layers.lit = isOn ? nil : kind } label: {
            VStack(spacing: 4) {
                Icon(kind, 22)
                Text(kind.shortTitle).font(.look(14, .semibold)).lineLimit(1).minimumScaleFactor(0.8)
            }
            .padding(.horizontal, 3).frame(maxWidth: .infinity).frame(height: 54)
        }
        .buttonStyle(.key(isOn ? .amber : .plain, isOn: isOn))
        .accessibilityLabel(kind.title).accessibilityAddTraits(isOn ? .isSelected : [])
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
