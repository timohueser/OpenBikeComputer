#if os(iOS)
import MapLibre
import MapKit
import OBCDomain
import OBCPlanner
import SwiftUI

struct MapStroke: Equatable {
    var coordinates: [Coordinate]
    var color: Color
    var isCased = true
    static let width: CGFloat = 4.6
}

/// The basemap with lines on it. Its sources change only at rest.
@MainActor
final class OBCNativeMapView: MLNMapView {
    var onFirstLayout: (() -> Void)?
    private var laidOut = false
    private var loading: Task<Void, Never>?
    private var retry: (() -> Void)?
    private var styleKey: String?
    private(set) var selectedRelease: PlannerRelease?
    private let notice = UIButton(type: .system)
    private let noticeText = UILabel()
    private var availability = NativeMapLoadState.loading
    private var strokes: [MapStroke]?
    /// MapLibre keeps the line pattern of a layer id that a solid line held, so each draw takes new ids.
    private var strokeGeneration = 0
    private var refreshViewport: (() -> Void)?

    init() {
        super.init(frame: .zero, styleURL: Bundle.module.url(forResource: "blank", withExtension: "json", subdirectory: "Map")!)
        isPitchEnabled = false
        // `NorthKey` is the compass.
        showsCompassView = false
        logoView.isHidden = true
        noticeText.font = Look.wordFont(13)
        noticeText.adjustsFontForContentSizeCategory = true
        noticeText.textColor = UIColor(Look.ink)
        notice.backgroundColor = UIColor(Look.panel)
        notice.layer.cornerRadius = 5; notice.clipsToBounds = true
        noticeText.numberOfLines = 0
        noticeText.isAccessibilityElement = false
        notice.addSubview(noticeText)
        notice.accessibilityIdentifier = "map.availability"
        notice.isHidden = true
        addSubview(notice)
        notice.isUserInteractionEnabled = true
        notice.addTarget(self, action: #selector(retryLoading), for: .touchUpInside)
        registerForTraitChanges([UITraitPreferredContentSizeCategory.self]) { (map: OBCNativeMapView, _) in
            map.setNeedsLayout()
        }
    }
    required init?(coder: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layoutSubviews() {
        super.layoutSubviews()
        let size = noticeText.sizeThatFits(CGSize(width: max(0, bounds.width - 102), height: .greatestFiniteMagnitude))
        notice.frame = CGRect(x: 8, y: safeAreaInsets.top + 8, width: size.width + 12, height: size.height + 8)
        noticeText.frame = notice.bounds.insetBy(dx: 6, dy: 4)
        if !laidOut, bounds.width > 0, bounds.height > 0 {
            laidOut = true
            onFirstLayout?()
        }
    }

    func load(source: any PlannerDataSource, dark: Bool, online: Bool) {
        let visible = visibleCoordinateBounds
        let bounds = [visible.sw.longitude, visible.sw.latitude, visible.ne.longitude, visible.ne.latitude]
        let key = "\(dark)-\(online)-\(source.supportsOffline ? bounds.description : "")"
        guard key != styleKey else { return }
        styleKey = key
        refreshViewport = { [weak self] in
            self?.load(source: source, dark: dark, online: online)
        }
        retry = { [weak self] in
            self?.styleKey = nil
            self?.load(source: source, dark: dark, online: online)
        }
        loading?.cancel()
        if !online && !source.supportsOffline {
            availability = .offline
            updateCoverageStatus()
            styleURL = Bundle.module.url(forResource: "blank", withExtension: "json", subdirectory: "Map")!
            return
        }
        if selectedRelease == nil { availability = .loading; updateCoverageStatus() }
        loading = Task { [weak self] in
            do {
                let selected: PlannerRelease
                if source.supportsOffline {
                    selected = try await source.mapRelease(bounds: OfflineMap.valid(bounds) ? bounds : nil, allowNetwork: online)
                } else { selected = try await source.release() }
                try Task.checkCancellation()
                let url = try MapStyle.url(release: selected, dark: dark)
                guard let self else { return }
                self.selectedRelease = selected
                if self.styleURL != url || self.availability == .failed { self.availability = .loading; self.styleURL = url }
                else { self.updateCoverageStatus() }
                if abs(self.centerCoordinate.latitude) < 0.01, abs(self.centerCoordinate.longitude) < 0.01 { self.showRelease() }
            } catch is CancellationError {} catch {
                // The drawn track stays visible when the basemap cannot load.
                guard !Task.isCancelled else { return }
                self?.availability = .failed
                self?.updateCoverageStatus()
            }
        }
    }

    @objc private func retryLoading() { retry?() }
    func viewportSettled() { refreshViewport?() }

    func showNotice(_ text: String?) {
        noticeText.text = text; notice.accessibilityLabel = text
        notice.isHidden = text == nil; setNeedsLayout()
    }
    /// Nothing that shows lies in the region of the release.
    var isOutside: Bool {
        let bounds = visibleCoordinateBounds
        return selectedRelease.map { release in
            bounds.ne.longitude < release.bounds[0] || bounds.sw.longitude > release.bounds[2]
                || bounds.ne.latitude < release.bounds[1] || bounds.sw.latitude > release.bounds[3]
        } ?? false
    }
    func showRelease() {
        guard let area = selectedRelease?.bounds else { return }
        setCenter(CLLocationCoordinate2D(latitude: (area[1] + area[3]) / 2, longitude: (area[0] + area[2]) / 2), zoomLevel: 8, animated: false)
    }
    func updateCoverageStatus() {
        let bounds = visibleCoordinateBounds
        if availability == .ready, selectedRelease?.isLocal == true {
            let covered = selectedRelease.map { release in
                bounds.sw.longitude >= release.bounds[0] && bounds.sw.latitude >= release.bounds[1]
                    && bounds.ne.longitude <= release.bounds[2] && bounds.ne.latitude <= release.bounds[3]
            } ?? false
            showNotice(covered ? "Offline map" : "Offline map · Part of this area is not downloaded.")
        } else { showNotice(availability.message(outsideRegion: isOutside)) }
    }

    func didFinishLoadingMap() {
        guard availability == .loading, styleURL.lastPathComponent != "blank.json" else { return }
        availability = .ready
        if let strokes { draw(strokes, force: true) }
        updateCoverageStatus()
    }
    func didFailLoadingMap() {
        guard availability != .offline else { return }
        availability = .failed
        updateCoverageStatus()
    }

    func stop() { loading?.cancel(); loading = nil; delegate = nil }

    private func installPOIImages(_ style: MLNStyle) {
        // The shared web style creates these images at runtime; they are absent from its sprite atlas.
        guard style.image(forName: "poi-camp-light") == nil else { return }
        for category in PlaceCategory.allCases {
            style.setImage(PlannerPin.place(category, radius: 12, icon: 13, traitCollection), forName: "lit-\(category.rawValue)")
        }
        for dark in [false, true] {
            let traits = UITraitCollection(userInterfaceStyle: dark ? .dark : .light)
            let halo = UIColor(Look.panel).resolvedColor(with: traits), ink = UIColor(Look.ink).resolvedColor(with: traits)
            for category in PlaceCategory.allCases {
                let image = UIGraphicsImageRenderer(size: CGSize(width: 22, height: 22)).image { context in
                    let box = CGRect(x: 3, y: 3, width: 16, height: 16), path = Look.path(of: category)
                    PlannerPin.stroke(path, in: box, width: 4, halo, context.cgContext)
                    PlannerPin.stroke(path, in: box, width: 1.4, ink, context.cgContext)
                }
                style.setImage(image, forName: "poi-\(category.rawValue)-\(dark ? "dark" : "light")")
            }
        }
    }

    func draw(_ lines: [MapStroke], force: Bool = false) {
        guard let style else { return }
        installPOIImages(style)
        guard force || strokes != lines else { return }
        strokes = lines
        strokeGeneration += 1
        for layer in style.layers where layer.identifier.hasPrefix("obc-line-") { style.removeLayer(layer) }
        for source in style.sources where source.identifier.hasPrefix("obc-line-") { style.removeSource(source) }
        var groups: [[MapStroke]] = []
        for line in lines where line.coordinates.count > 1 {
            if let index = groups.firstIndex(where: { group in
                let first = group[0]
                return first.color == line.color && first.isCased == line.isCased
            }) { groups[index].append(line) } else { groups.append([line]) }
        }
        for (index, group) in groups.enumerated() {
            let line = group[0]
            let shapes = group.map { stroke -> MLNPolyline in
                var coordinates = MapGeometry.clLocations(stroke.coordinates)
                return MLNPolyline(coordinates: &coordinates, count: UInt(coordinates.count))
            }
            let shape = MLNShapeCollection(shapes: shapes)
            let id = "obc-line-\(strokeGeneration)-\(index)"
            let source = MLNShapeSource(identifier: id, shape: shape, options: [.simplificationTolerance: 0.375])
            style.addSource(source)
            if line.isCased {
                let casing = MLNLineStyleLayer(identifier: id + "-case", source: source)
                casing.lineColor = NSExpression(forConstantValue: UIColor(Look.panel).resolvedColor(with: traitCollection))
                casing.lineWidth = NSExpression(forConstantValue: MapStroke.width + 3.6)
                casing.lineJoin = NSExpression(forConstantValue: "round")
                casing.lineCap = NSExpression(forConstantValue: "round")
                style.addLayer(casing)
            }
            let layer = MLNLineStyleLayer(identifier: id, source: source)
            layer.lineColor = NSExpression(forConstantValue: UIColor(line.color).resolvedColor(with: traitCollection))
            layer.lineWidth = NSExpression(forConstantValue: MapStroke.width)
            layer.lineJoin = NSExpression(forConstantValue: "round")
            layer.lineCap = NSExpression(forConstantValue: "round")
            style.addLayer(layer)
        }
    }

    /// The mapped place that a finger touches at `point`.
    func place(at point: CGPoint) -> MapPlace? {
        let features = visibleFeatures(in: CGRect(x: point.x - 10, y: point.y - 10, width: 20, height: 20),
                                       styleLayerIdentifiers: ["planner-poi-highlight", "planner-poi-icons", "highlighted-place-icons"])
        guard let feature = features.first as? MLNPointFeature, let kind = feature.attributes["kind"] as? String else { return nil }
        func text(_ key: String) -> String? { feature.attributes[key] as? String }
        let coordinate = Coordinate(latitude: text("lat").flatMap(Double.init) ?? feature.coordinate.latitude,
                                    longitude: text("lon").flatMap(Double.init) ?? feature.coordinate.longitude)
        return MapPlace(id: NativePlaceKind.source(for: feature.identifier) ?? "\(kind)-\(coordinate.latitude)-\(coordinate.longitude)",
                        name: text("name:en") ?? text("name") ?? NativePlaceKind.entries[kind]?.label ?? "Place", coordinate: coordinate,
                        kind: NativePlaceKind.kind(for: kind), label: NativePlaceKind.label(of: kind), hours: text("opening_hours"),
                        website: text("website"), phone: text("phone"), description: text("description"), detailsLoaded: feature.attributes["description"] != nil)
    }

    func fit(_ points: [Coordinate], top: CGFloat = 0, bottom: CGFloat = 0, animated: Bool = false) {
        guard !points.isEmpty, bounds.width > 0, bounds.height > top + bottom + 80 else { return }
        let region = MapGeometry.boundingRegion(for: points)
        let sw = CLLocationCoordinate2D(latitude: region.center.latitude - region.span.latitudeDelta / 2,
                                       longitude: region.center.longitude - region.span.longitudeDelta / 2)
        let ne = CLLocationCoordinate2D(latitude: region.center.latitude + region.span.latitudeDelta / 2,
                                       longitude: region.center.longitude + region.span.longitudeDelta / 2)
        setVisibleCoordinateBounds(MLNCoordinateBounds(sw: sw, ne: ne),
                                   edgePadding: UIEdgeInsets(top: top + 30, left: 24, bottom: bottom + 30, right: 24),
                                   animated: animated, completionHandler: nil)
    }
}
#endif
