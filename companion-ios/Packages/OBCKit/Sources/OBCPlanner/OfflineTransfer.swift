import Foundation

/// Four network transfers share one bounded decoder and monotonic progress.
actor OfflineTransfer {
    private let root: URL
    private let service: URL
    private let pool: URL
    private let total: Int64
    private let session: URLSession
    private let step: @Sendable (OfflineStep) -> Void
    private var received: [String: Int64] = [:]

    /// `pool` has each object by its SHA-256, except those of the download service, which `service` has.
    init(root: URL, service: URL, pool: URL, total: Int64, session: URLSession,
         step: @escaping @Sendable (OfflineStep) -> Void) {
        self.root = root; self.service = service; self.pool = pool; self.total = total; self.session = session
        self.step = step
    }

    private func update(_ key: String, bytes: Int64, limit: Int64) {
        received[key] = max(received[key] ?? 0, min(bytes, limit))
        step(.loading(part: total > 0 ? min(1, Double(received.values.reduce(0, +)) / Double(total)) : 0))
    }

    func install(_ entry: OfflineBundle.Entry) async throws {
        try Task.checkCancellation()
        let fm = FileManager.default
        let wire = OfflineFile(bytes: entry.transport.bytes, sha256: entry.transport.sha256)
        let target = root.appending(path: "objects/\(entry.sha256)")
        let download = root.appending(path: "downloads/\(wire.sha256)")
        let resume = download.appendingPathExtension("resume")
        if !fm.fileExists(atPath: download.path) {
            let delegate = OfflineDownloadProgress(waits: { [step] in step(.waiting) }) { [weak self] count in
                Task { await self?.update(entry.sha256, bytes: count, limit: wire.bytes) }
            }
            do {
                // Resume data is good for one task, so a try after a refused resume starts over.
                var resumeData = try? Data(contentsOf: resume)
                let (temporary, response) = try await retryingRefusals(discard: { try? fm.removeItem(at: $0) }) {
                    if let data = resumeData {
                        resumeData = nil
                        return try await session.download(resumeFrom: data, delegate: delegate)
                    }
                    let objects = entry.transport.service == true ? service : pool
                    var request = URLRequest(url: objects.appending(path: wire.sha256))
                    request.setValue("identity", forHTTPHeaderField: "Accept-Encoding")
                    return try await session.download(for: request, delegate: delegate)
                }
                defer { try? fm.removeItem(at: temporary) }
                if let http = response as? HTTPURLResponse, [404, 410].contains(http.statusCode) {
                    throw OfflineMapFailure.unavailable("There is a newer map now. Remove this one and choose the area again.")
                }
                guard let http = response as? HTTPURLResponse, [200, 206].contains(http.statusCode) else {
                    throw PlannerFailure.unavailable
                }
                try fm.moveItem(at: temporary, to: download)
                try? fm.removeItem(at: resume)
            } catch {
                if let data = (error as NSError).userInfo["NSURLSessionDownloadTaskResumeData"] as? Data {
                    try data.write(to: resume, options: .atomic)
                } else { try? fm.removeItem(at: resume) }
                throw error
            }
        }
        do { try OfflineMapStore.verify(download, wire) }
        catch is CancellationError { throw CancellationError() }
        catch { try? fm.removeItem(at: download); throw error }
        update(entry.sha256, bytes: wire.bytes, limit: wire.bytes)
        if fm.fileExists(atPath: target.path) { try fm.removeItem(at: target) }
        if entry.transport.encoding == "identity" { try fm.moveItem(at: download, to: target) }
        else {
            let decoded = target.appendingPathExtension("part")
            defer { try? fm.removeItem(at: decoded) }
            try OfflineMapStore.unpack(download, to: decoded, bytes: entry.bytes)
            try OfflineMapStore.verify(decoded, OfflineFile(bytes: entry.bytes, sha256: entry.sha256))
            try fm.moveItem(at: decoded, to: target)
            try fm.removeItem(at: download)
        }
    }
}

private final class OfflineDownloadProgress: NSObject, URLSessionDownloadDelegate, Sendable {
    let waits: @Sendable () -> Void
    let update: @Sendable (Int64) -> Void
    init(waits: @escaping @Sendable () -> Void, _ update: @escaping @Sendable (Int64) -> Void) { self.waits = waits; self.update = update }
    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {}
    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData bytesWritten: Int64,
                    totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) { update(totalBytesWritten) }
    func urlSession(_ session: URLSession, taskIsWaitingForConnectivity task: URLSessionTask) { waits() }
}
