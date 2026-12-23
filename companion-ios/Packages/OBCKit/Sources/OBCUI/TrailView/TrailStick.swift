#if os(iOS)
import SwiftUI

/// The stick for the right thumb. It moves the eye over the land while a finger leans it.
struct TrailStick: View {
    /// To the right and ahead, each from -1 to 1.
    let push: (CGVector) -> Void

    var body: some View {
        Knob(field: CGSize(width: 124, height: 124), knob: CGSize(width: 52, height: 52)) { push(CGVector(dx: $0.width, dy: -$0.height)) } marks: {
            ForEach(0..<4) { side in Icon(.up, 15).offset(y: -50).rotationEffect(.degrees(Double(side) * 90)) }
        }
        .accessibilityLabel("Move")
    }
}

/// The lever for the left thumb. It raises and lowers the eye, down to the ground.
struct TrailLever: View {
    /// Up, from -1 to 1.
    let push: (Double) -> Void

    var body: some View {
        Knob(field: CGSize(width: 56, height: 124), knob: CGSize(width: 44, height: 38)) { push(-$0.height) } marks: {
            Icon(.up, 15).offset(y: -50)
            Icon(.up, 15).rotationEffect(.degrees(180)).offset(y: 50)
        }
        .accessibilityElement().accessibilityLabel("Height")
    }
}

/// A knob that a finger leans within its field, and that springs back.
private struct Knob<Marks: View>: View {
    let field: CGSize
    let knob: CGSize
    /// How far the knob leans to the right and down, as a share of its way.
    let lean: (CGSize) -> Void
    @ViewBuilder let marks: Marks
    @State private var offset = CGSize.zero
    @GestureState private var isHeld = false

    var body: some View {
        let way = CGSize(width: (field.width - knob.width) / 2 - 4, height: (field.height - knob.height) / 2 - 4), isLever = way.width < 8
        RoundedRectangle(cornerRadius: 14).fill(Look.parchment.opacity(isHeld ? 0.72 : 0.5)).overlay { RoundedRectangle(cornerRadius: 14).strokeBorder(Look.wood.opacity(0.45)) }
            .overlay { ZStack { marks }.foregroundStyle(Look.ink.opacity(0.6)) }
            .overlay {
                RoundedRectangle(cornerRadius: 9).fill(isHeld ? Look.amber : .white)
                    .overlay { RoundedRectangle(cornerRadius: 9).strokeBorder(isHeld ? Look.onAmber.opacity(0.5) : Look.wood) }
                    .frame(width: knob.width, height: knob.height).offset(offset)
            }
            .frame(width: field.width, height: field.height)
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0).updating($isHeld) { _, isHeld, _ in isHeld = true }.onChanged { finger in
                let x = isLever ? 0 : (finger.location.x - field.width / 2) / way.width, y = (finger.location.y - field.height / 2) / way.height
                let far = max(1, hypot(x, y)), share = CGSize(width: x / far, height: y / far)
                offset = CGSize(width: share.width * way.width, height: share.height * way.height)
                lean(share)
            })
            // It also ends when iOS takes the finger away.
            .onChange(of: isHeld) { if !isHeld { withAnimation(.arrive) { offset = .zero }; lean(.zero) } }
            .sensoryFeedback(.selection, trigger: isHeld) { _, isHeld in isHeld }
    }
}
#endif
