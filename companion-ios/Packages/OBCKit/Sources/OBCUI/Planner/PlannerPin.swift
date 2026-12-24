#if os(iOS)
import SwiftUI
import UIKit

/// The faces of the points on the map: as in the web planner, and the same as in the list of points.
@MainActor enum PlannerPin {
    /// The tap target of every pin.
    private static let box = CGSize(width: 44, height: 44)

    static func image(_ pin: PlannerMapPin, selected: Bool, traits: UITraitCollection) -> UIImage {
        let ink = color(Look.ink, traits), panel = color(Look.panel, traits), amber = color(Look.amber, traits), route = color(Look.route, traits)
        let onFace = selected || pin.kind == .place || pin.kind == .detour ? color(Look.onAmber, traits) : ink
        return UIGraphicsImageRenderer(size: box).image { context in
            let cg = context.cgContext
            switch pin.kind {
            case .shape:
                disc(9, fill: selected ? amber : panel, line: selected ? ink : route, width: selected ? 1.5 : 4)
                return
            case .spot:
                disc(9, fill: amber, line: color(Look.onAmber, traits), width: 2)
                return
            case .finish, .detour:
                let face = UIBezierPath(roundedRect: CGRect(x: 7, y: 7, width: 30, height: 30).insetBy(dx: 0.75, dy: 0.75), cornerRadius: 5)
                (selected || pin.kind == .detour ? amber : panel).setFill(); face.fill()
                onFace.setStroke(); face.lineWidth = 1.5; face.stroke()
            case .place where !selected:
                disc(11, fill: amber, line: onFace, width: 1.25)
            case .night(let day) where !selected:
                disc(13, fill: color(Look.day(day - 1), traits), line: panel, width: 1.5)
            default:
                disc(15, fill: selected || pin.kind == .place ? amber : panel, line: onFace, width: 1.5)
            }
            @MainActor func icon(_ glyph: Glyph, _ size: CGFloat) {
                let box = CGRect(x: 22 - size / 2, y: 22 - size / 2, width: size, height: size)
                if glyph.isFilled { fill(Look.path(glyph), in: box, onFace, cg) } else { stroke(Look.path(glyph), in: box, width: 1.4, onFace, cg) }
            }
            switch pin.kind {
            case .start: icon(.play, 14)
            case .finish: icon(.finish, 17)
            case .place, .detour:
                let size: CGFloat = selected || pin.kind == .detour ? 16 : 12
                guard let category = pin.category else { return icon(.place, size) }
                stroke(Look.path(of: category), in: CGRect(x: 22 - size / 2, y: 22 - size / 2, width: size, height: size), width: size > 12 ? 1.4 : 1.2, onFace, cg)
            case .night(let day): number(day, selected ? onFace : panel)
            default: if let number = pin.number { Self.number(number, onFace) } else { icon(.place, 17) }
            }
        }
    }

    /// A place of a kind that is lit, in its amber disc.
    static func place(_ category: PlaceCategory, radius: CGFloat, icon size: CGFloat, _ traits: UITraitCollection) -> UIImage {
        let ink = color(Look.onAmber, traits), side = radius * 2
        return UIGraphicsImageRenderer(size: CGSize(width: side, height: side)).image { context in
            let face = UIBezierPath(ovalIn: CGRect(x: 0, y: 0, width: side, height: side).insetBy(dx: 0.6, dy: 0.6))
            color(Look.amber, traits).setFill(); face.fill()
            ink.setStroke(); face.lineWidth = 1.2; face.stroke()
            stroke(Look.path(of: category), in: CGRect(x: radius - size / 2, y: radius - size / 2, width: size, height: size), width: 1.3, ink, context.cgContext)
        }
    }

    /// The place on the map that the profile reads.
    static func cursor(_ traits: UITraitCollection) -> UIImage {
        UIGraphicsImageRenderer(size: CGSize(width: 20, height: 20)).image { _ in
            let face = UIBezierPath(ovalIn: CGRect(x: 3, y: 3, width: 14, height: 14))
            color(Look.amber, traits).setFill(); face.fill()
            color(Look.onAmber, traits).setStroke(); face.lineWidth = 2; face.stroke()
        }
    }

    static func stroke(_ path: String, in box: CGRect, width: CGFloat, _ color: UIColor, _ context: CGContext) {
        context.addPath(scaled(path, box))
        context.setStrokeColor(color.cgColor)
        context.setLineWidth(width); context.setLineCap(.round); context.setLineJoin(.round)
        context.strokePath()
    }
    private static func fill(_ path: String, in box: CGRect, _ color: UIColor, _ context: CGContext) {
        context.addPath(scaled(path, box))
        context.setFillColor(color.cgColor)
        context.fillPath()
    }
    private static func scaled(_ path: String, _ box: CGRect) -> CGPath {
        var place = CGAffineTransform(translationX: box.minX, y: box.minY).scaledBy(x: box.width / 24, y: box.height / 24)
        return SVGPath.path(path).copy(using: &place)!
    }
    private static func disc(_ radius: CGFloat, fill: UIColor, line: UIColor, width: CGFloat) {
        let face = UIBezierPath(arcCenter: CGPoint(x: 22, y: 22), radius: radius - width / 2, startAngle: 0, endAngle: 2 * .pi, clockwise: true)
        fill.setFill(); face.fill()
        line.setStroke(); face.lineWidth = width; face.stroke()
    }
    private static func number(_ number: Int, _ color: UIColor) {
        let text = NSAttributedString(string: "\(number)", attributes: [.font: Look.numberFont(14), .foregroundColor: color]), size = text.size()
        text.draw(at: CGPoint(x: 22 - size.width / 2, y: 22 - size.height / 2))
    }
    private static func color(_ color: Color, _ traits: UITraitCollection) -> UIColor { UIColor(color).resolvedColor(with: traits) }
}
#endif
