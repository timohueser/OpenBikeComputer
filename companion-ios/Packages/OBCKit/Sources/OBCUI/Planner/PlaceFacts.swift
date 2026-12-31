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
    /// The hours of a shop matter, so it says when they are not known.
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
        expectsHours = [.shop, .food, .cafe, .pharmacy, .bike].contains(place.kind)
    }

    /// There is something under the first line.
    var hasMore: Bool { hours != nil || writtenHours != nil || !contacts.isEmpty || about != nil || article != nil }
    var isEmpty: Bool { !hasMore && !expectsHours }
}

/// The first line of the facts, which opens and closes the rest.
struct FactsLine: View {
    let facts: PlaceFacts
    let isOpen: Bool
    let toggle: () -> Void
    static let height: CGFloat = 40

    var body: some View {
        Button(action: toggle) {
            HStack(spacing: 10) {
                Icon(glyph, 19).foregroundStyle(Look.inkSoft).frame(width: 24)
                words.font(.look(16)).foregroundStyle(Look.ink).lineLimit(1).minimumScaleFactor(0.85)
                Spacer(minLength: 8)
                if facts.hasMore { Icon(.down, 18).foregroundStyle(Look.inkSoft).rotationEffect(.degrees(isOpen ? 0 : 180)) }
            }
            .frame(height: Self.height).contentShape(Rectangle())
        }
        .buttonStyle(QuietPress()).disabled(!facts.hasMore)
        .accessibilityValue(facts.hasMore ? isOpen ? "Open" : "Closed" : "")
    }

    private var speaksOfHours: Bool { facts.expectsHours || facts.hours != nil || facts.writtenHours != nil }
    private var glyph: Glyph { speaksOfHours ? .clock : facts.contacts.first?.glyph ?? .info }
    private var words: Text {
        switch facts.hours?.state() {
        case .open(let until): Text("Open").font(.look(16, .bold)) + Text(until.map { " until \($0)" } ?? " day and night")
        case .closed(let opens): Text("Closed").font(.look(16, .bold)) + Text(opens.map { ", opens \($0)" } ?? "")
        case nil where facts.writtenHours != nil: Text("Opening hours")
        case nil where speaksOfHours: Text("No opening hours listed")
        case nil:
            Text(facts.contacts.isEmpty ? "About this place" : facts.contacts.count == 1 ? facts.contacts[0].glyph == .globe ? "Website" : "Phone" : "Website and phone")
        }
    }
}

/// The week of hours, the website, the phone and the words about a place.
struct FactsList: View {
    let facts: PlaceFacts
    @Environment(\.openURL) private var openURL

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Group {
                if let hours = facts.hours { week(hours) }
                if let text = facts.writtenHours { Text(text).font(.look(15)).foregroundStyle(Look.ink) }
            }
            .padding(.leading, 34).padding(.bottom, 10)
            ForEach(facts.contacts, id: \.url) { contact in
                Rectangle().fill(Look.fill).frame(height: 1)
                Button { openURL(contact.url) } label: {
                    HStack(spacing: 10) {
                        Icon(contact.glyph, 19).foregroundStyle(Look.inkSoft).frame(width: 24)
                        Text(contact.text).font(.look(16, .semibold)).foregroundStyle(Look.ink).lineLimit(1).truncationMode(.middle)
                        Spacer(minLength: 8)
                        Icon(.chevron, 16).foregroundStyle(Look.inkFaint)
                    }
                    .frame(height: 46).contentShape(Rectangle())
                }
                .buttonStyle(QuietPress()).accessibilityAddTraits(.isLink)
            }
            if facts.about != nil || facts.article != nil {
                Rectangle().fill(Look.fill).frame(height: 1)
                VStack(alignment: .leading, spacing: 6) {
                    if let about = facts.about { Text(about) }
                    if let article = facts.article {
                        Text(article.text)
                        if let source = URL(string: article.attribution.source_url) {
                            Button("Wikipedia") { openURL(source) }.font(.look(13)).foregroundStyle(Look.inkSoft).buttonStyle(QuietPress()).accessibilityAddTraits(.isLink)
                        }
                    }
                }
                .font(.look(15)).foregroundStyle(Look.ink).fixedSize(horizontal: false, vertical: true).padding(.vertical, 10)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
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
