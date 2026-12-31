import Foundation
import Observation
import OBCDomain
import OBCTransport

/// Finds a device nearby and pairs with it.
@MainActor @Observable
public final class PairingModel {
    public enum Failure: Equatable, Sendable { case notFound, refused, bluetoothOff, bluetoothDenied }
    public enum Phase: Equatable, Sendable {
        case idle
        /// More than one device answered, so the rider chooses. Empty while the phone still looks.
        case searching([PairingDevice])
        case pairing
        case failed(Failure)
    }

    public struct Timing: Sendable {
        public var scan: Duration
        /// The words about the code stand before iOS covers them with its question.
        public var beat: Duration
        public init(scan: Duration = .seconds(30), beat: Duration = .milliseconds(700)) { self.scan = scan; self.beat = beat }
    }

    public private(set) var phase = Phase.idle
    /// Gets the name of the paired device.
    @ObservationIgnored var onPaired: (String) -> Void = { _ in }

    private let transport: any DeviceLink & DevicePairing
    private let timing: Timing
    @ObservationIgnored private var flow: Task<Void, Never>?
    @ObservationIgnored private var teardown: Task<Void, Never>?

    public init(transport: any DeviceLink & DevicePairing, timing: Timing = Timing()) {
        self.transport = transport
        self.timing = timing
    }

    deinit { flow?.cancel() }

    /// The fixed link in the QR code of the device (`specs/ble-interface.md` §9.1).
    public static func accepts(_ url: URL) -> Bool { url.absoluteString == "https://openbikecomputer.com/app" }

    /// iOS asks for Bluetooth at the first start of this.
    public func start() {
        cancel()
        phase = .searching([])
        let teardown = teardown
        flow = Task { [transport, timing] in
            await teardown?.value
            await run {
                let devices = try await Self.within(timing.scan) { try await transport.scanForPairing() }
                try Task.checkCancellation()
                guard let first = devices.first else { throw DeviceError.deviceNotFound }
                if devices.count == 1 { try await self.pair(first) } else { self.phase = .searching(devices) }
            }
        }
    }

    public func choose(_ device: PairingDevice) {
        guard case .searching(let devices) = phase, devices.contains(device) else { return }
        phase = .pairing
        flow = Task { await run { try await self.pair(device) } }
    }

    public func cancel() {
        flow?.cancel()
        switch phase {
        case .searching, .pairing:
            let previous = teardown
            teardown = Task { [transport] in
                await previous?.value
                await transport.disconnect()
            }
        case .idle, .failed: break
        }
        phase = .idle
    }

    private func pair(_ device: PairingDevice) async throws {
        phase = .pairing
        try await Self.within(timing.scan) { [transport] in try await transport.discover(device) }
        try Task.checkCancellation()
        let name = (try? await transport.deviceInfo())?.name ?? device.name
        try await Task.sleep(for: timing.beat)
        try await transport.authenticate()
        try Task.checkCancellation()
        phase = .idle
        onPaired(name)
    }

    private func run(_ steps: @MainActor () async throws -> Void) async {
        do { try await steps() } catch {
            guard !Task.isCancelled else { return }
            await transport.disconnect()
            guard !Task.isCancelled else { return }
            phase = switch error {
            case DeviceError.bluetoothUnavailable(.unauthorized): .failed(.bluetoothDenied)
            case DeviceError.bluetoothUnavailable: .failed(.bluetoothOff)
            case DeviceError.deviceNotFound: .failed(.notFound)
            default: .failed(.refused)
            }
        }
    }

    private static func within<T: Sendable>(_ window: Duration, _ operation: @escaping @Sendable () async throws -> T) async throws -> T {
        try await withThrowingTaskGroup(of: T.self) { group in
            group.addTask { try await operation() }
            group.addTask {
                try await Task.sleep(for: window)
                throw DeviceError.deviceNotFound
            }
            defer { group.cancelAll() }
            return try await group.next()!
        }
    }
}
