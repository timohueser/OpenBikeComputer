import Foundation
import OBCDomain
import OBCUI
import Observation

@MainActor @Observable
final class Drafts {
    struct Entry: Identifiable, Hashable {
        var id = UUID()
        let model: PlannerPreviewModel

        static func == (lhs: Self, rhs: Self) -> Bool { lhs.id == rhs.id }
        func hash(into hasher: inout Hasher) { hasher.combine(id) }
    }

    private struct Saved: Codable {
        let id: UUID
        let plan: PlannerPlan
    }

    private let file = URL.applicationSupportDirectory.appending(path: "plans.json")
    private(set) var items: [Entry] = []
    private(set) var loadError: String?
    private(set) var writeError: String?

    init() {
        guard FileManager.default.fileExists(atPath: file.path) else { return }
        do {
            let saved = try JSONDecoder().decode([Saved].self, from: Data(contentsOf: file))
            items = saved.map { Entry(id: $0.id, model: PlannerPreviewModel(plan: $0.plan)) }
        } catch { loadError = error.localizedDescription }
    }

    func keep(_ entry: Entry) {
        guard loadError == nil else { return }
        items.removeAll { $0.id == entry.id }
        if entry.model.start != nil { items.insert(entry, at: 0) }
        do {
            let saved = items.map { Saved(id: $0.id, plan: $0.model.exportPlan()) }
            try FileManager.default.createDirectory(at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
            try JSONEncoder().encode(saved).write(to: file, options: .atomic)
            writeError = nil
        } catch { writeError = error.localizedDescription }
    }
}
