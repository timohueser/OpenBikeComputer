#if os(iOS)
import MapLibre
import OBCDomain
import SwiftUI

/// What the screen asks the map: the name of a place, the rider's position, the part that shows.
@MainActor @Observable final class PlannerMapHandle {
    @ObservationIgnored weak var map: MLNMapView?
    /// The height of what lies over the upper edge of the map.
    @ObservationIgnored var top: CGFloat = 0
    /// The rider moved the map with a finger.
    @ObservationIgnored var onMove: () -> Void = {}
    /// The map stands still again.
    @ObservationIgnored var onRest: () -> Void = {}
    /// How far two fingers turned the map from north, clockwise from -180 to 180 degrees.
    private(set) var turn = 0.0

    /// The map moved, so it may have turned too.
    func moved() {
        let turn = map.map { $0.direction.remainder(dividingBy: 360) } ?? 0, clean = abs(turn) < 0.5 ? 0 : turn
        if clean != self.turn { self.turn = clean }
    }
    /// The map came to rest. A new position of the rider can stop the snap to north on its way.
    func rested() {
        moved()
        if let map, turn != 0, abs(turn) < map.toleranceForSnappingToNorth { faceNorth() } else { onRest() }
    }
    /// The map is on its way to north, and follows the rider again after it.
    @ObservationIgnored private(set) var isTurning = false
    func faceNorth() {
        guard let map, !isTurning else { return }
        let mode = map.userTrackingMode == .none ? MLNUserTrackingMode.none : .follow
        isTurning = true
        // A new position would stop the turn.
        map.userTrackingMode = .none
        map.setCenter(map.centerCoordinate, zoomLevel: map.zoomLevel, direction: 0, animated: !UIAccessibility.isReduceMotionEnabled) { [weak self, weak map] in
            self?.isTurning = false
            map?.setUserTrackingMode(mode, animated: false, completionHandler: nil)
        }
    }

    /// The nearest village, town or city within 5 km, from the loaded tiles and the shown labels.
    func name(near coordinate: Coordinate) -> String? {
        guard let map else { return nil }
        let loaded = (map.style?.source(withIdentifier: "basemap") as? MLNVectorTileSource)?
            .features(sourceLayerIdentifiers: ["places"], predicate: nil) ?? []
        let kx = cos(coordinate.latitude * .pi / 180)
        var best: (name: String, km: Double)?
        for case let feature as MLNPointFeature in loaded + map.visibleFeatures(in: map.bounds, styleLayerIdentifiers: ["places_locality"]) {
            guard feature.attributes["kind"] as? String == "locality", let name = feature.attributes["name"] as? String else { continue }
            let dx = (feature.coordinate.longitude - coordinate.longitude) * kx, dy = feature.coordinate.latitude - coordinate.latitude
            let km = (dx * dx + dy * dy).squareRoot() * 111.2
            if km < 5, km < best?.km ?? .infinity { best = (name, km) }
        }
        return best?.name
    }

    /// Shows the rider's position and centres it. The first time iOS asks for the permission.
    func locate() {
        map?.showsUserLocation = true
        map?.setUserTrackingMode(.follow, animated: true, completionHandler: nil)
    }
    /// The metres of a point of the screen at `coordinate`.
    func metersPerPoint(at coordinate: Coordinate) -> Double { map?.metersPerPoint(atLatitude: coordinate.latitude) ?? 1 }
    /// The part of the map over the drawer.
    func view(bottom: CGFloat) -> [Double]? {
        guard let map, map.bounds.height > top + bottom else { return nil }
        let view = map.convert(map.bounds.inset(by: UIEdgeInsets(top: top, left: 0, bottom: bottom, right: 0)), toCoordinateBoundsFrom: map)
        return [view.sw.longitude, view.sw.latitude, view.ne.longitude, view.ne.latitude]
    }
    var position: Coordinate? {
        map?.userLocation?.location.map { Coordinate(latitude: $0.coordinate.latitude, longitude: $0.coordinate.longitude) }
    }
    /// iOS asks the rider for the permission.
    var isAsking: Bool { CLLocationManager().authorizationStatus == .notDetermined }
    var isRefused: Bool { [.denied, .restricted].contains(CLLocationManager().authorizationStatus) }
    func showCredits() { map?.showAttribution(self) }
    /// A new plan starts where there is a map.
    func leaveUnmapped() { if let map = map as? OBCNativeMapView, map.isOutside { map.showRelease() } }
    /// Shows `coordinate` with the land about it, from which the rider taps where to go.
    func overlook(_ coordinate: Coordinate, reach: Double = 0.06, bottom: CGFloat) {
        let corners = [-reach, reach].map { Coordinate(latitude: coordinate.latitude + $0, longitude: coordinate.longitude + $0) }
        (map as? OBCNativeMapView)?.fit(corners, top: top, bottom: bottom, animated: !UIAccessibility.isReduceMotionEnabled)
    }
    /// Whether `coordinate` shows over the drawer.
    func shows(_ coordinate: Coordinate, bottom: CGFloat) -> Bool {
        guard let map else { return false }
        return map.bounds.inset(by: UIEdgeInsets(top: top + 40, left: 30, bottom: bottom + 40, right: 70)).contains(map.convert(MapGeometry.clLocation(coordinate), toPointTo: map))
    }
    /// Shows `coordinate` above the drawer, unless it shows already.
    func show(_ coordinate: Coordinate, bottom: CGFloat) {
        guard let map, map.zoomLevel < 10 || !shows(coordinate, bottom: bottom) else { return }
        overlook(coordinate, reach: 0.012, bottom: bottom)
    }
}

/// Shows where the rider is. After a no to the location it leads to the settings of the phone, where a yes is.
struct PositionKey: View {
    let map: PlannerMapHandle
    @Environment(\.openURL) private var openURL
    var body: some View {
        IconKey(glyph: .locate, label: "My position", style: .key(.plain, .bottom)) { if map.isRefused { openURL(.phoneSettings) } else { map.locate() } }
    }
}
extension URL {
    /// The page of this app in the settings of the phone.
    @MainActor static var phoneSettings: URL { URL(string: UIApplication.openSettingsURLString)! }
}

/// The compass is there while the map does not face north. It is a view of its own, so a turn moves only the needle.
struct NorthKey: View {
    let map: PlannerMapHandle
    var body: some View {
        ZStack { if map.turn != 0 { CompassKey(heading: map.turn, turn: map.faceNorth).transition(.scale(scale: 0.8).combined(with: .opacity)) } }
            .animation(.arrive, value: map.turn != 0)
    }
}
#endif
