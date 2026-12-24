import Foundation
import JavaScriptCore
import OBCPlanner

/// Rules of the web planner that the app runs as they are (`WebAssets/prepare.mjs`). A function takes one value and gives one back.
final class WebScript {
    private let function: JSValue

    /// `part` is the name of a script in `WebAssets`.
    init(_ part: String) throws {
        guard let context = JSContext(), let url = Bundle.module.url(forResource: "rules", withExtension: "js", subdirectory: "Map") else { throw PlannerFailure.invalidData }
        context.evaluateScript(try String(contentsOf: url, encoding: .utf8))
        guard let function = context.evaluateScript("(name, input) => JSON.stringify(WebRules.\(part)()[name](JSON.parse(input)) ?? null)"), function.isObject else { throw PlannerFailure.invalidData }
        self.function = function
    }

    func call<Answer: Decodable>(_ name: String, json: Data) throws -> Answer {
        guard let answer = function.call(withArguments: [name, String(decoding: json, as: UTF8.self)]), answer.isString else { throw PlannerFailure.invalidData }
        return try JSONDecoder().decode(Answer.self, from: Data(answer.toString().utf8))
    }
    func call<Answer: Decodable>(_ name: String, _ input: some Encodable) throws -> Answer { try call(name, json: JSONEncoder().encode(input)) }
}
