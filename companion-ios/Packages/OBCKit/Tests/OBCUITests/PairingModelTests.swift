import Foundation
import OBCDomain
import OBCMock
import OBCTransport
import Testing
@testable import OBCUI

@MainActor
struct PairingModelTests {
    private func make(_ scenario: Scenario = .noDevice, scan: Duration = .seconds(2)) -> (PairingModel, MockControl, Names) {
        let control = MockControl(scenario: scenario), names = Names()
        control.latency = .zero
        let model = PairingModel(transport: MockTransport(control: control), timing: .init(scan: scan, beat: .zero))
        model.onPaired = { names.paired.append($0) }
        return (model, control, names)
    }
    private final class Names { var paired: [String] = [] }

    @Test func theOnlyDeviceNearbyIsTheOne() async throws {
        let (model, control, names) = make()
        #expect(control.connection == .disconnected)
        model.start()
        #expect(model.phase == .searching([]))
        try await waitFor("the pairing") { names.paired == ["Trailhead"] }
        #expect(model.phase == .idle)
        #expect(control.connection == .connected)
    }

    @Test func theRiderChoosesFromMoreThanOne() async throws {
        let (model, control, names) = make()
        let first = PairingDevice(id: UUID(), name: "OBC-First"), second = PairingDevice(id: UUID(), name: "OBC-Second")
        control.pairingDevices = [first, second]
        model.start()
        try await waitFor("both") { model.phase == .searching([first, second]) }
        #expect(names.paired.isEmpty)
        model.choose(PairingDevice(id: UUID(), name: first.name))
        #expect(model.phase == .searching([first, second]))
        model.choose(second)
        model.choose(first)
        try await waitFor("the pairing") { !names.paired.isEmpty }
        #expect(names.paired == ["OBC-Second"])
    }

    @Test func eachFailureIsNamedAndTheNextTryCanPass() async throws {
        for (scenario, failure) in [(Scenario.bluetoothOff, PairingModel.Failure.bluetoothOff), (.permissionDenied, .bluetoothDenied), (.pairingRejected, .refused)] {
            let (model, _, names) = make(scenario)
            model.start()
            try await waitFor("\(failure)") { model.phase == .failed(failure) }
            #expect(names.paired.isEmpty)
        }
        let (model, control, names) = make()
        control.pairingDevices = []
        model.start()
        try await waitFor("nothing there") { model.phase == .failed(.notFound) }
        control.pairingDevices = nil
        model.start()
        try await waitFor("the pairing") { names.paired == ["Trailhead"] }
    }

    @Test func aSearchThatFindsNothingEnds() async throws {
        let (model, control, _) = make(scan: .milliseconds(30))
        control.latency = .seconds(30)
        model.start()
        try await waitFor("the end") { model.phase == .failed(.notFound) }
    }

    @Test func aStoppedPairingDoesNotFinishLater() async throws {
        let (model, control, names) = make()
        control.latency = .milliseconds(40)
        model.start()
        try await waitFor("the pairing") { model.phase == .pairing }
        model.cancel()
        #expect(model.phase == .idle)
        #expect(await neverHolds({ !names.paired.isEmpty || model.phase != .idle }, for: .milliseconds(200)))
        #expect(control.connection == .disconnected)
    }

    @Test func onlyTheLinkOfTheQRCodeStartsAPairing() throws {
        #expect(PairingModel.accepts(try #require(URL(string: "https://openbikecomputer.com/app"))))
        for other in ["http://openbikecomputer.com/app", "https://other.example/app", "https://openbikecomputer.com/app/", "https://openbikecomputer.com/app?device=123",
                      "https://openbikecomputer.com/app#pair", "https://user@openbikecomputer.com/app", "https://openbikecomputer.com:443/app",
                      "https://openbikecomputer.com/application"] {
            #expect(!PairingModel.accepts(try #require(URL(string: other))))
        }
    }

    @Test func aNameFitsTheFieldOfTheDevice() {
        let name = DeviceRenaming.normalized("  " + String(repeating: "🚲", count: 30) + "  ")
        #expect(name.utf8.count <= DeviceSettings.maxNameUTF8Bytes)
        #expect(!name.isEmpty && name.allSatisfy { $0 == "🚲" })
    }
}
