import OBCDomain
import OBCPlanner
import SwiftUI

/// The surfaces of the part that shows, the longest first. A tap leaves only that one bright, on the map and on the profile.
struct SurfaceKeys: View {
    let surfaces: [PlannerSurfaceRun]
    let window: ClosedRange<Double>
    @Binding var lit: RouteSurface?

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 14) {
                ForEach(Self.shares(of: surfaces, in: window), id: \.surface) { item in
                    let isLit = lit == item.surface
                    Button { withAnimation(.arrive) { lit = isLit ? nil : item.surface } } label: {
                        HStack(spacing: 5) {
                            RoundedRectangle(cornerRadius: 2).fill(Look.surface(item.surface)).frame(width: 11, height: 11)
                            Text(item.surface.rawValue).font(.look(14))
                            Text("\(Int((item.share * 100).rounded()))%").font(.figures(13))
                        }
                        .foregroundStyle(isLit ? Look.ink : Look.inkSoft)
                        .opacity(lit == nil || isLit ? 1 : 0.55)
                        .frame(height: 34)
                        .overlay(alignment: .bottom) { Rectangle().fill(Look.ink).frame(height: 3).opacity(isLit ? 1 : 0) }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(QuietPress())
                    .accessibilityAddTraits(isLit ? .isSelected : [])
                }
            }
            .padding(.horizontal, Look.edge)
        }
        .frame(height: 34)
    }

    static func shares(of surfaces: [PlannerSurfaceRun], in window: ClosedRange<Double>) -> [(surface: RouteSurface, share: Double)] {
        let span = window.upperBound - window.lowerBound
        guard span > 0 else { return [] }
        return Dictionary(grouping: surfaces, by: \.surface)
            .mapValues { $0.reduce(0) { $0 + max(0, min(window.upperBound, $1.to) - max(window.lowerBound, $1.from)) } / span }
            .filter { $0.value > 0.005 }.sorted { $0.value > $1.value }.map { ($0.key, $0.value) }
    }
}

/// A press on something that is not a key: it only pales.
struct QuietPress: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.opacity(configuration.isPressed ? 0.5 : 1)
            .animation(configuration.isPressed ? .press : .arrive, value: configuration.isPressed)
    }
}
