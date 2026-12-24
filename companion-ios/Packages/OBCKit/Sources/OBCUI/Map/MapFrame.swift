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

    /// The place of a coordinate in a picture of this size.
    func point(_ at: Coordinate, in size: CGSize) -> CGPoint {
        let scale = Self.world * pow(2, zoom), a = Self.project(at), b = Self.project(center)
        return CGPoint(x: size.width / 2 + (a.x - b.x) * scale, y: size.height / 2 + (a.y - b.y) * scale)
    }

    /// The Mercator square, from 0 to 1, with the north at the top.
    private static func project(_ at: Coordinate) -> CGPoint {
        CGPoint(x: (at.longitude + 180) / 360, y: 0.5 - asinh(tan(at.latitude * .pi / 180)) / (2 * .pi))
    }
    private static func place(_ point: CGPoint) -> Coordinate {
        Coordinate(latitude: atan(sinh((0.5 - point.y) * 2 * .pi)) * 180 / .pi, longitude: point.x * 360 - 180)
    }
}

/// How a page shows a route as a picture.
enum StillLook: String {
    /// Fills the top of Home, with words over it.
    case cover
    /// Fills the top of a page, with a name over it.
    case page
    /// Stands small in a row.
    case card

    /// A small picture is a larger one made smaller, so its names stay small too.
    var shrink: CGFloat { self == .card ? 1.6 : 1 }

    /// The room for what stands over the picture: the keys at the top, and the words at the bottom with a name of one or two lines.
    /// A line that passes between the keys goes up to the clock.
    func insets(for line: [Coordinate], isLong: Bool, in size: CGSize) -> EdgeInsets {
        guard self != .card else { return EdgeInsets(top: 20, leading: 24, bottom: 20, trailing: 24) }
        let words: CGFloat = (self == .cover ? 150 : 122) + (isLong ? self == .cover ? 43 : 32 : 0)
        let high = EdgeInsets(top: 62, leading: 40, bottom: words, trailing: 40), frame = MapFrame(line, size: size, insets: high)
        let isUnderKeys = line.contains { at in
            guard let point = frame?.point(at, in: size), point.y < 108 else { return false }
            return point.x < 68 || point.x > size.width - 160
        }
        return isUnderKeys ? EdgeInsets(top: 110, leading: 40, bottom: words, trailing: 40) : high
    }
}
