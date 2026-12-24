#if os(iOS)
import MapLibre
import OBCDomain
import OBCPlanner
import SwiftUI

/// The map of a ride: the route, the ridden part of the way, and the rider.
struct RecordMap: UIViewRepresentable {
    /// What the map moves to. A new revision moves it again.
    /// Without a line it goes to the rider; iOS asks for the location only when `asks` is true.
    struct Shot: Equatable { var line: [Coordinate]?; var asks = false; var revision = 0 }

    let source: any PlannerDataSource
    let isOnline: Bool
    let route: [Coordinate]
    /// The ends of the route, the stops of the ride, and the places that the rider looks at.
    let pins: [PlannerMapPin]
    let selected: String?
    let ridden: [RidePoint]
    let isRiding: Bool
    /// A map that nobody sees asks for no position.
    let isOpen: Bool
    /// Drawn as seldom as the rider moves, because that takes the least power.
    let isLocked: Bool
    let shot: Shot
    /// The height of the drawer over the map.
    let bottom: CGFloat
    let handle: PlannerMapHandle
    /// The map stays with the rider until a finger moves it.
    @Binding var follows: Bool
    /// On a ride the direction of travel is up, not north.
    @Binding var turns: Bool
    let onTap: (Touched) -> Void
    enum Touched { case pin(String), place(MapPlace), spot(Coordinate) }

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> OBCNativeMapView {
        let map = OBCNativeMapView()
        handle.map = map
        map.delegate = context.coordinator
        map.automaticallyAdjustsContentInset = false
        map.attributionButton.isHidden = true
        map.accessibilityIdentifier = "record.map"
        map.tintColor = UIColor(Color(day: 0x2F6FB5, tent: 0x6FA8E0))
        map.onFirstLayout = { [weak map, weak coordinator = context.coordinator] in if let map { coordinator?.aim(map, animated: false) } }
        let tap = UITapGestureRecognizer(target: context.coordinator, action: #selector(Coordinator.tap(_:)))
        tap.delegate = context.coordinator
        tap.cancelsTouchesInView = false
        map.addGestureRecognizer(tap)
        return map
    }

    func updateUIView(_ map: OBCNativeMapView, context: Context) {
        let coordinator = context.coordinator, old = coordinator.parent
        coordinator.parent = self
        map.load(source: source, dark: false, online: isOnline)
        if old.isLocked != isLocked {
            // Each new position starts the glide of MapLibre anew, so a map that is drawn this seldom would never arrive. While it is locked, it jumps.
            map.userTrackingMode = isLocked ? .none : coordinator.following
            map.preferredFramesPerSecond = isLocked ? .init(rawValue: 2) : .default
        }
        var isNew = coordinator.shot != shot
        // The way ahead gets more room than the way back.
        let inset = UIEdgeInsets(top: isRiding && turns && shot.line == nil ? max(0, map.bounds.height - bottom) * 0.36 : 0, left: 0, bottom: bottom, right: 0)
        if map.contentInset != inset {
            // A new inset stops the map on its way.
            isNew = isNew || coordinator.isMoving
            map.setContentInset(inset, animated: false, completionHandler: nil)
        }
        if old.route != route || old.pins != pins || old.selected != selected { coordinator.showPins(map) }
        if old.route != route { coordinator.drawRoute(map) } else if old.ridden.count != ridden.count { coordinator.drawRide(map) }
        if !isOpen { map.showsUserLocation = false } else if old.isRiding != isRiding, map.showsUserLocation {
            // MapLibre asks for the face of the rider only when it shows the position anew.
            map.showsUserLocation = false; map.showsUserLocation = true
        }
        // The first shot comes with the first layout.
        if coordinator.shot != nil, isNew { DispatchQueue.main.async { coordinator.aim(map, animated: true) } }
    }

    static func dismantleUIView(_ map: OBCNativeMapView, coordinator: Coordinator) { map.stop() }

    @MainActor final class Coordinator: NSObject, @preconcurrency MLNMapViewDelegate, UIGestureRecognizerDelegate {
        var parent: RecordMap
        private(set) var shot: Shot?
        /// The map waits for the first position of the rider.
        private var isWaiting = false
        /// The map is on its way to the shot.
        private(set) var isMoving = false
        private var moves = 0
        private static let close = 14.2
        init(_ parent: RecordMap) { self.parent = parent }
        var following: MLNUserTrackingMode { parent.isRiding && parent.turns ? .followWithCourse : .follow }

        func aim(_ map: OBCNativeMapView, animated: Bool) {
            shot = parent.shot
            moves += 1
            let animated = animated && !UIAccessibility.isReduceMotionEnabled, move = moves
            map.showsUserLocation = parent.isOpen && (parent.shot.asks || !parent.handle.isAsking)
            let here = map.userLocation?.location?.coordinate
            isWaiting = parent.shot.line == nil && here == nil
            if let line = parent.shot.line {
                map.userTrackingMode = .none
                map.fit(line, animated: animated)
            } else if let here {
                isMoving = true
                // A map that is with the rider keeps the zoom that the rider gave it.
                map.setCenter(here, zoomLevel: map.userTrackingMode == .none ? Self.close : map.zoomLevel, direction: direction(map), animated: animated) { [weak self, weak map] in
                    // A move that another one stopped ends here too.
                    guard let self, move == moves else { return }
                    isMoving = false
                    if !parent.isLocked { map?.userTrackingMode = following }
                }
            }
            isMoving = animated && !isWaiting
        }
        /// The rider's direction of travel. Someone who stands has none.
        private func direction(_ map: MLNMapView) -> CLLocationDirection {
            guard following == .followWithCourse, let course = map.userLocation?.location?.course, course >= 0 else { return map.direction }
            return course
        }
        func mapView(_ map: MLNMapView, didUpdate userLocation: MLNUserLocation?) {
            guard let map = map as? OBCNativeMapView, let here = userLocation?.location?.coordinate else { return }
            if isWaiting { aim(map, animated: true) } else if parent.isLocked { map.setCenter(here, zoomLevel: map.zoomLevel, direction: direction(map), animated: false) }
        }

        func drawRoute(_ map: OBCNativeMapView) {
            map.draw([MapStroke(coordinates: parent.route, color: Look.route)], force: true)
            drawRide(map)
        }
        func showPins(_ map: OBCNativeMapView) {
            for case let pin as MLNPointAnnotation in map.annotations ?? [] { map.removeAnnotation(pin) }
            map.addAnnotations(parent.pins.map(MapCanvas.PinAnnotation.init))
        }
        /// The ridden way keeps one source, because it grows every second. It lies over the route.
        func drawRide(_ map: OBCNativeMapView) {
            guard let style = map.style else { return }
            var pieces: [[Coordinate]] = []
            for point in parent.ridden { if point.segmentStart || pieces.isEmpty { pieces.append([]) }; pieces[pieces.count - 1].append(point.coordinate) }
            let shape = MLNShapeCollection(shapes: pieces.filter { $0.count > 1 }.map { piece in
                var line = MapGeometry.clLocations(piece)
                return MLNPolyline(coordinates: &line, count: UInt(line.count))
            })
            let source = style.source(withIdentifier: "ride") as? MLNShapeSource ?? {
                let source = MLNShapeSource(identifier: "ride", shape: nil, options: [.simplificationTolerance: 0.375])
                style.addSource(source)
                return source
            }()
            source.shape = shape
            let layers = style.layers.map(\.identifier)
            guard layers.last != "ride-line" else { return }
            for id in ["ride-case", "ride-line"] { if let layer = style.layer(withIdentifier: id) { style.removeLayer(layer) } }
            for (id, color, width) in [("ride-case", Look.panel, MapStroke.width + 3.6), ("ride-line", Look.rust, MapStroke.width)] {
                let layer = MLNLineStyleLayer(identifier: id, source: source)
                layer.lineColor = NSExpression(forConstantValue: UIColor(color)); layer.lineWidth = NSExpression(forConstantValue: width)
                layer.lineJoin = NSExpression(forConstantValue: "round"); layer.lineCap = NSExpression(forConstantValue: "round")
                style.addLayer(layer)
            }
        }

        func mapView(_ map: MLNMapView, didFinishLoading style: MLNStyle) { if let map = map as? OBCNativeMapView { drawRoute(map); showPins(map) } }
        func mapViewDidFinishLoadingMap(_ map: MLNMapView) {
            guard let map = map as? OBCNativeMapView else { return }
            map.didFinishLoadingMap(); drawRide(map)
        }
        func mapViewDidFailLoadingMap(_ map: MLNMapView, withError error: any Error) { (map as? OBCNativeMapView)?.didFailLoadingMap() }
        func mapViewRegionIsChanging(_ map: MLNMapView) { (map as? OBCNativeMapView)?.uncover(); parent.handle.moved() }
        func mapView(_ map: MLNMapView, regionDidChangeAnimated animated: Bool) {
            isMoving = false
            // A way that goes nearly north stays as it is.
            if parent.follows, following == .followWithCourse { parent.handle.moved() } else { parent.handle.rested() }
            if let map = map as? OBCNativeMapView { map.updateCoverageStatus(); map.viewportSettled() }
        }
        func mapView(_ map: MLNMapView, didChange mode: MLNUserTrackingMode, animated: Bool) {
            let follows = mode != .none || parent.isLocked || parent.handle.isTurning || isMoving
            DispatchQueue.main.async {
                if self.parent.follows != follows { withAnimation(.arrive) { self.parent.follows = follows } }
                // Two fingers that turn the map end the direction of travel too.
                if mode == .follow, self.parent.isRiding, self.parent.turns { withAnimation(.arrive) { self.parent.turns = false } }
            }
        }
        func mapView(_ map: MLNMapView, viewFor annotation: any MLNAnnotation) -> MLNAnnotationView? {
            // Before the ride, the rider is the blue dot of MapLibre.
            if annotation is MLNUserLocation { return parent.isRiding ? RiderView() : nil }
            guard let pin = annotation as? MapCanvas.PinAnnotation else { return nil }
            let view = PlannerPinView(reuseIdentifier: "pin"), isSelected = pin.pin.id == parent.selected
            view.image = PlannerPin.image(pin.pin, selected: isSelected, traits: map.traitCollection)
            view.accessibilityLabel = pin.pin.title
            view.layer.zPosition = isSelected ? 2 : pin.pin.kind == .place ? 0 : 1
            view.isUserInteractionEnabled = false
            return view
        }

        /// A pin counts before the place under it. Without the ride there is nothing to stop for.
        @objc func tap(_ recognizer: UITapGestureRecognizer) {
            guard parent.isRiding, let map = recognizer.view as? OBCNativeMapView else { return }
            let point = recognizer.location(in: map)
            func distance(_ pin: PlannerMapPin) -> CGFloat {
                let at = map.convert(MapGeometry.clLocation(pin.coordinate), toPointTo: map)
                return hypot(at.x - point.x, at.y - point.y)
            }
            let pins = parent.pins.filter { ![.start, .finish].contains($0.kind) }
            if let pin = pins.min(by: { distance($0) < distance($1) }), distance(pin) < 24 { return parent.onTap(.pin(pin.id)) }
            if let place = map.place(at: point) { return parent.onTap(.place(place)) }
            let at = map.convert(point, toCoordinateFrom: map)
            parent.onTap(.spot(Coordinate(latitude: at.latitude, longitude: at.longitude)))
        }
        /// Two taps bring the map closer.
        func gestureRecognizer(_ tap: UIGestureRecognizer, shouldRequireFailureOf other: UIGestureRecognizer) -> Bool {
            (other as? UITapGestureRecognizer)?.numberOfTapsRequired ?? 0 > 1
        }
    }
}

/// The rider on the way: an arrow in the direction of the ride.
private final class RiderView: MLNUserLocationAnnotationView {
    private let arrow = UIImageView(image: UIGraphicsImageRenderer(size: CGSize(width: 44, height: 44)).image { context in
        let shape = UIBezierPath()
        shape.move(to: CGPoint(x: 22, y: 3)); shape.addLine(to: CGPoint(x: 36, y: 37)); shape.addLine(to: CGPoint(x: 22, y: 30)); shape.addLine(to: CGPoint(x: 8, y: 37)); shape.close()
        shape.lineJoinStyle = .round
        UIColor(Look.panel).setStroke(); shape.lineWidth = 6; shape.stroke()
        UIColor(Look.onAmber).setStroke(); shape.lineWidth = 3; shape.stroke()
        UIColor(Look.amber).setFill(); shape.fill()
    })

    private var course: CLLocationDirection?

    override func update() {
        if arrow.superview == nil { frame.size = arrow.bounds.size; addSubview(arrow); accessibilityLabel = "Your position" }
        guard let course = userLocation?.location?.course, course >= 0, let map = mapView else { return }
        let angle = CGAffineTransform(rotationAngle: (course - map.direction) * .pi / 180)
        // A new course glides. A turn of the map takes the arrow along at once.
        guard course != self.course else { arrow.transform = angle; return }
        self.course = course
        UIView.animate(withDuration: 0.3, delay: 0, options: .beginFromCurrentState) { self.arrow.transform = angle }
    }
}
#endif
