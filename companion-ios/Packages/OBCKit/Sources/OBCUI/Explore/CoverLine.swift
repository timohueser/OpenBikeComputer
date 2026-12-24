import CoreGraphics
import Foundation
import OBCDomain

/// The places of the points of a route in its picture (`specs/route-pictures.md`), and how the web planner draws the line there:
/// a glow that fades out, the line, and a light core. The line gets thinner with the distance, and it stops behind a ridge.
struct CoverLine: Decodable, Sendable {
    let x, y: [Double?]
    /// 0 for a point with no place. Else the distance from the eye in steps, and 128 more where the point shows.
    let eye: [Int]
    /// The points are places in a picture of this size.
    static let frame = CGSize(width: 960, height: 640)
    /// A stretch shorter than this joins the one before it, so the edge of a ridge does not cut the line into dashes.
    private static let join = 16.0

    struct Run: Equatable { var from, to: Int; var isVisible: Bool }

    private func point(_ i: Int) -> CGPoint? { eye[i] & 127 == 0 ? nil : x[i].flatMap { x in y[i].map { CGPoint(x: x, y: $0) } } }
    private func distance(_ i: Int) -> Double { pow(2, Double(eye[i] & 127) / 8) }

    var runs: [Run] {
        var segments: [(run: Run, length: Double)] = []
        for i in x.indices.dropFirst() {
            guard let a = point(i - 1), let b = point(i) else { continue }
            let isVisible = eye[i] >= 128, length = hypot(b.x - a.x, b.y - a.y)
            if let last = segments.last, last.run.to == i - 1, last.run.isVisible == isVisible {
                segments[segments.count - 1].run.to = i; segments[segments.count - 1].length += length
            } else { segments.append((Run(from: i - 1, to: i, isVisible: isVisible), length)) }
        }
        var joined: [Run] = []
        for (run, length) in segments {
            if let last = joined.last, last.to == run.from, length < Self.join || run.isVisible == last.isVisible { joined[joined.count - 1].to = run.to }
            else { joined.append(run) }
        }
        return joined
    }

    /// The part of the frame that a box shows, always in its whole width. A lower box has the middle of the route, as near as the frame
    /// permits. A higher one has room above the frame, for the clock and the keys of a page, and twice as much under it, for the name.
    func cut(for box: CGSize) -> CGRect {
        let frame = Self.frame, height = box.height * frame.width / box.width, spare = frame.height - height
        guard spare > 0 else { return CGRect(x: 0, y: spare / 3, width: frame.width, height: height) }
        let places = x.indices.compactMap { point($0)?.y }, middle = places.isEmpty ? frame.height / 2 : (max(places.min()!, 0) + min(places.max()!, frame.height)) / 2
        return CGRect(x: 0, y: max(0, min(spare, middle - height / 2)), width: frame.width, height: height)
    }

    /// Where a box shows a place of the route. `line` has the coordinates of the points. Nil where the picture has no place for it.
    func place(of at: Coordinate, on line: [Coordinate], in box: CGSize) -> CGPoint? {
        let across = cos(at.latitude * .pi / 180), cut = cut(for: box), scale = box.width / cut.width
        func way(to end: Coordinate) -> CGPoint { CGPoint(x: (end.longitude - at.longitude) * across, y: end.latitude - at.latitude) }
        var nearest = Double.infinity, place: CGPoint?
        for i in line.indices.dropFirst() {
            let a = way(to: line[i - 1]), b = way(to: line[i]), x = b.x - a.x, y = b.y - a.y, square = x * x + y * y
            let share = square > 0 ? min(1, max(0, -(a.x * x + a.y * y) / square)) : 0, far = hypot(a.x + share * x, a.y + share * y)
            guard far < nearest else { continue }
            nearest = far; place = nil
            guard let from = point(i - 1), let to = point(i) else { continue }
            place = CGPoint(x: (from.x + share * (to.x - from.x) - cut.minX) * scale, y: (from.y + share * (to.y - from.y) - cut.minY) * scale)
        }
        return place
    }

    /// Draws the line into a box that shows `cut`. `dot` is the radius of the mark at the start.
    func draw(in context: CGContext, box: CGSize, cut: CGRect, dot: CGFloat) {
        let scale = box.width / cut.width, widest = max(2, 0.012 * min(box.width, box.height))
        func place(_ i: Int) -> CGPoint { let at = point(i)!; return CGPoint(x: (at.x - cut.minX) * scale, y: (at.y - cut.minY) * scale) }
        let nearest = x.indices.filter { point($0) != nil }.map(distance).min() ?? 1
        func width(_ i: Int) -> Double { widest * max(1 / 3, min(1, nearest / distance(i))) }
        // The segments of one width are one path, so a weak stroke shows no dots at its joints.
        var pieces: [(width: Double, path: CGMutablePath)] = []
        for run in runs where run.isVisible {
            var last: Double?
            for i in run.from + 1...run.to {
                let width = ((width(i - 1) + width(i)).rounded()) / 2
                if last != width { let path = CGMutablePath(); path.move(to: place(i - 1)); pieces.append((width, path)); last = width }
                pieces[pieces.count - 1].path.addLine(to: place(i))
            }
        }
        context.setLineCap(.round); context.setLineJoin(.round)
        func stroke(_ hex: UInt32, _ alpha: Double, _ width: (Double) -> Double) {
            context.setStrokeColor(red: Double(hex >> 16 & 0xFF) / 255, green: Double(hex >> 8 & 0xFF) / 255, blue: Double(hex & 0xFF) / 255, alpha: alpha)
            for piece in pieces { context.addPath(piece.path); context.setLineWidth(width(piece.width)); context.strokePath() }
        }
        let reach = max(2, 0.6 * widest)
        for step in 0..<5 { stroke(0xEE8FCF, 0.14) { $0 + 2 * reach * Double(5 - step) / 5 } }
        stroke(0xCC2A93, 1) { $0 }
        stroke(0xF8B8E2, 0.3) { $0 / 4 }
        guard let first = x.indices.first, eye[first] >= 128 else { return }
        let mark = CGRect(origin: place(first), size: .zero).insetBy(dx: -dot, dy: -dot)
        context.setFillColor(red: 1, green: 1, blue: 1, alpha: 1); context.fillEllipse(in: mark)
        context.setStrokeColor(red: 0.8, green: 0.165, blue: 0.576, alpha: 1); context.setLineWidth(dot / 2); context.strokeEllipse(in: mark)
    }
}
