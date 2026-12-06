import Foundation
import Testing
@testable import OBCPlanner

@Suite("Refused requests")
struct RefusalTests {
    /// Answers `statuses` in turn, the last one again and again, with a spread of 0.25.
    private func run(_ statuses: [Int], retryAfter: String? = nil) async throws -> (status: Int, tries: Int, waits: [Double]) {
        var tries = 0, waits: [Double] = []
        let (_, response) = try await retryingRefusals(sleep: { waits.append($0 / .seconds(1)) }, spread: { 0.25 }) {
            tries += 1
            return ((), answer(statuses[min(tries, statuses.count) - 1], retryAfter: retryAfter))
        }
        return ((response as! HTTPURLResponse).statusCode, tries, waits)
    }

    @Test func waitsAsRetryAfterSaysInSecondsOrAsADate() async throws {
        let seconds = try await run([429, 200], retryAfter: "3")
        #expect(seconds.status == 200 && seconds.tries == 2 && seconds.waits == [3.75])
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.timeZone = TimeZone(identifier: "GMT")
        format.dateFormat = "EEE, dd MMM yyyy HH:mm:ss 'GMT'"
        let date = try await run([503, 200], retryAfter: format.string(from: Date(timeIntervalSinceNow: 10)))
        #expect(date.status == 200 && date.tries == 2)
        #expect(date.waits.count == 1 && (8 * 1.25...10 * 1.25).contains(date.waits[0]))
    }

    @Test func withoutRetryAfterWaitsOneTwoFourEightSecondsThenGivesUp() async throws {
        let result = try await run([503])
        #expect(result.status == 503 && result.tries == 5 && result.waits == [1.25, 2.5, 5, 10])
    }

    @Test func aRetryAfterOverAMinuteGivesUpAtOnce() async throws {
        let minute = try await run([429, 200], retryAfter: "60")
        #expect(minute.status == 200 && minute.waits == [75])
        let longer = try await run([429, 200], retryAfter: "61")
        #expect(longer.status == 429 && longer.tries == 1 && longer.waits.isEmpty)
    }

    @Test(arguments: [200, 404, 408, 500])
    func otherAnswersAreNotRetried(_ status: Int) async throws {
        let result = try await run([status, 200], retryAfter: "1")
        #expect(result.status == status && result.tries == 1 && result.waits.isEmpty)
    }

    @Test func aCancelledTaskStopsWaiting() async throws {
        let start = ContinuousClock.now
        let task = Task { _ = try await retryingRefusals { ((), answer(429, retryAfter: "30")) } }
        task.cancel()
        await #expect(throws: CancellationError.self) { try await task.value }
        #expect(ContinuousClock.now - start < .seconds(5))
    }
}

private func answer(_ status: Int, retryAfter: String?) -> HTTPURLResponse {
    HTTPURLResponse(url: URL(string: "https://planner.test")!, statusCode: status, httpVersion: nil,
                    headerFields: retryAfter.map { ["Retry-After": $0] })!
}
