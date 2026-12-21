#if os(iOS)
import OBCPlanner
import SwiftUI

struct PlaceMatches: View {
    let query: String
    let model: PlannerPreviewModel
    let choose: (PlannerPreviewPlace) -> Void
    @State private var places: [PlannerPreviewPlace] = []
    @State private var message: String?

    var body: some View {
        List(places) { place in
            Button {
                choose(place)
            } label: {
                VStack(alignment: .leading) {
                    Text(place.name).foregroundStyle(OBCTheme.ink)
                    if let note = place.note {
                        Text(note).font(.subheadline).foregroundStyle(OBCTheme.secondary)
                    }
                }
                .frame(minHeight: 44)
            }
        }
        .listStyle(.plain)
        .background(OBCTheme.page)
        .overlay {
            if let message { Text(message).padding() }
            else if places.isEmpty { ProgressView("Searching…") }
        }
        .task(id: query) {
            places = []
            message = nil
            do {
                try await Task.sleep(for: .milliseconds(200))
                let matches = try await model.searchPlaces(PlannerSearchQuery(text: query))
                try Task.checkCancellation()
                places = matches
                if matches.isEmpty { message = "No places found" }
            } catch {
                if !Task.isCancelled { message = error.localizedDescription }
            }
        }
    }
}
#endif
