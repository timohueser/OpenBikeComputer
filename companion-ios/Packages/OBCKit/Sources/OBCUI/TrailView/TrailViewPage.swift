#if os(iOS)
import OBCDomain
import SwiftUI

/// TrailView over the whole app: the land, the keys over it, and the heights of the route under it.
struct TrailViewPage: View {
    let close: () -> Void
    @State private var scene: TrailScene
    @State private var showsLight = false
    @State private var showsCredits = false
    /// The place on the line under the finger, in metres.
    @State private var cursor: Double?

    init(_ opening: TrailOpening, close: @escaping () -> Void) {
        self.close = close
        _scene = State(initialValue: TrailScene(opening))
    }

    var body: some View {
        VStack(spacing: 0) {
            ZStack(alignment: .top) {
                land
                if showsLight { Color.clear.contentShape(Rectangle()).onTapGesture { withAnimation(.arrive) { showsLight = false } } }
                keys.padding(.horizontal, 12).padding(.top, 8)
                if showsLight {
                    TrailLightPanel(scene: scene).padding(.horizontal, 12).padding(.top, 60)
                        .frame(maxWidth: .infinity, alignment: .leading).transition(.panel(.topLeading))
                }
            }
            if hasProfile { profile }
        }
        // The clock and the battery are white.
        .overlay(alignment: .top) { Color.clear.frame(height: 0).background(Look.rust, ignoresSafeAreaEdges: .top).opacity(isReady ? 0 : 1) }
        .background(Look.parchment.ignoresSafeArea())
        // A first start takes minutes without a touch, and iOS stops the graphics of a locked phone.
        .onChange(of: scene.state, initial: true) { UIApplication.shared.isIdleTimerDisabled = scene.state == .loading }
        .onDisappear { UIApplication.shared.isIdleTimerDisabled = false }
    }

    private var line: MeasuredLine { scene.opening.line }
    private var hasProfile: Bool { line.hasElevation && line.length > 0 }
    private var isReady: Bool { scene.state == .ready }

    @ViewBuilder private var land: some View {
        if case .failed(let text) = scene.state {
            VStack(spacing: 14) {
                Icon(.binoculars, 40).foregroundStyle(Look.wood)
                Text(text).font(.look(17)).foregroundStyle(Look.ink).multilineTextAlignment(.center)
                Button { withAnimation(.arrive) { scene = TrailScene(scene.opening) } } label: { Text("Try again").font(.look(16, .bold)).padding(.horizontal, 20).frame(height: 44) }
                    .buttonStyle(.key(.amber))
            }
            .padding(.horizontal, 44).frame(maxWidth: .infinity, maxHeight: .infinity).transition(.opacity)
        } else {
            TrailCanvas(scene: scene).id(ObjectIdentifier(scene))
                .overlay(alignment: .top) { LinearGradient(colors: [.black.opacity(0.45), .clear], startPoint: .top, endPoint: .bottom).frame(height: 96).opacity(isReady ? 1 : 0).allowsHitTesting(false) }
                .ignoresSafeArea(edges: hasProfile ? .top : .vertical)
        }
    }

    private var keys: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(alignment: .top, spacing: 0) {
                if isReady { lightKey.transition(.opacity) }
                Spacer(minLength: 8)
                VStack(alignment: .trailing, spacing: 10) {
                    HStack(spacing: -1) {
                        if isReady, line.length > 0 {
                            IconKey(glyph: scene.showsRoute ? .eye : .eyeOff, label: scene.showsRoute ? "Hide the route" : "Show the route", style: .key(.plain, .leading)) { scene.showsRoute.toggle() }
                            IconKey(glyph: .close, label: "Close TrailView", style: .key(.plain, .trailing), action: close)
                        } else { IconKey(glyph: .close, label: "Close TrailView", action: close) }
                    }
                    if isReady, !showsLight { SceneCompass(scene: scene).transition(.opacity) }
                }
            }
            Spacer(minLength: 0)
            if isReady {
                HStack(alignment: .bottom, spacing: 12) {
                    TrailLever { scene.lever = $0 }
                    if !scene.credits.isEmpty { credits }
                    Spacer(minLength: 0)
                    TrailStick { scene.stick = $0 }
                }
                .padding(.bottom, 12).transition(.opacity)
            }
        }
    }

    private var lightKey: some View {
        Button { withAnimation(.arrive) { showsLight.toggle() } } label: {
            HStack(spacing: 8) {
                Icon(scene.light.weather.glyph, 20)
                Text("\(TrailLight.words(scene.light.day)) · \(TrailLight.clock(scene.light.minute))").font(.look(16, .semibold)).monospacedDigit()
                Icon(.down, 15).rotationEffect(.degrees(showsLight ? 180 : 0))
            }
            .padding(.horizontal, 12).frame(height: 44)
        }
        .buttonStyle(.key(isOn: showsLight)).accessibilityHint("Date, time, weather and labels")
    }

    private var credits: some View {
        HStack(alignment: .bottom, spacing: 8) {
            Button { withAnimation(.arrive) { showsCredits.toggle() } } label: {
                Icon(.info, 18).foregroundStyle(Look.ink).frame(width: 26, height: 26).background(Look.parchment.opacity(0.75), in: RoundedRectangle(cornerRadius: 4))
                    .frame(width: 44, height: 44, alignment: .bottomLeading).contentShape(Rectangle())
            }
            .buttonStyle(QuietPress()).accessibilityLabel("Credits")
            if showsCredits {
                Text(scene.credits.joined(separator: " · ")).font(.look(12)).foregroundStyle(Look.ink).padding(8)
                    .background(Look.parchment.opacity(0.9), in: RoundedRectangle(cornerRadius: 4)).padding(.leading, -18).transition(.opacity)
            }
        }
    }

    /// A finger along the heights marks the place in the land. The rider stands there once it lifts.
    private var profile: some View {
        VStack(spacing: 6) {
            HStack {
                if let cursor {
                    Text(LookNumber.distance(cursor)); Spacer(); Text(LookNumber.altitude(line.elevation(at: cursor)))
                } else { Text("Slide along the route to look around there").foregroundStyle(Look.inkSoft); Spacer() }
            }
            .font(.look(14, .semibold)).foregroundStyle(Look.ink).monospacedDigit()
            RouteProfile(line: line, surfaces: [], lit: nil, from: 0, to: line.length, strip: 0)
                .overlay {
                    GeometryReader { area in
                        if let cursor { Rectangle().fill(Look.ink).frame(width: 2).padding(.bottom, RouteProfile.scaleHeight).offset(x: cursor / line.length * area.size.width - 1) }
                        Color.clear.contentShape(Rectangle()).gesture(DragGesture(minimumDistance: 0).onChanged { finger in
                            let place = min(1, max(0, finger.location.x / area.size.width)) * line.length
                            cursor = place
                            scene.mark(line.coordinate(at: place))
                        }.onEnded { _ in
                            if let cursor { withAnimation(.arrive) { scene.stand(at: line.coordinate(at: cursor)) } }
                        })
                    }
                }
                .frame(height: 84)
        }
        .padding(.horizontal, Look.edge).padding(.top, 10).padding(.bottom, 8)
        .background(Look.parchment.ignoresSafeArea(edges: .bottom))
        .opacity(isReady ? 1 : 0.5).allowsHitTesting(isReady)
    }
}

/// It is a view of its own, so a look around moves only the needle.
private struct SceneCompass: View {
    let scene: TrailScene
    var body: some View { CompassKey(heading: scene.heading, turn: scene.lookNorth) }
}

/// How TrailView opens from any page.
private struct OpenTrailViewKey: EnvironmentKey { static let defaultValue: @MainActor @Sendable (TrailOpening) -> Void = { _ in } }
extension EnvironmentValues {
    var openTrailView: @MainActor @Sendable (TrailOpening) -> Void { get { self[OpenTrailViewKey.self] } set { self[OpenTrailViewKey.self] = newValue } }
}
#endif
