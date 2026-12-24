import Foundation
import Observation
import OBCDomain
import OBCTransport
import SwiftUI

/// The bike computer of the rider: what the phone knows of it, and what goes over while it is near. At each visit its clock is set, its
/// rides come to the phone, and the routes for it go there.
@MainActor @Observable
public final class DeviceSession {
    /// Why nothing goes over although a device is paired.
    public enum Trouble: Equatable, Sendable {
        case bluetoothOff, bluetoothDenied, unpaired, oldFirmware, oldApp
        /// The app and the device do not speak the same protocol, so nothing goes over.
        var needsUpdate: Bool { self == .oldFirmware || self == .oldApp }
    }

    /// Nil while no device is paired. A new name shows at once, and the device gets it now or at the next visit.
    public private(set) var name: String?
    public private(set) var connection = ConnectionState.disconnected
    public private(set) var battery: Int?
    /// Nil until the device told them. A change shows at once, and the device gets it now or at the next visit.
    public var settings: DeviceSettings? { didSet { if settings != oldValue { exchange() } } }
    /// The settings that the device has, as far as the phone knows.
    private var known: DeviceSettings?
    /// The device does not have all changes yet.
    public var isBehind: Bool { settings != known }
    public private(set) var trouble: Trouble?
    public let pairing: PairingModel
    public let routes: DeviceRoutes
    public let rides: RideSyncCoordinator
    public let firmware: FirmwareUpdateModel

    private let transport: any DeviceTransport
    private let bonds: any BondStore
    private let link: LinkLifecycleModel
    private let activity = TransferActivity()
    /// Something goes over right now.
    var isBusy: Bool { activity.isActive }
    private let retry: Duration
    /// The device is known and speaks our language, so routes and rides can go over.
    private(set) var isReady = false
    /// The device speaks our language, so its settings can go over also without a card in it.
    private var isMet = false
    @ObservationIgnored private var watches: [Task<Void, Never>] = []
    @ObservationIgnored private var reaching: Task<Void, Never>?
    @ObservationIgnored private var visit: Task<Void, Never>?
    private var exchanging: Task<Void, Never>?
    /// The settings are on their way. A device that is here without them has a firmware that this app cannot read.
    var isExchanging: Bool { exchanging != nil || !isMet }
    private let pause: Duration

    public init(
        transport: any DeviceTransport, bonds: any BondStore, library: any LibraryStore, updates: UpdateChecker? = nil,
        backgroundTasks: any BackgroundTaskRunner = SystemBackgroundTasks(), retry: Duration = .seconds(5), pause: Duration = .milliseconds(300), pairingTiming: PairingModel.Timing = .init()
    ) {
        self.transport = transport
        self.bonds = bonds
        self.retry = retry
        self.pause = pause
        let name = bonds.load()?.deviceName
        self.name = name
        pairing = PairingModel(transport: transport, timing: pairingTiming)
        routes = DeviceRoutes(transport: transport, library: library, activity: activity)
        rides = RideSyncCoordinator(transport: transport, library: library, activity: activity)
        firmware = FirmwareUpdateModel(transport: transport, deviceName: name ?? DeviceInfo.unnamed, activity: activity, updateChecker: updates)
        link = LinkLifecycleModel(transport: transport, activity: activity, backgroundTasks: backgroundTasks) { bonds.load() != nil }
        pairing.onPaired = { [weak self] in self?.paired(with: $0) }
        // Without the pairing, iOS would ask for it each time the app opens.
        link.isPaired = { [weak self] in bonds.load() != nil && self?.trouble != .unpaired }
    }

    deinit { watches.forEach { $0.cancel() }; reaching?.cancel(); visit?.cancel() }

    /// The library changed here, so the pages read it again.
    public func onLibraryChange(_ changed: @escaping () -> Void) {
        routes.onChange = changed
        rides.onRideLanded = { _ in changed() }
    }

    public func start() {
        guard watches.isEmpty else { return }
        watches = [
            Task { [weak self, transport] in for await state in transport.state { self?.changed(to: state) } },
            Task { [weak self, transport] in for await level in transport.battery { self?.battery = level } },
        ]
    }

    public func scenePhaseChanged(to phase: ScenePhase) { link.scenePhaseChanged(to: phase) }

    /// Rides that the device recorded since it connected come only when the rider asks.
    public func sync() {
        guard isReady else { return }
        rides.sync()
    }

    // MARK: The connection

    private func changed(to state: ConnectionState) {
        connection = state
        guard name != nil else { return }
        if state == .connected { return meet() }
        visit?.cancel()
        isMet = false; isReady = false
        routes.leave()
        if state == .disconnected { reach() }
    }

    /// Looks for the device until it is there. The transport itself finds a device that went out of range.
    private func reach() {
        guard reaching == nil, trouble != .unpaired else { return }
        reaching = Task {
            var refusals = 0
            while !Task.isCancelled, name != nil, link.phase == .foreground, connection == .disconnected {
                do { try await transport.connect(); break } catch {
                    guard !Task.isCancelled else { break }
                    if case DeviceError.pairingFailed = error { refusals += 1 } else { refusals = 0 }
                    switch error {
                    case DeviceError.bluetoothUnavailable(.unauthorized): trouble = .bluetoothDenied
                    case DeviceError.bluetoothUnavailable: trouble = .bluetoothOff
                    // One refusal can come from a weak signal. After two, another try would only bring the question of iOS again.
                    case DeviceError.pairingFailed where refusals > 1: trouble = .unpaired
                    default: trouble = nil
                    }
                    if trouble == .unpaired { break }
                    try? await Task.sleep(for: retry)
                }
            }
            reaching = nil
        }
    }

    private func meet() {
        trouble = nil
        visit?.cancel()
        visit = Task {
            // The device has no clock that runs while it is off.
            _ = try? await transport.setClock(WallClockSample())
            var info: DeviceInfo?
            while info == nil {
                guard !Task.isCancelled else { return }
                info = try? await transport.deviceInfo()
                if info == nil { try? await Task.sleep(for: retry) }
            }
            guard let info, !Task.isCancelled else { return }
            guard info.protocolVersion == OBCProtocol.version else {
                trouble = info.protocolVersion < OBCProtocol.version ? .oldFirmware : .oldApp
                return
            }
            isMet = true
            exchange()
            guard let scope = info.libraryScope else { return }
            isReady = true
            var isListed = await routes.meet(scope)
            guard !Task.isCancelled else { return }
            rides.sync()
            while !isListed, !Task.isCancelled {
                try? await Task.sleep(for: retry)
                isListed = await routes.meet(scope)
            }
            if known == nil { exchange() }
        }
    }

    // MARK: Pairing

    private func paired(with name: String) {
        keep(name)
        if connection == .connected { meet() }
    }
    /// The rider gave it a name that it does not have yet.
    private var hasNewName: Bool { bonds.load()?.isUnsent == true }
    private func keep(_ name: String, isUnsent: Bool = false) {
        self.name = name
        firmware.deviceName = name
        bonds.save(BondRecord(deviceName: name, isUnsent: isUnsent))
    }

    /// The routes and rides stay on the phone. A device that is not here keeps its side of the pairing.
    public func forget() {
        let isHere = connection == .connected
        isMet = false; isReady = false
        name = nil; known = nil; settings = nil; battery = nil; trouble = nil
        bonds.clear()
        reaching?.cancel()
        visit?.cancel()
        routes.leave()
        Task { [transport] in
            if isHere { try? await transport.forgetBond() }
            await transport.disconnect()
        }
    }

    // MARK: Its settings

    public func rename(to text: String) {
        let new = DeviceRenaming.normalized(text)
        guard !new.isEmpty, name != nil, new != name else { return }
        keep(new, isUnsent: true)
        settings?.name = new
        exchange()
    }

    /// The settings may have changed on the device itself.
    public func refresh() { exchange() }

    /// Reads the settings of the device and writes back what changed here. A finger that is still busy comes first, so the device
    /// stores the settings once and not at each step.
    private func exchange() {
        guard isMet, exchanging == nil else { return }
        exchanging = Task {
            defer { exchanging = nil }
            repeat {
                while isBehind {
                    let before = settings
                    try? await Task.sleep(for: pause)
                    if settings == before { break }
                }
                guard isMet, let now = try? await transport.readConfig(), let name else { return }
                let mine = settings ?? now
                var new = known.map { now.taking(from: $0, to: mine) } ?? now
                // Without a new name from the rider, the device knows its name best: it can have got one elsewhere.
                new.name = hasNewName ? name : now.name
                if new != now, (try? await transport.writeConfig(new)) == nil { return }
                guard let latest = self.name else { return }
                // A device with its factory name sends none.
                if latest == name { keep(new.name.isEmpty ? name : new.name) }
                known = new
                settings = new.taking(from: mine, to: settings ?? mine)
            } while isBehind || hasNewName
        }
    }
}
