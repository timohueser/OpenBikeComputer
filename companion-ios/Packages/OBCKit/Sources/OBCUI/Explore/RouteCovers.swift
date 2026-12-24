#if os(iOS)
import CoreImage.CIFilterBuiltins
import CryptoKit
import OBCDomain
import OBCPlanner
import SwiftUI

/// The pictures of signed routes from the air, with their lines (`specs/route-pictures.md`). A finished one stays on the phone.
@MainActor final class RouteCovers {
    /// The live set, as its manifest names it.
    private struct Live: Decodable {
        let format: Int
        let set, look, default_month: String
        let months: [String: String]
        let credits: [String]
        /// The light of the pictures of this month.
        var light: String? { months[String(format: "%02d", Calendar.current.component(.month, from: .now))] ?? months[default_month] }
    }
    private struct Cell: Decodable { let format: Int; let routes: [String: String] }

    private let disk = KeptFiles(folder: URL.cachesDirectory.appending(path: "RouteCovers"))
    private let words: ExploreWords
    private var live: Task<Live?, Never>?
    /// The pictures that were shown, so the next page has them in its first frame.
    private let shown = NSCache<NSString, UIImage>()
    private(set) var credits: [String] = []

    init(words: ExploreWords) { self.words = words; shown.totalCostLimit = 60_000_000 }

    private static func key(_ route: Int, _ size: CGSize) -> NSString { "\(route)-\(Int(size.width))x\(Int(size.height))" as NSString }
    func shown(_ route: Int, _ size: CGSize) -> UIImage? { shown.object(forKey: Self.key(route, size)) }

    func hasPicture(_ route: Int) async -> Bool { await key(of: route) != nil }
    /// The name of the files of a route. A picture belongs to one line: a route that changed has none until the next set.
    private func key(of route: Int) async -> String? {
        guard let line = try? await words.line(route), let live = await set(), let key = await cell(line.cell, live)?.routes[String(route)] else { return nil }
        return key == Self.key(live.look, line.steps) ? key : nil
    }
    /// The line of a route, and the places of its points in the picture.
    func places(of route: Int) async -> (line: [Coordinate], cover: CoverLine)? {
        guard let key = await key(of: route), let line = await line(route), let cover = await Self.places(route, key, disk), cover.x.count == line.count else { return nil }
        return (line, cover)
    }
    private nonisolated static func places(_ route: Int, _ key: String, _ disk: KeptFiles) async -> CoverLine? {
        guard let file = try? await disk.data("\(route)-\(key).json", from: url("covers/\(route)/\(key).json")),
              let cover = try? JSONDecoder().decode(CoverLine.self, from: file), cover.x.count == cover.eye.count, cover.y.count == cover.eye.count else { return nil }
        return cover
    }
    /// The line of a route for a map.
    func line(_ route: Int) async -> [Coordinate]? {
        guard let steps = try? await words.line(route)?.steps else { return nil }
        var at = (0, 0)
        return stride(from: 0, to: steps.count - 1, by: 2).map { i in
            at = (at.0 + steps[i], at.1 + steps[i + 1])
            return Coordinate(latitude: Double(at.1) / 1e6, longitude: Double(at.0) / 1e6)
        }
    }

    /// The picture of a route for a box of `size` points. Nil when it has none, or without a signal.
    func picture(of route: Int, size: CGSize) async -> UIImage? {
        if let image = shown(route, size) { return image }
        guard let line = try? await words.line(route), let live = await set(), let light = live.light, let cell = await cell(line.cell, live),
              let key = cell.routes[String(route)] else { return nil }
        let scale = UIScreen.main.scale, box = CGSize(width: size.width * scale, height: size.height * scale), disk = disk
        // The small picture is enough for a card.
        let row = max(box.width, box.height * 1.5) <= 640 ? "-row" : ""
        let image = await Task.detached(priority: .userInitiated) { () -> UIImage? in
            guard key == Self.key(live.look, line.steps) else { return nil }
            let done = "\(route)-\(key)-\(light)-\(Int(box.width))x\(Int(box.height)).jpg"
            if let image = UIImage(contentsOfFile: disk.file(done).path)?.preparingForDisplay() { return image }
            guard let file = try? await disk.fresh(Self.url("covers/\(route)/\(key)-\(light)\(row).webp")), let picture = UIImage(data: file),
                  let line = await Self.places(route, key, disk) else { return nil }
            let format = UIGraphicsImageRendererFormat(); format.scale = 1; format.opaque = true
            let cut = line.cut(for: box), zoom = box.width / cut.width
            let place = CGRect(x: -cut.minX * zoom, y: -cut.minY * zoom, width: CoverLine.frame.width * zoom, height: CoverLine.frame.height * zoom)
            let ground = UIGraphicsImageRenderer(size: box, format: format).image { context in
                // Above and under the picture stands its mirror image, which joins it with no edge.
                for edge in [place.minY, place.maxY] where edge > 0 && edge < box.height {
                    context.cgContext.saveGState()
                    context.cgContext.translateBy(x: 0, y: 2 * edge); context.cgContext.scaleBy(x: 1, y: -1)
                    picture.draw(in: place)
                    context.cgContext.restoreGState()
                }
                picture.draw(in: place)
            }
            let image = UIGraphicsImageRenderer(size: box, format: format).image { context in
                Self.soft(ground, above: place.minY, under: box.height - place.maxY).draw(at: .zero)
                line.draw(in: context.cgContext, box: box, cut: cut, dot: (row.isEmpty ? 4 : 3) * scale)
            }
            if let data = image.jpegData(compressionQuality: 0.88) { disk.keep(data, as: done) }
            return image
        }.value
        if let image { shown.setObject(image, forKey: Self.key(route, size), cost: Int(box.width * box.height * 4)) }
        return image
    }

    /// Blurs what stands above and under a picture, more towards the edge.
    private nonisolated static func soft(_ image: UIImage, above: CGFloat, under: CGFloat) -> UIImage {
        guard above > 0, let input = CIImage(image: image) else { return image }
        func edge(at y: CGFloat, _ height: CGFloat) -> CIImage? {
            let mask = CIFilter.smoothLinearGradient()
            (mask.point0, mask.color0) = (CGPoint(x: 0, y: y - 0.7 * height), .black)
            (mask.point1, mask.color1) = (CGPoint(x: 0, y: y + 0.5 * height), .white)
            return mask.outputImage
        }
        let both = CIFilter.maximumCompositing(), blur = CIFilter.maskedVariableBlur()
        both.inputImage = edge(at: input.extent.maxY - above, above); both.backgroundImage = edge(at: input.extent.minY + under, -under)
        blur.inputImage = input.clampedToExtent(); blur.mask = both.outputImage?.cropped(to: input.extent); blur.radius = 40
        guard let output = blur.outputImage?.cropped(to: input.extent), let result = CIContext().createCGImage(output, from: input.extent) else { return image }
        return UIImage(cgImage: result)
    }

    /// The manifest changes with a new set. Without a signal the last one leads to the pictures on the phone.
    private func set() async -> Live? {
        let task = live ?? Task { [disk] in
            let data = try? await disk.fresh(Self.url("manifest.json"))
            if let data { disk.keep(data, as: "manifest.json") }
            guard let data = data ?? disk.read("manifest.json"), let live = try? JSONDecoder().decode(Live.self, from: data), live.format == 1 else { return nil }
            return live
        }
        live = task
        let found = await task.value
        if let found { credits = found.credits } else { live = nil }
        return found
    }
    private func cell(_ id: String, _ live: Live) async -> Cell? {
        guard let data = try? await disk.data("\(live.set)-\(id).json", from: Self.url("sets/\(live.set)/cells/\(id).json")) else { return nil }
        return try? JSONDecoder().decode(Cell.self, from: data)
    }

    private nonisolated static func url(_ path: String) -> URL { URL(string: "https://maps.openbikecomputer.com/route-pictures/\(path)")! }
    private nonisolated static func key(_ look: String, _ steps: [Int]) -> String {
        SHA256.hash(data: Data("\(look)|\(steps.map(String.init).joined(separator: ","))".utf8)).prefix(8).map { String(format: "%02x", $0) }.joined()
    }
}
#endif
