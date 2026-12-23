import Foundation
import OBCDomain
#if os(iOS)
import SwiftUI
import WebKit
#endif

/// What TrailView opens with.
struct TrailOpening: Equatable {
    /// The route or the ride; it can be empty.
    var line: MeasuredLine
    /// Where the rider wants to stand. Nil shows the whole line from the air.
    var place: Coordinate?
    /// The scale of the map that the rider tapped.
    var metersPerPoint = 1.0
    /// The day of a ride. Nil is today.
    var day: Date?

    /// The value that the page reads when it starts.
    var script: String {
        struct Page: Encodable { let line: [[Double]], at: [Double]?, metresPerPx: Double, date: String? }
        let page = Page(line: line.vertices.map { Self.pair($0.coordinate) }, at: place.map(Self.pair), metresPerPx: metersPerPoint,
                        date: day.map { TrailLight(day: TrailLight.today($0), minute: 0).date })
        return "var opening = \(Self.json(page));"
    }
    static func pair(_ coordinate: Coordinate) -> [Double] { [coordinate.longitude, coordinate.latitude] }
    static func json(_ value: some Encodable) -> String { (try? JSONEncoder().encode(value)).map { String(decoding: $0, as: UTF8.self) } ?? "null" }
}

#if os(iOS)
/// TrailView as the app sees it: what the page says of itself, and what the keys tell the page.
@MainActor @Observable
final class TrailScene {
    enum State: Equatable { case loading, ready, failed(String) }
    struct Labels: Encodable, Equatable { var towns = true, peaks = true, places = false }

    let opening: TrailOpening
    private(set) var state = State.loading
    /// Degrees clockwise from north.
    private(set) var heading = 0.0
    private(set) var credits: [String] = []
    /// The minutes of sunrise and sunset.
    private(set) var daylight: ClosedRange<Int>?
    var light = TrailLight(day: TrailLight.today(), minute: 720) { didSet { if light != oldValue, state == .ready { call("light(\(TrailOpening.json(light)))") } } }
    var labels = Labels() { didSet { tellWhatShows() } }
    var showsRoute = true { didSet { tellWhatShows() } }
    private func tellWhatShows() {
        call("labels({ peaks: '\(labels.peaks ? "rest" : "off")', towns: \(labels.towns), poi: \(labels.places) })")
        call("route(\(showsRoute))")
    }
    @ObservationIgnored fileprivate weak var page: WKWebView?

    init(_ opening: TrailOpening) { self.opening = opening }

    func lookNorth() { call("north()") }
    /// The stick to the right and ahead, and the lever up, each from -1 to 1.
    @ObservationIgnored var stick = CGVector.zero { didSet { push() } }
    @ObservationIgnored var lever = 0.0 { didSet { push() } }
    private func push() { call("push([\(stick.dx), \(stick.dy), \(lever)])") }
    /// Marks a place on the line, or none.
    func mark(_ place: Coordinate?) { call("mark(\(place.map { TrailOpening.json(TrailOpening.pair($0)) } ?? "null"))") }
    func stand(at place: Coordinate) {
        state = .loading
        call("stand(\(TrailOpening.json(TrailOpening.pair(place))))")
    }

    private func call(_ function: String) { page?.evaluateJavaScript("trailView.\(function); null") }

    fileprivate func hear(_ message: [String: Any]) {
        if let heading = message["heading"] as? Double { self.heading = heading }
        if let credits = message["credits"] as? [String] { self.credits = credits }
        if let day = message["daylight"] { daylight = (day as? [Int]).flatMap { $0.count == 2 && $0[0] <= $0[1] ? $0[0]...$0[1] : nil } }
        if let ready = message["ready"], let data = try? JSONSerialization.data(withJSONObject: ready), let light = try? JSONDecoder().decode(TrailLight.self, from: data) {
            self.light = light
            state = .ready
            // A page that had to start again knows nothing of this.
            tellWhatShows()
        }
        if let text = message["failed"] as? String { fail(text) }
    }
    fileprivate func fail(_ text: String) { state = .failed(text) }
    fileprivate func restart() { state = .loading }
}

/// The page of the TrailView engine, which the app carries. Only the data of the land comes from the network.
struct TrailCanvas: UIViewRepresentable {
    let scene: TrailScene

    func makeCoordinator() -> Coordinator { Coordinator(scene: scene) }

    func makeUIView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.userContentController.addUserScript(WKUserScript(source: scene.opening.script, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        configuration.userContentController.add(context.coordinator, name: "trailView")
        let view = WKWebView(frame: .zero, configuration: configuration)
        #if DEBUG
        view.isInspectable = true
        #endif
        view.isOpaque = false
        view.backgroundColor = .clear
        view.scrollView.isScrollEnabled = false
        view.scrollView.pinchGestureRecognizer?.isEnabled = false
        view.scrollView.contentInsetAdjustmentBehavior = .never
        view.navigationDelegate = context.coordinator
        view.accessibilityLabel = "TrailView"
        scene.page = view
        context.coordinator.load()
        return view
    }

    func updateUIView(_ view: WKWebView, context: Context) {}

    static func dismantleUIView(_ view: WKWebView, coordinator: Coordinator) {
        view.configuration.userContentController.removeAllScriptMessageHandlers()
        view.stopLoading()
        // The engine frees its memory with its page.
        view.loadHTMLString("", baseURL: nil)
        coordinator.server.stop()
    }

    final class Coordinator: NSObject, WKNavigationDelegate, WKScriptMessageHandler {
        let scene: TrailScene
        let server = PageServer(folder: Bundle.main.url(forResource: "TrailView", withExtension: nil)!)
        private var starts = 0
        /// The page broke while the app was away, where a new start would break too.
        private var isBroken = false

        init(scene: TrailScene) {
            self.scene = scene
            super.init()
            NotificationCenter.default.addObserver(self, selector: #selector(wake), name: UIApplication.willEnterForegroundNotification, object: nil)
        }
        @objc private func wake() { if isBroken { load() } else { server.start() } }

        func load() {
            (starts, isBroken) = (starts + 1, false)
            server.start { [weak self] in
                Task { @MainActor in self?.scene.page?.load(URLRequest(url: URL(string: PageServer.origin + "/trailview-app.html")!)) }
            }
        }
        /// iOS can end the compiler, the graphics or the page during a first start. What was compiled stays, so a new start gets further.
        private func again(orFail text: String) {
            guard starts < 4 else { return scene.fail(text) }
            scene.restart()
            if UIApplication.shared.applicationState == .background { isBroken = true } else { load() }
        }

        func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
            guard let message = message.body as? [String: Any] else { return }
            withAnimation(.arrive) { if let text = message["broken"] as? String { again(orFail: text) } else { scene.hear(message) } }
        }
        func webView(_ view: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: any Error) {
            again(orFail: "TrailView could not start.")
        }
        /// iOS ends a page that takes too much memory.
        func webViewWebContentProcessDidTerminate(_ view: WKWebView) {
            again(orFail: "TrailView stopped because the iPhone ran out of memory.")
        }
    }
}
#endif
