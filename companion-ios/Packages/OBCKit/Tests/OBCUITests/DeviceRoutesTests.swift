import Foundation
import OBCDomain
import OBCMock
import OBCTransport
import Testing
@testable import OBCUI

/// The routes that the rider wants on the device, through visits, changes, broken links and refusals.
@MainActor
struct DeviceRoutesTests {
    private let library = InMemoryLibraryStore()
    private let activity = TransferActivity()
    private let control: MockControl
    private let routes: DeviceRoutes
    private let id = RouteID("pass")

    init() {
        control = MockControl(scenario: .emptyLibrary)
        control.latency = .zero
        control.throughputBytesPerSec = 200_000_000
        Self.save("pass", "Grimsel", to: library)
        routes = DeviceRoutes(transport: MockTransport(control: control), library: library, activity: activity)
    }

    private static func save(_ id: String, _ name: String, to library: any LibraryStore) {
        let old = library.plannedRoutes().first { $0.id.rawValue == id }
        let points = (0..<20).map { RoutePoint(coordinate: .init(latitude: 46.5 + Double($0) * 0.001, longitude: 8.3), elevationMeters: 1000) }
        var record = PlannedRouteRecord(id, name: name, points: points)
        if let old { (record.deviceLink, record.uploadedCRC32, record.goesToDevice) = (old.deviceLink, old.uploadedCRC32, old.goesToDevice) }
        library.savePlannedRoute(record)
    }
    private var scope: LibraryScope { control.deviceInfo.libraryScope! }
    private var record: PlannedRouteRecord { library.plannedRoutes().first { $0.id == id }! }
    private func onDevice() async throws -> [RouteCatalogEntry] { try await MockTransport(control: control).listRoutes() }

    @Test func aRouteWaitsForTheDeviceAndGoesAtTheVisit() async throws {
        var changes = 0
        routes.onChange = { changes += 1 }
        #expect(routes.state(of: id) == nil)
        routes.send(id)
        #expect(routes.state(of: id) == .waiting)
        #expect(record.goesToDevice)
        await routes.meet(scope)
        #expect(activity.isActive, "a phone that is put away finishes the transfer")
        try await waitFor("the route") { routes.state(of: id) == .onDevice }
        #expect(try await onDevice().map(\.name) == ["Grimsel"])
        #expect(record.deviceLink?.matches(scope) == true)
        #expect(changes >= 2)
        try await waitFor("the transfer ends") { !activity.isActive }
        routes.leave()
        #expect(routes.state(of: id) == .onDevice, "it is still there when the device is away")
    }

    @Test func nothingGoesBeforeTheDeviceToldItsRoutes() async throws {
        control.failNextOp(.readFailed)
        routes.send(id)
        #expect(await !routes.meet(scope))
        #expect(routes.state(of: id) == .waiting && !activity.isActive)
        #expect(await routes.meet(scope))
        try await waitFor("the route") { routes.state(of: id) == .onDevice }
    }

    @Test func aPhoneWithoutRoomDoesNotSendTheRouteAgainAndAgain() async throws {
        let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString), library = FileLibraryStore(directory: folder)
        Self.save("pass", "Grimsel", to: library)
        let routes = DeviceRoutes(transport: MockTransport(control: control), library: library, activity: activity)
        func set(_ rights: Int) throws { try FileManager.default.setAttributes([.posixPermissions: rights], ofItemAtPath: folder.appending(path: "planned/pass").path) }
        defer { try? set(0o700); try? FileManager.default.removeItem(at: folder) }
        await routes.meet(scope)
        routes.send(id)
        // From here on nothing can be saved.
        try set(0o500)
        try await waitFor("it stops") { routes.state(of: id) == .failed(.refused) && !activity.isActive }
        #expect(try await onDevice().count == 1)
    }

    @Test func aChangedRouteTakesThePlaceOfItsCopy() async throws {
        await routes.meet(scope)
        routes.send(id)
        try await waitFor("the route") { routes.state(of: id) == .onDevice }
        let first = try await onDevice()
        routes.leave()
        Self.save("pass", "Furka", to: library)
        routes.libraryChanged()
        #expect(routes.state(of: id) == .waiting)
        await routes.meet(scope)
        try await waitFor("the change") { routes.state(of: id) == .onDevice }
        let second = try await onDevice()
        #expect(second.map(\.id) == first.map(\.id))
        #expect(second.map(\.name) == ["Furka"])
    }

    @Test func aRemovedRouteLeavesTheDeviceAtTheVisit() async throws {
        await routes.meet(scope)
        routes.send(id)
        try await waitFor("the route") { routes.state(of: id) == .onDevice }
        routes.leave()
        routes.remove(id)
        #expect(routes.state(of: id) == nil)
        await routes.meet(scope)
        try await waitFor("the copy is gone") { record.deviceLink == nil }
        #expect(try await onDevice().isEmpty)
        #expect(library.plannedRoutes().count == 1)
    }

    @Test func aRouteDeletedOnTheDeviceStaysAway() async throws {
        await routes.meet(scope)
        routes.send(id)
        try await waitFor("the route") { routes.state(of: id) == .onDevice }
        routes.leave()
        control.removeRoute(try #require(record.deviceLink).objectID)
        await routes.meet(scope)
        #expect(routes.state(of: id) == nil)
        #expect(!record.goesToDevice)
        #expect(await neverHolds({ routes.state(of: id) != nil }, for: .milliseconds(40)))
        #expect(try await onDevice().isEmpty)
    }

    @Test func aBrokenLinkSendsTheRouteAtTheNextVisit() async throws {
        await routes.meet(scope)
        control.dropTransfer(atFraction: 0.5)
        routes.send(id)
        try await waitFor("the drop") { control.connection == .outOfRange }
        try await waitFor("half of it went") { if case .sending(let part) = routes.state(of: id) { part > 0.4 && part < 0.6 } else { false } }
        routes.leave()
        try await waitFor("it waits") { routes.state(of: id) == .waiting && !activity.isActive }
        control.connection = .connected
        await routes.meet(scope)
        try await waitFor("the route") { routes.state(of: id) == .onDevice }
        #expect(try await onDevice().count == 1)
    }

    @Test func aFullDeviceIsNotAskedAgainUntilTheRiderDoes() async throws {
        await routes.meet(scope)
        control.refuseNextRoute(.storageFull)
        routes.send(id)
        try await waitFor("the refusal") { routes.state(of: id) == .failed(.full) }
        #expect(await neverHolds({ routes.state(of: id) != .failed(.full) }, for: .milliseconds(40)))
        control.refuseNextRoute(.transferRejected)
        routes.send(id)
        try await waitFor("another refusal") { routes.state(of: id) == .failed(.refused) }
        routes.send(id)
        try await waitFor("the route") { routes.state(of: id) == .onDevice }
    }

    @Test func aRouteThatIsStoppedOnItsWayDoesNotGo() async throws {
        await routes.meet(scope)
        control.throughputBytesPerSec = 1_000
        routes.send(id)
        try await waitFor("it is on its way") { if case .sending = routes.state(of: id) { true } else { false } }
        routes.remove(id)
        try await waitFor("it stops") { routes.state(of: id) == nil && !activity.isActive }
        #expect(try await onDevice().isEmpty)
    }

    /// The device kept the route, and the link broke before it could say so.
    @Test func aCopyWithTheSameContentIsNotSentTwice() async throws {
        await routes.meet(scope)
        routes.send(id)
        try await waitFor("the route") { routes.state(of: id) == .onDevice }
        routes.leave()
        var lost = record
        lost.deviceLink = nil; lost.uploadedCRC32 = nil
        library.savePlannedRoute(lost)
        routes.libraryChanged()
        control.refuseNextRoute(.transferRejected)
        await routes.meet(scope)
        #expect(routes.state(of: id) == .onDevice)
        #expect(try await onDevice().count == 1)
    }

    @Test func anotherDeviceGetsTheRouteToo() async throws {
        var old = record
        old.deviceLink = DeviceRouteLink(serial: "other", storeID: String(repeating: "f", count: 32), objectID: DeviceObjectID(7))
        old.uploadedCRC32 = RouteObjectCodec.payloadCRC(for: old)
        old.goesToDevice = true
        library.savePlannedRoute(old)
        routes.libraryChanged()
        await routes.meet(scope)
        try await waitFor("the route") { routes.state(of: id) == .onDevice && record.deviceLink?.matches(scope) == true }
        #expect(try await onDevice().count == 1)
    }

    @Test func aRouteThatOnlyTheDeviceHasIsListedAndCanGo() async throws {
        await routes.meet(scope)
        routes.send(id)
        try await waitFor("the route") { routes.state(of: id) == .onDevice }
        let elsewhere = DeviceRoutes(transport: MockTransport(control: control), library: InMemoryLibraryStore(), activity: activity)
        await elsewhere.meet(scope)
        let row = try #require(elsewhere.rows.first)
        #expect(row.route == nil && row.name == "Grimsel")
        elsewhere.remove(row)
        #expect(elsewhere.rows.isEmpty)
        try await waitFor("the copy is gone") { !activity.isActive }
        #expect(try await onDevice().isEmpty)
    }

    @Test func aRefusedRemovalShowsAndIsTriedAtTheNextVisit() async throws {
        await routes.meet(scope)
        routes.send(id)
        try await waitFor("the route") { routes.state(of: id) == .onDevice && !activity.isActive }
        control.failNextRouteDelete()
        routes.remove(id)
        try await waitFor("the refusal") { !activity.isActive }
        #expect(try await onDevice().count == 1)
        await routes.meet(scope)
        try await waitFor("the copy is gone") { record.deviceLink == nil }
        #expect(try await onDevice().isEmpty)
    }
}
