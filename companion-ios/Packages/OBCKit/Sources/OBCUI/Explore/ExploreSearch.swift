#if os(iOS)
import OBCDomain
import SwiftUI

/// What a search found: how many, what was chosen, and the routes.
struct FoundRoutes: View {
    let model: ExploreModel
    let stills: RouteStills
    @State private var isOrdering = false

    var body: some View {
        let found = model.found
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Text(ExploreModel.count(found?.cards.count ?? 0, model.kind)).font(.look(20, .bold)).foregroundStyle(Look.ink).contentTransition(.numericText()).accessibilityAddTraits(.isHeader)
                Spacer(minLength: 0)
                if let found, found.cards.count > 1 {
                    Button { withAnimation(.arrive) { isOrdering.toggle() } } label: {
                        HStack(spacing: 6) { Text(found.order.name).font(.look(15, .semibold)).lineLimit(1); Icon(.down, 15).foregroundStyle(Look.inkSoft) }.padding(.horizontal, 12).frame(height: 40)
                    }
                    .buttonStyle(.key(isOn: isOrdering)).accessibilityLabel("Order").accessibilityValue(found.order.name)
                }
                IconKey(glyph: .sliders, label: "Choose", size: 40) { model.open(writing: false) }
            }
            .padding(.horizontal, Look.edge).padding(.top, 10).padding(.bottom, 10)
            if let chosen = found?.choices.chosen, !chosen.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) { ForEach(chosen) { choice in ChipKey(label: choice.label, icon: choice.icon, goes: true) { model.drop(choice) } } }
                        .padding(.horizontal, Look.edge).padding(.bottom, 12)
                }
                .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
            }
            if let found, found.cards.isEmpty {
                Empty(title: "Nothing fits", words: found.unknown.first.map { "No route knows “\($0)”." } ?? "Take a choice away, or ask for something else.") {
                    Button { model.showAll() } label: { Text("Show all \(ExploreModel.noun(model.kind))").font(.look(17, .bold)).padding(.horizontal, 22).frame(height: 48) }.buttonStyle(.key(.amber))
                }
            } else if let found {
                ScrollView { SignedGrid(cards: found.cards, model: model, stills: stills).padding(.bottom, 20) }
                    // Another search starts at its first route.
                    .id(found.ask)
            }
        }
        .frame(maxHeight: .infinity, alignment: .top)
        .menu($isOrdering, top: 54) { close in
            MenuPanel(groups: [ExploreModel.Order.allCases.filter { $0 != .near || !model.places.isRefused }.map { order in MenuRow(name: order.name, isOn: found?.order == order) { Task { await model.order(order) } } }], close: close)
        }
    }
}

/// What the rider looks for: in words, or with the choices.
struct ExploreSearch: View {
    let model: ExploreModel
    let stills: RouteStills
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
                Text(count == 0 ? "Nothing fits" : "Show \(ExploreModel.count(count, model.kind))").font(.look(18, .bold)).contentTransition(.numericText()).frame(maxWidth: .infinity).frame(height: 50)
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
                if let shelf = model.shelf { ChipKey(label: shelf, goes: true) { model.leaveShelf() } }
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
