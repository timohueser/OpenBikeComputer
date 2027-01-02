import OBCPlanner
import SwiftUI

/// What is known of a mapped place besides where it is.
struct PlaceFacts: Equatable {
    struct Contact: Equatable { let glyph: Glyph; let text: String; let url: URL }

    let hours: OpeningHours?
    /// Hours of a shape that only a person can read.
    let writtenHours: String?
    let contacts: [Contact]
    let about: String?
    let article: PlaceContent.Variant?
    /// The hours of a shop matter, so it says when none are listed.
    let expectsHours: Bool

    init(_ place: MapPlace) {
        func text(_ value: String?) -> String? { value.flatMap { $0.isEmpty ? nil : $0 } }
        hours = text(place.hours).flatMap(OpeningHours.init)
        writtenHours = hours == nil ? text(place.hours) : nil
        let website = PlaceContact.website(place.website).map { Contact(glyph: .globe, text: PlaceContact.label($0), url: $0) }
        let phones = PlaceContact.numbers(place.phone).compactMap { number in PlaceContact.phone(number).map { Contact(glyph: .phone, text: number, url: $0) } }
        contacts = (website.map { [$0] } ?? []) + phones
        about = text(place.description)
        article = place.content?.article
        expectsHours = place.detailsLoaded && [.shop, .food, .cafe, .pharmacy, .bike].contains(place.kind)
    }

    var speaksOfHours: Bool { expectsHours || hours != nil || writtenHours != nil }
    var hasWords: Bool { about != nil || article != nil }
    /// The lines of the folded facts.
    var lines: Int { (speaksOfHours ? 1 : 0) + contacts.count + (hasWords ? 1 : 0) }
}

/// The facts of a place, one line each. The week of hours and the words about the place unfold from their lines.
struct FactRows: View {
    let facts: PlaceFacts
    /// From 0 to 1.
    let unfolded: CGFloat
    /// How much longer the unfolded facts are.
    @Binding var more: CGFloat
    let toggle: () -> Void
    static let line: CGFloat = 42
    @State private var hoursHeight = Self.line
    @State private var wordsHeight = Self.line
    @Environment(\.openURL) private var openURL

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if facts.speaksOfHours { hours }
            ForEach(facts.contacts, id: \.url) { contact in
                Button { openURL(contact.url) } label: {
                    line(contact.glyph) { Text(contact.text).font(.look(16, .semibold)).lineLimit(1).truncationMode(.middle) } end: { Icon(.chevron, 16).foregroundStyle(Look.inkFaint) }
                }
                .buttonStyle(QuietPress()).accessibilityAddTraits(.isLink)
                .overlay(alignment: .top) { if facts.speaksOfHours || contact != facts.contacts.first { rule } }
            }
            if facts.hasWords { words.overlay(alignment: .top) { if facts.lines > 1 { rule } } }
        }
        .foregroundStyle(Look.ink).frame(maxWidth: .infinity, alignment: .leading)
        .onChange(of: longer, initial: true) { more = longer }
    }

    private var longer: CGFloat { (facts.speaksOfHours ? hoursHeight - Self.line : 0) + (facts.hasWords ? wordsHeight - Self.line : 0) }
    private var rule: some View { Rectangle().fill(Look.fill).frame(height: 1) }

    private func line(_ glyph: Glyph, @ViewBuilder text: () -> some View, @ViewBuilder end: () -> some View) -> some View {
        HStack(spacing: 10) {
            Icon(glyph, 19).foregroundStyle(Look.inkSoft).frame(width: 24)
            text()
            Spacer(minLength: 8)
            end()
        }
        .frame(height: Self.line).contentShape(Rectangle())
    }
    /// It points up while the card can grow, and turns with it.
    private func arrow(_ isLong: Bool) -> some View { Icon(.down, 18).foregroundStyle(Look.inkSoft).rotationEffect(.degrees(180 * (1 - unfolded))).opacity(isLong ? 1 : 0) }

    /// As high as its line, and as high as its content when it is unfolded.
    private func unfolding(_ height: Binding<CGFloat>, @ViewBuilder content: () -> some View) -> some View {
        content().fixedSize(horizontal: false, vertical: true)
            .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { height.wrappedValue = max(Self.line, $0) }
            .frame(height: Self.line + unfolded * (height.wrappedValue - Self.line), alignment: .top).clipped()
    }

    private var hours: some View {
        unfolding($hoursHeight) {
            VStack(alignment: .leading, spacing: 0) {
                let isLong = hoursHeight > Self.line
                Button(action: toggle) { line(.clock) { state.font(.look(16)).lineLimit(1).minimumScaleFactor(0.85) } end: { arrow(isLong) } }
                    .buttonStyle(QuietPress()).disabled(!isLong).accessibilityValue(isLong ? unfolded > 0 ? "Open" : "Closed" : "")
                Group {
                    if let hours = facts.hours { week(hours) }
                    if let text = facts.writtenHours { Text(text).font(.look(15)) }
                }
                .padding(.leading, 34).padding(.bottom, 12).opacity(unfolded).accessibilityHidden(unfolded == 0)
            }
        }
    }
    private var state: Text {
        switch facts.hours?.state() {
        case .open(let until): Text("Open").font(.look(16, .bold)) + Text(until.map { " until \($0)" } ?? " day and night")
        case .closed(let opens): Text("Closed").font(.look(16, .bold)) + Text(opens.map { ", opens \($0)" } ?? "")
        case nil: facts.writtenHours != nil ? Text("Opening hours") : Text("No opening hours listed").foregroundStyle(Look.inkSoft)
        }
    }

    /// Its line is the start of the text itself.
    private var words: some View {
        let start = facts.about ?? facts.article?.text ?? "", isLong = wordsHeight > Self.line
        return unfolding($wordsHeight) {
            HStack(alignment: .top, spacing: 10) {
                Icon(.info, 19).foregroundStyle(Look.inkSoft).frame(width: 24, height: 20)
                VStack(alignment: .leading, spacing: 6) {
                    if let about = facts.about { Text(about) }
                    if let article = facts.article {
                        Text(article.text)
                        if let source = URL(string: article.attribution.source_url) {
                            Button("Wikipedia") { openURL(source) }.font(.look(13)).foregroundStyle(Look.inkSoft).buttonStyle(QuietPress()).accessibilityAddTraits(.isLink)
                        }
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading).opacity(unfolded > 0 ? 1 : 0).accessibilityHidden(unfolded == 0)
                .overlay(alignment: .topLeading) { Text(start).lineLimit(1).opacity(unfolded > 0 ? 0 : 1).accessibilityHidden(unfolded > 0) }
                // The line of the hours has the arrow when both are long.
                let hasArrow = isLong && !(facts.speaksOfHours && hoursHeight > Self.line)
                Button(action: toggle) { arrow(hasArrow) }
                    .buttonStyle(QuietPress()).disabled(!hasArrow).accessibilityHidden(!hasArrow)
                    .accessibilityLabel("About this place").accessibilityValue(unfolded > 0 ? "Open" : "Closed")
            }
            .font(.look(15)).padding(.vertical, 11)
        }
        .contentShape(Rectangle()).onTapGesture { if isLong { toggle() } }
    }

    private func week(_ hours: OpeningHours) -> some View {
        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 18, verticalSpacing: 5) {
            ForEach(hours.rows(), id: \.days) { row in
                GridRow {
                    Text(row.days).font(.look(15, row.isToday ? .bold : .regular))
                    Group {
                        if row.hours.isEmpty { Text("Closed").font(.look(15, row.isToday ? .bold : .regular)).foregroundStyle(Look.inkSoft) }
                        else { VStack(alignment: .leading, spacing: 2) { ForEach(row.hours, id: \.self) { Text($0).font(.look(15, row.isToday ? .bold : .regular)).monospacedDigit() } } }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .foregroundStyle(row.isToday ? Look.ink : Look.inkSoft)
                .accessibilityElement(children: .combine)
            }
        }
    }
}
