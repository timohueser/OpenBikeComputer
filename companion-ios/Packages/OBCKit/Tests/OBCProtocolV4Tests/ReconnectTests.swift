import Foundation
import Testing
@testable import OBCProtocolV4

@Suite("Reconnect", .timeLimit(.minutes(1)))
struct ReconnectTests {
    private let link = OneChannelLink()
    private let object = ObjectID(rawValue: 1)
    private let revision = Revision(rawValue: 1)

    @Test("A request given up while the link is away leaves the next channel open")
    func abandonedRecovery() async throws {
        let client = TransferClient(link: link)
        await link.fallSilent()
        let request = Task { try await client.storeID() }
        await link.wait { $0.opcodes == [.list] && $0.isParked }
        await link.drop()
        await link.wait { $0.restores == 1 }
        request.cancel()
        await #expect(throws: (any Error).self) { try await request.value }

        await expectHealthyVisits(client, restores: 1)
    }

    @Test("A cancelled download that the link loss ends leaves the next channel open")
    func cancelledTransfer() async throws {
        let client = TransferClient(link: link)
        await link.connect()
        _ = try await client.storeID()
        await link.fallSilent()
        let request = Task { try await client.get(objectID: ObjectID(rawValue: 1)) }
        await link.wait { $0.opcodes == [.list, .get] && $0.isParked }
        request.cancel()
        await link.wait { $0.opcodes == [.list, .get, .cancel] && $0.isParked }
        await link.drop()
        await #expect(throws: (any Error).self) { try await request.value }

        await expectHealthyVisits(client, restores: 0)
    }

    @Test("A request that still waits goes on when the link is back")
    func waitingRecovery() async throws {
        let client = TransferClient(link: link)
        await link.fallSilent()
        let request = Task { try await client.storeID() }
        await link.wait { $0.opcodes == [.list] && $0.isParked }
        await link.drop()
        await link.wait { $0.restores == 1 }
        await link.connect()
        #expect(try await request.value == (await link.store))

        await expectHealthyVisits(client, restores: 1)
    }

    @Test("Another card after an idle disconnect is known at the next visit, and a request for the old card stops")
    func cardSwap() async throws {
        let client = TransferClient(link: link)
        let old = await link.store
        #expect(try await client.storeID() == old)
        await link.drop()
        let new = try await link.swapCard()
        await link.connect()
        await expectRefusal(of: old, by: new, client)

        await link.drop()
        await expectHealthyVisits(client, restores: 0)

        await link.connect()
        #expect(try await client.catalog().storeID == new)
        await expectRefusal(of: old, by: new, client)
        await #expect(throws: TransferClientError.storeChanged(previous: old, current: new)) {
            try await client.requestInstall(storeID: old, objectID: object, revision: revision)
        }
        #expect(await link.opcodes.allSatisfy { $0 == .list })
    }

    private func expectRefusal(of old: StoreID, by new: StoreID, _ client: TransferClient) async {
        await #expect(throws: TransferClientError.storeChanged(previous: old, current: new)) {
            try await client.get(objectID: object, revision: revision, expectedStoreID: old)
        }
        await #expect(throws: TransferClientError.storeChanged(previous: old, current: new)) {
            try await client.archiveRide(storeID: old, objectID: object, revision: revision,
                                         payloadLength: 1, payloadCRC32: 0)
        }
    }

    /// The first visit follows the interrupted request, the later ones an idle link.
    private func expectHealthyVisits(_ client: TransferClient, restores: Int) async {
        for _ in 1...3 {
            await link.connect()
            #expect((try? await client.storeID()) == (await link.store))
            #expect(await link.isLinked)
            await link.drop()
        }
        #expect(await link.restores == restores)
    }
}

/// A phone and a device that serves one stream channel for each link, as `BLETransport` and the
/// firmware do: a second open while the device holds the first channel ends the link.
private actor OneChannelLink: TransferLink {
    nonisolated let maximumStreamPayload = 512
    private(set) var store = try! StoreID(bytes: Data(repeating: 0x71, count: 16))
    private(set) var isLinked = true
    private(set) var restores = 0
    private(set) var opcodes: [Opcode] = []
    private var isSilent = false
    private var answers: [Data] = []
    private var control: CheckedContinuation<Data, Error>?
    private var stream: CheckedContinuation<Data, Error>?
    var isParked: Bool { control != nil }

    func fallSilent() { isSilent = true }

    func swapCard() throws -> StoreID {
        store = try StoreID(bytes: Data(repeating: 0x72, count: 16))
        return store
    }

    func connect() {
        isLinked = true
        isSilent = false
    }

    func drop() {
        isLinked = false
        answers = []
        control?.resume(throwing: TransferLinkLost()); control = nil
        stream?.resume(throwing: TransferLinkLost()); stream = nil
    }

    func wait(until condition: @Sendable (isolated OneChannelLink) -> Bool) async {
        while !condition(self), !Task.isCancelled { try? await Task.sleep(for: .milliseconds(1)) }
    }

    func sendControlRecord(_ record: Data) async throws {
        guard isLinked else { throw TransferLinkLost() }
        let frame = try ControlFrame(decodingRequest: record)
        opcodes.append(frame.opcode)
        guard !isSilent else { return }
        var page = store.bytes
        page.appendLE(UInt64(1))
        let answer = responseRecord(frame.opcode, requestID: frame.requestID, payload: page)
        if let control {
            self.control = nil
            control.resume(returning: answer)
        } else { answers.append(answer) }
    }

    func receiveControlRecord() async throws -> Data {
        guard isLinked else { throw TransferLinkLost() }
        if !answers.isEmpty { return answers.removeFirst() }
        return try await withCheckedThrowingContinuation { control = $0 }
    }

    func cancelControlReceive() async {
        control?.resume(throwing: CancellationError()); control = nil
    }

    func sendStreamRecord(_ record: Data) async throws { throw TransferClientError.unexpectedStream }

    func receiveStreamRecord() async throws -> Data {
        guard isLinked else { throw TransferLinkLost() }
        return try await withCheckedThrowingContinuation { stream = $0 }
    }

    func cancelStreamReceive() async {
        stream?.resume(throwing: CancellationError()); stream = nil
    }

    func restore() async throws {
        restores += 1
        if isLinked {
            drop()
            throw TransferLinkLost()
        }
        while !isLinked {
            guard !Task.isCancelled else { throw TransferLinkLost() }
            try? await Task.sleep(for: .milliseconds(1))
        }
    }
}
