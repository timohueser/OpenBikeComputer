import Foundation
import OBCDomain
import OBCMock
import OBCTransport
import Testing
@testable import OBCUI

/// The visits of the device: what goes over without a tap, its name and units, and what stops them.
@MainActor
struct DeviceSessionTests {
    private func make(_ scenario: Scenario = .happyPath, library: any LibraryStore = InMemoryLibraryStore(), pause: Duration = .milliseconds(1)) -> (DeviceSession, MockControl) {
        let control = MockControl(scenario: scenario)
        control.latency = .zero
        control.throughputBytesPerSec = 200_000_000
        return (session(control, library, pause: pause), control)
    }
    private func session(_ control: MockControl, _ library: any LibraryStore = InMemoryLibraryStore(), pause: Duration = .milliseconds(1)) -> DeviceSession {
        let session = DeviceSession(transport: MockTransport(control: control), bonds: MockBondStore(control: control), library: library,
                                    retry: .milliseconds(5), pause: pause, pairingTiming: .init(scan: .seconds(2), beat: .zero))
        session.start()
        return session
    }

    @Test func aVisitSetsTheClockAndBringsTheRidesWithoutATap() async throws {
        let library = InMemoryLibraryStore(), (session, control) = make(library: library)
        var changes = 0
        session.onLibraryChange { changes += 1 }
        try await waitFor("the rides") { session.rides.isUpToDate }
        #expect(library.rideSummaries().count == 4)
        #expect(changes == 4)
        #expect(control.setClockSamples.count == 1)
        #expect(session.battery == 82)
        #expect(session.name == "Trailhead")
        #expect(session.trouble == nil)
    }

    @Test func aPhoneWithoutADeviceLooksForNone() async {
        let (session, control) = make(.noDevice)
        #expect(await neverHolds({ control.connection != .disconnected }, for: .milliseconds(60)))
        #expect(session.name == nil)
    }

    @Test func theDeviceIsFoundAfterAFailedTry() async throws {
        let control = MockControl(scenario: .happyPath)
        control.latency = .zero
        control.connection = .disconnected
        control.failNextOp(.notConnected)
        let session = session(control)
        try await waitFor("the second try") { session.isReady }
    }

    @Test func aFailedReadOfTheDeviceIsTriedAgain() async throws {
        let (session, control) = make()
        try await waitFor("the first visit") { session.isReady && session.rides.isUpToDate }
        // The clock takes the first failure, and the read of the device the second one.
        control.connection = .outOfRange
        try await waitFor("away") { !session.isReady }
        control.failNextOp(.readFailed)
        control.failNextOp(.readFailed)
        control.connection = .connected
        try await waitFor("the next visit") { session.isReady }
    }

    @Test func bluetoothThatComesBackBringsTheDevice() async throws {
        let control = MockControl(scenario: .happyPath)
        control.latency = .zero
        control.connection = .disconnected
        control.setRadio(.off)
        let session = session(control)
        try await waitFor("it says why") { session.trouble == .bluetoothOff }
        control.setRadio(.unauthorized)
        try await waitFor("the other reason") { session.trouble == .bluetoothDenied }
        control.setRadio(.on)
        try await waitFor("the visit") { session.isReady }
        #expect(session.trouble == nil)
    }

    @Test func oneRefusedPairingIsTriedAgain() async throws {
        let control = MockControl(scenario: .happyPath)
        control.latency = .zero
        control.connection = .disconnected
        control.failNextOp(.pairingFailed)
        let session = session(control)
        try await waitFor("the visit") { session.isReady }
        #expect(session.trouble == nil)
    }

    @Test func aDeviceThatForgotThePhoneIsNotAskedAgain() async throws {
        let control = MockControl(scenario: .happyPath)
        control.latency = .zero
        control.connection = .disconnected
        control.failPairing(.rejected)
        let session = session(control)
        try await waitFor("it says so") { session.trouble == .unpaired && session.connection == .disconnected }
        #expect(await neverHolds({ session.connection != .disconnected }, for: .milliseconds(60)))
        // Nor when the app comes back.
        session.scenePhaseChanged(to: .background)
        session.scenePhaseChanged(to: .active)
        #expect(await neverHolds({ session.connection != .disconnected }, for: .milliseconds(60)))
    }

    @Test(arguments: [(UInt16(3), DeviceSession.Trouble.oldFirmware), (5, .oldApp)])
    func aDeviceWithAnotherProtocolGetsAndGivesNothing(version: UInt16, trouble: DeviceSession.Trouble) async throws {
        let control = MockControl(scenario: .happyPath), library = InMemoryLibraryStore()
        control.latency = .zero
        control.deviceInfo = DeviceInfo(name: "Trailhead", firmwareVersion: "0.1.0", protocolVersion: version)
        let session = session(control, library)
        try await waitFor("it says why") { session.trouble == trouble }
        session.sync()
        #expect(await neverHolds({ session.isReady || session.rides.syncState != .idle }, for: .milliseconds(60)))
        #expect(library.rideSummaries().isEmpty)
    }

    // MARK: Its name and settings

    @Test func aNewNameGoesToTheDeviceAndKeepsTheSettings() async throws {
        let (session, control) = make()
        control.fixtures.config.isImperial = true
        try await waitFor("the settings") { session.settings != nil }
        session.rename(to: "  Summit  ")
        #expect(session.name == "Summit")
        #expect(session.firmware.deviceName == "Summit")
        #expect(control.bondedName == "Summit")
        try await waitFor("the write") { control.fixtures.config.name == "Summit" }
        #expect(control.fixtures.config.isImperial)
        session.rename(to: "   ")
        #expect(session.name == "Summit")
    }

    @Test func aChangeThatDidNotArriveGoesAtTheNextVisit() async throws {
        let (session, control) = make()
        try await waitFor("the settings") { session.settings != nil && session.rides.isUpToDate }
        control.failNextOp(.writeFailed)
        session.rename(to: "Summit")
        #expect(await neverHolds({ control.fixtures.config.name == "Summit" }, for: .milliseconds(60)), "no second try in the same visit")
        #expect(session.isBehind)
        control.connection = .outOfRange
        try await waitFor("away") { !session.isReady }
        session.rename(to: "Top")
        session.settings?.isDark = true
        control.connection = .connected
        try await waitFor("the next visit") { control.fixtures.config.name == "Top" && control.fixtures.config.isDark }
        try await waitFor("both agree") { !session.isBehind }
    }

    @Test func aNameThatTheDeviceGotElsewhereComesToThePhone() async throws {
        let (session, control) = make()
        try await waitFor("the settings") { session.settings != nil && session.rides.isUpToDate }
        control.fixtures.config.name = "Ridge"
        session.refresh()
        try await waitFor("the name") { session.name == "Ridge" }
        #expect(control.bondedName == "Ridge" && session.settings?.name == "Ridge" && !session.isBehind)
        #expect(control.configWrites == 0)
    }

    @Test func settingsThatAgreeAreNotWritten() async throws {
        let (session, control) = make()
        try await waitFor("the settings") { session.settings != nil && session.rides.isUpToDate }
        session.refresh()
        #expect(await neverHolds({ control.configWrites > 0 }, for: .milliseconds(60)))
    }

    @Test func aBusyFingerGivesOneWriteWithItsLastValue() async throws {
        let (session, control) = make(pause: .milliseconds(300))
        try await waitFor("the settings") { session.settings != nil && session.rides.isUpToDate }
        // A sleep between the changes can take longer than the pause on a busy computer.
        for level in [3, 2, 1] { session.settings?.brightness = level; await Task.yield() }
        #expect(session.settings?.brightness == 1)
        try await waitFor("the write") { control.fixtures.config.brightness == 1 }
        #expect(control.configWrites == 1)
    }

    @Test func aChangeOnTheDeviceStaysWhenThePhoneChangesSomethingElse() async throws {
        let (session, control) = make()
        try await waitFor("the settings") { session.settings != nil && session.rides.isUpToDate }
        control.fixtures.config.brightness = 1
        session.settings?.isDark = true
        try await waitFor("the write") { control.fixtures.config.isDark }
        #expect(control.fixtures.config.brightness == 1)
        try await waitFor("the phone knows it") { session.settings?.brightness == 1 }
    }

    // MARK: Forget

    @Test func forgettingADeviceThatIsHereFreesBothSides() async throws {
        let library = InMemoryLibraryStore(), (session, control) = make(library: library)
        try await waitFor("the rides") { session.rides.isUpToDate }
        session.forget()
        #expect(session.name == nil)
        #expect(!control.bonded)
        try await waitFor("the link ends") { control.connection == .disconnected }
        #expect(control.forgetBondCount == 1)
        #expect(library.rideSummaries().count == 4)
        #expect(await neverHolds({ control.connection != .disconnected }, for: .milliseconds(60)))
    }

    @Test func forgettingADeviceThatIsAwayAsksItNothing() async throws {
        let (session, control) = make(.outOfRange)
        try await waitFor("away") { session.connection == .outOfRange }
        session.forget()
        try await waitFor("the link ends") { control.connection == .disconnected }
        #expect(control.forgetBondCount == 0)
        #expect(!control.bonded)
    }

    // MARK: Pairing

    @Test func aDeviceThatIsPairedAgainKeepsItsName() async throws {
        let (session, control) = make(.noDevice)
        // Its Bluetooth name has only room for the first part.
        control.fixtures.config.name = "Trailhead of the long way home"
        session.pairing.start()
        try await waitFor("the name") { session.name == "Trailhead of the long way home" }
        #expect(control.configWrites == 0)
    }

    @Test func aDeviceWithItsFactoryNameKeepsIt() async throws {
        let (session, control) = make(.noDevice)
        control.fixtures.config.name = ""
        session.pairing.start()
        try await waitFor("the settings") { session.settings != nil && session.rides.isUpToDate }
        #expect(session.name == "Trailhead" && !session.isBehind)
        #expect(control.configWrites == 0)
    }

    @Test func aNewDeviceStartsItsFirstVisitAtOnce() async throws {
        let (session, control) = make(.noDevice)
        session.pairing.start()
        try await waitFor("the first visit") { session.isReady }
        #expect(session.name == "Trailhead")
        #expect(control.bondedName == "Trailhead")
        #expect(session.pairing.phase == .idle)
    }
}
