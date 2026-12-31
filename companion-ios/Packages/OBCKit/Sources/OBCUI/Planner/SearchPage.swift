#if os(iOS)
import SwiftUI

/// Find, Where and When as three joined keys under the search field. Each shows its value and opens its choices.
struct SlotRow: View {
    let search: PlannerSearch
    static let height: CGFloat = 60

    var body: some View {
        let bar = search.bar
        HStack(spacing: -1) {
            key(.find, bar.act == "route" ? "Route to" : bar.act == "add_point" ? "Add a stop at" : "Find", bar.find, unset: "Choose", .leading)
            key(.where, "Where", bar.where, unset: "In this map view", .middle)
            key(.when, "When", bar.when, unset: "Any time", .trailing)
        }
        .padding(.horizontal, Look.edge).padding(.top, 2)
        .frame(height: Self.height, alignment: .top)
        .background(Look.rust)
    }

    private func key(_ slot: PlannerSearch.Slot, _ name: String, _ value: String, unset: String, _ place: KeyStyle.Place) -> some View {
        let isOpen = search.stage == .list(slot)
        return Button {
            withAnimation(.arrive) { if isOpen, slot != .find { search.leaveList() } else { search.open(slot) } }
        } label: {
            VStack(alignment: .leading, spacing: 0) {
                Text(name).font(.look(12)).foregroundStyle(Look.inkSoft)
                Text(value.isEmpty ? unset : value).font(.look(15, value.isEmpty ? .regular : .bold)).minimumScaleFactor(0.8)
                    .id(value).transition(.opacity.combined(with: .offset(y: 5)).animation(.arrive))
            }
            .lineLimit(1).padding(.horizontal, 9).frame(maxWidth: .infinity, alignment: .leading).frame(height: 46)
        }
        .buttonStyle(KeyStyle(place: place, isOn: isOpen, isOnBar: true))
        .overlay { Flash(value: value) }
        .disabled(slot != .find && search.bar.choices[slot].isEmpty)
        .accessibilityLabel("\(name): \(value.isEmpty ? unset : value)")
    }
}

/// A new value lights its key for a moment.
private struct Flash: View {
    let value: String
    @State private var light = 0.0
    var body: some View {
        Look.amber.opacity(light).allowsHitTesting(false)
            .onChange(of: value) { _, value in
                guard !value.isEmpty else { return }
                light = 0.45
                withAnimation(.easeOut(duration: 0.6)) { light = 0 }
            }
    }
}

extension SearchBar.Choices {
    subscript(_ slot: PlannerSearch.Slot) -> [SearchBar.Choice] { switch slot { case .find: find; case .where: `where`; case .when: when } }
}

/// The list under the slots: suggestions while the rider writes, else the choices of a slot.
struct SearchPage: View {
    let session: PlannerSession
    let slot: PlannerSearch.Slot

    var body: some View {
        let search = session.search
        ScrollView {
            Group {
                if slot != .find { rows(search.choices[slot]) }
                else if search.offersKinds { kinds }
                else { suggestions }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, Look.edge).padding(.vertical, 12)
            .transition(.opacity)
        }
        .scrollDismissesKeyboard(.immediately)
        .background(Look.parchment)
    }

    // MARK: Find

    private var kinds: some View {
        let choices = session.search.choices.find
        let tiles = choices.filter { $0.category != nil && $0.isUnder != true }, others = choices.filter { $0.category == nil && $0.icon == nil && $0.isUnder != true }
        let under = choices.filter { $0.isUnder == true }, facts = choices.filter { $0.icon != nil }
        return VStack(alignment: .leading, spacing: 18) {
            if !under.isEmpty { Chips(choices: under, act: choose) }
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 5), spacing: 10) {
                ForEach(tiles) { choice in
                    Button { choose(choice) } label: {
                        VStack(spacing: 4) {
                            if let category = choice.category.flatMap(PlaceCategory.init) { Icon(category, 22) }
                            Text(choice.label).font(.look(13, .semibold)).lineLimit(1).minimumScaleFactor(0.75)
                        }
                        .padding(.horizontal, 3).frame(maxWidth: .infinity).frame(height: 60)
                    }
                    .buttonStyle(.key(isOn: choice.isOn || under.contains { $0.isOn && $0.category == choice.category }))
                }
            }
            VStack(alignment: .leading, spacing: 0) {
                title("Or ask")
                ForEach(session.search.examples, id: \.self) { example in
                    Button { withAnimation(.settle) { session.search.submit(example) } } label: {
                        HStack(spacing: 12) { Icon(.search, 18).foregroundStyle(Look.inkSoft).frame(width: 24); Text(example).font(.look(17)).lineLimit(1); Spacer(minLength: 0) }
                            .frame(height: 42).contentShape(Rectangle())
                    }
                    .buttonStyle(QuietPress())
                }
            }
            if !facts.isEmpty { VStack(alignment: .leading, spacing: 8) { title("The route itself"); Chips(choices: facts, act: choose) } }
            VStack(alignment: .leading, spacing: 8) { title("More places"); Chips(choices: others, act: choose) }
        }
        .foregroundStyle(Look.ink)
    }
    private func title(_ text: String) -> some View { Text(text).font(.look(15, .bold)) }
    private func choose(_ choice: SearchBar.Choice) { withAnimation(.settle) { session.search.choose(choice) } }

    // MARK: Where and When

    private func rows(_ choices: [SearchBar.Choice]) -> some View {
        VStack(spacing: 0) {
            ForEach(choices) { choice in
                Button { choose(choice) } label: {
                    HStack(spacing: 12) {
                        Group { if let icon = choice.icon.flatMap(Glyph.init) { Icon(icon, 20) } }.foregroundStyle(Look.inkSoft).frame(width: 24)
                        Text(choice.label).font(.look(17, choice.isOn ? .bold : .regular)).lineLimit(1)
                        Spacer(minLength: 0)
                        if choice.isOn { Icon(.check, 19) }
                    }
                    .frame(height: 48).contentShape(Rectangle())
                }
                .buttonStyle(QuietPress()).accessibilityAddTraits(choice.isOn ? .isSelected : [])
                if choice != choices.last { Rectangle().fill(Look.fill).frame(height: 1) }
            }
        }
        .foregroundStyle(Look.ink)
    }

    // MARK: Suggestions

    @ViewBuilder private var suggestions: some View {
        let search = session.search
        LazyVStack(spacing: 0) {
            ForEach(search.suggestions) { row in
                PlaceRow(session: session, row: row) { Task { await session.pick(row) } }
                Rectangle().fill(Look.fill).frame(height: 1)
            }
            if search.suggestions.isEmpty, !search.isSuggesting {
                Button { withAnimation(.settle) { search.submit() } } label: {
                    HStack(spacing: 12) { Icon(.search, 20).foregroundStyle(Look.inkSoft).frame(width: 24); Text("Search for “\(search.text)”").font(.look(17)).lineLimit(1); Spacer(minLength: 0) }
                        .foregroundStyle(Look.ink).frame(height: 58).contentShape(Rectangle())
                }
                .buttonStyle(QuietPress())
            }
        }
        .animation(.arrive, value: search.suggestions)
    }
}

/// Choices as keys that wrap, for names without an icon of their own size.
private struct Chips: View {
    let choices: [SearchBar.Choice]
    let act: (SearchBar.Choice) -> Void

    var body: some View {
        WrapLayout(spacing: 8) {
            ForEach(choices) { choice in
                Button { act(choice) } label: {
                    HStack(spacing: 6) {
                        if let icon = choice.icon { Icon(named: icon, 17) }
                        Text(choice.label).font(.look(15, .semibold)).lineLimit(1)
                    }
                    .padding(.horizontal, 12).frame(height: 38)
                }
                .buttonStyle(.key(isOn: choice.isOn)).accessibilityAddTraits(choice.isOn ? .isSelected : [])
            }
        }
    }
}

/// Lays its views out in lines, as words.
private struct WrapLayout: Layout {
    let spacing: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout Void) -> CGSize {
        CGSize(width: proposal.width ?? 0, height: places(subviews, width: proposal.width ?? .infinity).height)
    }
    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout Void) {
        for (view, point) in zip(subviews, places(subviews, width: bounds.width).points) {
            view.place(at: CGPoint(x: bounds.minX + point.x, y: bounds.minY + point.y), proposal: .unspecified)
        }
    }
    private func places(_ subviews: Subviews, width: CGFloat) -> (points: [CGPoint], height: CGFloat) {
        var points: [CGPoint] = [], x: CGFloat = 0, y: CGFloat = 0, line: CGFloat = 0
        for size in subviews.map({ $0.sizeThatFits(.unspecified) }) {
            if x > 0, x + size.width > width { x = 0; y += line + spacing; line = 0 }
            points.append(CGPoint(x: x, y: y))
            x += size.width + spacing; line = max(line, size.height)
        }
        return (points, y + line)
    }
}
#endif
