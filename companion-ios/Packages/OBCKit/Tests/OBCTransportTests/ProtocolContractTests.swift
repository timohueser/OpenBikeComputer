import XCTest
import OBCDomain

/// The wire version, persisted identifiers and transfer progress exposed to the UI.
final class ProtocolContractTests: XCTestCase {
    func testProtocolVersionIsPinned() {
        // Bump deliberately, in lockstep with the firmware wire.
        XCTAssertEqual(OBCProtocol.version, 4)
    }

    func testDeviceInfoDefaultsToTheExpectedProtocolVersion() {
        let info = DeviceInfo(name: "OBC", firmwareVersion: "1.0.0")
        XCTAssertEqual(info.protocolVersion, OBCProtocol.version)
    }

    func testDeviceObjectIDCodesAsABareNumber() throws {
        // Persisted DTOs store a bare number; the typed wrapper must not change their JSON shape.
        XCTAssertEqual(
            String(decoding: try JSONEncoder().encode([DeviceObjectID(7)]), as: UTF8.self), "[7]")
        XCTAssertEqual(
            try JSONDecoder().decode([DeviceObjectID].self, from: Data("[7]".utf8)),
            [DeviceObjectID(7)])
    }

    func testRideIDBridgesTheDeviceNamespace() {
        // Ride identity is shared across the BLE boundary: a device-minted id round-trips.
        let id = RideID(deviceObjectID: DeviceObjectID(42))
        XCTAssertEqual(id, RideID("42"))
        XCTAssertEqual(id.deviceObjectID, DeviceObjectID(42))
        // A library-only id reports honestly that it never came from a device catalog.
        XCTAssertNil(RideID("ride-kettle-moraine").deviceObjectID)
    }

    func testTransferProgressFraction() {
        XCTAssertEqual(TransferProgress(bytesDone: 25, total: 100).fraction, 0.25)
        // Unknown total → 0, never a divide-by-zero.
        XCTAssertEqual(TransferProgress(bytesDone: 5, total: 0).fraction, 0)
    }
}
