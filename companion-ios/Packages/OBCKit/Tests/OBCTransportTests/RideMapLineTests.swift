import Testing
import Foundation
import OBCDomain

/// `RideMapLine`: simplification and gaps.
struct RideMapLineTests {
    /// Planar metres east and north of a fixed origin at 47° N.
    private func point(_ x: Double, _ y: Double) -> Coordinate {
        Coordinate(latitude: 47 + y / 111_320, longitude: 8 + x / (111_320 * cos(47 * Double.pi / 180)))
    }

    private func ridePoints(_ xy: [(Double, Double)], gapAt gap: Int? = nil) -> [RidePoint] {
        xy.enumerated().map { index, p in
            RidePoint(timestamp: Date(timeIntervalSince1970: Double(index)), coordinate: point(p.0, p.1),
                      segmentStart: index == gap)
        }
    }

    @Test
    func baseLevelDropsWobbleUnderTenMetresAndKeepsCorners() {
        // 1 km east with 3 m wobble, then 1 km north.
        let east = (0...100).map { (Double($0) * 10, $0.isMultiple(of: 2) ? 0.0 : 3.0) }
        let north = (1...100).map { (1000.0, Double($0) * 10) }
        let line = RideMapLine(id: RideID("a"), points: ridePoints(east + north))
        #expect(line.pieces.count == 1)
        #expect(line.pieces[0].count <= 4)
        #expect(line.pieces[0].first == point(0, 0))
        #expect(line.pieces[0].last == point(1000, 1000))
        #expect(line.pieces[0].contains { $0.distance(to: point(1000, 0)) < 5 }, "the corner survives")
    }

    @Test
    func aSegmentStartOpensANewPieceAndALonePointIsDropped() {
        let line = RideMapLine(
            id: RideID("a"),
            points: ridePoints([(0, 0), (500, 0), (2000, 0), (2500, 0), (4000, 0)], gapAt: 2)
        )
        #expect(line.pieces == [[point(0, 0), point(500, 0)], [point(2000, 0), point(4000, 0)]])

        let lone = RideMapLine(id: RideID("b"), points: ridePoints([(0, 0), (500, 0), (900, 0)], gapAt: 2))
        #expect(lone.pieces == [[point(0, 0), point(500, 0)]])
    }
}
