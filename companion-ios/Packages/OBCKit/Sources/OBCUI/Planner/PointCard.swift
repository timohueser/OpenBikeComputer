#if os(iOS)
import OBCDomain
import SwiftUI

/// The keys of what is open: the kinds of a point together, and what else can be done with it apart.
struct PointKeys: View {
    let session: PlannerSession

    var body: some View {
        let groups = groups
        GeometryReader { area in
            // Every key of the row has the same width.
            let count = groups.reduce(0) { $0 + $1.count }, gap: CGFloat = 8
            let width = (area.size.width - gap * CGFloat(groups.count - 1)) / CGFloat(max(1, count))
            HStack(spacing: gap) {
                ForEach(Array(groups.enumerated()), id: \.offset) { TileRow(tiles: $1).frame(width: width * CGFloat($1.count)) }
            }
        }
        .frame(height: 62)
    }

    private var groups: [[TileRow.Tile]] {
        let model = session.model
        switch session.card {
        case .spot(let place), .place(let place):
            guard model.hasRoute else {
                let hasStart = model.start != nil
                let start = TileRow.Tile(glyph: .play, name: "Start here", tone: hasStart ? .plain : .amber) { act { session.start(at: place) } }
                return [hasStart ? [start, .init(glyph: .finish, name: "Finish here", tone: .amber) { act { session.finish(at: place) } }] : [start]]
            }
            let visit = TileRow.Tile(glyph: .flag, name: "Visit", tone: isSpot ? .plain : .amber) { act { session.add(place, as: .visit) } }
            let marker = TileRow.Tile(glyph: .place, name: "Marker") { act { session.add(place, as: .marker) } }
            let ends: [TileRow.Tile] = [.init(glyph: .play, name: "Start") { act { session.start(at: place) } },
                                        .init(glyph: .finish, name: "Finish") { act { session.finish(at: place) } }]
            guard isSpot else { return [[visit, marker], ends] }
            return [[.init(glyph: .route, name: "Shape", tone: .amber) { act { session.add(place, as: .shape) } }, visit, marker], ends]
        case .point:
            guard let point = session.pointCard else { return [] }
            let remove = TileRow.Tile(glyph: .trash, name: "Remove", isDanger: true) { act { model.removePoint(id: point.id); session.show(nil) } }
            switch model.face(of: point) {
            case .start:
                return [[.init(glyph: .locate, name: "My position") { Task { await session.startHere() } }]
                        + (model.hasRoute ? [loop] : []), [remove]]
            case .finish: return [[loop], [remove]]
            default:
                let kinds: [(PlannerPointKind, Glyph)] = [(.shape, .route), (.visit, .flag), (.marker, .place)]
                let kindTiles = kinds.map { kind, glyph in
                    TileRow.Tile(glyph: glyph, name: kind.title, isOn: point.kind == kind) { act { session.setKind(of: point, to: kind) } }
                }
                let finish = TileRow.Tile(glyph: .finish, name: "Finish") { act { model.finish(at: point.id); session.show(nil) } }
                return [kindTiles, point.kind == .marker ? [remove] : [finish, remove]]
            }
        case nil: return []
        }
    }

    private var isSpot: Bool { if case .spot = session.card { true } else { false } }
    private var loop: TileRow.Tile {
        .init(glyph: .loop, name: "Back to start", isOn: session.model.isLoop) {
            act { if session.model.isLoop { session.model.openLoop() } else { session.model.closeLoop() } }
        }
    }
    private func act(_ change: @escaping () -> Void) { withAnimation(.settle) { change() } }
}

/// What a tap opened. It takes the place of the drawer's content.
struct PointCard: View {
    let session: PlannerSession
    /// Half open. The first line of the facts is its last one.
    static func height(_ facts: PlaceFacts?) -> CGFloat { facts == nil ? 124 : 118 + FactsLine.height }
    /// The length of the facts under that line.
    @Binding var more: CGFloat

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .top, spacing: 0) {
                VStack(alignment: .leading, spacing: 1) {
                    HStack(spacing: 0) {
                        if session.renaming != nil { NameField(session: session, font: .look(18, .bold)) }
                        else { Text(title).font(.look(18, .bold)).foregroundStyle(Look.ink).lineLimit(1) }
                        if let point = session.pointCard, point.kind != .shape {
                            RenameKey(session: session, named: .point(point.id), name: title).padding(.vertical, -9)
                        }
                    }
                    Text(note).font(.look(14)).foregroundStyle(Look.inkSoft).lineLimit(1)
                }
                Spacer(minLength: 8)
                IconKey(glyph: .close, label: "Close", style: .key(.quiet)) { withAnimation(.settle) { session.show(nil) } }
                    .padding(.trailing, -10).padding(.top, -8)
            }
            .frame(height: 50, alignment: .top)
            PointKeys(session: session)
            if let facts = session.facts {
                FactsLine(facts: facts, isOpen: session.showsFacts) { withAnimation(.settle) { session.showsFacts.toggle() } }.padding(.top, 6)
                ScrollView {
                    FactsList(facts: facts).padding(.bottom, 10)
                        .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { more = $0 }
                }
                .scrollBounceBehavior(.basedOnSize).scrollIndicators(.hidden)
                .unread(!session.showsFacts)
            }
        }
        .padding(.horizontal, Look.edge)
    }

    private var title: String {
        switch session.card {
        case .spot(let place), .place(let place): place.name
        default: session.pointCard?.place.name ?? ""
        }
    }

    private var note: String {
        let model = session.model
        switch session.card {
        case .spot: return model.hasRoute ? "What is this point?" : "Tap another place to move it"
        case .place(let place):
            var parts = [place.label ?? place.kind.title]
            if model.hasRoute, model.routeLine.length > 0 {
                let place = model.positionedPlace(place), off = place.offRouteMeters
                parts.append(LookNumber.along(place.alongRouteMeters))
                parts.append(off < 60 ? "on the route" : LookNumber.off(off))
            } else if let town = place.note { parts.append(town) }
            return parts.joined(separator: " · ")
        default:
            guard let point = session.pointCard else { return "" }
            switch model.face(of: point) {
            case .start: return model.isLoop ? "Start and finish" : "Start"
            case .marker: return "Leaves the route as it is"
            case .night(let day): return ["Night \(day)", model.pointDistances[point.id].map { LookNumber.along($0) }].compactMap { $0 }.joined(separator: " · ")
            case .finish, .stop, .shape: return model.pointDistances[point.id].map { LookNumber.along($0) } ?? "On the route"
            }
        }
    }
}
#endif
