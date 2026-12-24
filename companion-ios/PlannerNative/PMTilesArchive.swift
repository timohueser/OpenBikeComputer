import Foundation
import zlib

/// An immutable PMTiles v3 archive, read in byte ranges. Only requested directories and tiles are decoded.
actor PMTilesArchive {
    /// The bytes of a range, or fewer where the archive ends inside it.
    typealias Read = @Sendable (Range<UInt64>) async throws -> Data
    private struct Entry {
        var id: UInt64
        var offset: UInt64 = 0
        var length: UInt64 = 0
        var run: UInt64 = 0
    }
    private let read: Read
    private let internalCompression: UInt8
    private let tileCompression: UInt8
    private let leafOffset: UInt64
    private let leafLength: UInt64
    private let tileOffset: UInt64
    private let tileLength: UInt64
    private let root: [Entry]
    private var leaves: [(UInt64, [Entry])] = []

    init(_ url: URL) async throws {
        let file = try Data(contentsOf: url, options: .mappedIfSafe), end = UInt64(file.count)
        try await self.init { file.subdata(in: Int(min($0.lowerBound, end))..<Int(min($0.upperBound, end))) }
    }

    /// The first 16 KiB of an archive hold its header and its root directory.
    init(read: @escaping Read) async throws {
        let head = try await read(0..<16384)
        guard head.count >= 127, head.prefix(8) == Data([80, 77, 84, 105, 108, 101, 115, 3]),
              [1, 2].contains(head[97]), [1, 2].contains(head[98]) else { throw URLError(.cannotParseResponse) }
        let number = { (offset: Int) in head.withUnsafeBytes { $0.loadUnaligned(fromByteOffset: offset, as: UInt64.self).littleEndian } }
        self.read = read
        internalCompression = head[97]; tileCompression = head[98]
        leafOffset = number(40); leafLength = number(48)
        tileOffset = number(56); tileLength = number(64)
        let start = number(8), length = number(16)
        guard start >= 127, start <= 16384, length <= 16384 - start, start + length <= head.count,
              !leafOffset.addingReportingOverflow(leafLength).overflow, !tileOffset.addingReportingOverflow(tileLength).overflow
        else { throw URLError(.cannotParseResponse) }
        root = try Self.directory(head.subdata(in: Int(start)..<Int(start + length)), compression: internalCompression)
    }

    func tile(z: Int, x: Int, y: Int) async throws -> Data? {
        guard (0...22).contains(z), (0..<(1 << z)).contains(x), (0..<(1 << z)).contains(y) else { throw URLError(.badURL) }
        let wanted = Self.tileID(z: z, x: x, y: y)
        var directory = root
        for _ in 0..<4 {
            var low = 0, high = directory.count
            while low < high {
                let middle = (low + high) / 2
                if directory[middle].id <= wanted { low = middle + 1 } else { high = middle }
            }
            guard low > 0 else { return nil }
            let entry = directory[low - 1]
            if entry.run > 0 {
                guard wanted - entry.id < entry.run else { return nil }
                guard entry.offset <= tileLength, entry.length <= tileLength - entry.offset else { throw URLError(.cannotParseResponse) }
                let data = try await slice(tileOffset + entry.offset, entry.length)
                return tileCompression == 2 ? try Self.inflate(data) : data
            }
            guard entry.offset <= leafLength, entry.length <= leafLength - entry.offset else { throw URLError(.cannotParseResponse) }
            if let index = leaves.firstIndex(where: { $0.0 == entry.offset }) {
                let cached = leaves.remove(at: index); leaves.append(cached); directory = cached.1
            } else {
                directory = try Self.directory(await slice(leafOffset + entry.offset, entry.length), compression: internalCompression)
                leaves.append((entry.offset, directory))
                if leaves.count > 4 { leaves.removeFirst() }
            }
        }
        throw URLError(.cannotParseResponse)
    }
    private func slice(_ offset: UInt64, _ length: UInt64) async throws -> Data {
        guard length <= 32 * 1024 * 1024 else { throw URLError(.dataLengthExceedsMaximum) }
        let data = try await read(offset..<offset + length)
        guard data.count == length else { throw URLError(.cannotParseResponse) }
        return data
    }
    private static func directory(_ data: Data, compression: UInt8) throws -> [Entry] {
        let data = compression == 2 ? try inflate(data) : data
        var cursor = 0
        func integer() throws -> UInt64 {
            var value: UInt64 = 0
            for shift in stride(from: 0, to: 64, by: 7) {
                guard cursor < data.count else { throw URLError(.cannotParseResponse) }
                let byte = data[cursor]; cursor += 1
                guard shift < 63 || byte < 2 else { throw URLError(.cannotParseResponse) }
                value |= UInt64(byte & 127) << shift
                if byte & 128 == 0 { return value }
            }
            throw URLError(.cannotParseResponse)
        }
        func sum(_ a: UInt64, _ b: UInt64) throws -> UInt64 {
            let result = a.addingReportingOverflow(b)
            guard !result.overflow else { throw URLError(.cannotParseResponse) }
            return result.partialValue
        }
        let count = try integer()
        guard count > 0, count <= 1_000_000, count <= data.count / 4 else { throw URLError(.cannotParseResponse) }
        var entries: [Entry] = [], previous: UInt64 = 0
        entries.reserveCapacity(Int(count))
        for index in 0..<Int(count) {
            let delta = try integer()
            guard index == 0 || delta > 0 else { throw URLError(.cannotParseResponse) }
            previous = try sum(previous, delta)
            entries.append(Entry(id: previous))
        }
        for index in entries.indices { entries[index].run = try integer() }
        for index in entries.indices {
            entries[index].length = try integer()
            guard entries[index].length > 0 else { throw URLError(.cannotParseResponse) }
        }
        for index in entries.indices {
            let value = try integer()
            if value == 0 {
                guard index > 0 else { throw URLError(.cannotParseResponse) }
                entries[index].offset = try sum(entries[index - 1].offset, entries[index - 1].length)
            } else { entries[index].offset = value - 1 }
        }
        guard cursor == data.count else { throw URLError(.cannotParseResponse) }
        return entries
    }
    private static func tileID(z: Int, x: Int, y: Int) -> UInt64 {
        var result = ((1 << (z * 2)) - 1) / 3
        var x = x, y = y
        if z > 0 {
            for a in stride(from: z - 1, through: 0, by: -1) {
                let size = 1 << a, rx = size & x, ry = size & y
                result += ((3 * rx) ^ ry) << a
                if ry == 0 {
                    if rx != 0 { x = size - 1 - x; y = size - 1 - y }
                    swap(&x, &y)
                }
            }
        }
        return UInt64(result)
    }
    static func inflate(_ data: Data) throws -> Data {
        var stream = z_stream()
        guard inflateInit2_(&stream, 15 + 32, ZLIB_VERSION, Int32(MemoryLayout<z_stream>.size)) == Z_OK else { throw URLError(.cannotDecodeContentData) }
        defer { inflateEnd(&stream) }
        return try data.withUnsafeBytes { input in
            stream.next_in = UnsafeMutablePointer(mutating: input.bindMemory(to: Bytef.self).baseAddress)
            stream.avail_in = uInt(input.count)
            var result = Data(), buffer = [UInt8](repeating: 0, count: 64 * 1024)
            while true {
                let (status, count) = buffer.withUnsafeMutableBytes { output -> (Int32, Int) in
                    stream.next_out = output.bindMemory(to: Bytef.self).baseAddress; stream.avail_out = uInt(output.count)
                    let status = zlib.inflate(&stream, Z_NO_FLUSH)
                    return (status, output.count - Int(stream.avail_out))
                }
                guard result.count + count <= 32 * 1024 * 1024 else { throw URLError(.dataLengthExceedsMaximum) }
                result.append(contentsOf: buffer.prefix(count))
                if status == Z_STREAM_END { return result }
                guard status == Z_OK, count > 0 else { throw URLError(.cannotDecodeContentData) }
            }
        }
    }
}
