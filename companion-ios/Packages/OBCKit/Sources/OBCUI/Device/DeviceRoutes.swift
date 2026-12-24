import Foundation
import Observation
import OBCDomain
import OBCTransport

/// The routes that the rider wants on the device. A route goes there while the device is connected, and again after each change. One that
/// was deleted on the device stays away.
@MainActor @Observable
public final class DeviceRoutes {
    public enum State: Equatable, Sendable {
        case waiting, sending(Double), onDevice, failed(Problem)
    }
    public enum Problem: Equatable, Sendable { case full, refused }
    /// A route on the device, or on its way there. One without a `route` is not in the library of this phone.
    public struct Row: Identifiable, Equatable, Sendable {
        public let id: String
        public let name: String
        public let route: RouteID?
        let object: DeviceObjectID?
        public let state: State
    }

    public private(set) var rows: [Row] = []
    /// The library changed here, so other pages read it again.
    @ObservationIgnored public var onChange: () -> Void = {}

    private let transport: any DeviceObjects
    private let library: any LibraryStore
    @ObservationIgnored private let activity: TransferActivity?
    /// The device and its memory card. Nil until the routes on it are known, and nothing goes there before.
    private var scope: LibraryScope?
    /// The device told which routes are on it.
    var isKnown: Bool { scope != nil }
    @ObservationIgnored private var catalog: [RouteCatalogEntry] = []
    /// The routes of the library that are on a device or shall go there.
    @ObservationIgnored private var records: [PlannedRouteRecord] = []
    /// What an upload of each wanted route would send now.
    @ObservationIgnored private var checksums: [RouteID: UInt32] = [:]
    @ObservationIgnored private var problems: [RouteID: Problem] = [:]
    /// Copies without a route in the library, which the rider removes.
    @ObservationIgnored private var strays: [DeviceObjectID] = []
    @ObservationIgnored private var sending: (id: RouteID, fraction: Double, handle: TransferHandle)?
    @ObservationIgnored private var work: Task<Void, Never>?

    public init(transport: any DeviceObjects, library: any LibraryStore, activity: TransferActivity? = nil) {
        self.transport = transport
        self.library = library
        self.activity = activity
        read()
    }

    public func state(of id: RouteID) -> State? { rows.first { $0.route == id }?.state }

    // MARK: What the rider wants

    public func send(_ id: RouteID) {
        problems[id] = nil
        change(id) { $0.goesToDevice = true }
        go()
    }

    public func remove(_ id: RouteID) {
        change(id) { $0.goesToDevice = false }
        if sending?.id == id { sending?.handle.cancel() }
        go()
    }

    public func remove(_ row: Row) {
        if let route = row.route { return remove(route) }
        guard let object = row.object else { return }
        strays.append(object)
        go()
    }

    public func libraryChanged() {
        read()
        go()
    }

    // MARK: The device comes and goes

    /// Reads what is on the device, and brings it and the library together. False when the device did not tell.
    @discardableResult public func meet(_ scope: LibraryScope) async -> Bool {
        guard let catalog = try? await transport.listRoutes(), !Task.isCancelled else { return false }
        self.catalog = catalog
        self.scope = scope
        problems = [:]
        strays = []
        reconcile(scope)
        go()
        return true
    }

    /// A transfer cannot go on after the link broke. Its route goes again at the next visit.
    public func leave() {
        scope = nil
        sending?.handle.cancel()
        show()
    }

    private func reconcile(_ scope: LibraryScope) {
        for record in records {
            guard let link = record.deviceLink, link.matches(scope) else { continue }
            let entry = catalog.first { $0.id == link.objectID }
            // A checksum of zero is an unknown one.
            if let entry, entry.crc32 == 0 || record.uploadedCRC32 == nil || entry.crc32 == record.uploadedCRC32 { continue }
            change(record.id) {
                $0.deviceLink = nil; $0.uploadedCRC32 = nil
                // The rider deleted it on the device.
                if entry == nil { $0.goesToDevice = false }
            }
        }
        // A copy whose answer never came is known by its content, so it is not sent a second time.
        let unknown = catalog.filter { entry in entry.crc32 != 0 && !records.contains { $0.link(in: scope) == entry.id } }
        guard !unknown.isEmpty else { return }
        let all = library.plannedRoutes()
        for entry in unknown {
            guard let record = all.first(where: { $0.link(in: scope) == nil && RouteObjectCodec.payloadCRC(for: $0) == entry.crc32 }) else { continue }
            change(record.id) {
                $0.deviceLink = DeviceRouteLink(scope: scope, objectID: entry.id); $0.uploadedCRC32 = entry.crc32; $0.goesToDevice = true
            }
        }
    }

    // MARK: The work

    private enum Step { case send(PlannedRouteRecord, DeviceObjectID?), delete(DeviceObjectID, RouteID?) }

    private var next: Step? {
        guard let scope else { return nil }
        if let stray = strays.first { return .delete(stray, nil) }
        for record in records where problems[record.id] == nil {
            let link = record.link(in: scope)
            if record.goesToDevice {
                if link == nil || checksums[record.id] != record.uploadedCRC32 { return .send(record, link) }
            } else if let link { return .delete(link, record.id) }
        }
        return nil
    }

    private func go() {
        show()
        guard work == nil, next != nil else { return }
        let claim = activity?.begin()
        work = Task {
            while let step = next {
                switch step {
                case .send(let record, let object): await send(record, replacing: object)
                case .delete(let object, let route): await delete(object, of: route)
                }
                show()
            }
            if let claim { activity?.end(claim) }
            work = nil
        }
    }

    private func send(_ record: PlannedRouteRecord, replacing object: DeviceObjectID?) async {
        let payload = RouteObjectCodec.encode(points: record.route.points, waypoints: record.route.waypoints, name: record.summary.name, bikeType: record.bikeType)
        let handle = transport.uploadRoute(RouteBlob(summary: record.summary, waypoints: record.route.waypoints, payload: payload, targetObjectID: object))
        sending = (record.id, 0, handle)
        show()
        let ticks = Task {
            for await tick in handle.progress { sending?.fraction = tick.fraction; show() }
        }
        defer { ticks.cancel(); sending = nil }
        switch await handle.outcome {
        case .completed:
            guard let object = await handle.assignedObjectID, let scope else { problems[record.id] = .refused; return }
            let checksum = CRC32.checksum(payload)
            catalog.removeAll { $0.id == object }
            catalog.append(.init(id: object, name: record.summary.name, distanceMeters: 0, elevationGainMeters: 0, crc32: checksum))
            change(record.id) { $0.deviceLink = DeviceRouteLink(scope: scope, objectID: object); $0.uploadedCRC32 = checksum }
            // A full phone keeps the old entry, and without this the route would go over again and again.
            if let kept = records.first(where: { $0.id == record.id }), kept.uploadedCRC32 != checksum { problems[record.id] = .refused }
        case .canceled:
            // The rider or a broken link stopped it. Anything else must not start over at once.
            if scope != nil, records.first(where: { $0.id == record.id })?.goesToDevice == true { problems[record.id] = .refused }
        case .failed(let error):
            problems[record.id] = error == .storageFull ? .full : .refused
        }
    }

    private func delete(_ object: DeviceObjectID, of route: RouteID?) async {
        let isGone = (try? await transport.deleteRoute(object)) != nil
        strays.removeAll { $0 == object }
        if isGone { catalog.removeAll { $0.id == object } }
        guard let route else { return }
        if isGone { change(route) { $0.deviceLink = nil; $0.uploadedCRC32 = nil } } else { problems[route] = .refused }
    }

    // MARK: The library

    private func read() {
        records = library.savedRoutes().filter(\.concernsDevice).compactMap { library.plannedRoute($0.id) }
        checksums = Dictionary(uniqueKeysWithValues: records.filter(\.goesToDevice).map { ($0.id, RouteObjectCodec.payloadCRC(for: $0)) })
    }

    /// The planner can have saved the route a moment ago, so each change starts from the library.
    private func change(_ id: RouteID, _ edit: (inout PlannedRouteRecord) -> Void) {
        guard var record = library.plannedRoute(id) else { return }
        let old = record
        edit(&record)
        guard record != old else { return }
        library.savePlannedRoute(record)
        read()
        onChange()
    }

    private func show() {
        var rows: [Row] = records.filter(\.goesToDevice).map { record in
            let link = record.deviceLink.flatMap { link in scope.map(link.matches) ?? true ? link.objectID : nil }
            let state: State = if let sending, sending.id == record.id { .sending(sending.fraction) }
                else if let problem = problems[record.id] { .failed(problem) }
                else { link != nil && checksums[record.id] == record.uploadedCRC32 ? .onDevice : .waiting }
            return Row(id: record.id.rawValue, name: record.summary.name, route: record.id, object: link, state: state)
        }
        if let scope {
            rows += catalog.filter { entry in !records.contains { $0.link(in: scope) == entry.id } && !strays.contains(entry.id) }
                .map { Row(id: "\($0.id.raw)", name: $0.name, route: nil, object: $0.id, state: .onDevice) }
        }
        if rows != self.rows { self.rows = rows }
    }
}

private extension PlannedRouteRecord {
    func link(in scope: LibraryScope) -> DeviceObjectID? { deviceLink.flatMap { $0.matches(scope) ? $0.objectID : nil } }
}
