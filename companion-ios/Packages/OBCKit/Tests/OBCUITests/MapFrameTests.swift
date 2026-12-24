import OBCDomain
import SwiftUI
import Testing
@testable import OBCUI

struct MapFrameTests {
    private let size = CGSize(width: 400, height: 500)
    /// The place of a coordinate in the picture, from the camera alone.
    private func place(_ at: Coordinate, _ frame: MapFrame) -> CGPoint {
        func project(_ c: Coordinate) -> CGPoint { CGPoint(x: c.longitude / 360, y: -asinh(tan(c.latitude * .pi / 180)) / (2 * .pi)) }
        let scale = 512 * pow(2, frame.zoom), a = project(at), b = project(frame.center)
        return CGPoint(x: size.width / 2 + (a.x - b.x) * scale, y: size.height / 2 + (a.y - b.y) * scale)
    }

    @Test func aLineFillsTheRoomBetweenTheInsets() throws {
        let insets = EdgeInsets(top: 100, leading: 40, bottom: 160, trailing: 20)
        let west = Coordinate(latitude: 46.7, longitude: 8.0), east = Coordinate(latitude: 46.9, longitude: 8.4)
        let frame = try #require(MapFrame([west, east], size: size, insets: insets))
        let a = place(west, frame), b = place(east, frame), room = CGRect(x: 40, y: 100, width: 340, height: 240).insetBy(dx: -0.01, dy: -0.01)
        #expect(room.contains(a) && room.contains(b))
        #expect(abs((b.x - a.x) - 340) < 0.01 || abs((a.y - b.y) - 240) < 0.01)
        #expect(abs((a.x + b.x) / 2 - 210) < 0.01 && abs((a.y + b.y) / 2 - 220) < 0.01)
    }

    @Test func onePlaceIsNotShownTooClose() throws {
        let frame = try #require(MapFrame([Coordinate(latitude: 46.7, longitude: 8.0)], size: size, insets: .init()))
        #expect(frame.zoom == MapFrame.closest)
        #expect(MapFrame([], size: size, insets: .init()) == nil)
    }

    @Test func aLineGoesUpBesideTheKeysButNotUnderThem() {
        func top(_ places: [(Double, Double)]) -> CGFloat {
            StillLook.page.insets(for: places.map { Coordinate(latitude: $0.0, longitude: $0.1) }, isLong: false, in: size).top
        }
        let narrow = top([(46.7, 8.0), (46.9, 8.05)]), toTheCorner = top([(46.7, 8.0), (46.9, 8.4)])
        #expect(narrow < toTheCorner)
        // A name of two lines takes from the picture, not from the keys.
        let line = [Coordinate(latitude: 46.7, longitude: 8.0), Coordinate(latitude: 46.9, longitude: 8.05)]
        #expect(StillLook.page.insets(for: line, isLong: true, in: size).bottom > StillLook.page.insets(for: line, isLong: false, in: size).bottom)
    }
}
