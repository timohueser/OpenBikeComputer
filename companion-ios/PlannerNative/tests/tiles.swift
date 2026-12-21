import Foundation

@main struct TileTests {
    struct Expected: Decodable { let z: Int; let x: Int; let y: Int; let text: String }
    static func main() async throws {
        let root = URL(fileURLWithPath: CommandLine.arguments[1])
        let archive = try PMTilesArchive(root.appendingPathComponent("tiles.pmtiles"))
        let expected = try JSONDecoder().decode([Expected].self, from: Data(contentsOf: root.appendingPathComponent("expected.json")))
        for tile in expected {
            let actual = try archive.tile(z: tile.z, x: tile.x, y: tile.y)
            guard actual == Data(tile.text.utf8) else { throw URLError(.cannotDecodeContentData) }
        }
        guard try archive.tile(z: 9, x: 0, y: 0) == nil else { throw URLError(.cannotParseResponse) }
        let file = try Data(contentsOf: root.appendingPathComponent("tiles.pmtiles"))
        let remote = try PMTilesArchive(prefix: file.prefix(16384), size: file.count)
        for tile in [expected.first!, expected.last!] {
            let actual = try await remote.tile(z: tile.z, x: tile.x, y: tile.y) { @Sendable in file.subdata(in: $0) }
            guard actual == Data(tile.text.utf8) else { throw URLError(.cannotDecodeContentData) }
        }
        var invalid = file
        invalid.replaceSubrange(8..<16, with: repeatElement(UInt8(255), count: 8))
        let broken = root.appendingPathComponent("invalid.pmtiles")
        try invalid.write(to: broken)
        do { _ = try PMTilesArchive(broken); fatalError("Invalid archive was accepted") }
        catch let error as URLError { guard error.code == .cannotParseResponse else { throw error } }
        func served(_ z: Int, _ x: Int, _ y: Int) throws -> String? {
            guard let file = offlinePack(root.appendingPathComponent("offline"), kind: "basemap", z: z, x: x, y: y) else { return nil }
            return try PMTilesArchive(file).tile(z: z, x: x, y: y).map { String(decoding: $0, as: UTF8.self) }
        }
        let offline: [(Int, Int, Int, String?)] = [
            (6, 33, 22, "tile 6/33/22"), (8, 133, 89, "tile 8/133/89"), (9, 267, 178, "tile 9/267/178"),
            (11, 1069, 713, "tile 11/1069/713"), (10, 535, 357, nil), (9, 268, 178, nil), (9, 264, 176, nil),
        ]
        for (z, x, y, text) in offline {
            guard try served(z, x, y) == text else { throw URLError(.fileDoesNotExist) }
        }
        print("PMTiles: \(expected.count) tiles match the upstream writer; missing and malformed data handled; "
            + "\(offline.count) offline tiles found in their packs")
    }
}
