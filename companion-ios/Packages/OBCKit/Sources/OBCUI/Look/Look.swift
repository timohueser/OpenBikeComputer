import CoreText
import OBCPlanner
import SwiftUI

/// The look of the web planner. `WebAssets/prepare.mjs` writes its colours, icons, pictures and typefaces to `Resources/Look`.
enum Look {
    private struct Tokens: Decodable {
        let light, dark, icons, places, surfaces: [String: String]
        let grades, days: [[String]]
    }
    private static let folder = Bundle.module.resourceURL!.appending(path: "Look")
    private static let tokens = try! JSONDecoder().decode(Tokens.self, from: Data(contentsOf: folder.appending(path: "look.json")))

    static let parchment = color("parchment"), panel = color("panel")
    static let tint = color("tan-1"), fill = color("tan-2")
    static let line = color("line"), lineStrong = color("line-strong"), wood = color("wood"), water = color("water")
    static let ink = color("ink"), inkSoft = color("ink-soft"), inkFaint = color("ink-faint")
    static let amber = color("amber"), amberDeep = color("amber-deep"), onAmber = color("on-amber")
    static let amberOff = color("amber-off"), amberOffLine = color("amber-off-line")
    static let amberOffLedge = color("amber-off-ledge"), amberOffText = color("amber-off-text")
    static let rust = color("rust"), cream = color("cream"), danger = color("coral"), route = color("route")
    /// The rust of the bars in the shade: a field in the bar, and the edge of the bar.
    static let rustDeep = Color(day: 0x803B13, tent: 0x6E3310)
    /// What was done on foot, beside the rust of the rides.
    static let fern = Color(day: 0x4C7B70, tent: 0x86AE9C)
    /// The rest of the route while a part of it is chosen.
    static let routeOff = Color(day: 0xB3A7B0, tent: 0x75697A)
    /// The routes, and the rides, beside the chosen one.
    static let routePale = Color(day: 0xE38DC4, tent: 0x8A3E72), rustPale = Color(day: 0xD59B78, tent: 0x7D4A2C)
    /// The kinds of bike in the statistics: near tones, the rust of the rides first.
    static let kinds = [rust, Color(day: 0xCB8F52, tent: 0xC79058), color("wood"), Color(day: 0xC8C6B5, tent: 0x6B675A)]
    static let key = color("key"), ledge = color("ledge"), keyOff = color("key-off")

    static let radius: CGFloat = 5
    /// The space between the edge of the screen and what stands on a page.
    static let edge: CGFloat = 14

    static func path(_ glyph: Glyph) -> String { glyph.own ?? tokens.icons[glyph.rawValue]! }
    static func path(named name: String) -> String { tokens.icons[name] ?? path(Glyph(rawValue: name) ?? .route) }
    static func path(of category: PlaceCategory) -> String { tokens.places[category.rawValue]! }
    static func surface(_ surface: RouteSurface) -> Color { let hex = hex(tokens.surfaces[surface.rawValue]!); return Color(day: hex, tent: hex) }

    /// The colour of a band of `RouteGrade`.
    static func grade(_ band: Int) -> Color { grades[band] }
    private static let grades = tokens.grades.map { Color(day: hex($0[0]), tent: hex($0[1])) }
    /// The colour of a day of a route, from 0. They come round again after a few days.
    static func day(_ index: Int) -> Color { days[index % days.count] }
    private static let days = tokens.days.map { Color(day: hex($0[0]), tent: hex($0[1])) }

    private static func color(_ name: String) -> Color {
        let day = tokens.light[name]!
        return Color(day: hex(day), tent: hex(tokens.dark[name] ?? day))
    }
    private static func hex(_ text: String) -> UInt32 { UInt32(text.dropFirst(), radix: 16)! }

    fileprivate static let registeredFonts: Void = {
        for face in ["next", "mono"] {
            CTFontManagerRegisterFontsForURL(folder.appending(path: "\(face).woff2") as CFURL, .process, nil)
        }
    }()

    #if os(iOS)
    /// The map with the signed routes of `network`.
    static func picture(of network: RouteNetwork, dark: Bool) -> UIImage {
        UIImage(contentsOfFile: folder.appending(path: "\(network.rawValue)-\(dark ? "dark" : "light").jpg").path)!
    }
    static func wordFont(_ size: CGFloat, _ weight: Font.LookWeight = .regular) -> UIFont {
        registeredFonts
        return UIFontMetrics(forTextStyle: .body).scaledFont(for: UIFont(name: "AtkinsonHyperlegibleNext-Regular" + weight.rawValue, size: size) ?? .systemFont(ofSize: size))
    }
    static func numberFont(_ size: CGFloat) -> UIFont {
        registeredFonts
        return UIFont(name: "AtkinsonHyperlegibleMono-ExtraLight_Bold", size: size) ?? .monospacedSystemFont(ofSize: size, weight: .bold)
    }
    #endif
}

extension Font {
    enum LookWeight: String { case regular = "", semibold = "_SemiBold", bold = "_Bold" }

    /// The typeface of the words.
    static func look(_ size: CGFloat, _ weight: LookWeight = .regular) -> Font {
        Look.registeredFonts
        return .custom("AtkinsonHyperlegibleNext-Regular" + weight.rawValue, size: size, relativeTo: .body)
    }
    /// The typeface of the numbers.
    static func figures(_ size: CGFloat) -> Font {
        Look.registeredFonts
        return .custom("AtkinsonHyperlegibleMono-ExtraLight_Bold", size: size, relativeTo: .body)
    }
}

extension Animation {
    /// A key goes down, a colour changes.
    static let press = Animation.easeOut(duration: 0.09)
    /// A panel or a card appears, a page changes.
    static let arrive = Animation.timingCurve(0.23, 1, 0.32, 1, duration: 0.24)
    /// One page takes the place of another.
    static let page = Animation.timingCurve(0.23, 1, 0.32, 1, duration: 0.22)
    /// What follows the finger settles.
    static let settle = Animation.spring(response: 0.32, dampingFraction: 0.86)
}

extension Color {
    /// `day` in the light appearance, `tent` in the dark one, each `0xRRGGBB`.
    init(day: UInt32, tent: UInt32) {
        #if os(iOS)
        self.init(uiColor: UIColor { UIColor(Color(hex: $0.userInterfaceStyle == .dark ? tent : day)) })
        #else
        self.init(hex: day)
        #endif
    }
    init(hex: UInt32) {
        self.init(red: Double(hex >> 16 & 0xFF) / 255, green: Double(hex >> 8 & 0xFF) / 255, blue: Double(hex & 0xFF) / 255)
    }
}
