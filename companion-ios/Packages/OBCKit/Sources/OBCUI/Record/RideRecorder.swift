#if os(iOS)
import CoreLocation
import OBCDomain
import OBCTransport
import SwiftUI

/// Records a ride from the positions of the phone. It goes on while the phone is locked or another app is open.
@MainActor @Observable
final class RideRecorder: NSObject {
    /// Why no ride can be recorded.
    enum Obstacle: Equatable {
        case refused, coarse
        var words: String { self == .refused ? "Allow the location in Settings to record a ride." : "Turn on Precise Location in Settings to record a ride." }
    }
    private enum Wish { case start(RouteActivity, PlannedRouteRecord?), resume }

    private(set) var ride: RideRecording?
    private(set) var route: PlannedRouteRecord?
    /// The route with the detours of this ride. Nil without both.
    private(set) var way: RideWay?
    /// How far along the way the rider is.
    private(set) var progress: RouteProgress?
    private(set) var fix: RideFix?
    private(set) var obstacle: Obstacle?
    /// The last time with a sharp position.
    @ObservationIgnored private var heard = Date.now
    /// What waits for the answer of the rider to iOS.
    @ObservationIgnored private var asked: Wish?
    @ObservationIgnored private let log = RideLog.phone
    @ObservationIgnored private lazy var manager = {
        let manager = CLLocationManager()
        manager.desiredAccuracy = kCLLocationAccuracyBest
        manager.activityType = .fitness
        manager.pausesLocationUpdatesAutomatically = false
        manager.delegate = self
        return manager
    }()

    /// Brings back the ride that ran when the app was closed. It is paused.
    func restore(from library: any LibraryStore) {
        guard ride == nil, let ride = RideRecording(log.read()) else { return }
        self.ride = ride
        measure(along: ride.own?.record ?? ride.route.flatMap { library.route(toFollow: RouteID($0)) })
    }

    func start(_ activity: RouteActivity, along route: PlannedRouteRecord?) { ask(.start(activity, route)) }
    /// The permission can be gone after a long pause.
    func resume() { ask(.resume) }
    private func ask(_ wish: Wish) {
        asked = wish
        if manager.authorizationStatus == .notDetermined { manager.requestWhenInUseAuthorization() } else { answer() }
    }
    /// Without the permission for sharp positions, the page shows the way to Settings.
    func checkAccess() {
        obstacle = [.denied, .restricted].contains(manager.authorizationStatus) ? .refused : manager.accuracyAuthorization == .reducedAccuracy ? .coarse : nil
    }
    private func answer() {
        checkAccess()
        // A ride never starts by itself when the rider comes back from Settings.
        defer { asked = nil }
        guard let asked, obstacle == nil else { return }
        switch asked {
        case .start(let activity, let route): begin(activity, along: route)
        case .resume: change { $0.resume(.now); return .resume(.now) }; run()
        }
    }
    private func begin(_ activity: RouteActivity, along route: PlannedRouteRecord?) {
        let ride = RideRecording(id: UUID().uuidString, start: .now, activity: activity, route: route?.id.rawValue)
        withAnimation(.arrive) { self.ride = ride; measure(along: route) }
        log.clear()
        keep(.start(id: ride.id.rawValue, at: ride.start, activity: activity, route: ride.route))
        run()
    }
    private func measure(along route: PlannedRouteRecord?) {
        self.route = route
        way = nil; progress = nil
        guard let ride, route != nil || !ride.detours.isEmpty else { return }
        let way = RideWay(route: MeasuredLine(routePoints: route?.route.points ?? []), detours: ride.detours)
        self.way = way
        progress = RouteProgress(way.line, climb: way.climb(of: route?.summary.elevationGainMeters))
        if let along = ride.along { progress?.join(along: along) } else if ride.before > 0 { progress?.join(at: ride.points[ride.before - 1].coordinate) }
        for point in ride.points.dropFirst(ride.before) { progress?.move(to: point.coordinate) }
    }
    /// Takes another route, or none, while the ride goes on.
    func follow(_ route: PlannedRouteRecord?) {
        change { $0.follow(route?.id.rawValue); return .route(route?.id.rawValue) }
        withAnimation(.settle) { measure(along: route) }
    }
    /// Takes a route that the library does not have.
    func follow(own route: PlannedRouteRecord) {
        change { $0.follow(own: RideRoute(route)); return .own(RideRoute(route)) }
        withAnimation(.settle) { measure(along: route) }
    }
    /// Takes the detours of `way`, which has the same route.
    func take(_ way: RideWay) {
        let along = way.along(progress?.along ?? 0, of: self.way ?? .none)
        change { $0.take(way.detours, along: along); return .detours(way.detours, along: along) }
        withAnimation(.settle) { measure(along: route) }
    }

    /// The route that another page chose for the ride. The page that records takes it.
    var wanted: PlannedRouteRecord?

    func pause() { change { $0.pause(); return .pause }; stop() }
    private func change(_ step: (inout RideRecording) -> RideEvent) {
        guard var ride else { return }
        keep(step(&ride))
        withAnimation(.arrive) { self.ride = ride }
    }

    /// Saves the ride and ends it. After an error the ride is still there.
    func save(named name: String, in library: any LibraryStore) throws {
        guard let ride else { return }
        try library.saveRide(ride.ride(named: name))
        discard()
    }
    /// Ends the ride and forgets it.
    func discard() {
        stop(); log.clear()
        ride = nil; route = nil; way = nil; progress = nil
    }

    /// The phone gives a position every second. In a tunnel it stops.
    func hasSignal(_ now: Date) -> Bool { now.timeIntervalSince(heard) < 15 }

    private func run() { heard = .now; manager.allowsBackgroundLocationUpdates = true; manager.startUpdatingLocation() }
    private func stop() { manager.stopUpdatingLocation(); manager.allowsBackgroundLocationUpdates = false; fix = nil }
    /// On a full phone the ride goes on in memory.
    private func keep(_ event: RideEvent) { try? log.append(event) }
}

extension RideRecorder: @preconcurrency CLLocationManagerDelegate {
    func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        // iOS asks again.
        if manager.authorizationStatus == .notDetermined { obstacle = nil } else { answer() }
    }
    func locationManager(_ manager: CLLocationManager, didFailWithError error: any Error) {}
    func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        for location in locations {
            let at = location.coordinate
            let fix = RideFix(time: location.timestamp, latitude: at.latitude, longitude: at.longitude, accuracy: location.horizontalAccuracy,
                              elevation: location.verticalAccuracy > 0 ? location.altitude : nil, speed: location.speed >= 0 ? location.speed : nil)
            self.fix = fix
            if fix.accuracy >= 0, fix.accuracy <= RideRecording.sharp { heard = fix.time }
            guard ride?.add(fix) == true else { continue }
            keep(.fix(fix))
            progress?.move(to: fix.coordinate)
            // Without a route, the last stop is the end of the way.
            if route == nil, let progress, progress.off == nil, progress.toGo < RouteProgress.near { follow(nil) }
        }
    }
}
#endif
