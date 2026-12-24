import Testing
import Foundation
import OBCDomain

/// `MeasuredLine`: distances along a line with gaps, lookups by distance, and the windowed
/// projection that keeps a dragged marker on its own leg of a switchback or an out-and-back.
struct MeasuredLineTests {
    /// Planar metres east and north of a fixed origin at 47° N.
    private func point(_ x: Double, _ y: Double) -> Coordinate {
        Coordinate(latitude: 47 + y / 111_320, longitude: 8 + x / (111_320 * cos(47 * Double.pi / 180)))
    }

    /// Two 1,000 m legs: east, then a 30 m hairpin north and back west.
    private var switchback: MeasuredLine {
        MeasuredLine(coordinates: [point(0, 0), point(1000, 0), point(1000, 30), point(0, 30)])
    }

    /// 2,000 m east and the same way back.
    private var outAndBack: MeasuredLine {
        MeasuredLine(coordinates: [point(0, 0), point(2000, 0), point(0, 0)])
    }

    @Test
    func distanceAccumulatesAndAGapCountsNothing() {
        let line = MeasuredLine(
            coordinates: [point(0, 0), point(1000, 0), point(3000, 0), point(4000, 0)],
            pieceStarts: [2]
        )
        #expect(abs(line.vertices[1].distance - 1000) < 2)
        #expect(abs(line.vertices[2].distance - 1000) < 2, "the jump into the second piece is free")
        #expect(abs(line.length - 2000) < 2)
    }

    @Test
    func aGapCountsNoClimb() {
        let line = MeasuredLine(
            coordinates: [point(0, 0), point(1000, 0), point(3000, 0), point(4000, 0)],
            elevations: [500, 540, 900, 880],
            pieceStarts: [2]
        )
        #expect(line.climb(from: 0, to: line.length) == 40)
        #expect(line.descent(from: 0, to: line.length) == 20)
    }

    @Test
    func theDirectionOfATravellerTellsTheLegOfAnOutAndBack() {
        let place = point(1500, 3)
        #expect(abs(outAndBack.projection(of: place, near: 2000, window: 1000, from: point(1470, 3)).distance - 1500) < 2)
        #expect(abs(outAndBack.projection(of: place, near: 2000, window: 1000, from: point(1530, 3)).distance - 2500) < 2)
        // The other leg is much nearer, so the traveller only turned around.
        let hairpin = MeasuredLine(coordinates: [point(0, 0), point(1000, 0), point(1000, 40), point(0, 40)])
        #expect(abs(hairpin.projection(of: point(500, 1), near: 1000, window: 1000, from: point(530, 1)).distance - 500) < 2)
    }

    @Test
    func lookupsInterpolateAndResolveAGapToThePieceEnd() {
        let line = MeasuredLine(
            coordinates: [point(0, 0), point(1000, 0), point(3000, 0), point(4000, 0)],
            elevations: [100, 200, nil, 300],
            pieceStarts: [2]
        )
        let mid = line.coordinate(at: 500)
        #expect(abs(mid.longitude - point(500, 0).longitude) < 1e-6)
        #expect(abs(line.elevation(at: 500) - 150) < 1)
        let boundary = line.vertices[1].distance
        #expect(line.index(at: boundary) == 1, "the shared distance belongs to the piece end")
        #expect(abs(line.coordinate(at: boundary).longitude - point(1000, 0).longitude) < 1e-6)
        #expect(abs(line.elevation(at: boundary) - 200) < 1e-9)
        #expect(abs(line.elevation(at: 1500) - 250) < 1, "a missing elevation repeats the last one")
    }

    @Test
    func climbComesFromTheCumulativeWalk() {
        let line = MeasuredLine(
            coordinates: (0..<6).map { point(Double($0) * 1000, 0) },
            elevations: [100, 101, 100.5, 105, 103, 110]
        )
        #expect(abs(line.climb(from: 0, to: line.length) - 10) < 0.01, "jitter inside the 3 m band is ignored")
        #expect(abs(line.climb(from: 3000, to: 5000) - 5) < 0.01)
        #expect(line.climb(from: 5000, to: 3000) == 0)
        #expect(line.vertices.last?.descent == 0, "the 2 m dip stays inside the band")
    }

    @Test
    func theProfileRunsOnDistanceSoAGapAndDenseSamplesDoNotSkewIt() {
        // Dense samples on the first kilometre, one on the second, and a free jump between them.
        let line = MeasuredLine(
            coordinates: [point(0, 0), point(250, 0), point(500, 0), point(750, 0), point(1000, 0),
                          point(5000, 0), point(6000, 0)],
            elevations: [100, 100, 100, 100, 100, 100, 300],
            pieceStarts: [5]
        )
        let profile = line.elevationProfile(count: 5)
        #expect(profile.count == 5)
        #expect(zip(profile, [100, 100, 100, 200, 300]).allSatisfy { abs($0 - $1) < 1 })
        #expect(MeasuredLine(coordinates: [point(0, 0), point(1000, 0)]).elevationProfile(count: 5).isEmpty)
    }
}
