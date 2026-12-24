import Foundation

/// A question to the search in the words of the web planner.
public struct PlannerQuestion: Sendable {
    /// The body of the request, with the view, the plan, and a sentence or a request.
    public let body: Data
    /// The part of the map that the answer is about: west, south, east, north. An installed map that holds it can answer.
    public let bounds: [Double]
    /// A sentence needs the language model of the service.
    public let isSentence: Bool
    public init(body: Data, bounds: [Double], isSentence: Bool = false) { self.body = body; self.bounds = bounds; self.isSentence = isSentence }
}

/// The answer of the search: places, stretches of the route, or a change of the plan. All distances are in km.
public struct PlannerAnswer: Decodable, Sendable {
    public enum Kind: String, Decodable, Sendable { case places, stretches, change, unresolved }
    public struct Stretch: Decodable, Equatable, Sendable {
        public let from: Double
        public let to: Double
        public let label: String
        /// In metres, for a climb.
        public var ascent: Double?
        /// The average of a climb or a descent, in percent.
        public var gradient: Double?
    }
    public struct Point: Decodable, Sendable {
        public let coordinate: [Double]
        public let label: String
        public let source: String?
        public let kind: String?
    }
    public struct Change: Decodable, Sendable {
        public let op: String
        public let id: String?
        public let point: Point?
        public let points: [Point]?
    }
    public let type: Kind?
    public let results: [PlannerPlace]?
    public let stretches: [Stretch]?
    public let changes: [Change]?
    public let description: String?
    /// The part of the map or of the route that was searched, such as "Along the route".
    public let area: String?
    public let hasMore: Bool?
    public let note: String?
    public let notice: String?
    /// `location` when the question needs the position of the rider.
    public let code: String?
    /// The answer as it came, for the script that reads its request.
    public private(set) var text = ""

    public init(json text: String) throws {
        self = try JSONDecoder().decode(Self.self, from: Data(text.utf8))
        self.text = text
    }

    private enum CodingKeys: CodingKey { case type, results, stretches, changes, description, area, hasMore, note, notice, code }
}
