import SwiftUI

/// The compass that turns while TrailView loads (`TrailViewCover.svelte`), as a key: the needle points north, and a tap turns the view there.
struct CompassKey: View {
    /// Where the view looks, in degrees clockwise from north.
    let heading: Double
    let turn: () -> Void

    var body: some View {
        Button(action: turn) { Compass(heading: heading).frame(width: 44, height: 44) }
            .buttonStyle(.key()).accessibilityLabel("Turn to north")
    }
}

struct Compass: View {
    let heading: Double
    // The needle keeps the colours of the device in every look.
    private static let amber = Color(hex: 0xF4A81D), wood = Color(hex: 0xA4501E), steel = Color(hex: 0xB4B4AA), shade = Color(hex: 0x5C5C55)
    private static let hub = Color(hex: 0x1C1B14), light = Color(hex: 0xFFF2D1)

    var body: some View {
        Canvas { context, size in
            context.translateBy(x: size.width / 2, y: size.height / 2)
            let rim: CGFloat = 17, length: CGFloat = 13, width: CGFloat = 3.6
            var ring = Path(ellipseIn: CGRect(x: -rim, y: -rim, width: 2 * rim, height: 2 * rim))
            for (x, y) in [(0, -1), (1, 0), (0, 1), (-1, 0)] as [(CGFloat, CGFloat)] {
                ring.move(to: CGPoint(x: x * rim, y: y * rim)); ring.addLine(to: CGPoint(x: x * (rim - 3), y: y * (rim - 3)))
            }
            context.stroke(ring, with: .color(Look.lineStrong), lineWidth: 1.2)
            context.rotate(by: .degrees(-heading))
            for (color, side, tip) in [(Self.amber, -1, -1), (Self.wood, 1, -1), (Self.steel, -1, 1), (Self.shade, 1, 1)] as [(Color, CGFloat, CGFloat)] {
                var half = Path()
                half.addLines([CGPoint(x: 0, y: tip * length), CGPoint(x: side * width, y: 0), .zero]); half.closeSubpath()
                context.fill(half, with: .color(color))
            }
            for (color, radius) in [(Self.hub, 2.4), (Self.light, 0.8)] as [(Color, CGFloat)] {
                context.fill(Path(ellipseIn: CGRect(x: -radius, y: -radius, width: 2 * radius, height: 2 * radius)), with: .color(color))
            }
        }
    }
}
