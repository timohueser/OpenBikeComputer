import Foundation
import JavaScriptCore
import OBCDomain
import OBCPlanner

/// The three slots of a search in words, with the choices of each.
struct SearchBar: Decodable, Equatable, Sendable {
    /// One choice, and the slots after a tap on it.
    struct Choice: Decodable, Equatable, Identifiable, Sendable {
        let label: String
        var icon: String?
        var category: String?
        let slots: String
        let isOn: Bool
        /// A kind under the chosen one, such as "Bakery" under "Food".
        var isUnder: Bool?
        var id: String { label }
    }
    struct Choices: Decodable, Equatable, Sendable { var find: [Choice] = [], `where`: [Choice] = [], when: [Choice] = [] }

    /// Nil while there is nothing to find.
    var request: String?
    var isEmpty = true
    var usesView = true
    var usesRoute = false
    var find = "", `where` = "", when = ""
    /// What the rider asked to do with a place: `route`, `add_point` or `end_day`.
    var act: String?
    var choices = Choices()
    /// A name has no area and no time to choose.
    var isName: Bool { request != nil && choices.where.isEmpty }
}

/// The plan as a search needs it.
struct SearchPlan: Sendable {
    struct Point: Encodable, Sendable { let id, label: String; let coordinate: [Double]; let kind: String }
    var isHiking = false
    var path: PlannedPath?
    /// The shares of the route at which its days end.
    var ends: [Double] = []
    var points: [Point] = []
}

/// The search rules of the web planner, as its own script (`WebAssets/search.ts`). Only the script reads the texts of slots,
/// requests and answers.
actor SearchWords {
    static let noSlots = "{}"
    struct Took: Decodable { let slots: String?; let again: Bool?; let isUnknown: Bool?; let notice: String? }
    /// `isPart` when the place is only the end of a sentence, such as "water near Sar".
    struct Suggestion: Decodable { let body: String; let isPart: Bool }
    struct Completion: Decodable { let text: String; let slots: String }
    private var script: JSValue?
    /// The line that the script holds.
    private var line: [RoutePoint] = []

    func bar(slots: String, days: Int) throws -> SearchBar {
        struct Input: Encodable { let slots: String; let days: Int }
        return try call("bar", Input(slots: slots, days: days))
    }
    /// The slots after a text of areas and times alone. Nil for a sentence that needs the language model.
    func read(_ text: String, slots: String) throws -> String? {
        try call("read", ["text": text, "slots": slots])
    }
    /// The slots after the language model read `text`. None for a change of the plan that they cannot hold.
    func took(_ text: String, slots: String, answer: String, days: Int) throws -> Took {
        struct Input: Encodable { let text, slots, answer: String; let days: Int }
        return try call("took", Input(text: text, slots: slots, answer: answer, days: days))
    }
    /// The question for suggestions. Nil while `text` cannot be the name of a place.
    func suggestion(for text: String, view: [Double]) throws -> Suggestion? {
        struct Input: Encodable { let text: String; let view: [Double] }
        return try call("suggestion", Input(text: text, view: view))
    }
    /// A text such as "water near Sar" with the name of `place`. Nil when the place is all that the rider looks for.
    func complete(_ text: String, slots: String, with place: PlannerPlace) throws -> Completion? {
        struct Place: Encodable { let name, source: String; let precision: String?; let lon, lat: Double }
        struct Input: Encodable { let text, slots: String; let place: Place }
        return try call("complete", Input(text: text, slots: slots, place: .init(name: place.name, source: place.source, precision: place.precision, lon: place.lon, lat: place.lat)))
    }

    /// The body of a question: `text` for the language model, or a request.
    func body(text: String, request: String?, view: [Double], here: Coordinate?, plan: SearchPlan) throws -> Data {
        let points = plan.path?.points ?? []
        if points != line {
            struct Route: Encodable { let coordinates: [[Double]]; let elevation: [Double?]; let elapsed: [Double]; let surfaces: [String] }
            let route = plan.path.map { path in
                Route(coordinates: points.map { [$0.coordinate.longitude, $0.coordinate.latitude] }, elevation: points.map(\.elevationMeters),
                      elapsed: path.elapsed, surfaces: path.surfaces.map(\.rawValue))
            }
            let _: Bool? = try call("setRoute", route)
            line = points
        }
        struct Input: Encodable {
            let text: String; let request: String?; let view: [Double]; let here: [Double]?; let hiking: Bool; let ends: [Double]; let points: [SearchPlan.Point]
        }
        let body: String = try call("body", Input(text: text, request: request, view: view, here: here.map { [$0.longitude, $0.latitude] },
                                                  hiking: plan.isHiking, ends: plan.ends, points: plan.points))
        return Data(body.utf8)
    }

    private func call<Answer: Decodable>(_ name: String, _ input: some Encodable) throws -> Answer {
        if script == nil {
            guard let context = JSContext(), let url = Bundle.module.url(forResource: "search", withExtension: "js", subdirectory: "Map") else { throw PlannerFailure.invalidData }
            context.evaluateScript(try String(contentsOf: url, encoding: .utf8))
            script = context.evaluateScript("(name, input) => JSON.stringify(PlannerWords[name](JSON.parse(input)) ?? null)")
        }
        let input = String(decoding: try JSONEncoder().encode(input), as: UTF8.self)
        guard let answer = script?.call(withArguments: [name, input]), answer.isString else { throw PlannerFailure.invalidData }
        return try JSONDecoder().decode(Answer.self, from: Data(answer.toString().utf8))
    }
}
