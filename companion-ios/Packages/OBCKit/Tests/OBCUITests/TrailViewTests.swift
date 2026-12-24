import Foundation
import OBCDomain
import Testing
@testable import OBCUI

@Suite struct TrailViewTests {
    private func day(_ text: String) throws -> Date {
        try TrailLight.calendar.date(from: DateComponents(year: Int(text.prefix(4)), month: Int(text.dropFirst(5).prefix(2)), day: Int(text.suffix(2)))) ?? #require(nil)
    }

    @Test func aMonthSkipKeepsTheDayOrTakesTheLastOne() throws {
        var light = TrailLight(day: try day("2026-01-31"), minute: 725)
        light.skip(months: 1)
        #expect(light.date == "2026-02-28")
        light.skip(days: 1)
        #expect(light.date == "2026-03-01")
        #expect(light.time == "12:05" && light.minute == 725)
    }

    @Test func aCalendarPageStartsOnMondayAndHasSixRows() throws {
        let page = TrailLight.weeks(ofMonthWith: try day("2026-12-22"))
        #expect(page.count == 42)
        #expect(page.firstIndex { $0 != nil } == 1)
        #expect(page.compactMap(\.self).count == 31)
        #expect(page[1] == (try day("2026-12-01")))
    }

    @Test func thePageGetsThePlaceAndTheLineWithTheLongitudeFirst() throws {
        let line = MeasuredLine(coordinates: [.init(latitude: 46.5, longitude: 8.25), .init(latitude: 46.75, longitude: 8.5)])
        let script = TrailOpening(line: line, place: .init(latitude: 46.5, longitude: 8.25), metersPerPoint: 3).script
        let json = try #require(script.wholeMatch(of: /var opening = (.*);/)?.1)
        let page = try #require(try JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any])
        #expect(page["line"] as? [[Double]] == [[8.25, 46.5], [8.5, 46.75]])
        #expect(page["at"] as? [Double] == [8.25, 46.5])
        #expect(page["metresPerPx"] as? Double == 3)
        #expect(page["date"] == nil)
    }

    @Test func theServerServesItsFolderAndNothingBesideIt() throws {
        let root = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString), folder = root.appending(path: "page")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        try Data("inside".utf8).write(to: folder.appending(path: "a.js"))
        try Data("outside".utf8).write(to: root.appending(path: "secret.txt"))
        let server = PageServer(folder: folder)
        func answer(_ target: String) -> String { String(decoding: server.answer(to: "GET \(target) HTTP/1.1\r\nHost: x\r\n\r\n"), as: UTF8.self) }
        #expect(answer("/a.js?v=1").hasPrefix("HTTP/1.1 200 OK\r\nContent-Type: text/javascript\r\nContent-Length: 6\r\n"))
        #expect(answer("/a.js").hasSuffix("\r\n\r\ninside"))
        for target in ["/../secret.txt", "/%2e%2e/secret.txt", "/", "/b.js"] { #expect(answer(target).hasPrefix("HTTP/1.1 404")) }
    }
}
