import Foundation
import CoreLocation
import Observation
import OBCDomain
import OBCPlanner

@MainActor @Observable
final class Recorder: NSObject, CLLocationManagerDelegate {
    enum Phase { case ready, running, paused, review }

    private(set) var phase: Phase = .ready
    var course: Journey?
    var sport = RouteActivity(rawValue: UserDefaults.standard.string(forKey: "sport") ?? "gravel") ?? .gravel
    var locked = false
    var problem: String?
    var reading: CLLocation?
    var review = Journey()
    private var start: Date?
    private var started = Date()
    private var accumulated = 0.0
    private var replay: PathMetrics?
    private var replayTime = 0.0
    private var gps: [TrackSample] = []
    private var wantsLocation = false
    private var simulated = false
    @ObservationIgnored private lazy var location: CLLocationManager = {
        let manager = CLLocationManager()
        manager.delegate = self
        manager.activityType = .fitness
        manager.desiredAccuracy = kCLLocationAccuracyBest
        manager.distanceFilter = 4
        return manager
    }()

    var paused: Bool { phase == .paused || phase == .review }
    var tabTitle: String {
        switch phase {
        case .ready: "Record"
        case .running: "Recording"
        case .paused: "Paused"
        case .review: "Review"
        }
    }
    var elapsed: Double { accumulated + (start.map { max(0, Date().timeIntervalSince($0)) * (simulated ? 30 : 1) } ?? 0) }

    func choose(_ route: Journey?) {
        guard phase == .ready else { return }
        if let route, route.estimated || route.line.count < 2 { return }
        course = route
        if let route { sport = route.sport }
    }
    func begin(example: Journey?) {
        guard phase == .ready else { return }
        problem = nil
        simulated = example != nil
        if let example {
            let route = course ?? example
            replay = PathMetrics(route)
            replayTime = max(1, route.seconds)
        }
        if !simulated {
            switch location.authorizationStatus {
            case .notDetermined:
                wantsLocation = true
                location.requestWhenInUseAuthorization()
                return
            case .authorizedAlways, .authorizedWhenInUse: break
            default:
                problem = "Allow location access in iPhone Settings to record a track."
                return
            }
        }
        gps.removeAll()
        accumulated = 0
        started = Date()
        resume()
    }

    func resume() {
        start = Date()
        phase = .running
        if !simulated { reading = nil; location.startUpdatingLocation() }
    }
    func pause() {
        guard phase == .running else { return }
        accumulated = elapsed
        start = nil
        phase = .paused
        if !simulated { location.stopUpdatingLocation() }
    }
    func finish() {
        guard phase == .paused else { return }
        review = track()
        phase = .review
    }
    func reopen() { phase = .paused }
    func reset() {
        if !simulated { location.stopUpdatingLocation() }
        gps.removeAll()
        start = nil
        accumulated = 0
        locked = false
        replay = nil
        course = nil
        reading = nil
        review = Journey()
        phase = .ready
        problem = nil
    }
    func track() -> Journey {
        let duration = elapsed
        let walk = sport == .hiking
        let title = course?.name ?? (walk ? "Hike" : "Ride") + " · " + started.formatted(.dateTime.day().month(.abbreviated))
        var ride = Journey(title: title, date: started, recorded: true, seconds: duration, example: simulated)
        ride.plan.bike = sport.rawValue
        if let replay, !replay.line.isEmpty {
            let progress = min(1, duration / replayTime)
            let i = max(1, replay.index(progress))
            guard replay.line.indices.contains(i) else { return ride }
            ride.line = Array(replay.line.prefix(i))
            var end = replay.line[i]
            let a = replay.line[i-1]
            let range = replay.fractions[i] - replay.fractions[i-1]
            let weight = range > 0 ? (progress - replay.fractions[i-1]) / range : 1
            end.lat = a.lat + (end.lat - a.lat) * weight
            end.lon = a.lon + (end.lon - a.lon) * weight
            if let h = a.height, let next = end.height { end.height = h + (next - h) * weight }
            ride.line.append(end)
        } else { ride.line = gps }
        ride.measure()
        return ride
    }

    nonisolated func locationManagerDidChangeAuthorization(_ manager: CLLocationManager) {
        Task { @MainActor in
            if wantsLocation, location.authorizationStatus != .notDetermined {
                wantsLocation = false
                begin(example: nil)
            }
        }
    }
    nonisolated func locationManager(_ manager: CLLocationManager, didUpdateLocations locations: [CLLocation]) {
        Task { @MainActor in
            guard phase == .running, !simulated else { return }
            for fix in locations where fix.horizontalAccuracy >= 0 && fix.horizontalAccuracy <= 50 && abs(fix.timestamp.timeIntervalSinceNow) < 15 {
                reading = fix
                let coordinate = Coordinate(latitude: fix.coordinate.latitude, longitude: fix.coordinate.longitude)
                gps.append(TrackSample(coordinate, fix.verticalAccuracy >= 0 ? fix.altitude : nil, elapsed: elapsed))
            }
        }
    }
    nonisolated func locationManager(_ manager: CLLocationManager, didFailWithError error: any Error) {
        let code = (error as? CLError)?.code
        if code == .locationUnknown { return }
        let text = error.localizedDescription
        Task { @MainActor in
            guard phase == .running, !simulated else { return }
            if code == .denied { pause() }
            problem = text
        }
    }
}
