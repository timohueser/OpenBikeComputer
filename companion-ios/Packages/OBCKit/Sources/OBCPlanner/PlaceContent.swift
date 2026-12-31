import Foundation

public struct PlaceContent: Decodable, Equatable, Sendable {
    public struct Attribution: Decodable, Equatable, Sendable {
        public let source_url: String
    }
    public struct Variant: Decodable, Equatable, Sendable {
        public let language: String
        public let text: String
        public let attribution: Attribution
    }
    public let default_language: String
    public let variants: [Variant]
    public var article: Variant? {
        variants.first { $0.language == "en" } ?? variants.first { $0.language == default_language }
    }
}
