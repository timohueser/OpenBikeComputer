import OBCPlanner
import SwiftUI
import Testing
@testable import OBCUI

@MainActor struct LookTests {
    /// A name that the web's icon set does not have, or a path command that the parser does not know, fails here.
    @Test func everyIconDrawsInsideItsBox() {
        let box = CGRect(x: -0.5, y: -0.5, width: 25, height: 25)
        for path in Glyph.allCases.map(Look.path) + PlaceCategory.allCases.map(Look.path(of:)) {
            let bounds = SVGPath.path(path).boundingBoxOfPath
            #expect(!bounds.isNull && box.contains(bounds), "\(path)")
        }
    }
    @Test func anArcEndsWhereItSays() {
        let half = SVGPath.path("M4 12a8 8 0 0 1 16 0").boundingBoxOfPath
        #expect(abs(half.minY - 4) < 0.05 && abs(half.maxX - 20) < 0.05 && abs(half.maxY - 12) < 0.05)
        #expect(SVGPath.path("M1 1h2v2H1z").currentPoint == CGPoint(x: 1, y: 1))
    }
    @Test func everySurfaceAndGradeHasAColour() {
        _ = RouteSurface.allCases.map(Look.surface)
        _ = (0...11).map(Look.grade)
    }

    @Test func aFlickOpensTheNextPositionAndASlowDragSettlesOnTheNearest() {
        let heights = DrawerHeights(folded: 60, half: 220, full: 500)
        #expect(heights.position(from: .half, drag: 30, predicted: 40) == .half)
        #expect(heights.position(from: .half, drag: 30, predicted: 200) == .full)
        #expect(heights.position(from: .half, drag: -40, predicted: -120) == .folded)
        // Past the ends the drawer follows less and less.
        #expect(heights.height(from: .full, drag: 100) == 520 && heights.height(from: .folded, drag: -50) == 50)
    }
}
