import Testing
@testable import OBCUI

struct GPXFileTests {
    @Test func aNameIsCleanedForTheFileSystem() {
        #expect(GPXFile.fileName(for: "Furka: day 2/3") == "Furka- day 2-3.gpx")
        #expect(GPXFile.fileName(for: " .hidden ") == "hidden.gpx")
        #expect(GPXFile.fileName(for: "  ") == "Route.gpx")
    }

    /// A cut keeps whole characters, here four-byte emoji.
    @Test func aNameIsCutToTheFileSystemLimit() {
        #expect(GPXFile.fileName(for: String(repeating: "a", count: 300)) == String(repeating: "a", count: GPXFile.maxBaseBytes) + ".gpx")
        let emoji = GPXFile.fileName(for: String(repeating: "\u{1F6B2}", count: 300))
        #expect(emoji.utf8.count <= GPXFile.maxBaseBytes + 4 && emoji.dropLast(4).allSatisfy { $0 == "\u{1F6B2}" })
    }
}
