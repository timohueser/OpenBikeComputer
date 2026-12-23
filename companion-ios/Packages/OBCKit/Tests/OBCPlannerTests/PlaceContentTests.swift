import Foundation
import Testing
@testable import OBCPlanner

@Suite("Shared planner place content")
struct PlaceContentTests {
}

private final class ContentPhotoHTTP: URLProtocol, @unchecked Sendable {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func startLoading() {
        let body = Data(#"""
        {"query":{"pages":[{"pageid":7,"lastrevid":42,"title":"File:Image.jpg","imageinfo":[
          {"timestamp":"2026-01-01T00:00:00Z","sha1":"abc","thumburl":"https://thumb.wikimedia.org/wikipedia/commons/thumb/a/ab/Image.jpg/500px-Image.jpg?utm_source=commons.wikimedia.org"}]}]}}
        """#.utf8)
        client?.urlProtocol(self, didReceive: HTTPURLResponse(url: request.url!, statusCode: 200, httpVersion: nil, headerFields: nil)!, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: body)
        client?.urlProtocolDidFinishLoading(self)
    }
    override func stopLoading() { }
}
