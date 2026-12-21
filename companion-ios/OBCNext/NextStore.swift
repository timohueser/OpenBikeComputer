import Foundation
import Observation
import OBCDomain
import OBCPlanner

enum NextTab: String, CaseIterable {
    case home = "Home", planner = "Planner", record = "Record", library = "Library", explore = "Explore"
    var symbol: String {
        switch self {
        case .home: "house"
        case .planner: "point.topleft.down.to.point.bottomright.curvepath"
        case .record: "record.circle"
        case .library: "books.vertical"
        case .explore: "safari"
        }
    }
}

enum Page: Hashable {
    case settings, device, stats(Bool), journey(String)
}

@MainActor @Observable
final class NextStore {
    private struct Archive: Codable {
        var saved: [Journey] = []
        var rides: [Journey] = []
        var working: Journey?
        var sent: [String] = []
    }

    private var archive = Archive()
    private let file: URL
    let examples: Bool
    var error: String?
    private var readable = true
    private(set) var samples: [Journey] = []
    private var history: [Journey] = []
    private var previousDrafts: [Journey] = []
    var tab = NextTab.home
    var homePath: [Page] = []
    var libraryPath: [Page] = []
    var explorePath: [Page] = []
    var activities = false
    var plannerExpanded = false
    var pending: Journey?
    var message: String?
    let recorder = Recorder()
    var device = DemoDevice()
    var working = Journey()
    var undo: [Journey] = []
    var redo: [Journey] = []
    var routing = false
    var routingIssue: String?
    private var routeTask: Task<Void, Never>?

    init(examples: Bool, transient: UUID? = nil) {
        self.examples = examples
        file = transient.map { URL.temporaryDirectory.appending(path: $0.uuidString) }
            ?? URL.applicationSupportDirectory.appending(path: examples ? "preview.json" : "library.json")
        do {
            if examples {
                samples = try Examples.routes()
                history = Examples.rides(samples)
                device.seed(samples)
            }
            if FileManager.default.fileExists(atPath: file.path) {
                archive = try JSONDecoder().decode(Archive.self, from: Data(contentsOf: file))
            }
            if transient == nil {
                let drafts = Drafts()
                previousDrafts = drafts.items.map {
                    let plan = $0.model.exportPlan()
                    return Journey(id: $0.id.uuidString, title: plan.name ?? "", plan: plan)
                }
                error = drafts.loadError
            }
        } catch {
            readable = false
            self.error = "Couldn’t open the library. \(error.localizedDescription)"
        }
        working = archive.working ?? plans.first ?? Journey()
        if working.plan.routePoints.count > 1 && (working.line.isEmpty || working.estimated) { route() }
    }

    var plans: [Journey] {
        let ids = Set(archive.saved.map(\.id))
        return archive.saved + (Array(samples.prefix(12)) + previousDrafts).filter { !ids.contains($0.id) }
    }
    var rides: [Journey] { archive.rides + history }
    var dirty: Bool {
        guard !working.plan.points.isEmpty else { return false }
        let saved = plans.first { $0.id == working.id }
        return saved?.plan != working.plan || saved?.title != working.title
    }
    var visiblePlans: [Journey] {
        dirty ? [working] + plans.filter { $0.id != working.id } : plans
    }
    func journey(_ id: String) -> Journey? {
        visiblePlans.first { $0.id == id } ?? rides.first { $0.id == id }
    }

    @discardableResult private func write() -> Bool {
        guard readable else { error = "Library unavailable. Existing data has been preserved."; return false }
        do {
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try JSONEncoder().encode(archive).write(to: file, options: .atomic)
            return true
        } catch {
            self.error = "Couldn’t save changes. \(error.localizedDescription)"
            return false
        }
    }

    func switchTab(_ next: NextTab) {
        if next == tab {
            switch next {
            case .home: homePath = []
            case .library: libraryPath = []
            case .explore: explorePath = []
            default: break
            }
        }
        if next == .record, recorder.phase == .ready {
            let path = tab == .home ? homePath : tab == .library ? libraryPath : tab == .explore ? explorePath : []
            if tab == .planner { recorder.choose(working) }
            else if case .journey(let id) = path.last, let plan = journey(id), !plan.recorded { recorder.choose(plan) }
        }
        tab = next
    }

    func show(_ journey: Journey) {
        switch tab {
        case .home: homePath.append(.journey(journey.id))
        case .explore: explorePath.append(.journey(journey.id))
        default: libraryPath.append(.journey(journey.id))
        }
    }

    func start() {
        var new = Journey()
        new.plan.bike = UserDefaults.standard.string(forKey: "sport") ?? "gravel"
        start(new)
    }

    func start(_ route: Journey) {
        if working.id == route.id { tab = .planner; return }
        if dirty { pending = route; return }
        open(route)
    }

    func open(_ route: Journey) {
        routeTask?.cancel()
        working = route
        undo = []
        redo = []
        routing = false
        routingIssue = nil
        pending = nil
        tab = .planner
        archive.working = route
        write()
        if route.plan.routePoints.count > 1 && (route.line.isEmpty || route.estimated) { self.route() }
    }

    func edit(_ change: (inout PlannerPlan) -> Void) {
        var value = working
        change(&value.plan)
        guard value.plan != working.plan else { return }
        undo.append(working)
        if undo.count > 30 { undo.removeFirst() }
        redo.removeAll()
        value.date = Date()
        let previous = working.plan.routePoints.map(\.coordinate)
        let reroute = previous != value.plan.routePoints.map(\.coordinate) || value.plan.bike != working.plan.bike
        working = value
        if reroute { route() }
        remember()
    }

    func rewind(forward: Bool) {
        guard let entry = forward ? redo.popLast() : undo.popLast() else { return }
        if forward { undo.append(working) } else { redo.append(working) }
        routeTask?.cancel()
        working = entry
        routing = false
        routingIssue = nil
        if entry.estimated { route() }
        remember()
    }

    private func remember() {
        archive.working = working
        write()
    }

    func route() {
        routeTask?.cancel()
        let coords = working.plan.routePoints.map(\.coordinate)
        let sport = working.sport
        routingIssue = nil
        routing = coords.count > 1
        working.line = coords.map { TrackSample($0) }
        working.shots = []
        working.measure()
        working.seconds = 0
        working.estimated = routing
        guard routing else { return }
        routeTask = Task { [weak self] in
            do {
                try await Task.sleep(for: .milliseconds(210))
                let service = PlannerService.shared
                let release = try await service.release()
                let result = try await service.route(points: coords, activity: sport, release: release)
                try Task.checkCancellation()
                self?.working.apply(result)
            } catch {
                guard !Task.isCancelled else { return }
                self?.routingIssue = "Straight-line preview. \(error.localizedDescription)"
            }
            self?.routing = false
            if let self, !self.dirty, !self.working.estimated {
                self.archive.saved.removeAll { $0.id == self.working.id }
                self.archive.saved.insert(self.working, at: 0)
            }
            self?.remember()
        }
    }

    @discardableResult func save(_ name: String, copy: Bool = false) -> Bool {
        var value = working
        if copy { value.id = UUID().uuidString; value.companion = nil }
        value.title = name.trimmingCharacters(in: .whitespacesAndNewlines)
        value.date = Date()
        let old = archive
        archive.saved.removeAll { $0.id == value.id }
        archive.saved.insert(value, at: 0)
        archive.working = value
        guard write() else { archive = old; return false }
        working = value
        if copy { undo = []; redo = [] }
        message = "Saved to Library"
        return true
    }

    func discard() {
        open(plans.first { $0.id == working.id } ?? Journey())
    }

    func finishRide(_ journey: Journey) {
        archive.rides.insert(journey, at: 0)
        guard write() else { archive.rides.removeFirst(); return }
        recorder.reset()
        activities = true
        libraryPath = [.journey(journey.id)]
        tab = .library
    }

    var waiting: [Journey] { device.inbox.filter { item in !archive.rides.contains { $0.id == item.id } } }
    func sync() {
        guard device.connected, !device.syncing, !waiting.isEmpty else { return }
        let items = waiting.reversed()
        device.syncing = true
        device.total = items.count
        device.progress = 0
        Task { [weak self] in
            for ride in items {
                do { try await Task.sleep(for: .milliseconds(900)) } catch { break }
                guard let self, self.device.connected else { break }
                self.archive.rides.insert(ride, at: 0)
                guard self.write() else { self.archive.rides.removeFirst(); break }
                self.device.progress += 1
            }
            self?.device.syncing = false
        }
    }

    func onDevice(_ route: Journey) -> Bool { archive.sent.contains(route.id) }
    func send(_ route: Journey) {
        guard device.connected else { error = "Connect the bike computer first."; return }
        guard !onDevice(route) else { message = "Already on device"; return }
        archive.sent.append(route.id)
        if write() { message = "Sent to \(device.name)" } else { archive.sent.removeLast() }
    }
    func removeFromDevice(_ route: Journey) {
        archive.sent.removeAll { $0 == route.id }
        write()
    }
}

struct DemoDevice {
    let name = "OBC-7C4A"
    var connected = false
    var inbox: [Journey] = []
    var syncing = false
    var progress = 0
    var total = 0

    mutating func seed(_ plans: [Journey]) {
        connected = true
        for (index, title) in [(10, "Morning ride to Kerns"), (6, "Flüeli loop")] where plans.indices.contains(index) {
            var ride = plans[index]
            ride.id = "device-\(index)"
            ride.title = title
            ride.recorded = true
            ride.example = true
            ride.date = Date()
            ride.companion = nil
            inbox.append(ride)
        }
    }
}
