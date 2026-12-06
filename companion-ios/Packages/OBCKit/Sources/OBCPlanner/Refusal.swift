import Foundation

/// A server answers 429 or 503 to a request that it refuses for now.
func refused(_ response: URLResponse) -> Bool {
    [429, 503].contains((response as? HTTPURLResponse)?.statusCode)
}

/// Runs `attempt` again while its answer is refused, and returns the last answer. The web app follows the same rule:
/// wait as `Retry-After` says, else 1, 2, 4 and 8 s, each wait times 1 + `spread()`; 5 tries in all; a
/// `Retry-After` over 60 s gives up at once. The waits outlast a block of the Cloudflare rate rule, 10 s with no
/// `Retry-After`. An error ends it, and so does a cancellation during a wait. `discard` frees the value
/// of each refused answer that it tries again. Only a request that is safe to repeat goes through it.
@usableFromInline func retryingRefusals<T>(
    isolation: isolated (any Actor)? = #isolation,
    sleep: (Duration) async throws -> Void = { try await Task.sleep(for: $0) },
    spread: () -> Double = { .random(in: 0..<0.5) },
    discard: (T) -> Void = { _ in },
    _ attempt: () async throws -> (T, URLResponse)
) async throws -> (T, URLResponse) {
    for backoff in [1.0, 2, 4, 8] {
        let answer = try await attempt()
        guard refused(answer.1) else { return answer }
        let wait = retryAfter(answer.1) ?? backoff
        guard wait <= 60 else { return answer }
        discard(answer.0)
        try await sleep(.seconds(wait * (1 + spread())))
    }
    return try await attempt()
}

/// The seconds that `Retry-After` asks for: delta-seconds or an HTTP date.
private func retryAfter(_ response: URLResponse) -> Double? {
    guard let value = (response as? HTTPURLResponse)?.value(forHTTPHeaderField: "Retry-After")?
        .trimmingCharacters(in: .whitespaces) else { return nil }
    if let seconds = UInt(value) { return Double(seconds) }
    let format = DateFormatter()
    format.locale = Locale(identifier: "en_US_POSIX")
    format.timeZone = TimeZone(identifier: "GMT")
    format.dateFormat = "EEE, dd MMM yyyy HH:mm:ss zzz"
    return format.date(from: value).map { max(0, $0.timeIntervalSinceNow) }
}
