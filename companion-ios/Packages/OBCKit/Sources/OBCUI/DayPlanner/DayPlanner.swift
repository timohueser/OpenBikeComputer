#if os(iOS)
import OBCDomain
import SwiftUI

public struct DayPlanner: View {
    private let model: PlannerPreviewModel
    @State private var namer = PlannerPlaceNamer()
    @State private var fit = 0
    @State private var selection: String?
    @State private var candidate: PlannerPreviewPlace?
    @State private var fraction: Double?
    @State private var trace: DayTrace?
    @State private var query = ""
    @FocusState private var searching: Bool
    @Environment(\.dismiss) private var dismiss

    public init(model: PlannerPreviewModel) {
        self.model = model
    }

    public var body: some View {
        VStack(spacing: 0) {
            map.overlay {
                if !query.isEmpty {
                    PlaceMatches(query: query, model: model) { place in
                        choose(place)
                        fit += 1
                    }
                }
            }
            VStack(spacing: 8) {
                if model.hasRoute, let trace {
                    trace.profile(fraction: $fraction)
                        .opacity(model.canSave ? 1 : 0.55)
                        .disabled(!model.canSave)
                }
                actions.frame(minHeight: 52)
            }
            .padding(.horizontal)
            .padding(.vertical, 10)
        }
        .background(OBCTheme.page)
        .navigationTitle(model.hasRoute ? model.routeTitle : model.start.map { "From \($0.name)" } ?? "New route")
        .navigationBarTitleDisplayMode(.inline)
        .toolbar {
            ToolbarItemGroup(placement: .topBarTrailing) {
                if model.canUndo {
                    Button("Undo", systemImage: "arrow.uturn.backward") {
                        clearSelection()
                        model.undo()
                    }
                }
                if model.canRedo {
                    Button("Redo", systemImage: "arrow.uturn.forward") {
                        clearSelection()
                        model.redo()
                    }
                }
                Button("Fit route", systemImage: "arrow.up.left.and.arrow.down.right") { fit += 1 }
            }
        }
        .task(id: model.routingRevision) {
            fraction = nil
            guard model.hasRoute else { trace = nil; return }
            if !model.canSave { await model.calculateRoute() }
            guard !Task.isCancelled, model.canSave else { return }
            if trace == nil { fit += 1 }
            trace = DayTrace(model: model)
        }
    }

    private var map: some View {
        let line = trace?.line
        let cursor = fraction.flatMap { value in line.map { $0.coordinate(at: value * $0.length) } }
        return PlannerPreviewMap(
            coordinates: trace?.coordinates ?? [], routeLine: line, pins: pins,
            selectedID: selection ?? candidate?.id, cursor: cursor, bottomInset: 0, fitRevision: fit,
            onSelect: { id, _ in
                guard id != candidate?.id else { return }
                candidate = nil
                selection = selection == id ? nil : id
            },
            onMapPoint: { coordinate, _ in
                let name = namer.name(near: coordinate) ?? PlannerPreviewModel.mapPointName
                choose(.init(id: UUID().uuidString, name: name, coordinate: coordinate))
            },
            onDrag: { id, coordinate in
                clearSelection()
                model.movePoint(id: id, to: coordinate, name: namer.name(near: coordinate))
            },
            release: model.release, source: model.service, onPlace: choose,
            focus: model.start == nil ? Self.example.points.map(\.coordinate) : nil, namer: namer
        )
    }

    public static let example = PlannerPlan(points: [
        PlanPoint(id: "interlaken", label: "Interlaken", coordinate: .init(latitude: 46.6901, longitude: 7.8694), kind: .start),
        PlanPoint(id: "meiringen", label: "Meiringen", coordinate: .init(latitude: 46.7270, longitude: 8.1852), kind: .finish)
    ], mode: .route, bike: "gravel", routeOrder: [])

    private var pins: [PlannerPreviewMapPin] {
        var result = model.points.enumerated().map { index, point in
            PlannerPreviewMapPin(id: point.id, title: point.place.name, coordinate: point.place.coordinate,
                                 kind: index == 0 ? .start : model.isEndpoint(point.id) ? .finish : .shape,
                                 isDraggable: true)
        }
        if let candidate {
            result.append(.init(id: candidate.id, title: candidate.name, coordinate: candidate.coordinate))
        }
        return result
    }

    private func clearSelection() {
        selection = nil
        candidate = nil
        searching = false
        query = ""
    }

    private func choose(_ place: PlannerPreviewPlace) {
        let moving = selection
        clearSelection()
        if let moving {
            model.movePoint(id: moving, to: place.coordinate, name: place.name)
        } else if model.start == nil {
            model.setStart(place)
        } else if !model.hasRoute {
            model.setFinish(place)
        } else if model.canSave {
            candidate = place
        }
    }

    @ViewBuilder private var actions: some View {
        if let selection {
            HStack {
                Button("Done", action: clearSelection).frame(minHeight: 44)
                Spacer()
                Text("Tap map to move").font(.subheadline)
                Spacer()
                Button("Remove", role: .destructive) {
                    clearSelection()
                    model.removePoint(id: selection)
                }.frame(minHeight: 44)
            }
        } else if let candidate {
            HStack {
                Button("Cancel", action: clearSelection).frame(minHeight: 44)
                Button("Route via here") {
                    clearSelection()
                    model.shapeRoute(via: candidate.coordinate)
                }
                .buttonStyle(.obcPrimary)
            }
        } else if !model.hasRoute {
            searchField
        } else if let error = model.routeError {
            HStack {
                Text(error).font(.footnote).foregroundStyle(OBCTheme.danger)
                Button("Retry") { model.retryRoute() }.frame(minHeight: 44)
            }
        } else if model.canSave {
            HStack {
                Text("Tap the map to add a point")
                    .font(.subheadline).foregroundStyle(OBCTheme.secondary)
                Spacer()
                Button("Done") { dismiss() }.buttonStyle(.obcPrimary(fullWidth: false))
            }
        } else {
            ProgressView(trace == nil ? "Finding a route…" : "Updating route…")
        }
    }

    private var searchField: some View {
        HStack {
            OBCSearchField(text: $query, prompt: model.start == nil ? "Find a start or tap the map" : "Find a finish or tap the map")
                .focused($searching)
            if searching || !query.isEmpty {
                Button("Cancel", action: clearSelection).frame(minHeight: 44)
            }
        }
    }
}
#endif
