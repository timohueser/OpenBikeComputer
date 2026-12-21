#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// A map with a stable camera. Only a new fit revision requests a viewport change.
public struct DayMap: View {
    private let lines: [[Coordinate]]
    private let points: [PlanPoint]
    private let places: [PlannerPreviewPlace]
    private let selected: String?
    private let cursor: Coordinate?
    private let focus: [Coordinate]?
    private let revision: Int
    private let showsLine: Bool
    private let recording: Bool
    private let categories: Set<String>?
    private let select: (String) -> Void
    private let choose: (PlannerPreviewPlace) -> Void
    private let drag: (String, Coordinate) -> Void
    @State private var names = PlannerPlaceNamer()
    @State private var release: PlannerRelease?

    public init(lines: [[Coordinate]], points: [PlanPoint] = [], places: [PlannerPreviewPlace] = [],
                selected: String? = nil, cursor: Coordinate? = nil, focus: [Coordinate]? = nil,
                revision: Int = 0, showsLine: Bool = true, recording: Bool = false, categories: Set<String>? = nil,
                select: @escaping (String) -> Void = { _ in },
                choose: @escaping (PlannerPreviewPlace) -> Void = { _ in },
                drag: @escaping (String, Coordinate) -> Void = { _, _ in }) {
        self.lines = lines
        self.points = points
        self.places = places
        self.selected = selected
        self.cursor = cursor
        self.focus = focus
        self.revision = revision
        self.showsLine = showsLine
        self.recording = recording
        self.categories = categories
        self.select = select
        self.choose = choose
        self.drag = drag
    }

    public static var placeGroups: [(id: String, label: String)] {
        PlannerPreviewPlaceCategory.allCases.map { ($0.rawValue, $0.title) }
    }

    public static func search(_ text: String, along line: [Coordinate], distance: Double) async throws -> [PlannerPreviewPlace] {
        let request = PlannerPreviewPlaceQuery.parse(text, hasRoute: line.count > 1)?
            .serverQuery(text: text, view: nil, coordinates: line, length: distance) ?? PlannerSearchQuery(text: text)
        return try await PlannerPreviewModel().searchPlaces(request)
    }

    private var pins: [PlannerPreviewMapPin] {
        let stops = points.map { point -> PlannerPreviewMapPin in
            let kind: PlannerPreviewMapPin.Kind = switch point.kind {
            case .start: .start
            case .finish: .finish
            case .via: .shape
            case .marker: .marker
            default: .stop
            }
            return .init(id: point.id, title: point.label, coordinate: point.coordinate, kind: kind, isDraggable: true)
        }
        return stops + places.map {
            PlannerPreviewMapPin(id: $0.id, title: $0.name, coordinate: $0.coordinate, symbol: $0.kind.symbol)
        }
    }

    private var strokes: [MapStroke] {
        guard showsLine else { return [] }
        return lines.enumerated().compactMap { i, line in
            guard line.count > 1 else { return nil }
            let ridden = recording && i == lines.count-1
            return MapStroke(coordinates: line, color: ridden ? Color(red: 0.05, green: 0.35, blue: 0.42) : OBCTheme.route,
                             width: ridden ? 4.7 : 3.8, casingColor: .white)
        }
    }

    public var body: some View {
        PlannerPreviewMap(
            coordinates: lines.first ?? [], pins: pins, selectedID: selected, cursor: cursor, bottomInset: 0,
            fitRevision: revision, onSelect: { id, _ in
                if let p = places.first(where: { $0.id == id }) { choose(p) } else { select(id) }
            }, onMapPoint: { coordinate, _ in
                choose(.init(id: UUID().uuidString, name: names.name(near: coordinate) ?? "Map point", coordinate: coordinate))
            }, onDrag: drag, release: release,
            hiddenCategories: Set(PlannerPreviewPlaceCategory.allCases.filter { categories?.contains($0.rawValue) == false }),
            onPlace: choose,
            strokes: strokes,
            focus: focus, namer: names
        )
        .task { release = try? await PlannerService.shared.release() }
    }
}
#endif
