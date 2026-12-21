import SwiftUI
import OBCUI

typealias Ink = OBCTheme

extension Color {
    static let action = Color(uiColor: UIColor { style in
        style.userInterfaceStyle == .dark ? UIColor(red: 1, green: 0.69, blue: 0.4, alpha: 1) :
            UIColor(red: 0.63, green: 0.29, blue: 0.09, alpha: 1)
    })
    static let rule = Ink.secondary.opacity(0.31)
}

struct Key: ButtonStyle {
    var primary = false
    var height: CGFloat = 46
    var destructive = false
    @Environment(\.isEnabled) private var enabled
    @Environment(\.accessibilityReduceMotion) private var reduced

    func makeBody(configuration: Configuration) -> some View {
        let pressed = configuration.isPressed
        let paint = primary ? Ink.amber : Ink.surface
        let edge = primary ? Ink.rust : Ink.secondary.opacity(0.59)
        let shape = RoundedRectangle(cornerRadius: 7, style: .continuous)
        configuration.label
            .font(.subheadline.weight(.semibold))
            .lineLimit(1).minimumScaleFactor(0.8)
            .foregroundStyle(destructive ? Ink.danger : primary ? Ink.onAmber : Ink.ink)
            .frame(minHeight: height)
            .background(shape.fill(paint).overlay(shape.fill(.black.opacity(pressed ? 0.075 : 0))))
            .overlay(shape.strokeBorder(edge.opacity(0.66)))
            .background(shape.fill(edge).offset(y: pressed || !enabled ? 0 : 2))
            .contentShape(shape)
            .offset(y: pressed ? 2 : 0)
            .opacity(enabled ? 1 : 0.52)
            .animation(reduced ? nil : .easeOut(duration: pressed ? 0.055 : 0.14), value: pressed)
    }
}

struct Touch: ButtonStyle {
    var color = Ink.fill
    @Environment(\.accessibilityReduceMotion) private var reduced
    @Environment(\.isEnabled) private var enabled
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .contentShape(Rectangle())
            .background(RoundedRectangle(cornerRadius: 7).fill(configuration.isPressed ? color : .clear))
            .scaleEffect(configuration.isPressed && !reduced ? 0.985 : 1)
            .opacity(enabled ? 1 : 0.4)
            .animation(reduced ? nil : .easeOut(duration: 0.105), value: configuration.isPressed)
    }
}

struct ComputerGlyph: View {
    var scale: CGFloat = 1

    var body: some View {
        RoundedRectangle(cornerRadius: 4 * scale)
            .frame(width: 17 * scale, height: 24 * scale)
            .overlay {
                VStack(spacing: 2 * scale) {
                    RoundedRectangle(cornerRadius: 1.5 * scale).frame(width: 13 * scale, height: 14 * scale)
                    HStack(spacing: 2 * scale) {
                        ForEach(0..<3) { _ in Circle().frame(width: 2 * scale, height: 2 * scale) }
                    }
                }.foregroundStyle(Ink.surface)
            }
            .accessibilityHidden(true)
    }
}

struct Signpost: View {
    var body: some View {
        OBCLogo().padding(1).frame(width: 31, height: 31)
            .background(Ink.onRust, in: RoundedRectangle(cornerRadius: 6))
    }
}

struct Header<Trailing: View>: View {
    let title: String
    var back: Bool
    var trailing: Trailing
    @Environment(\.dismiss) private var dismiss

    init(_ title: String, back: Bool = false, @ViewBuilder trailing: () -> Trailing = { EmptyView() }) {
        self.title = title
        self.back = back
        self.trailing = trailing()
    }
    var body: some View {
        HStack(spacing: 10) {
            if back {
                Button { dismiss() } label: { Glyph("arrow.left", "Back") }
            } else { Signpost() }
            Text(title)
                .font(title == "OpenBikeComputer" ? .headline.monospaced().weight(.bold) : .title3.bold())
                .tracking(-0.45).lineLimit(1).minimumScaleFactor(0.77)
            Spacer(minLength: 0)
            trailing
        }
        .buttonStyle(Touch(color: .black.opacity(0.15)))
        .foregroundStyle(Ink.onRust)
        .padding(.leading, back ? 3 : 15).padding(.trailing, 9)
        .frame(minHeight: 50).padding(.bottom, 5)
        .background(Ink.rust.ignoresSafeArea(edges: .top))
    }
}

struct Glyph: View {
    var symbol: String
    var name: String
    init(_ symbol: String, _ name: String) { self.symbol = symbol; self.name = name }
    var body: some View {
        Image(systemName: symbol).font(.system(size: 19, weight: .medium))
            .frame(width: 44, height: 44).contentShape(Rectangle()).accessibilityLabel(name)
    }
}

struct Strip<KeyType: Hashable>: View {
    let options: [(KeyType, String)]
    @Binding var selection: KeyType
    @Environment(\.accessibilityReduceMotion) private var reduced
    init(_ options: [(KeyType, String)], _ selection: Binding<KeyType>) {
        self.options = options
        _selection = selection
    }
    var body: some View {
        HStack(spacing: 2) {
            ForEach(options, id: \.0) { item in
                let selected = item.0 == selection
                Button {
                    withAnimation(reduced ? nil : .easeOut(duration: 0.14)) { selection = item.0 }
                } label: {
                    Text(item.1).font(.subheadline.weight(.semibold)).lineLimit(1).minimumScaleFactor(0.76)
                        .foregroundStyle(selected ? Ink.ink : Ink.secondary)
                        .frame(maxWidth: .infinity, minHeight: 44)
                        .background(RoundedRectangle(cornerRadius: 5).fill(selected ? Ink.surface : .clear)
                            .shadow(color: .black.opacity(0.19), radius: 1, y: 1).padding(.vertical, 3))
                }
                .buttonStyle(Touch()).accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
        .padding(.horizontal, 3)
        .background(Ink.fill, in: RoundedRectangle(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Color.rule))
    }
}

struct Numbers: View {
    let journey: Journey
    var compact = false
    var body: some View {
        HStack(spacing: 6) {
            cell("point.topleft.down.to.point.bottomright.curvepath", "Distance", Fmt.km(journey.distance))
            Spacer(minLength: 0)
            cell("arrow.up.right", "Ascent", Fmt.m(journey.ascent))
            if !compact {
                Spacer(minLength: 0)
                cell("arrow.down.right", "Descent", Fmt.m(journey.descent))
            }
            Spacer(minLength: 0)
            cell("clock", journey.recorded ? "Duration" : "Est. time", Fmt.time(journey.seconds))
        }.lineLimit(1).minimumScaleFactor(0.68).monospacedDigit()
    }
    @ViewBuilder private func cell(_ symbol: String, _ label: String, _ value: String) -> some View {
        if compact {
            HStack(spacing: 4) {
                if label != "Distance" { Image(systemName: symbol).foregroundStyle(Ink.secondary) }
                Text(value)
            }.font(.subheadline.weight(.semibold))
        } else {
            VStack(alignment: .leading, spacing: 5) {
                HStack(spacing: 3) { Image(systemName: symbol); Text(label) }
                    .font(.caption.weight(.medium)).foregroundStyle(Ink.secondary)
                Text(value).font(.body.bold())
            }
        }
    }
}

struct TitleRow: View {
    var symbol: String?
    var title: String
    var detail: String
    var body: some View {
        HStack(spacing: 13) {
            Group {
                if let symbol { Image(systemName: symbol) }
                else { ComputerGlyph() }
            }.frame(width: 26).foregroundStyle(Ink.secondary)
            VStack(alignment: .leading, spacing: 3) {
                Text(title).font(.body.weight(.semibold))
                if !detail.isEmpty { Text(detail).font(.subheadline).foregroundStyle(Ink.secondary) }
            }
            Spacer()
            Image(systemName: "chevron.right").font(.caption.bold()).foregroundStyle(Ink.secondary)
        }.frame(minHeight: 54).multilineTextAlignment(.leading)
    }
}
