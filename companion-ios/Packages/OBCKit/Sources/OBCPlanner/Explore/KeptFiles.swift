import Foundation

/// Files of a server that never change: each one loads once, and then it stays on the phone.
public struct KeptFiles: Sendable {
    public typealias Transport = @Sendable (URLRequest) async throws -> (Data, URLResponse)
    /// The server has no such file.
    public struct Missing: Error {}
    let folder: URL
    let transport: Transport

    public static let live: Transport = { request in try await retryingRefusals { try await URLSession.shared.data(for: request) } }
    public init(folder: URL, transport: @escaping Transport = Self.live) { self.folder = folder; self.transport = transport }

    public func file(_ name: String) -> URL { folder.appending(path: name) }
    public func read(_ name: String) -> Data? { try? Data(contentsOf: file(name)) }
    public func keep(_ data: Data, as name: String) {
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? data.write(to: file(name), options: .atomic)
    }
    /// `bytes` is the size that a whole answer has.
    public func data(_ name: String, from url: URL, bytes: Int? = nil) async throws -> Data {
        if let data = read(name) { return data }
        let data = try await fresh(url, bytes: bytes)
        keep(data, as: name)
        return data
    }
    /// The file from the server, which is not kept.
    public func fresh(_ url: URL, bytes: Int? = nil) async throws -> Data {
        var request = URLRequest(url: url.absoluteURL)
        request.timeoutInterval = 25
        let data: Data, response: URLResponse
        do { (data, response) = try await transport(request) } catch { try Task.checkCancellation(); throw PlannerFailure.unavailable }
        let status = (response as? HTTPURLResponse)?.statusCode
        if status == 404 { throw Missing() }
        guard status == 200, bytes == nil || bytes == data.count else { throw PlannerFailure.unavailable }
        return data
    }
}
