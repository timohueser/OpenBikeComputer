#if os(iOS)
import MapLibre
import OBCPlanner
import OBCDomain
import SwiftUI

struct PlannerMapPin: Identifiable, Equatable {
    /// `night` ends a day and shows the day's number.
    /// `spot` is the place of a tap on the map.
    /// `detour` is a stop of the ride that is not on its route.
    enum Kind: Equatable { case start, finish, stop, shape, night(Int), marker, place, spot, detour }
    let id: String
    let title: String
    let coordinate: Coordinate
    var category: PlaceCategory?
    /// The number of a stop in ride order.
    var number: Int?
    var kind: Kind = .place
    /// A press and hold picks the pin up; the drop moves it.
    var isDraggable = false
}

/// The map of the planner: the basemap, the route, the points and the places.
struct MapCanvas: UIViewRepresentable {
    let coordinates: [Coordinate]
    let pins: [PlannerMapPin]
    let selectedID: String?
    let cursor: Coordinate?
    var topInset: CGFloat = 0
    let bottomInset: CGFloat
    let fitRevision: Int
    let onSelect: (String) -> Void
    let onMapPoint: (Coordinate) -> Void
    /// A draggable pin was dropped at a new place.
    var onDrag: (String, Coordinate) -> Void = { _, _ in }
    var network = RouteNetwork.none
    let source: any PlannerDataSource
    let isOnline: Bool
    var hiddenCategories: Set<PlaceCategory> = []
    var highlightedCategories: Set<PlaceCategory> = []
    var onPlace: (MapPlace) -> Void = { _ in }
    /// Lines in place of the route line.
    var strokes: [MapStroke]?
    /// What a fit shows in place of the route and its pins.
    var focus: [Coordinate]?
    let handle: PlannerMapHandle
    @Environment(\.colorScheme) private var colorScheme

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> OBCNativeMapView {
        let map = OBCNativeMapView()
        handle.map = map
        map.delegate = context.coordinator
        map.accessibilityIdentifier = "planner.map"
        map.onFirstLayout = { [weak map, weak coordinator = context.coordinator] in
            guard let map, let coordinator else { return }
            coordinator.fit(map, animated: false)
        }
        let tap = UITapGestureRecognizer(target: context.coordinator, action: #selector(Coordinator.tapMap(_:)))
        tap.delegate = context.coordinator
        tap.cancelsTouchesInView = false
        map.addGestureRecognizer(tap)
        map.attributionButton.isHidden = true
        return map
    }

    func updateUIView(_ map: OBCNativeMapView, context: Context) {
        handle.top = topInset; map.top = topInset
        let coordinator = context.coordinator
        coordinator.parent = self
        map.load(source: source, dark: colorScheme == .dark, online: isOnline)
        coordinator.updatePlaces(map)
        if coordinator.coordinates != coordinates || coordinator.strokes != strokes {
            coordinator.coordinates = coordinates
            coordinator.strokes = strokes
            coordinator.drawRoute(map)
        }
        coordinator.updateNetworks(map)
        let pinsChanged = coordinator.pins != pins
        if pinsChanged {
            coordinator.pins = pins
            // A pin that stays keeps its view, so it moves and changes its face in place.
            var fresh = Dictionary(pins.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
            for case let annotation as PinAnnotation in map.annotations ?? [] {
                guard let pin = fresh.removeValue(forKey: annotation.pin.id), pin.isDraggable == annotation.pin.isDraggable else {
                    fresh[annotation.pin.id] = pins.first { $0.id == annotation.pin.id }
                    map.removeAnnotation(annotation); continue
                }
                annotation.show(pin)
            }
            coordinator.hideCrowded(map)
            map.addAnnotations(pins.filter { fresh[$0.id] != nil }.map(PinAnnotation.init))
        }
        if let cursor {
            coordinator.cursorAnnotation.coordinate = MapGeometry.clLocation(cursor)
            if !(map.annotations ?? []).contains(where: { $0 === coordinator.cursorAnnotation }) {
                map.addAnnotation(coordinator.cursorAnnotation)
            }
        } else {
            map.removeAnnotation(coordinator.cursorAnnotation)
        }
        if pinsChanged || coordinator.selectedID != selectedID || coordinator.pinAppearance != map.traitCollection.userInterfaceStyle {
            coordinator.selectedID = selectedID
            coordinator.pinAppearance = map.traitCollection.userInterfaceStyle
            for annotation in map.annotations ?? [] {
                guard let pin = annotation as? PinAnnotation, let view = map.view(for: pin) as? PlannerPinView else { continue }
                coordinator.style(view, pin: pin, traits: map.traitCollection)
            }
        }
        if coordinator.fitRevision != fitRevision {
            let animated = coordinator.fitRevision != nil
            coordinator.fitRevision = fitRevision
            // The first update precedes UIKit layout. Fit once the map has its screen bounds.
            DispatchQueue.main.async { coordinator.fit(map, animated: animated) }
        }
    }

    static func dismantleUIView(_ map: OBCNativeMapView, coordinator: Coordinator) {
        coordinator.places.stop(); map.stop()
    }

    final class PinAnnotation: MLNPointAnnotation {
        private(set) var pin: PlannerMapPin
        init(_ pin: PlannerMapPin) {
            self.pin = pin
            super.init()
            show(pin)
        }
        func show(_ pin: PlannerMapPin) {
            self.pin = pin
            title = pin.title
            coordinate = MapGeometry.clLocation(pin.coordinate)
        }
        required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }
    }

    final class Coordinator: NSObject, @preconcurrency MLNMapViewDelegate, UIGestureRecognizerDelegate {
        var parent: MapCanvas
        var coordinates: [Coordinate] = []
        var strokes: [MapStroke]?
        var pins: [PlannerMapPin] = []
        var fitRevision: Int?
        /// A tap on a pin reaches both native annotation selection and the map tap; the tap yields.
        private var pinSelectedAt: Date?
        var selectedID: String?
        var pinAppearance: UIUserInterfaceStyle?
        /// The found places without room at `crowdedZoom` and `crowdedDirection`.
        private var crowded: Set<String> = []
        private var crowdedZoom = 0.0, crowdedDirection = 0.0
        private struct PlaceFilter: Equatable { let shown, lit: Set<String>; let pinned: [String] }
        private var placeFilter: PlaceFilter?
        let cursorAnnotation = MLNPointAnnotation()
        let places = NativeViewportLayer(identifier: "highlighted-places")
        init(_ parent: MapCanvas) {
            self.parent = parent
            cursorAnnotation.title = "Elevation position"
        }

        func fit(_ map: OBCNativeMapView, animated: Bool) {
            let points = parent.focus ?? (parent.coordinates + parent.pins.map(\.coordinate))
            map.fit(points, top: parent.topInset, bottom: parent.bottomInset, animated: animated && !UIAccessibility.isReduceMotionEnabled)
        }

        func drawRoute(_ map: OBCNativeMapView, force: Bool = false) {
            map.draw(strokes ?? [MapStroke(coordinates: coordinates, color: Look.route)], force: force)
        }
        func mapViewDidFinishLoadingMap(_ mapView: MLNMapView) {
            (mapView as? OBCNativeMapView)?.didFinishLoadingMap()
        }
        func mapViewDidFailLoadingMap(_ mapView: MLNMapView, withError error: Error) {
            (mapView as? OBCNativeMapView)?.didFailLoadingMap()
        }
        func mapView(_ map: MLNMapView, didFinishLoading style: MLNStyle) {
            guard let map = map as? OBCNativeMapView else { return }
            drawRoute(map, force: true)
            placeFilter = nil
            updatePlaces(map)
            updateNetworks(map)
        }
        func updateNetworks(_ map: OBCNativeMapView) {
            for id in ["planner-networks", "planner-network-labels"] {
                for kind in RouteNetwork.shown { map.style?.layer(withIdentifier: "\(id)-\(kind.rawValue)")?.isVisible = kind == parent.network }
            }
        }
        func updatePlaces(_ map: OBCNativeMapView) {
            let shown = Set(PlaceCategory.allCases.filter { !parent.hiddenCategories.contains($0) }.map(\.rawValue))
            let highlighted = Set(parent.highlightedCategories.map(\.rawValue))
            let source = parent.source
            // A category with no query kind, such as cable cars, is ringed on the map's own places only: a search
            // without kinds would look for a place named "places".
            let kinds = NativePlaceKind.searchKinds(in: highlighted.intersection(shown))
            places.update(map, key: kinds.isEmpty ? nil : kinds.joined(separator: ","),
                          release: map.selectedRelease, maximumZoom: 13) { bounds, _, release in
                var query = PlannerSearchQuery(text: "places", view: bounds)
                query.kinds = kinds
                return try await NativePlaceKind.geoJSON(source.search(query, release: release))
            }
            let filter = PlaceFilter(shown: shown, lit: highlighted.intersection(shown), pinned: parent.pins.map(\.id).sorted())
            guard filter != placeFilter, let style = map.style else { return }
            placeFilter = filter
            func of(_ categories: Set<String>) -> NSPredicate { NSPredicate(format: "kind IN %@", NativePlaceKind.kinds(in: categories)) }
            // A pin stands for its place, so the map does not draw the place a second time. The place keeps its
            // room: without it, the map would draw a neighbour half under the pin.
            func show(_ id: String, _ predicate: NSPredicate?, without pinned: [Any]) {
                guard let layer = style.layer(withIdentifier: id) as? MLNSymbolStyleLayer else { return }
                if let predicate { layer.predicate = predicate }
                let opacity = NSExpression(mglJSONObject: ["case", ["in", ["id"], ["literal", pinned]], 0, 1])
                layer.iconOpacity = opacity; layer.textOpacity = opacity
            }
            let features = filter.pinned.compactMap(NativePlaceKind.feature).map { NSNumber(value: $0) }
            show("planner-poi-icons", of(filter.shown.subtracting(filter.lit)), without: features)
            show("planner-poi-highlight", of(filter.lit), without: features)
            show("highlighted-place-icons", nil, without: filter.pinned)
        }

        func mapView(_ map: MLNMapView, viewFor annotation: any MLNAnnotation) -> MLNAnnotationView? {
            if annotation === cursorAnnotation {
                let view = PlannerPinView(reuseIdentifier: "cursor")
                view.image = PlannerPin.cursor(map.traitCollection)
                view.isUserInteractionEnabled = false
                return view
            }
            // Nil for the rider's position, which the map draws itself.
            guard let pin = annotation as? PinAnnotation else { return nil }
            let view = map.dequeueReusableAnnotationView(withIdentifier: "pin") as? PlannerPinView
                ?? PlannerPinView(reuseIdentifier: "pin")
            view.annotation = annotation
            view.accessibilityIdentifier = "planner.pin.\(pin.pin.id)"
            view.canMove = pin.pin.isDraggable
            view.onDrop = { [weak self, weak map, weak view] center in
                guard let self, let map, let view else { return }
                let point = map.convert(center, toCoordinateFrom: view.superview)
                // The view stays where it was dropped until the plan has the new place.
                pin.coordinate = point
                self.parent.onDrag(pin.pin.id, Coordinate(latitude: point.latitude, longitude: point.longitude))
            }
            style(view, pin: pin, traits: map.traitCollection)
            return view
        }

        func style(_ view: PlannerPinView, pin: PinAnnotation, traits: UITraitCollection) {
            let selected = pin.pin.id == parent.selectedID
            let kind = pin.pin.kind
            view.accessibilityLabel = pin.pin.title
            view.show(PlannerPin.image(pin.pin, selected: selected, traits: traits), pops: selected && !view.isSelectedPin)
            view.isSelectedPin = selected
            // The points of the plan lie over the found places, and the chosen one over all.
            view.layer.zPosition = selected ? 2 : kind == .place ? 0 : 1
            view.isEnabled = selected || !crowded.contains(pin.pin.id)
            view.alpha = view.isEnabled ? 1 : 0
        }

        /// Where found places would lie over each other, the first of them shows. The others come as the map gets closer.
        func hideCrowded(_ map: MLNMapView) {
            (crowdedZoom, crowdedDirection) = (map.zoomLevel, map.direction)
            func point(_ pin: PlannerMapPin) -> CGPoint { map.convert(MapGeometry.clLocation(pin.coordinate), toPointTo: map) }
            var shown = pins.filter { $0.kind != .place }.map(point), hidden: Set<String> = []
            for pin in pins where pin.kind == .place {
                let at = point(pin)
                if shown.contains(where: { hypot($0.x - at.x, $0.y - at.y) < 21 }) { hidden.insert(pin.id) } else { shown.append(at) }
            }
            guard hidden != crowded else { return }
            crowded = hidden
            UIView.animate(withDuration: 0.2, delay: 0, options: .allowUserInteraction) {
                for case let pin as PinAnnotation in map.annotations ?? [] {
                    guard let view = map.view(for: pin) as? PlannerPinView else { continue }
                    view.isEnabled = view.isSelectedPin || !hidden.contains(pin.pin.id)
                    view.alpha = view.isEnabled ? 1 : 0
                }
            }
        }
        func mapViewRegionIsChanging(_ map: MLNMapView) {
            parent.handle.moved()
            (map as? OBCNativeMapView)?.uncover()
            if abs(map.zoomLevel - crowdedZoom) > 0.2 || abs((map.direction - crowdedDirection).remainder(dividingBy: 360)) > 10 { hideCrowded(map) }
        }

        func mapView(_ map: MLNMapView, regionDidChangeWith reason: MLNCameraChangeReason, animated: Bool) {
            if !reason.isDisjoint(with: [.gesturePan, .gesturePinch, .gestureZoomIn, .gestureZoomOut, .gestureOneFingerZoom]) { parent.handle.onMove() }
            parent.handle.rested()
            if map.zoomLevel != crowdedZoom || map.direction != crowdedDirection { hideCrowded(map) }
            if let map = map as? OBCNativeMapView { updateNetworks(map); updatePlaces(map); map.viewportSettled() }
        }

        func mapView(_ map: MLNMapView, didSelect annotation: any MLNAnnotation) {
            guard let pin = annotation as? PinAnnotation, pin.pin.kind != .spot else { return }
            pinSelectedAt = Date()
            parent.onSelect(pin.pin.id)
            map.deselectAnnotation(annotation, animated: false)
        }

        @objc func tapMap(_ recognizer: UITapGestureRecognizer) {
            guard let map = recognizer.view as? OBCNativeMapView else { return }
            let location = recognizer.location(in: map)
            let point = map.convert(location, toCoordinateFrom: map)
            // Native annotation's selection may land just after this tap; give it a moment, then yield to it.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { [weak self] in
                guard let self, self.pinSelectedAt.map({ Date().timeIntervalSince($0) > 0.4 }) ?? true else { return }
                if let place = map.place(at: location) { return self.parent.onPlace(place) }
                self.parent.onMapPoint(Coordinate(latitude: point.latitude, longitude: point.longitude))
            }
        }

        func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
            var view = touch.view
            while let current = view {
                if current is MLNAnnotationView { return false }
                view = current.superview
            }
            return true
        }

        func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer,
                               shouldRequireFailureOf otherGestureRecognizer: UIGestureRecognizer) -> Bool {
            guard let tap = otherGestureRecognizer as? UITapGestureRecognizer else { return false }
            return tap.numberOfTapsRequired > 1
        }
    }
}
#endif
