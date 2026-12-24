import Foundation
import OBCDomain
import OBCPlanner

/// A choice of a search, with the search after a tap on it.
struct ExploreChoice: Decodable, Equatable, Identifiable, Sendable {
    let label: String
    let icon: String?
    let search: String
    let isOn: Bool
    /// How many routes it leaves.
    let count: Int?
    var id: String { label }
}

struct ExploreChoices: Decodable, Equatable, Sendable {
    static let none = Self(chosen: [], lengths: [], climbs: [], grades: [], shapes: [], wishes: [])
    var chosen, lengths, climbs, grades, shapes, wishes: [ExploreChoice]
}

/// The Explore page of the web planner as its own script (`WebAssets/explore.ts`). It holds the routes of the catalog; only it
/// reads the text of a search.
actor ExploreWords {
    struct Ask: Encodable, Hashable, Sendable {
        var search: String
        /// The day in the order of ISO, for the snow.
        var today: String
        var here: [Double]?
        var sort: String?
        var collection: String?
        /// Finds the routes of this name, whatever the search says.
        var name: String?
        var text: String?
    }
    struct Shelves: Decodable, Equatable, Sendable { var count = 0; var shelves: [ExploreShelf] = [] }
    struct Typed: Decodable, Equatable, Sendable {
        let search: String
        /// What was understood, and what was not.
        let words, unknown: [String]
        let count: Int
        let choices: [ExploreChoice]
        let routes: [SignedCard]
        let trails: [TrailCard]
    }
    struct Line: Decodable, Equatable, Sendable { let id: Int; let line: [[Double]] }
    /// The line as the catalog writes it, and the first of its cells.
    struct Steps: Decodable, Equatable, Sendable { let steps: [Int]; let cell: String }

    private var script: WebScript?
    private var release: String?
    private var files: Set<String> = []

    /// Takes the files that it does not have yet. A new release starts afresh.
    func add(_ part: RouteCatalog.Part, isMiles: Bool) throws {
        if release != part.release.id { script = nil; files = []; release = part.release.id }
        for file in part.files where files.insert(file.name).inserted { let _: Bool? = try call { try $0.call("add", json: file.json) } }
        let _: Bool? = try call { try $0.call("units", isMiles ? "mi" : "km") }
    }
    func opening(_ bike: RouteActivity, today: String) throws -> String { try call { try $0.call("opening", ["bike": bike.rawValue, "today": today]) } }
    func shelves(_ ask: Ask) throws -> Shelves { try call { try $0.call("shelves", ask) } }
    func list(_ ask: Ask) throws -> [SignedCard] { try call { try $0.call("list", ask) } }
    func lines(_ ask: Ask) throws -> [Line] { try call { try $0.call("lines", ask) } }
    func choices(_ ask: Ask) throws -> ExploreChoices { try call { try $0.call("choices", ask) } }
    func typed(_ ask: Ask) throws -> Typed { try call { try $0.call("typed", ask) } }
    func picks(_ bike: RouteActivity, today: String, here: [Double]?) throws -> [SignedCard] {
        struct Input: Encodable { let bike, today: String; let here: [Double]? }
        return try call { try $0.call("picks", Input(bike: bike.rawValue, today: today, here: here)) }
    }
    func trails(_ bike: RouteActivity) throws -> [TrailCard] { try call { try $0.call("trailList", bike.rawValue) } }
    /// A stage of a trail has no shape of its own.
    func page(_ id: SignedCard.ID, today: String) throws -> SignedPage? {
        struct Input: Encodable { let id: Int; let shape: String?; let today: String }
        return try call { try $0.call("page", Input(id: id.route, shape: id.shape, today: today)) }
    }
    func line(_ id: Int) throws -> Steps? { try call { try $0.call("line", id) } }
    /// The stages of the trail that the catalog holds.
    func way(_ page: TrailPage) throws -> TrailWay {
        struct Input: Encodable { let id: Int; let backwards: Bool }
        return TrailWay(page, ways: try page.stages.map { stage in stage.isMissing ? nil : try call { try $0.call("stage", Input(id: stage.id, backwards: stage.isBackwards)) } })
    }
    /// `file` is that of the whole trail.
    func trailPage(_ file: Data) throws -> TrailPage? {
        try call { try $0.call("trailFile", json: file) }
    }

    private func call<Answer>(_ body: (WebScript) throws -> Answer) throws -> Answer {
        let script = try script ?? WebScript("explore")
        self.script = script
        return try body(script)
    }
}
