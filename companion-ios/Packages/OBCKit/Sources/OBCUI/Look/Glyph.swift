import SwiftUI

/// An icon of the web's set, drawn as a 24 pt stroke path.
enum Glyph: String, CaseIterable {
    case search, down, close, plus, undo, redo, fit, locate, layers, place, pencil, trash, flag, route, sync, loop, grip
    case check, road, gravel, touring, mtb, hiking, arrow, warning, back, chevron
    case more, share, sliders, snow, mountain
    case clock, globe, phone, info, gear, binoculars, eye, calendar, sun, weather, rain, lock
    case up = "triangle-up", downhill = "triangle-down"
    // Only the app has these.
    case play, pause, finish, points, eyeOff, skip, device, travel, map, sound, heart, bookmark, ridge, file, sort

    var own: String? {
        switch self {
        case .play: "M8 5v14l11-7Z"
        case .pause: "M6.5 5h4v14h-4ZM13.5 5h4v14h-4Z"
        case .finish: "M5 22V3h15v11H5M5 6.7h3.75M12.5 6.7h3.75M8.75 10.3h3.75M16.25 10.3H20M8.75 3v11M12.5 3v11M16.25 3v11"
        case .points: "M8.2 5.5a2.2 2.2 0 1 1-4.4 0 2.2 2.2 0 0 1 4.4 0ZM8.2 18.5a2.2 2.2 0 1 1-4.4 0 2.2 2.2 0 0 1 4.4 0ZM6 7.7v8.6M12 5.5h8.5M12 12h8.5M12 18.5h8.5"
        case .eyeOff: Look.path(.eye) + "M4 4l16 16"
        case .skip: "m5 6 6 6-6 6m8-12 6 6-6 6"
        case .travel: "M12 3.5 19 20l-7-3.4L5 20Z"
        case .device: "M8 3h8a2.5 2.5 0 0 1 2.5 2.5v13a2.5 2.5 0 0 1-2.5 2.5h-8a2.5 2.5 0 0 1-2.5-2.5v-13a2.5 2.5 0 0 1 2.5-2.5ZM8.8 6.6h6.4v7.6h-6.4ZM10.5 17.8h3"
        case .sound: "M4 9.500h3.500L12.500 5v14l-5-4.500H4ZM16 9a4.500 4.500 0 0 1 0 6M18.500 6.500a8 8 0 0 1 0 11"
        case .bookmark: "M7 4h10a1 1 0 0 1 1 1v15l-6-4.300L6 20V5a1 1 0 0 1 1-1Z"
        case .heart: "M12 20C5 15.500 3 12 3 9a4.500 4.500 0 0 1 9-1.500A4.500 4.500 0 0 1 21 9c0 3-2 6.500-9 11Z"
        case .file: "M7 3h7l4 4v13a1 1 0 0 1-1 1H7a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1ZM14 3v4h4"
        case .sort: "M7 4.500v15m-3.500-3.500 3.500 3.500 3.500-3.500M13 6h8M13 11.500h6M13 17h4"
        case .ridge: "m3 17.500 4.500-7 3.500 4L15.500 7l2.500 4.500 3 5.500"
        default: nil
        }
    }
    var isFilled: Bool { [.play, .pause, .up, .downhill].contains(self) }
}

struct Icon: View {
    private let path: String
    private let isFilled: Bool
    private let size: CGFloat

    init(_ glyph: Glyph, _ size: CGFloat = 20) {
        path = Look.path(glyph); isFilled = glyph.isFilled; self.size = size
    }
    /// An icon that the search script names.
    init(named name: String, _ size: CGFloat = 20) { path = Look.path(named: name); isFilled = false; self.size = size }
    init(_ category: PlaceCategory, _ size: CGFloat = 20) {
        path = Look.path(of: category); isFilled = false; self.size = size
    }

    private var shape: Path { Path(SVGPath.path(path)).applying(CGAffineTransform(scaleX: size / 24, y: size / 24)) }
    private var stroke: StrokeStyle { StrokeStyle(lineWidth: 1.7 * size / 24, lineCap: .round, lineJoin: .round) }
    /// The icon as a letter of a text.
    var inText: Image { Image(size: CGSize(width: size, height: size)) { $0.stroke(shape, with: .color(.black), style: stroke) }.renderingMode(.template) }

    var body: some View {
        Group { if isFilled { shape.fill() } else { shape.stroke(style: stroke) } }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
    }
}
