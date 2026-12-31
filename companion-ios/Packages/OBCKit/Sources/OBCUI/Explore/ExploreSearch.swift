#if os(iOS)
import OBCDomain
import SwiftUI

/// What the rider looks for: in words, or with the choices.
struct ExploreSearch: View {
    let model: ExploreModel
    @State private var keyboard: CGFloat = 0

    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                Group { if model.text.trimmingCharacters(in: .whitespaces).isEmpty { choices.transition(.opacity) } else { meaning.transition(.opacity) } }
                    .frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, Look.edge).padding(.vertical, 14)
            }
            .scrollDismissesKeyboard(.immediately)
            show.padding(.bottom, keyboard)
        }
        .foregroundStyle(Look.ink)
        .background(Look.parchment)
        .keyboardRoom($keyboard)
    }

    /// Shows what was found. It tells how many before the tap.
    @ViewBuilder private var show: some View {
        let count = model.typed?.count ?? model.draft?.count ?? 0
        // Where only a trail has this name, there is nothing to show.
        if count > 0 || model.typed?.words.isEmpty != true {
            Button { model.submit() } label: {
                Text(count == 0 ? "Nothing fits" : "Show \(count) \(model.kind == .hiking ? "hike" : "ride")\(count == 1 ? "" : "s")").font(.look(18, .bold)).contentTransition(.numericText()).frame(maxWidth: .infinity).frame(height: 50)
            }
            .buttonStyle(.key(.amber, ledge: 3)).disabled(count == 0).animation(.arrive, value: count)
            .padding(.horizontal, Look.edge).padding(.top, 10).padding(.bottom, 12)
            .overlay(alignment: .top) { Rectangle().fill(Look.line).frame(height: 1) }
        }
    }

    // MARK: Choices

    @ViewBuilder private var choices: some View {
        if let choices = model.draft?.choices {
            VStack(alignment: .leading, spacing: 20) {
                if let group = model.draft?.group { ChipKey(label: group.title, icon: group.icon, isOn: true, goes: true) { model.leaveGroup() } }
                if !choices.wishes.isEmpty {
                    LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 4), spacing: 10) {
                        ForEach(choices.wishes) { wish in
                            Button { model.choose(wish) } label: {
                                // The icons of a row stand on one line, also where a name takes two.
                                VStack(spacing: 0) {
                                    Icon(named: wish.icon ?? "", 23).padding(.top, 8)
                                    Text(wish.label).font(.look(13, .semibold)).lineLimit(2).multilineTextAlignment(.center).minimumScaleFactor(0.85).frame(maxHeight: .infinity)
                                }
                                .padding(.horizontal, 3).padding(.bottom, 4).frame(maxWidth: .infinity).frame(height: 72)
                            }
                            .buttonStyle(.key(isOn: wish.isOn)).disabled(!wish.isOn && wish.count == 0).accessibilityAddTraits(wish.isOn ? .isSelected : [])
                        }
                    }
                }
                group("Length", LookNumber.lengthUnit) { keys(choices.lengths, .figures(14)) }
                group("Climb", LookNumber.heightUnit) { keys(choices.climbs, .figures(14)) }
                if !choices.grades.isEmpty {
                    group("Hardest path", choices.grades.first { $0.isOn }?.icon) { keys(choices.grades, .figures(15)) }
                }
                group("Way", nil) {
                    JoinedKeys(items: choices.shapes.map { shape in .init(name: shape.label, isOn: shape.isOn) { model.choose(shape) } }, font: .look(15, .semibold))
                }
            }
        }
    }
    private func group(_ title: String, _ note: String?, @ViewBuilder keys: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack(alignment: .firstTextBaseline, spacing: 7) {
                Text(title).font(.look(16, .bold)).accessibilityAddTraits(.isHeader)
                if let note { Text(note).font(.look(15)).foregroundStyle(Look.inkSoft).contentTransition(.opacity) }
            }
            keys()
        }
    }
    private func keys(_ choices: [ExploreChoice], _ font: Font) -> some View {
        JoinedKeys(items: choices.map { choice in .init(name: choice.label, isOn: choice.isOn) { model.choose(choice) } }, font: font)
    }

    // MARK: Words

    @ViewBuilder private var meaning: some View {
        if let typed = model.typed {
            VStack(alignment: .leading, spacing: 0) {
                let words = (model.draft?.choices.chosen.map(\.label) ?? []) + typed.words
                if !words.isEmpty {
                    WrapLayout(spacing: 8) {
                        ForEach(words, id: \.self) { word in
                            HStack(spacing: 6) { Icon(.check, 15); Text(word).font(.look(15, .semibold)) }.frame(height: 30).padding(.trailing, 8)
                        }
                    }
                    .padding(.bottom, 6)
                }
                ForEach(typed.choices) { choice in
                    Button { model.complete(choice) } label: {
                        line { HStack(spacing: 12) { Icon(named: choice.icon ?? "search", 20).foregroundStyle(Look.inkSoft).frame(width: 24); Text(choice.label).font(.look(17)).lineLimit(1) } }
                    }
                }
                ForEach(typed.trails) { trail in
                    Button { model.open(trail) } label: { named(trail.listName, trail.meters, trail.ascent, glyph: .flag) }
                }
                ForEach(typed.routes) { route in
                    Button { model.open(route.id) } label: { named(route.name, route.meters, route.ascent, glyph: route.bike.glyph) }
                }
                if typed.words.isEmpty, typed.choices.isEmpty, typed.routes.isEmpty, typed.trails.isEmpty {
                    Text("No route has this name.").font(.look(17)).foregroundStyle(Look.inkSoft).padding(.vertical, 10)
                }
            }
            .buttonStyle(QuietPress())
        }
    }
    private func line(@ViewBuilder _ content: () -> some View) -> some View {
        content().frame(maxWidth: .infinity, minHeight: 52, alignment: .leading).contentShape(Rectangle())
            .overlay(alignment: .bottom) { Rectangle().fill(Look.fill).frame(height: 1) }
    }
    private func named(_ name: String, _ meters: Double, _ climb: Double, glyph: Glyph) -> some View {
        line {
            HStack(spacing: 12) {
                Icon(glyph, 20).foregroundStyle(Look.inkSoft).frame(width: 24)
                Text(name).font(.look(17)).lineLimit(1)
                Spacer(minLength: 8)
                Text(LookNumber.distance(meters)).font(.figures(13)).foregroundStyle(Look.inkSoft)
            }
        }
    }
}
#endif
