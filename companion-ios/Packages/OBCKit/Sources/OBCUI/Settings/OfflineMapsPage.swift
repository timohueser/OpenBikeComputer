#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// The maps that work without a signal. Without one, the page starts with the choice of an area.
struct OfflineMapsPage: View {
    let maps: OfflineMaps
    let source: any PlannerDataSource
    let stills: RouteStills
    let close: () -> Void
    @State private var isChoosing: Bool
    private let isFirst: Bool

    init(maps: OfflineMaps, source: any PlannerDataSource, stills: RouteStills, close: @escaping () -> Void) {
        self.maps = maps; self.source = source; self.stills = stills; self.close = close
        isFirst = maps.maps.isEmpty && maps.next == nil
        _isChoosing = State(initialValue: isFirst)
    }

    var body: some View {
        ZStack {
            list.offset(x: isChoosing ? -14 : 0).unread(isChoosing)
            if isChoosing {
                OfflineAreaPage(title: isFirst ? "Offline maps" : "Add an area", maps: maps, source: source, close: isFirst ? close : back, done: back)
                    .transition(.page).zIndex(1)
            }
        }
    }
    private func back() { withAnimation(.page) { isChoosing = false } }

    private var list: some View {
        VStack(spacing: 0) {
            PageBar(title: "Offline maps", back: close)
            ScrollView {
                VStack(alignment: .leading, spacing: 18) {
                    RowSheet {
                        if let next = maps.next { NextRow(map: next, maps: maps, stills: stills).transition(.opacity) }
                        ForEach(maps.maps) { map in
                            Row {
                                AreaStill(map: map, stills: stills)
                                RowText(title: map.name, words: map.installedBytes.size)
                                RemoveKey(label: "Remove \(map.name)", asks: true) { withAnimation(.arrive) { maps.remove(map) } }.disabled(maps.isBusy).opacity(maps.isBusy ? 0.35 : 1)
                            }
                            .transition(.opacity)
                        }
                        if maps.maps.isEmpty, maps.next == nil { Row { RowText(title: "No maps yet") } }
                    }
                    .animation(.arrive, value: maps.maps).animation(.arrive, value: maps.next)
                    Button { withAnimation(.page) { isChoosing = true } } label: { Text("Add an area").font(.look(17, .bold)).frame(maxWidth: .infinity).frame(height: 50) }
                        .buttonStyle(.key(.amber)).disabled(maps.next != nil)
                    Text("In these areas the map, the search and the planner work without a signal.\(maps.free.map { " \($0.size) are free on this iPhone." } ?? "")")
                        .font(.look(14)).foregroundStyle(Look.inkSoft).fixedSize(horizontal: false, vertical: true)
                }
                .padding(.horizontal, Look.edge).padding(.vertical, 16)
            }
        }
        .background { Look.parchment }.pullsBack(close)
    }
}

/// The map on its way.
private struct NextRow: View {
    let map: OfflineMap
    let maps: OfflineMaps
    let stills: RouteStills
    @Environment(\.isOnline) private var isOnline

    var body: some View {
        Row {
            AreaStill(map: map, stills: stills)
            VStack(alignment: .leading, spacing: 8) {
                RowText(title: map.name, words: words, isDanger: key?.isRepair == true)
                if let key { RowKey(name: key.name, action: key.action).transition(.opacity) }
            }
            .padding(.vertical, key == nil ? 0 : 4)
            RemoveKey(label: "Stop", glyph: .close) { withAnimation(.arrive) { maps.stop() } }
        }
        .overlay(alignment: .bottomLeading) { if case .going(.loading(let part)) = maps.state { ProgressLine(part: part) } }
        .animation(.arrive, value: key?.name)
    }

    private var words: String {
        switch maps.state {
        case .going(.loading(let part)): "\(Int(part * 100))% of \(map.installedBytes.size)"
        case .going(.waiting): isOnline ? "Waits for Wi-Fi" : "Waits for a signal"
        case .going(.finishing): "Almost there"
        case .failed(let words): words
        }
    }
    private var key: (name: String, isRepair: Bool, action: () -> Void)? {
        switch maps.state {
        case .going(.waiting) where isOnline: ("Use mobile data", false, maps.useMobileData)
        case .failed: ("Try again", true, maps.tryAgain)
        default: nil
        }
    }
}

/// The land of a map.
private struct AreaStill: View {
    let map: OfflineMap
    let stills: RouteStills
    var body: some View {
        // Two single points draw no line, and the picture shows both.
        RouteStill(pieces: map.bounds.corners.map { [$0] }, look: .card, stills: stills).frame(width: 84, height: 64).framed().accessibilityHidden(true)
    }
}

/// The rider moves the map under a frame. What is in the frame comes to the phone.
private struct OfflineAreaPage: View {
    let title: String
    let maps: OfflineMaps
    let source: any PlannerDataSource
    let close: () -> Void
    let done: () -> Void
    @State private var map = PlannerMapHandle()
    @State private var land: OfflineCoverage?
    @State private var hasFailed = false
    @State private var panel: CGFloat = 140
    @State private var fits = 0
    /// The part of the land that is in the frame.
    @State private var area: [Double]?
    @State private var tries = 0
    @State private var name = ""
    @State private var quote: OfflineDownloadQuote?
    @State private var isAsking = true
    @State private var problem: String?
    @Environment(\.isOnline) private var isOnline

    private struct Wanted: Hashable { let area: [Double]?; let tries: Int }
    /// One of the maps on the phone holds the whole area.
    private var isOwn: Bool { area.map { area in maps.maps.contains { $0.contains(area) } } ?? false }
    private var insets: UIEdgeInsets { UIEdgeInsets(top: 20, left: 20, bottom: panel + 32, right: 20) }

    var body: some View {
        VStack(spacing: 0) {
            PageBar(title: title, back: close)
            if land != nil {
                canvas
            } else if hasFailed {
                Empty(title: "This needs a signal", words: "Download a map once, and it works everywhere after that.") {
                    Button { hasFailed = false; tries += 1 } label: { Text("Try again").font(.look(16, .bold)).padding(.horizontal, 20).frame(height: 44) }.buttonStyle(.key())
                }
            } else { Look.tint.frame(maxHeight: .infinity) }
        }
        .background { Look.parchment }
        .task(id: tries) {
            guard land == nil else { return }
            do { land = try await maps.coverage(); fits += 1 } catch { hasFailed = !Task.isCancelled }
        }
    }

    private var canvas: some View {
        MapCanvas(coordinates: [], pins: [], selectedID: nil, cursor: nil, topInset: insets.top, bottomInset: insets.bottom, fitRevision: fits, onSelect: { _ in }, onMapPoint: { _ in },
                  source: source, isOnline: isOnline, hiddenCategories: Set(PlaceCategory.allCases),
                  strokes: maps.maps.map { MapStroke(coordinates: $0.ring, color: Look.inkSoft, isCased: false, width: 1.6) }, focus: land?.bounds.corners, handle: map)
            .overlay { AreaFrame(insets: insets, land: land?.bounds, own: maps.maps, map: map) }
            .overlay(alignment: .bottom) { offer.onGeometryChange(for: CGFloat.self) { $0.size.height } action: { panel = $0 }.padding(12) }
            .clipped()
            .onAppear {
                map.map?.isRotateEnabled = false
                map.onRest = look
            }
            .onChange(of: panel) { look() }
            .task(id: Wanted(area: area, tries: tries)) { await ask() }
    }

    private var offer: some View {
        VStack(spacing: 12) {
            HStack(alignment: .firstTextBaseline, spacing: 12) {
                Text(problem ?? (area == nil ? "There is no map here yet" : isOwn ? "Already on this iPhone" : name)).font(.look(problem == nil ? 19 : 16, problem == nil ? .bold : .semibold))
                    .foregroundStyle(problem == nil ? Look.ink : Look.danger).lineLimit(2).minimumScaleFactor(0.8).frame(maxWidth: .infinity, minHeight: 28, alignment: .leading)
                if problem == nil, area != nil, !isOwn { Text(quote.map { $0.map.installedBytes.size } ?? "").font(.figures(17)).foregroundStyle(Look.ink).contentTransition(.numericText()) }
            }
            .opacity(isAsking ? 0.4 : 1).animation(.arrive, value: isAsking)
            if problem != nil, quote == nil {
                key("Try again", .plain) { tries += 1 }
            } else {
                key("Download", .amber) { if let quote { maps.get(quote.named(name)); done() } }.disabled(isAsking || quote == nil || problem != nil)
            }
        }
        .padding(14).floatPanel()
    }
    private func key(_ name: String, _ tone: KeyStyle.Tone, action: @escaping () -> Void) -> some View {
        Button(action: action) { Text(name).font(.look(17, .bold)).frame(maxWidth: .infinity).frame(height: 50) }.buttonStyle(.key(tone))
    }

    /// The map came to rest, so the frame has its area.
    private func look() {
        guard let land, let view = map.view(inside: insets) else { return }
        area = land.part(of: view)
    }
    private func ask() async {
        problem = nil
        guard let area, let land, !isOwn else { quote = nil; isAsking = false; return }
        isAsking = true
        guard (try? await Task.sleep(for: .milliseconds(250))) != nil else { return }
        do {
            let answer = try await maps.quote(area)
            guard !Task.isCancelled else { return }
            quote = answer
            name = area == land.bounds ? answer.map.name : map.label(in: area).map { "Around \($0)" } ?? "Map area"
            if let free = maps.free, free < answer.requiredBytes { problem = OfflineMaps.words(OfflineMapFailure.notEnoughSpace(required: answer.requiredBytes, available: free)) }
        } catch {
            guard !Task.isCancelled else { return }
            quote = nil
            problem = error as? PlannerFailure == .invalidData ? "These maps do not fit this version of the app." : OfflineMaps.words(error)
        }
        isAsking = false
    }
}

/// Lights the part of the map that comes to the phone. The frame stays, and gives way only where the land with maps ends.
private struct AreaFrame: View {
    let insets: UIEdgeInsets
    let land: [Double]?
    let own: [OfflineMap]
    let map: PlannerMapHandle

    var body: some View {
        GeometryReader { area in
            let all = CGRect(origin: .zero, size: area.size), lit = lit(all)
            ForEach(own) { own in
                if let rect = map.rect(of: own.bounds), rect.width > 100, rect.height > 32 {
                    Text("On this iPhone").font(.look(12, .semibold)).foregroundStyle(Look.ink).padding(.horizontal, 5).frame(height: 22).background { Look.panel }.offset(x: rect.minX, y: rect.minY)
                }
            }
            Path { path in
                path.addRect(all)
                if let lit { path.addRoundedRect(in: lit, cornerSize: CGSize(width: Look.radius, height: Look.radius)) }
            }
            .fill(Color.black.opacity(0.34), style: FillStyle(eoFill: true))
            if let lit { RoundedRectangle(cornerRadius: Look.radius).strokeBorder(Look.ink, lineWidth: 2).frame(width: lit.width, height: lit.height).offset(x: lit.minX, y: lit.minY) }
        }
        .allowsHitTesting(false).accessibilityHidden(true)
    }
    private func lit(_ all: CGRect) -> CGRect? {
        _ = map.moves
        guard let land, let rect = map.rect(of: land) else { return nil }
        let lit = all.inset(by: insets).intersection(rect)
        return lit.width > 12 && lit.height > 12 ? lit : nil
    }
}

private extension [Double] {
    var corners: [Coordinate] { [Coordinate(latitude: self[1], longitude: self[0]), Coordinate(latitude: self[3], longitude: self[2])] }
}
private extension OfflineMap {
    /// Its edge as one closed line.
    var ring: [Coordinate] { [(0, 1), (2, 1), (2, 3), (0, 3), (0, 1)].map { Coordinate(latitude: bounds[$0.1], longitude: bounds[$0.0]) } }
}
#endif
