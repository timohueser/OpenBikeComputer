import CoreGraphics
import Foundation

/// Reads the `d` attribute of an SVG path: every command that the web's icons use.
@MainActor enum SVGPath {
    private static var cache: [String: CGPath] = [:]

    static func path(_ text: String) -> CGPath {
        if let path = cache[text] { return path }
        let path = parse(text)
        cache[text] = path
        return path
    }

    nonisolated static func parse(_ text: String) -> CGPath {
        let path = CGMutablePath()
        var reader = Reader(text), command: Character = "M", start = CGPoint.zero, at = CGPoint.zero, control: CGPoint?
        while let next = reader.command(after: command) {
            command = next
            let relative = command.isLowercase, origin = relative ? at : .zero
            func point() -> CGPoint { let x = reader.number(), y = reader.number(); return CGPoint(x: origin.x + x, y: origin.y + y) }
            var handle: CGPoint?
            switch command.uppercased() {
            case "M":
                at = point(); start = at; path.move(to: at)
                command = relative ? "l" : "L"
            case "L": at = point(); path.addLine(to: at)
            case "H": at.x = origin.x + reader.number(); path.addLine(to: at)
            case "V": at.y = origin.y + reader.number(); path.addLine(to: at)
            case "C", "S":
                let first = command.uppercased() == "C" ? point() : control.map { CGPoint(x: 2 * at.x - $0.x, y: 2 * at.y - $0.y) } ?? at
                let second = point()
                at = point(); handle = second
                path.addCurve(to: at, control1: first, control2: second)
            case "A":
                let rx = reader.number(), ry = reader.number(), turn = reader.number(), large = reader.flag(), sweep = reader.flag(), end = point()
                arc(path, from: at, to: end, rx: rx, ry: ry, turn: turn * .pi / 180, large: large, sweep: sweep)
                at = end
            case "Z": path.closeSubpath(); at = start
            default: assertionFailure("SVG command \(command)"); return path
            }
            control = handle
        }
        return path
    }

    /// The arc by its centre: SVG 1.1, appendix F.6.5.
    private nonisolated static func arc(_ path: CGMutablePath, from: CGPoint, to: CGPoint, rx: CGFloat, ry: CGFloat, turn: CGFloat, large: Bool, sweep: Bool) {
        guard from != to else { return }
        let back = CGAffineTransform(rotationAngle: -turn), half = CGPoint(x: (from.x - to.x) / 2, y: (from.y - to.y) / 2).applying(back)
        let grow = max(1, (half.x * half.x / (rx * rx) + half.y * half.y / (ry * ry)).squareRoot()), rx = rx * grow, ry = ry * grow
        let under = rx * rx * half.y * half.y + ry * ry * half.x * half.x
        let scale = (max(0, rx * rx * ry * ry - under) / under).squareRoot() * (large == sweep ? -1 : 1)
        let middle = CGPoint(x: scale * rx * half.y / ry, y: -scale * ry * half.x / rx)
        let centre = middle.applying(back.inverted())
        let first = atan2((half.y - middle.y) / ry, (half.x - middle.x) / rx), last = atan2((-half.y - middle.y) / ry, (-half.x - middle.x) / rx)
        let place = CGAffineTransform(translationX: centre.x + (from.x + to.x) / 2, y: centre.y + (from.y + to.y) / 2).rotated(by: turn).scaledBy(x: rx, y: ry)
        path.addArc(center: .zero, radius: 1, startAngle: first, endAngle: last, clockwise: !sweep, transform: place)
    }

    private struct Reader {
        private let text: [Character]
        private var i = 0
        init(_ text: String) { self.text = Array(text) }

        private mutating func skip() { while i < text.count, text[i] == " " || text[i] == "," { i += 1 } }
        /// The next command, or the last one again when numbers follow without a letter.
        mutating func command(after last: Character) -> Character? {
            skip()
            guard i < text.count else { return nil }
            guard text[i].isLetter else { return last }
            defer { i += 1 }
            return text[i]
        }
        mutating func number() -> CGFloat {
            skip()
            let from = i
            var dotted = false
            while i < text.count {
                let c = text[i]
                if c == ".", !dotted { dotted = true } else if !(c.isNumber || c == "-" && i == from) { break }
                i += 1
            }
            return CGFloat(Double(String(text[from..<i])) ?? 0)
        }
        /// The two flags of an arc need no space after them.
        mutating func flag() -> Bool { skip(); defer { i += 1 }; return text[i] == "1" }
    }
}
