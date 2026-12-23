import OBCDomain
import SwiftUI

/// Where a north-up map stands so that a line shows inside the insets of a picture.
struct MapFrame: Equatable {
    /// MapLibre's world is this wide at zoom 0.
    private static let world = 512.0
    static let closest = 13.5

    let center: Coordinate
    let zoom: Double

    /// Nil for no coordinates.
    init?(_ line: [Coordinate], size: CGSize, insets: EdgeInsets) {
        guard let first = line.first.map(Self.project) else { return nil }
        var box = CGRect(origin: first, size: .zero)
        for point in line.lazy.map(Self.project) { box = box.union(CGRect(origin: point, size: .zero)) }
        let free = CGSize(width: max(40, size.width - insets.leading - insets.trailing), height: max(40, size.height - insets.top - insets.bottom))
        let scale = min(free.width / max(box.width, 1e-9), free.height / max(box.height, 1e-9), Self.world * pow(2, Self.closest))
        zoom = log2(scale / Self.world)
        center = Self.place(CGPoint(x: box.midX - (insets.leading - insets.trailing) / 2 / scale,
                                    y: box.midY - (insets.top - insets.bottom) / 2 / scale))
    }

    /// The Mercator square, from 0 to 1, with the north at the top.
    private static func project(_ at: Coordinate) -> CGPoint {
        CGPoint(x: (at.longitude + 180) / 360, y: 0.5 - asinh(tan(at.latitude * .pi / 180)) / (2 * .pi))
    }
    private static func place(_ point: CGPoint) -> Coordinate {
        Coordinate(latitude: atan(sinh((0.5 - point.y) * 2 * .pi)) * 180 / .pi, longitude: point.x * 360 - 180)
    }
}
