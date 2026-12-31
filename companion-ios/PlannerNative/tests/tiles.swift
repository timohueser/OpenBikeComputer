import Foundation

/// The packs of `tiles.py` by a stand-in digest, and the block index of each, which lies two levels above the base level.
private let names = Dictionary(uniqueKeysWithValues: ["0-0-0", "7-66-44", "9-267-178", "10-534-356"].enumerated()
    .map { (String(repeating: "\($0)", count: 64), $1 + ".pmtiles") })
private let blocks = ["/releases/a/maps/tiles/basemap/0-0-0.json": ["0-0-0.pmtiles"], "/releases/a/maps/tiles/basemap/5-16-11.json": ["7-66-44.pmtiles"],
                      "/releases/a/maps/tiles/basemap/7-66-44.json": ["9-267-178.pmtiles", "10-534-356.pmtiles"]]

@main struct TileTests {
    struct Expected: Decodable { let z: Int; let x: Int; let y: Int; let text: String }
    static func main() async throws {
        let root = URL(fileURLWithPath: CommandLine.arguments[1])
        let archive = try await PMTilesArchive(root.appendingPathComponent("tiles.pmtiles"))
        let expected = try JSONDecoder().decode([Expected].self, from: Data(contentsOf: root.appendingPathComponent("expected.json")))
        for tile in expected {
            let actual = try await archive.tile(z: tile.z, x: tile.x, y: tile.y)
            guard actual == Data(tile.text.utf8) else { throw URLError(.cannotDecodeContentData) }
        }
        guard try await archive.tile(z: 9, x: 0, y: 0) == nil else { throw URLError(.cannotParseResponse) }
        var invalid = try Data(contentsOf: root.appendingPathComponent("tiles.pmtiles"))
        invalid.replaceSubrange(8..<16, with: repeatElement(UInt8(255), count: 8))
        let broken = root.appendingPathComponent("invalid.pmtiles")
        try invalid.write(to: broken)
        do { _ = try await PMTilesArchive(broken); fatalError("Invalid archive was accepted") }
        catch let error as URLError { guard error.code == .cannotParseResponse else { throw error } }
        func served(_ z: Int, _ x: Int, _ y: Int) async throws -> String? {
            guard let file = MapPack.installed(root.appendingPathComponent("offline"), kind: "basemap", z: z, x: x, y: y) else { return nil }
            return try await PMTilesArchive(file).tile(z: z, x: x, y: y).map { String(decoding: $0, as: UTF8.self) }
        }
        let offline: [(Int, Int, Int, String?)] = [
            (6, 33, 22, "tile 6/33/22"), (8, 133, 89, "tile 8/133/89"), (9, 267, 178, "tile 9/267/178"),
            (11, 1069, 713, "tile 11/1069/713"), (10, 535, 357, nil), (9, 268, 178, nil), (9, 264, 176, nil),
        ]
        // The same packs as objects of a release: a block index names each, and the reader asks for ranges.
        let host = URL(string: "https://maps.test")!, packs = root.appendingPathComponent("offline/maps/tiles/basemap")
        let online = OnlinePacks { url, range in
            if url.path.hasPrefix("/objects/") {
                let data = try Data(contentsOf: packs.appendingPathComponent(names[url.lastPathComponent]!)), range = range!
                return data[Int(range.lowerBound)..<min(data.count, Int(range.upperBound))]
            }
            guard range == nil, let block = blocks[url.path] else { return nil }
            return try JSONSerialization.data(withJSONObject: Dictionary(uniqueKeysWithValues: block.map { name in
                (name, ["sha256": names.first { $0.value == name }!.key, "encoding": "identity"])
            }))
        }
        for (z, x, y, text) in offline {
            let tile = try await online.tile(host.appendingPathComponent("releases/a/maps/basemap.json"), z: z, x: x, y: y)
            guard try await served(z, x, y) == text, tile.map({ String(decoding: $0, as: UTF8.self) }) == text else { throw URLError(.fileDoesNotExist) }
        }
        print("PMTiles: \(expected.count) tiles match the upstream writer; missing and malformed data handled; "
            + "\(offline.count) tiles found in installed and in online packs")
    }
}
