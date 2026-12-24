import XCTest
import OBCTransport
@testable import OBCMock

/// The mock side of the bond seam: scenario presets carry the bond bit, and `MockBondStore` is a
/// live view onto `MockControl`.
final class MockBondStoreTests: XCTestCase {
    func testPairingScenariosBootUnbonded() {
        let unbonded: [Scenario] = [
            .noDevice, .pairingTimeout, .pairingRejected, .bluetoothOff, .permissionDenied,
        ]
        for scenario in Scenario.allCases {
            XCTAssertEqual(
                scenario.preset.bonded, !unbonded.contains(scenario),
                "\(scenario) bond bit"
            )
        }
    }

    func testStoreIsALiveViewOntoTheControl() {
        let control = MockControl(scenario: .noDevice)
        let store = MockBondStore(control: control)

        XCTAssertNil(store.load())

        store.save(BondRecord(deviceName: "Summit"))
        XCTAssertTrue(control.bonded)
        // The saved name is served back: the bond record holds the desired name, which diverges
        // from `deviceInfo` when a rename's config write failed. The reconcile pass closes it.
        XCTAssertEqual(store.load(), BondRecord(deviceName: "Summit"))

        store.clear()
        XCTAssertFalse(control.bonded)
        XCTAssertNil(store.load())
    }

    /// Scenario boots never `save`: the store serves the control's live identity.
    func testScenarioBootsServeTheLiveIdentityUntilASave() {
        let control = MockControl(scenario: .happyPath)
        let store = MockBondStore(control: control)
        XCTAssertEqual(store.load(), BondRecord(deviceName: control.deviceInfo.name))

    }
}
