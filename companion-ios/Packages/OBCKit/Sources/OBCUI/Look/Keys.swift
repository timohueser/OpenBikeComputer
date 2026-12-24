import SwiftUI

/// A key of the web planner: a face over a ledge. A press moves the face down onto the ledge.
struct KeyStyle: ButtonStyle {
    enum Tone { case plain, amber, quiet }
    /// Where the key stands among joined keys. Only the lowest key of a column has a ledge.
    enum Place { case alone, leading, middle, trailing, top, centre, bottom }

    var tone = Tone.plain
    var place = Place.alone
    /// The chosen one of several keys, or a key whose panel is open, stays down.
    var isOn = false
    var ledge: CGFloat = 2
    /// On a rust bar the ledge is a deeper rust.
    var isOnBar = false
    @Environment(\.isEnabled) private var isEnabled

    func makeBody(configuration: Configuration) -> some View {
        let isDown = configuration.isPressed || isOn, shape = shape
        let moves = tone != .quiet && place != .top && place != .centre
        configuration.label
            .foregroundStyle(text)
            .background {
                if tone != .quiet {
                    shape.fill(face(isDown))
                        .overlay(alignment: .top) {
                            if isDown, tone == .plain { shape.fill(Look.line).mask(alignment: .top) { Rectangle().frame(height: 3) } }
                        }
                        .overlay { shape.strokeBorder(border, lineWidth: 1) }
                } else {
                    shape.fill(Look.tint).opacity(configuration.isPressed ? 1 : 0)
                }
            }
            .offset(y: isDown && moves ? ledge : 0)
            .background { if moves { shape.fill(edge).offset(y: ledge) } }
            .contentShape(FingerShape(isWide: place == .alone))
            .animation(configuration.isPressed ? .press : .arrive, value: isDown)
            .animation(.arrive, value: isEnabled)
    }

    private var text: Color {
        switch tone {
        case .amber: isEnabled ? Look.onAmber : Look.amberOffText
        default: isEnabled ? Look.ink : Look.keyOff
        }
    }
    private func face(_ isDown: Bool) -> Color {
        switch tone {
        case .amber: isEnabled ? Look.amber : Look.amberOff
        default: isDown ? Look.tint : Look.key
        }
    }
    private var border: Color {
        switch tone {
        case .amber: isEnabled ? Look.amberDeep : Look.amberOffLine
        default: isEnabled ? Look.line : Look.fill
        }
    }
    private var edge: Color {
        switch tone {
        case _ where isOnBar: Look.rustDeep
        case .amber: isEnabled ? Look.rust : Look.amberOffLedge
        default: isEnabled ? Look.ledge : Look.fill
        }
    }
    private var shape: UnevenRoundedRectangle {
        let r = Look.radius, left = [.alone, .leading].contains(place), right = [.alone, .trailing].contains(place)
        let up = place == .top, down = place == .bottom
        return UnevenRoundedRectangle(topLeadingRadius: left || up ? r : 0, bottomLeadingRadius: left || down ? r : 0,
                                      bottomTrailingRadius: right || down ? r : 0, topTrailingRadius: right || up ? r : 0)
    }
}

/// A finger needs 44 pt, also where a key is lower. Joined keys do not reach into each other.
struct FingerShape: Shape {
    var isWide = true
    func path(in rect: CGRect) -> Path { Path(rect.insetBy(dx: isWide ? min(0, (rect.width - 44) / 2) : 0, dy: min(0, (rect.height - 44) / 2))) }
}

extension ButtonStyle where Self == KeyStyle {
    static func key(_ tone: KeyStyle.Tone = .plain, _ place: KeyStyle.Place = .alone, isOn: Bool = false, ledge: CGFloat = 2) -> KeyStyle {
        KeyStyle(tone: tone, place: place, isOn: isOn, ledge: ledge)
    }
}

/// A square key with an icon.
struct IconKey: View {
    let glyph: Glyph
    let label: String
    var style = KeyStyle()
    var size: CGFloat = 44
    var tint: Color?
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Icon(glyph, size > 40 ? 21 : 18).tinted(tint).frame(width: size, height: size)
        }
        .buttonStyle(style)
        .accessibilityLabel(label)
    }
}

/// Keys with an icon over a name. All of a row have the same size. Joined ones set a value or belong to one thing; the actions of a page
/// stand apart.
struct TileRow: View {
    struct Tile: Identifiable {
        let glyph: Glyph
        let name: String
        var tone = KeyStyle.Tone.plain
        var isOn = false
        var isDanger = false
        let action: () -> Void
        var id: String { name }
    }
    let tiles: [Tile]
    var isJoined = true

    var body: some View {
        HStack(spacing: isJoined ? -1 : 8) {
            ForEach(Array(tiles.enumerated()), id: \.element.id) { index, tile in
                Button(action: tile.action) {
                    VStack(spacing: 3) {
                        Icon(tile.glyph, 21)
                        Text(tile.name).font(.look(14, .semibold)).lineLimit(1).minimumScaleFactor(0.8)
                    }
                    .tinted(tile.isDanger ? Look.danger : nil)
                    .frame(maxWidth: .infinity).frame(height: 60)
                }
                .buttonStyle(.key(tile.tone, place(index), isOn: tile.isOn))
                .accessibilityAddTraits(tile.isOn ? .isSelected : [])
            }
        }
    }
    private func place(_ index: Int) -> KeyStyle.Place {
        !isJoined || tiles.count == 1 ? .alone : index == 0 ? .leading : index == tiles.count - 1 ? .trailing : .middle
    }
}

private extension View {
    /// The colour of the key, or one of its own.
    @ViewBuilder func tinted(_ color: Color?) -> some View {
        if let color { foregroundStyle(color) } else { self }
    }
}

/// What a finger pushes along a slider.
struct SliderKnob: View {
    static let width: CGFloat = 26

    var body: some View {
        RoundedRectangle(cornerRadius: Look.radius).fill(Look.key).overlay { RoundedRectangle(cornerRadius: Look.radius).strokeBorder(Look.line) }
            .overlay { HStack(spacing: 4) { ForEach(0..<2, id: \.self) { _ in Capsule().fill(Look.lineStrong).frame(width: 1.5, height: 12) } } }
            .background { RoundedRectangle(cornerRadius: Look.radius).fill(Look.ledge).offset(y: 2) }
            .frame(width: Self.width, height: 30)
    }
}

/// What floats over the page: a menu or a panel over the map. It grows out of the key that opened it.
struct FloatPanel: ViewModifier {
    func body(content: Content) -> some View {
        content
            .background(Look.panel, in: RoundedRectangle(cornerRadius: 6))
            .overlay { RoundedRectangle(cornerRadius: 6).strokeBorder(Look.ink, lineWidth: 1.5) }
            .foregroundStyle(Look.ink)
    }
}

extension View {
    func floatPanel() -> some View { modifier(FloatPanel()) }
}

extension AnyTransition {
    /// A page over another one comes from its right side.
    static var page: AnyTransition { .offset(x: 28).combined(with: .opacity) }
    /// A panel grows out of the corner where its key is.
    static func panel(_ anchor: UnitPoint) -> AnyTransition {
        .asymmetric(insertion: .scale(scale: 0.92, anchor: anchor).combined(with: .opacity).animation(.arrive),
                    removal: .opacity.animation(.easeOut(duration: 0.1)))
    }
}
