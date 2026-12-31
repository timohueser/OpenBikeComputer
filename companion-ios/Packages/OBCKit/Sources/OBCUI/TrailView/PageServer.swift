import Foundation
import Network

/// Serves the files of one folder on 127.0.0.1. TrailView draws with WebGPU, which only a secure context has, and a loopback
/// address is one. The port stays the same, because what the page keeps on disk belongs to its address.
final class PageServer: @unchecked Sendable {
    static let port: UInt16 = 8771
    static let origin = "http://127.0.0.1:\(port)"

    private let folder: URL
    private let queue = DispatchQueue(label: "page-server")
    private var listener: NWListener?

    init(folder: URL) { self.folder = folder.resolvingSymlinksInPath() }

    /// Calls `ready` once the port answers, or once it is clear that it will not. iOS ends the listener of an app that goes to
    /// the background, so a second start replaces the first one.
    func start(ready: @escaping @Sendable () -> Void = {}) {
        queue.async { [self] in
            listener?.cancel()
            let parameters = NWParameters.tcp
            parameters.allowLocalEndpointReuse = true
            parameters.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .init(rawValue: Self.port)!)
            guard let listener = try? NWListener(using: parameters) else { return ready() }
            self.listener = listener
            listener.stateUpdateHandler = { [weak listener] state in
                switch state {
                case .ready, .failed: listener?.stateUpdateHandler = nil; ready()
                default: break
                }
            }
            listener.newConnectionHandler = { [weak self] connection in
                guard let self else { return connection.cancel() }
                connection.start(queue: queue)
                read(connection, Data())
            }
            listener.start(queue: queue)
        }
    }

    func stop() { queue.async { [self] in listener?.cancel(); listener = nil } }

    private func read(_ connection: NWConnection, _ head: Data) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 1 << 16) { [weak self] data, _, isDone, error in
            guard let self else { return connection.cancel() }
            let head = head + (data ?? Data())
            if head.range(of: Data("\r\n\r\n".utf8)) != nil {
                connection.send(content: answer(to: String(decoding: head, as: UTF8.self)), completion: .contentProcessed { _ in connection.cancel() })
            } else if isDone || error != nil || head.count > 1 << 16 { connection.cancel() } else { read(connection, head) }
        }
    }

    /// The whole answer to the head of a request.
    func answer(to request: String) -> Data {
        let words = request.prefix { $0 != "\r\n" }.split(separator: " ")
        guard words.count > 1, words[0] == "GET", let file = file(at: String(words[1])), let body = try? Data(contentsOf: file, options: .mappedIfSafe) else {
            return Data("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".utf8)
        }
        let type = Self.types[file.pathExtension] ?? "application/octet-stream"
        return Data("HTTP/1.1 200 OK\r\nContent-Type: \(type)\r\nContent-Length: \(body.count)\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n".utf8) + body
    }

    /// A file of the folder, never one outside it.
    private func file(at target: String) -> URL? {
        guard let path = target.prefix(while: { $0 != "?" }).description.removingPercentEncoding, !path.contains("\0") else { return nil }
        let file = folder.appendingPathComponent(path).standardizedFileURL
        var isFolder: ObjCBool = false
        guard file.path.hasPrefix(folder.path + "/"), FileManager.default.fileExists(atPath: file.path, isDirectory: &isFolder), !isFolder.boolValue else { return nil }
        return file
    }

    private static let types = [
        "html": "text/html", "js": "text/javascript", "css": "text/css", "json": "application/json", "wasm": "application/wasm",
        "svg": "image/svg+xml", "webp": "image/webp", "png": "image/png", "txt": "text/plain",
    ]
}
