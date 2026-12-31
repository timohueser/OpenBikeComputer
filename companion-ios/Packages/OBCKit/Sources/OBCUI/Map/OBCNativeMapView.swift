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
    var width: CGFloat = Self.width
    /// One of many: a hair from afar, and as wide as `width` close up.
    var isOneOfMany = false
    static let width: CGFloat = 4.6

    /// The lines of one look share a layer.
    fileprivate func looks(as other: Self) -> Bool { color == other.color && isCased == other.isCased && width == other.width && isOneOfMany == other.isOneOfMany }
}

/// The basemap with lines on it. Its sources change only at rest.
@MainActor
final class OBCNativeMapView: MLNMapView {
    var onFirstLayout: (() -> Void)?
    /// The height of what lies over the upper edge.
    var top: CGFloat = 0 { didSet { if top != oldValue { setNeedsLayout() } } }
    /// The map shows the place it was made for.
    private(set) var laidOut = false
    private var loading: Task<Void, Never>?
    private var retry: (() -> Void)?
    private var styleKey: String?
    private(set) var selectedRelease: PlannerRelease?
    private let notice = UIButton(type: .system)
    private let noticeText = UILabel()
    private var availability = NativeMapLoadState.loading
    /// The picture of the style that goes.
    private var old: UIView?
    private var strokes: [MapStroke]?
    /// The layers of the lines, the lowest first.
    private var drawn: [(id: String, lines: [MapStroke])] = []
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
        notice.frame = CGRect(x: 8, y: safeAreaInsets.top + top + 8, width: size.width + 12, height: size.height + 8)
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
        guard key != styleKey else { return updateCoverageStatus() }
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
                if self.styleURL != url || self.availability == .failed { self.cover(); self.availability = .loading; self.styleURL = url }
                else { self.updateCoverageStatus() }
                if abs(self.centerCoordinate.latitude) < 0.01, abs(self.centerCoordinate.longitude) < 0.01 { self.showRelease() }
            } catch is CancellationError {} catch {
                // The drawn track stays visible when the basemap cannot load. A map that is there stays as it is.
                guard !Task.isCancelled, let self else { return }
                if availability != .ready { availability = .failed }
                updateCoverageStatus()
            }
        }
    }

    @objc private func retryLoading() { retry?() }
    func viewportSettled() { refreshViewport?() }

    func showNotice(_ text: String?) {
        guard text != noticeText.text else { return }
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
        // A map of the phone that ends in the view means that there is no signal.
        let view = visibleCoordinateBounds, corners = [view.sw, view.ne].map { Coordinate(latitude: $0.latitude, longitude: $0.longitude) }
        let isCut = selectedRelease.map { release in release.isLocal && !corners.allSatisfy(release.contains) } ?? false
        showNotice(availability == .ready && !isOutside && isCut ? "The rest of this map needs a signal." : availability.message(outsideRegion: isOutside))
    }

    /// Keeps the picture of the map until the next style is complete.
    private func cover() {
        guard availability == .ready, let picture = snapshotView(afterScreenUpdates: false) else { return }
        uncover()
        insertSubview(picture, belowSubview: notice)
        old = picture
    }
    func uncover(slowly: Bool = false) {
        guard let picture = old else { return }
        old = nil
        guard slowly else { return picture.removeFromSuperview() }
        UIView.animate(withDuration: 0.16) { picture.alpha = 0 } completion: { _ in picture.removeFromSuperview() }
    }

    func didFinishLoadingMap() {
        uncover(slowly: true)
        guard availability == .loading, styleURL.lastPathComponent != "blank.json" else { return }
        availability = .ready
        if let strokes { draw(strokes, force: true) }
        updateCoverageStatus()
    }
    func didFailLoadingMap() {
        uncover()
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
        var groups: [[MapStroke]] = []
        for line in lines where line.coordinates.count > 1 {
            if let index = groups.firstIndex(where: { $0[0].looks(as: line) }) { groups[index].append(line) } else { groups.append([line]) }
        }
        // A layer whose lines stay is only coloured anew: a new source shows nothing for a moment.
        var kept = 0
        while !force, kept < min(groups.count, drawn.count), groups[kept].map(\.coordinates) == drawn[kept].lines.map(\.coordinates), groups[kept][0].isCased == drawn[kept].lines[0].isCased { kept += 1 }
        for (id, _) in drawn[kept...] {
            for name in [id, id + "-case"] { if let layer = style.layer(withIdentifier: name) { style.removeLayer(layer) } }
            if let source = style.source(withIdentifier: id) { style.removeSource(source) }
        }
        drawn.removeSubrange(kept...)
        for (index, group) in groups.enumerated() {
            if index < kept { drawn[index].lines = group } else { drawn.append((add(group, to: style), group)) }
            paint(drawn[index].id, as: group[0], in: style)
        }
    }

    private func add(_ group: [MapStroke], to style: MLNStyle) -> String {
        strokeGeneration += 1
        let id = "obc-line-\(strokeGeneration)"
        let shapes = group.map { stroke -> MLNPolyline in
            var coordinates = MapGeometry.clLocations(stroke.coordinates)
            return MLNPolyline(coordinates: &coordinates, count: UInt(coordinates.count))
        }
        let source = MLNShapeSource(identifier: id, shape: MLNShapeCollection(shapes: shapes), options: [.simplificationTolerance: 0.375])
        style.addSource(source)
        for name in group[0].isCased ? [id + "-case", id] : [id] {
            let layer = MLNLineStyleLayer(identifier: name, source: source)
            layer.lineJoin = NSExpression(forConstantValue: "round")
            layer.lineCap = NSExpression(forConstantValue: "round")
            style.addLayer(layer)
        }
        return id
    }
    private func paint(_ id: String, as line: MapStroke, in style: MLNStyle) {
        func paint(_ name: String, _ color: Color, _ width: CGFloat, afar: CGFloat) {
            guard let layer = style.layer(withIdentifier: name) as? MLNLineStyleLayer else { return }
            layer.lineColor = NSExpression(forConstantValue: UIColor(color).resolvedColor(with: traitCollection))
            layer.lineWidth = line.isOneOfMany
                ? NSExpression(format: "mgl_interpolate:withCurveType:parameters:stops:($zoomLevel, 'linear', nil, %@)", [7: afar, 12: width] as NSDictionary)
                : NSExpression(forConstantValue: width)
        }
        paint(id + "-case", Look.panel, line.width * 1.35 + 2, afar: 1.8)
        paint(id, line.color, line.width, afar: 1.1)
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
