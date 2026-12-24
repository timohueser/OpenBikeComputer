import OBCDomain
import Testing
@testable import OBCUI

struct RouteProfileTests {
    private let line = MeasuredLine(
        coordinates: (0...400).map { Coordinate(latitude: 46.9 + Double($0) * 0.0005, longitude: 8.2) },
        elevations: (0...400).map { 600 + Double(($0 * 37) % 90) })

    /// Other heights at each step of a moving profile would make the ridge tremble.
    @Test func theRidgeKeepsItsFormWhileThePartMoves() {
        let before = RouteProfile.Columns(line: line, from: 4000, to: 9000), after = RouteProfile.Columns(line: line, from: 4137, to: 9137)
        let shared = Set(before.places).intersection(after.places)
        #expect(shared.count == before.places.filter { $0 > 4137 && $0 < 9000 }.count)
        for place in shared {
            let old = before.places.firstIndex(of: place)!, new = after.places.firstIndex(of: place)!
            #expect(before.heights[old] == after.heights[new] && before.bands[old] == after.bands[new])
        }
    }

    @Test func theColumnsReachFromEdgeToEdge() {
        for to in [line.length, 5321, 1500] {
            let columns = RouteProfile.Columns(line: line, from: 1000, to: to)
            #expect(columns.places.first == 1000 && columns.places.last == to)
            #expect((180...362).contains(columns.bands.count) && columns.bands.count == columns.places.count - 1)
            #expect(zip(columns.places, columns.places.dropFirst()).allSatisfy { $0 < $1 })
        }
    }
}
