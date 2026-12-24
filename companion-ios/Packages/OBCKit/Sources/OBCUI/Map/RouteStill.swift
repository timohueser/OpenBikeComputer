#if os(iOS)
import CryptoKit
import MapLibre
import OBCDomain
import OBCPlanner
import OBCTransport
import SwiftUI

/// Makes the pictures of routes on the map. They stay on disk, so a page shows them at once.
@MainActor final class RouteStills {
    private let source: any PlannerDataSource
    private let folder = URL.cachesDirectory.appending(path: "RouteStills")
    /// The pictures that were shown, so the next page has them in its first frame.
    private let shown = NSCache<NSString, UIImage>()
    /// The pictures that are being made. A second page waits for the same one.
    private var making: [String: Task<UIImage?, Never>] = [:]
    /// Few are made at once, the one that a page asked for last first.
    private var turns = 3
    private var waiting: [(id: UUID, go: CheckedContinuation<Bool, Never>)] = []

    init(source: any PlannerDataSource) { self.source = source }

    /// The name of a picture: the same line at the same place in the same size has the same one.
    static func name(_ pieces: [[Coordinate]], _ look: StillLook, _ insets: EdgeInsets, _ size: CGSize, dark: Bool) -> String {
        var hash = SHA256()
        for line in pieces { for at in line { withUnsafeBytes(of: (at.latitude, at.longitude)) { hash.update(bufferPointer: $0) } }; hash.update(data: [0]) }
        withUnsafeBytes(of: insets) { hash.update(bufferPointer: $0) }
        return hash.finalize().prefix(10).map { String(format: "%02x", $0) }.joined() + "-\(look.rawValue)-\(Int(size.width))x\(Int(size.height))\(dark ? "-dark" : "")"
    }

    func shown(_ name: String) -> UIImage? { shown.object(forKey: name as NSString) }
    func show(_ name: String, _ image: UIImage) { shown.setObject(image, forKey: name as NSString) }

    func kept(_ name: String) async -> UIImage? {
        let file = folder.appending(path: name + ".jpg")
        return await Task.detached { UIImage(contentsOfFile: file.path)?.preparingForDisplay() }.value
    }

    /// Nil without a signal and without an installed map.
    func make(_ name: String, pieces: [[Coordinate]], look: StillLook, insets: EdgeInsets, size: CGSize, dark: Bool, online: Bool) async -> UIImage? {
        if let task = making[name] { return await task.value }
        guard await turn() else { return nil }
        defer { if let next = waiting.popLast() { next.go.resume(returning: true) } else { turns += 1 } }
        if let known = shown(name) { return known }
        let task = Task { await picture(name, pieces: pieces, look: look, insets: insets, size: size, dark: dark, online: online) }
        making[name] = task
        defer { making[name] = nil }
        return await task.value
    }

    /// False when nobody waits for the picture any more.
    private func turn() async -> Bool {
        if turns > 0 { turns -= 1; return true }
        let id = UUID()
        return await withTaskCancellationHandler {
            await withCheckedContinuation { waiting.append((id, $0)) }
        } onCancel: {
            Task { @MainActor in if let at = self.waiting.firstIndex(where: { $0.id == id }) { self.waiting.remove(at: at).go.resume(returning: false) } }
        }
    }

    private func picture(_ name: String, pieces: [[Coordinate]], look: StillLook, insets: EdgeInsets, size: CGSize, dark: Bool, online: Bool) async -> UIImage? {
        let line = pieces.flatMap { $0 }, lats = line.map(\.latitude), lons = line.map(\.longitude)
        let bounds = line.isEmpty ? nil : [lons.min()!, lats.min()!, lons.max()!, lats.max()!]
        guard let release = try? await source.mapRelease(bounds: bounds, allowNetwork: online),
              let style = try? MapStyle.url(release: release, dark: dark, still: true) else { return nil }
        // With no line the picture shows the land of the release.
        let area = release.bounds, middle = Coordinate(latitude: (area[1] + area[3]) / 2, longitude: (area[0] + area[2]) / 2)
        let full = CGSize(width: size.width * look.shrink, height: size.height * look.shrink)
        guard let frame = MapFrame(line.isEmpty ? [middle] : line, size: full, insets: insets) else { return nil }
        let camera = MLNMapCamera()
        camera.centerCoordinate = MapGeometry.clLocation(frame.center)
        let options = MLNMapSnapshotOptions(styleURL: style, camera: camera, size: full)
        options.zoomLevel = line.isEmpty ? 9 : frame.zoom
        options.scale = UIScreen.main.scale / look.shrink
        options.showsLogo = false; options.showsAttribution = false
        let maker = MLNMapSnapshotter(options: options)
        let picture: UIImage? = await withCheckedContinuation { done in
            maker.start { map, _ in done.resume(returning: map.map { Self.draw(pieces, on: $0, dark: dark) }) }
        }
        // A snapshotter stops when nothing holds it.
        withExtendedLifetime(maker) {}
        guard let picture else { return nil }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? picture.jpegData(compressionQuality: 0.86)?.write(to: folder.appending(path: name + ".jpg"), options: .atomic)
        return picture
    }

    private nonisolated static func draw(_ pieces: [[Coordinate]], on map: MLNMapSnapshot, dark: Bool) -> UIImage {
        let traits = UITraitCollection(userInterfaceStyle: dark ? .dark : .light)
        let format = UIGraphicsImageRendererFormat()
        format.scale = map.image.scale; format.opaque = true
        return UIGraphicsImageRenderer(size: map.image.size, format: format).image { context in
            map.image.draw(at: .zero)
            let path = CGMutablePath()
            for line in pieces where line.count > 1 { path.addLines(between: line.map { map.point(for: MapGeometry.clLocation($0)) }) }
            guard !path.isEmpty else { return }
            for (width, color) in [(MapStroke.width + 3.6, UIColor(Look.panel)), (MapStroke.width, UIColor(Look.route))] {
                context.cgContext.addPath(path)
                context.cgContext.setLineWidth(width); context.cgContext.setLineCap(.round); context.cgContext.setLineJoin(.round)
                context.cgContext.setStrokeColor(color.resolvedColor(with: traits).cgColor); context.cgContext.strokePath()
            }
        }
    }
}

/// A route on the map as a picture. It comes in whole; before the first one is made, the bare line stands in its place.
struct RouteStill: View {
    /// No line goes over the gap between two pieces.
    let pieces: [[Coordinate]]
    let look: StillLook
    /// The name that stands over the picture.
    let name: String
    /// The place of the marker in the profile of the page.
    let mark: Coordinate?
    let stills: RouteStills
    @Environment(\.isOnline) private var isOnline
    @Environment(\.colorScheme) private var scheme
    @State private var picture: (name: String, image: UIImage)?
    @State private var isBare = false

    private struct Wanted: Hashable { let name: String; let isOnline: Bool }

    init(pieces: [[Coordinate]], look: StillLook, name: String = "", mark: Coordinate? = nil, stills: RouteStills) {
        self.pieces = pieces; self.look = look; self.name = name; self.mark = mark; self.stills = stills
    }
    init(line: [Coordinate], look: StillLook, stills: RouteStills) { self.init(pieces: [line], look: look, stills: stills) }

    var body: some View {
        GeometryReader { area in
            let insets = look.insets(for: pieces.flatMap { $0 }, isLong: isLong(in: area.size.width), in: area.size)
            let wanted = Wanted(name: RouteStills.name(pieces, look, insets, area.size, dark: scheme == .dark), isOnline: isOnline)
            ZStack {
                Look.tint
                if let picture = picture ?? stills.shown(wanted.name).map({ (wanted.name, $0) }) {
                    Image(uiImage: picture.image).resizable().scaledToFill().frame(width: area.size.width, height: area.size.height).clipped()
                        .id(picture.name).transition(.opacity)
                } else if isBare {
                    BareLine(pieces: pieces, insets: insets, shrink: look.shrink).transition(.opacity)
                }
            }
            .preference(key: MarkedPlace.self, value: mark.flatMap { mark in MapFrame(pieces.flatMap { $0 }, size: area.size, insets: insets)?.point(mark, in: area.size) })
            .task(id: wanted) {
                guard area.size.width > 0, area.size.height > 0, picture?.name != wanted.name else { return }
                var image = stills.shown(wanted.name)
                if image == nil { image = await stills.kept(wanted.name) }
                if image == nil {
                    withAnimation(.arrive) { isBare = true }
                    image = await stills.make(wanted.name, pieces: pieces, look: look, insets: insets, size: area.size, dark: scheme == .dark, online: isOnline)
                }
                guard let image, !Task.isCancelled else { return }
                stills.show(wanted.name, image)
                withAnimation(.arrive) { picture = (wanted.name, image) }
            }
        }
        .accessibilityHidden(true)
    }

    /// The name takes two lines, beside its pencil.
    private func isLong(in width: CGFloat) -> Bool {
        look != .card && (name as NSString).size(withAttributes: [.font: Look.wordFont(31, .bold)]).width > width - 2 * Look.edge - (look == .page ? 48 : 0)
    }
}

/// The picture of a card. All pages use this one size, so the map of a route is drawn once.
struct CardStill: View {
    let pieces: [[Coordinate]]
    let stills: RouteStills
    /// A smaller place shows the same picture smaller.
    var height = RouteStill.card.height

    var body: some View {
        let size = RouteStill.card, scale = height / size.height
        RouteStill(pieces: pieces, look: .card, stills: stills).frame(width: size.width, height: size.height)
            .scaleEffect(scale).frame(width: size.width * scale, height: height)
    }
}
extension RouteStill {
    /// Two cards in the width of the screen.
    static let card = { let width = UIScreen.main.bounds.width - 3 * Look.edge; return CGSize(width: (width / 2).rounded(.down), height: (width / 3).rounded()) }()
}

/// The line of a route with no map behind it.
private struct BareLine: View {
    let pieces: [[Coordinate]]
    let insets: EdgeInsets
    let shrink: CGFloat

    var body: some View {
        Canvas { context, size in
            let across = cos((pieces.first?.first?.latitude ?? 0) * .pi / 180)
            let lines = pieces.map { $0.map { CGPoint(x: $0.longitude * across, y: -$0.latitude) } }, points = lines.flatMap { $0 }
            guard let left = points.map(\.x).min(), let right = points.map(\.x).max(), let top = points.map(\.y).min(), let bottom = points.map(\.y).max() else { return }
            let box = CGRect(x: insets.leading / shrink, y: insets.top / shrink, width: max(20, size.width - (insets.leading + insets.trailing) / shrink),
                             height: max(20, size.height - (insets.top + insets.bottom) / shrink))
            let scale = min(box.width / max(right - left, 1e-6), box.height / max(bottom - top, 1e-6))
            var path = Path()
            for line in lines { path.addLines(line.map { CGPoint(x: box.midX + ($0.x - (left + right) / 2) * scale, y: box.midY + ($0.y - (top + bottom) / 2) * scale) }) }
            context.stroke(path, with: .color(Look.route), style: StrokeStyle(lineWidth: MapStroke.width / shrink, lineCap: .round, lineJoin: .round))
        }
    }
}
#endif
