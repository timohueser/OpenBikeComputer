#if os(iOS)
import OBCDomain
import SwiftUI

/// The device, drawn from its plan. Its screen shows its own pages, and the compass while the phone looks for it.
struct DeviceDrawing: View {
    enum Screen: Equatable { case off, looking, panel(PanelScreen.Page, DeviceSettings) }

    /// Points for each of the 308 units of its width.
    let scale: CGFloat
    let screen: Screen
    static let green = Color(hex: 0x2F6350)
    static let bezel = Color(hex: 0x101317)
    private static let rim = Color(hex: 0x8BE3BC), knob = Color(hex: 0x2B2F36), glass = Color(hex: 0xB9BFAE)

    var body: some View {
        ZStack(alignment: .top) {
            ForEach([158, 246], id: \.self) { y in
                ForEach([-1, 1], id: \.self) { side in
                    RoundedRectangle(cornerRadius: 2).fill(Self.knob).frame(width: 19 * scale, height: 66 * scale).offset(x: CGFloat(side) * 160 * scale, y: CGFloat(y) * scale)
                }
            }
            RoundedRectangle(cornerRadius: 42 * scale).fill(Self.green)
                .background { RoundedRectangle(cornerRadius: 48 * scale).fill(Self.rim).padding(-6 * scale) }
            Group {
                switch screen {
                case .off: Self.glass
                case .looking: Self.glass.overlay { TurningCompass().scaleEffect(scale * 3) }
                case .panel(let page, let settings): PanelScreen(page: page, settings: settings, scale: scale)
                }
            }
            .transition(.opacity)
            .frame(width: 240 * scale, height: 320 * scale).clipShape(RoundedRectangle(cornerRadius: 10 * scale))
            .padding(16 * scale).background(Self.bezel, in: RoundedRectangle(cornerRadius: 26 * scale))
            .offset(y: 16 * scale)
            Text("OBC").font(.figures(40 * scale)).tracking(4 * scale).foregroundStyle(Self.rim.opacity(0.45))
                .frame(maxHeight: .infinity, alignment: .bottom).padding(.bottom, 20 * scale)
        }
        .frame(width: 308 * scale, height: 470 * scale)
        .padding(.horizontal, 16 * scale).padding(.vertical, 6 * scale)
        .animation(.arrive, value: screen)
        .accessibilityHidden(true)
    }
}

/// The compass that says that something is on its way.
struct TurningCompass: View {
    @Environment(\.accessibilityReduceMotion) private var isStill
    @State private var start = Date.now

    var body: some View {
        TimelineView(.animation(paused: isStill)) { time in
            Compass(heading: -time.date.timeIntervalSince(start) * 240).frame(width: 44, height: 44)
        }
    }
}
#endif
