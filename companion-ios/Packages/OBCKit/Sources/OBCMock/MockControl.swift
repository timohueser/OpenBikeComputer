#if DEBUG
import Foundation
import OBCDomain
import OBCTransport

/// Bluetooth radio power and permission, the actionable subset of `CBManagerState`.
public enum RadioState: Sendable, Equatable {
    case on
    case off
    case unauthorized
}

/// How a pairing attempt fails. Mock-local, because the wire contract's `DeviceError` does not
/// model pairing UX. `.timeout` fails in `discover()`, `.rejected` in `authenticate()`.
public enum PairingFail: Sendable, Equatable {
    case timeout
    case rejected
}

/// The single live fault-injection surface shared by the tests and `MockTransport`. A reference type on purpose: mutate it anywhere and every reader, including
/// every open `state` and `battery` stream, sees the change at once.
/// `@unchecked Sendable` with an `NSLock` around the plain knobs; the two live streams carry
/// their own locks.
public final class MockControl: @unchecked Sendable {
    // Live streams — thread-safe on their own; `connection`/`battery` are views onto them.
    let stateMulticast: AsyncMulticast<ConnectionState>
    let batteryMulticast: AsyncMulticast<Int>

    private let lock = NSLock()
    private var _latency: Duration
    private var _throughput: Int
    private var _radio: RadioState
    private var _pairingDevices: [PairingDevice]?
    private var _bonded: Bool
    private var _bondedName: String?
    private var _isBondedNameUnsent = false
    private var _pairingFail: PairingFail?
    private var _pendingFailures: [DeviceError]
    private var _dropFraction: Double?
    private var _routeDeleteFailure: DeviceError?
    private var _fixtures: FixtureSet
    /// Starts above every fixture `deviceObjectID`, so a freshly assigned id cannot collide.
    private var _nextObjectID: UInt64 = 1000
    private var _routeRefusal: DeviceError?
    private var _configWrites = 0
    /// How many `forgetBond` commands the transport sent.
    private var _forgetBondCount = 0

    /// The firmware version the phone staged this session, which a modelled reboot reconnects on.
    private var stagedFirmware: [FirmwareReceipt: String] = [:]
    private var _supportsClockSync: Bool
    /// Every `setClock` sample the transport sent, in order.
    private var _setClockSamples: [WallClockSample] = []

    public init(scenario: Scenario = .happyPath) {
        let preset = scenario.preset
        let fixtures = FixtureSet.load(preset.fixtures)
        self.stateMulticast = AsyncMulticast(preset.connection)
        self.batteryMulticast = AsyncMulticast(fixtures.battery)
        self._latency = preset.latency
        self._throughput = preset.throughputBytesPerSec
        self._radio = preset.radio
        self._bonded = preset.bonded
        self._pairingFail = preset.pairingFail
        self._pendingFailures = preset.pendingFailure.map { [$0] } ?? []
        self._dropFraction = preset.dropAtFraction
        self._supportsClockSync = preset.supportsClockSync
        self._fixtures = fixtures
    }

    // MARK: Live knobs

    /// A view onto the live `state` stream. Setting it pushes to every subscriber.
    public var connection: ConnectionState {
        get { stateMulticast.value }
        set { stateMulticast.send(newValue) }
    }

    /// A view onto the live `battery` stream.
    public var battery: Int {
        get { batteryMulticast.value }
        set { batteryMulticast.send(newValue) }
    }

    /// Per-op delay: the feel of a slow link.
    public var latency: Duration {
        get { lock.withLocked { _latency } }
        set { lock.withLocked { _latency = newValue } }
    }

    public var throughputBytesPerSec: Int {
        get { lock.withLocked { _throughput } }
        set { lock.withLocked { _throughput = max(1, newValue) } }
    }

    /// Gates `connect()`.
    public var radio: RadioState {
        get { lock.withLocked { _radio } }
        set { lock.withLocked { _radio = newValue } }
    }

    /// Whether the app has bonded before, which is what `MockBondStore` serves. Flip it live to
    /// replay first-run pairing.
    public var bonded: Bool {
        get { lock.withLocked { _bonded } }
        set { lock.withLocked { _bonded = newValue } }
    }

    /// The bond record's saved device name: the desired name after a rename, which diverges from
    /// `deviceInfo` when the config write failed. The reconcile pass keys off exactly that gap.
    public var bondedName: String? {
        get { lock.withLocked { _bondedName } }
        set { lock.withLocked { _bondedName = newValue } }
    }

    public var isBondedNameUnsent: Bool {
        get { lock.withLocked { _isBondedNameUnsent } }
        set { lock.withLocked { _isBondedNameUnsent = newValue } }
    }

    /// Nil uses the fixture device. An empty list models a scan with no nearby OBC.
    public var pairingDevices: [PairingDevice]? {
        get { lock.withLocked { _pairingDevices } }
        set { lock.withLocked { _pairingDevices = newValue } }
    }

    public var deviceInfo: DeviceInfo {
        get { lock.withLocked { _fixtures.deviceInfo } }
        set { lock.withLocked { _fixtures.deviceInfo = newValue } }
    }

    public var fixtures: FixtureSet {
        get { lock.withLocked { _fixtures } }
        set { lock.withLocked { _fixtures = newValue } }
    }

    // MARK: Fault injection

    /// Fail the next throwing op with this error. One-shot; a retry succeeds.
    public func failNextOp(_ error: DeviceError) {
        lock.withLocked { _pendingFailures.append(error) }
    }

    /// Arm the next transfer to drop at `fraction` of its bytes. The dropped transfer stalls with
    /// its stream open, and goes on when `connection` is `.connected` again.
    public func dropTransfer(atFraction fraction: Double) {
        lock.withLocked { _dropFraction = min(max(0, fraction), 1) }
    }

    /// The device refuses the next route, as one without room does.
    public func refuseNextRoute(_ error: DeviceError) {
        lock.withLocked { _routeRefusal = error }
    }

    public func failNextRouteDelete(_ error: DeviceError = .writeFailed) {
        lock.withLocked { _routeDeleteFailure = error }
    }

    func takeRouteDeleteFailure() throws {
        let error: DeviceError? = lock.withLocked {
            defer { _routeDeleteFailure = nil }
            return _routeDeleteFailure
        }
        if let error { throw error }
    }

    public func setRadio(_ state: RadioState) { radio = state }

    /// Arm the next `connect()` to fail pairing.
    public func failPairing(_ mode: PairingFail) {
        lock.withLocked { _pairingFail = mode }
    }

    /// The device recorded a ride.
    public func addRide(_ ride: RideSummary) {
        lock.withLocked { _fixtures.rides.insert(RideEntry(summary: ride), at: 0) }
    }

    // MARK: Transport-facing helpers

    /// Sleep the configured per-op latency.
    func delay() async {
        let duration = latency
        if duration > .zero { try? await Task.sleep(for: duration) }
    }

    /// The link is unusable only when down. `.outOfRange` still serves cached fixtures, because
    /// that state is content plus a banner, not an empty error screen.
    func requireReachable() throws {
        if connection == .disconnected { throw DeviceError.notConnected }
    }

    /// Throw one armed control-plane failure, if any (one-shot).
    func takePendingFailure() throws {
        let error: DeviceError? = lock.withLocked {
            _pendingFailures.isEmpty ? nil : _pendingFailures.removeFirst()
        }
        if let error { throw error }
    }

    /// Radio and scan gate for the un-gated `discover()` phase. A `.timeout` pairing fault
    /// surfaces here, because the device never turns up in the scan window.
    func radioGate() throws {
        let (radio, pairing) = lock.withLocked { (_radio, _pairingFail) }
        switch radio {
        case .on: break
        case .off: throw DeviceError.bluetoothUnavailable(.poweredOff)
        case .unauthorized: throw DeviceError.bluetoothUnavailable(.unauthorized)
        }
        if pairing == .timeout { throw DeviceError.deviceNotFound }
    }

    /// Pairing gate for the gated `authenticate()` phase: a declined or wrong passkey, mapped
    /// onto `pairingFailed`.
    func pairingGate() throws {
        if lock.withLocked({ _pairingFail }) == .rejected { throw DeviceError.pairingFailed }
    }

    /// Update the on-device config. A rename also updates the reported name.
    func setConfig(_ config: DeviceSettings) {
        lock.withLocked {
            _configWrites += 1
            _fixtures.config = config
            _fixtures.deviceInfo = _fixtures.deviceInfo.renamed(config.name)
        }
    }

    public var configWrites: Int { lock.withLocked { _configWrites } }

    /// The device's route catalog: the fixture routes it holds a copy of, in the shape the
    /// protocol catalog produces. Reconcile input for the "on device" badge, never list rows.
    func deviceRoutes() -> [RouteCatalogEntry] {
        let routes = lock.withLocked { _fixtures.routes }
        let now = Date()
        return routes.compactMap { entry -> RouteCatalogEntry? in
            guard let objectID = entry.deviceObjectID else { return nil }
            // The catalog carries the whole-object CRC. A real upload pinned it; a seeded copy
            // derives it from the fixture geometry, so a device-held fixture boots up to date.
            let crc32 = entry.crc32 ?? RouteObjectCodec.payloadCRC(for: entry.record(addedAt: now))
            return RouteCatalogEntry(
                id: objectID, name: entry.summary.name,
                distanceMeters: entry.summary.distanceMeters,
                elevationGainMeters: entry.summary.elevationGainMeters,
                pointCount: entry.summary.pointCount,
                crc32: crc32
            )
        }
    }

    func recordSetClock(_ sample: WallClockSample) -> ClockSyncOutcome {
        lock.withLocked {
            // The command was sent whatever the answer, so record it first. An old-firmware
            // device answers `unknownCommand` and the app degrades gracefully.
            _setClockSamples.append(sample)
            return _supportsClockSync ? .stamped : .unsupported
        }
    }

    /// Record a `forgetBond` request. The mock models no device-side bond slot, so the count is
    /// the observable effect the forget tests assert.
    func recordForgetBond() {
        lock.withLocked { _forgetBondCount += 1 }
    }

    /// Non-zero means the connected forget reached the device before the local record was cleared.
    public var forgetBondCount: Int {
        lock.withLocked { _forgetBondCount }
    }

    /// Delete a stored route by its device object id: the device forgets its copy. The library
    /// record, and its list row, are the app's own business.
    public func removeRoute(_ id: DeviceObjectID) {
        lock.withLocked {
            for index in _fixtures.routes.indices where _fixtures.routes[index].deviceObjectID == id {
                _fixtures.routes[index].deviceObjectID = nil
            }
        }
    }

    /// Non-empty means the connect-time clock stamp reached the device.
    public var setClockSamples: [WallClockSample] {
        lock.withLocked { _setClockSamples }
    }

    /// Begin a simulated route upload. On commit it reports a device object id, fresh or the
    /// `targetObjectID` when replacing, and the fixture set records the copy so a later reconcile
    /// keeps the badge lit. Paced over a design-scale fiction of about 37 B/m, because a real
    /// route is only a few kB and its progress screen would flash by.
    func beginRouteUpload(_ blob: RouteBlob) -> TransferHandle {
        if connection == .disconnected { return .immediatelyFinished(.failed(.notConnected)) }
        if blob.payload.isEmpty { return .immediatelyFinished(.failed(.transferRejected)) }
        let refusal: DeviceError? = lock.withLocked { defer { _routeRefusal = nil }; return _routeRefusal }
        if let refusal { return .immediatelyFinished(.failed(refusal)) }
        // A re-sent new object whose payload CRC
        // matches an on-device copy answers with that copy's id instead of minting a twin. An
        // entry with no pinned CRC, a seeded fixture never uploaded, never matches.
        let dedupID: DeviceObjectID? = blob.targetObjectID != nil ? nil : lock.withLocked {
            let crc = CRC32.checksum(blob.payload)
            return _fixtures.routes.first { $0.deviceObjectID != nil && $0.crc32 == crc }?.deviceObjectID
        }
        let assignedID = AsyncPromise<DeviceObjectID?>()
        // Whichever is larger: an explicit test payload, or the design-scale minimum from the
        // route length, so a real few-kB route still paces long enough to see.
        let pacingBytes = max(blob.payload.count, Int(blob.summary.distanceMeters * 37), 1)
        let handle = startTransfer(total: pacingBytes, segments: [], rides: nil, assignedObjectID: assignedID)
        let objectID = blob.targetObjectID ?? dedupID ?? lock.withLocked { () -> DeviceObjectID in
            let id = _nextObjectID
            _nextObjectID &+= 1
            return DeviceObjectID(id)
        }
        Task { [weak self] in
            guard await handle.outcome == .completed else {
                assignedID.fulfill(nil)
                return
            }
            self?.recordDeviceCopy(of: blob, objectID: objectID)
            assignedID.fulfill(objectID)
        }
        return handle
    }

    // MARK: Firmware update

    /// Pace a firmware upload like a route push. On completion, remember the container's version
    /// so a modelled install reboot can reconnect the device onto it.
    func beginFirmwareUpload(_ container: Data) -> TransferHandle {
        if connection == .disconnected { return .immediatelyFinished(.failed(.notConnected)) }
        if container.isEmpty { return .immediatelyFinished(.failed(.transferRejected)) }
        let version = (try? StagedFirmware.validate(container))?.version
        // Pace off the container, but never so briefly that the progress bar cannot be seen.
        let pacingBytes = max(container.count, 850_000)
        let result = AsyncPromise<FirmwareReceipt?>()
        let handle = startTransfer(total: pacingBytes, segments: [], rides: nil, firmwareReceipt: result)
        Task { [weak self] in
            guard await handle.outcome == .completed, let self, let version else {
                result.fulfill(nil)
                return
            }
            let receipt = lock.withLocked {
                let receipt = FirmwareReceipt(storeID: Data(repeating: 1, count: 16),
                    objectID: DeviceObjectID(_nextObjectID), revision: 1)
                _nextObjectID += 1
                stagedFirmware[receipt] = version
                return receipt
            }
            result.fulfill(receipt)
        }
        return handle
    }

    func installFirmware(_ receipt: FirmwareReceipt) -> FirmwareInstallResult {
        guard let version = lock.withLocked({ stagedFirmware[receipt] }) else { return .noStaged }
        scheduleFirmwareReboot(version)
        return .accepted
    }

    private func scheduleFirmwareReboot(_ version: String) {
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(2.5))
            guard let self else { return }
            connection = .outOfRange // the device reboots into the bootloader
            try? await Task.sleep(for: .seconds(2.5))
            let current = deviceInfo
            deviceInfo = DeviceInfo(
                name: current.name, firmwareVersion: version,
                hardwareVersion: current.hardwareVersion, serial: current.serial,
                protocolVersion: current.protocolVersion,
                // Firmware replacement keeps the mounted store's identity.
                storeID: current.storeID
            )
            connection = .connecting
            try? await Task.sleep(for: .seconds(1))
            connection = .connected
        }
    }

    /// A committed upload landed: remember the copy in the fixture set, replacing the entry that
    /// already owns `objectID`, or the library twin of the same route.
    private func recordDeviceCopy(of blob: RouteBlob, objectID: DeviceObjectID) {
        // The device CRCs exactly the payload bytes it received, the same value that the app keeps
        // as `uploadedCRC32`.
        let committedCRC = CRC32.checksum(blob.payload)
        lock.withLocked {
            if let index = _fixtures.routes.firstIndex(where: {
                $0.deviceObjectID == objectID || $0.summary.id == blob.summary.id
            }) {
                _fixtures.routes[index].summary = blob.summary
                _fixtures.routes[index].waypoints = blob.waypoints
                _fixtures.routes[index].deviceObjectID = objectID
                _fixtures.routes[index].crc32 = committedCRC
            } else {
                _fixtures.routes.append(RouteEntry(
                    summary: blob.summary, waypoints: blob.waypoints,
                    deviceObjectID: objectID, crc32: committedCRC
                ))
            }
        }
    }

    /// Begin a simulated ride download: one paced batch whose fixture rides land as their bytes
    /// complete. The payload is the codec-encoded ride, so the consumer's decode is the real one.
    func beginRideDownload(_ ids: [RideID]) -> RideDownload {
        let wanted = Set(ids)
        let segments = lock.withLocked {
            _fixtures.rides.filter { wanted.contains($0.summary.id) }
        }.map {
            MockTransfer.Segment(id: $0.summary.id, byteCount: max(1, $0.downloadByteCount),
                                 payload: RideObjectCodec.encode($0.ride()))
        }
        let total = segments.reduce(0) { $0 + $1.byteCount }

        if connection == .disconnected { return .finished(.failed(.notConnected)) }
        if total == 0 { return .finished() }
        let (rideStream, rideContinuation) = AsyncThrowingStream<DownloadedRide, Error>.makeStream()
        let handle = startTransfer(total: total, segments: segments, rides: rideContinuation)
        return RideDownload(handle: handle, rides: rideStream)
    }

    /// Shared pump setup: consume the one-shot fault knobs and start a `MockTransfer`.
    private func startTransfer(
        total: Int,
        segments: [MockTransfer.Segment],
        rides: AsyncThrowingStream<DownloadedRide, Error>.Continuation?,
        assignedObjectID: AsyncPromise<DeviceObjectID?>? = nil,
        firmwareReceipt: AsyncPromise<FirmwareReceipt?>? = nil
    ) -> TransferHandle {
        let (dropFraction, throughput) = lock.withLocked { () -> (Double?, Int) in
            let armedFailure = _pendingFailures.isEmpty ? false : { _pendingFailures.removeFirst(); return true }()
            let drop = _dropFraction ?? (armedFailure ? 0.0 : nil)
            _dropFraction = nil
            return (drop, _throughput)
        }

        let (stream, continuation) = AsyncStream<TransferProgress>.makeStream()
        let outcome = AsyncPromise<TransferOutcome>()
        let states = stateMulticast
        let transfer = MockTransfer(
            total: total, throughputBytesPerSec: throughput, dropAtFraction: dropFraction,
            segments: segments, rides: rides,
            linkChange: { state in states.send(state) }, progress: continuation,
            outcome: outcome
        )
        // The first state is the one from before the transfer.
        let later = states.stream().dropFirst()
        let link = Task { for await state in later where state == .connected { await transfer.resume() } }
        Task { await transfer.start(); _ = await outcome.value; link.cancel() }
        return TransferHandle(
            progress: stream,
            outcome: outcome,
            assignedObjectID: assignedObjectID, firmwareReceipt: firmwareReceipt,
            onCancel: { Task { await transfer.cancel() } }
        )
    }
}

// MARK: - NSLock convenience

extension NSLock {
    fileprivate func withLocked<T>(_ body: () -> T) -> T {
        lock(); defer { unlock() }; return body()
    }
}

extension DeviceInfo {
    func renamed(_ name: String) -> DeviceInfo {
        DeviceInfo(name: name, firmwareVersion: firmwareVersion, hardwareVersion: hardwareVersion,
                   serial: serial, protocolVersion: protocolVersion, storeID: storeID)
    }
}
#endif
