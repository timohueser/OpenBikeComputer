#if os(iOS)
import CoreLocation
import OBCDomain

/// Where the rider is, for lists that show the near things first.
@MainActor final class Whereabouts: NSObject {
    private let manager = CLLocationManager()
    private var waiting: CheckedContinuation<Void, Never>?

    /// The rider said no to the location.
    var isRefused: Bool { [.denied, .restricted].contains(manager.authorizationStatus) }
    /// The last place that the phone knows. Nil without the permission; this never asks for it.
    var here: Coordinate? {
        guard !isRefused, manager.authorizationStatus != .notDetermined else { return nil }
        return manager.location.map { Coordinate(latitude: $0.coordinate.latitude, longitude: $0.coordinate.longitude) }
    }
    /// Asks for the permission when nobody has yet, and waits for a place.
    func find() async -> Coordinate? {
        manager.delegate = self
        if manager.authorizationStatus == .notDetermined {
            manager.requestWhenInUseAuthorization()
            await withCheckedContinuation { waiting = $0 }
        }
        if let here { return here }
        guard !isRefused else { return nil }
        manager.startUpdatingLocation()
        defer { manager.stopUpdatingLocation() }
        for _ in 0..<40 where here == nil { try? await Task.sleep(for: .milliseconds(200)) }
        return here
    }
}

extension Whereabouts: @preconcurrency CLLocationManagerDelegate {
    func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        guard manager.authorizationStatus != .notDetermined else { return }
        waiting?.resume(); waiting = nil
    }
    func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {}
    func locationManager(_ manager: CLLocationManager, didFailWithError error: any Error) {}
}
#endif
