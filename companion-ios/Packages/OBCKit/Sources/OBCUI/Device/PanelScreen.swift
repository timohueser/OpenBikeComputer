#if os(iOS)
import OBCDomain
import SwiftUI

/// The screen of the device, pixel for pixel, with the settings applied. The pictures are frames of the device simulator, cut into the
/// parts that a setting changes.
struct PanelScreen: View {
    enum Page: Equatable { case stats(Int), map, climb, clock }
    static let size = CGSize(width: 240, height: 320)

    let page: Page
    let settings: DeviceSettings
    var scale: CGFloat = 1

    var body: some View {
        ZStack(alignment: .topLeading) {
            switch page {
            case .stats(let index):
                PanelPicture("stats", settings)
                let pages = StatPages(settings.fields)
                ForEach(settings.fields, id: \.self) { field in
                    if let start = pages.start(of: field), start / StatPages.cells == index {
                        let area = StatGrid.area(of: field, at: start % StatPages.cells)
                        PanelPicture("tile-\(field.rawValue)", settings).frame(width: area.width * scale, height: area.height * scale).offset(x: area.minX * scale, y: area.minY * scale)
                    }
                }
            case .map:
                PanelPicture("map", settings)
                piece("mi-scale", settings.isImperial && settings.layers.contains(.scale))
                ForEach(DeviceSettings.MapLayer.allCases, id: \.self) { layer in piece("no-\(layer)", !settings.layers.contains(layer)) }
                ForEach(DeviceSettings.PlaceKind.allCases, id: \.self) { kind in piece("no-\(kind.rawValue)", !settings.shows(kind)) }
            case .climb: PanelPicture("climb", settings)
            case .clock:
                PanelPicture("home", settings)
                piece("home-de", settings.language == .german); piece("home-fr", settings.language == .french); piece("home-es", settings.language == .spanish)
            }
            Color.black.opacity(0.13 * Double(4 - settings.brightness)).allowsHitTesting(false)
        }
        .frame(width: Self.size.width * scale, height: Self.size.height * scale)
        .animation(.arrive, value: settings)
        .accessibilityHidden(true)
    }

    /// The part of the screen that one setting changes.
    private func piece(_ name: String, _ isOn: Bool) -> some View { PanelPicture(name, settings).opacity(isOn ? 1 : 0) }
}

/// Where the six cells stand on the statistics screen.
enum StatGrid {
    static let origin = CGPoint(x: 12, y: 136), cell = CGSize(width: 105, height: 54), step = CGSize(width: 111, height: 60)
    static func size(of field: StatField) -> CGSize {
        field.cells == 1 ? cell : CGSize(width: 216, height: field.cells == 2 ? 54 : 174)
    }
    static func area(of field: StatField, at cell: Int) -> CGRect { CGRect(origin: point(cell), size: size(of: field)) }
    static func point(_ cell: Int) -> CGPoint { CGPoint(x: origin.x + CGFloat(cell % 2) * step.width, y: origin.y + CGFloat(cell / 2) * step.height) }
    /// The cell under a point of the screen.
    static func cell(at point: CGPoint) -> Int {
        let row = min(2, max(0, Int((point.y - origin.y) / step.height))), column = point.x < origin.x + step.width ? 0 : 1
        return row * 2 + column
    }
}

/// A picture of the device's own screen. Its pixels stay sharp.
struct PanelPicture: View {
    private let name: String
    private static let folder = Bundle.module.resourceURL!.appending(path: "Pictures/panel")
    @MainActor private static var known: [String: UIImage?] = [:]

    /// The pictures with a unit come a second time with miles.
    init(_ name: String, _ settings: DeviceSettings) {
        let colours = settings.theme.rawValue.lowercased()
        self.name = ["mi-\(name)-\(colours)"].first { settings.isImperial && Self.image($0) != nil } ?? "\(name)-\(colours)"
    }
    var body: some View { Image(uiImage: Self.image(name) ?? UIImage()).interpolation(.none).resizable() }

    private static func image(_ name: String) -> UIImage? {
        if let image = known[name] { return image }
        let image = UIImage(contentsOfFile: folder.appending(path: name + ".png").path)
        known[name] = .some(image)
        return image
    }
}
#endif
