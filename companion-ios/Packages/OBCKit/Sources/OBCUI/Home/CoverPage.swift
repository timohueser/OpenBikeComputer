#if os(iOS)
import OBCDomain
import SwiftUI

/// A page with a picture up to the edges of the screen, words and keys over it, and a drawer over its lower end.
/// It scrolls only where it does not fit.
struct CoverPage<Picture: View, Keys: View, Words: View, Drawer: View, More: View>: View {
    /// The height of the picture under the status bar. With nil it takes what the drawer leaves.
    var height: CGFloat?
    /// The height of the picture with the status bar.
    var whole: CGFloat?
    /// The least height of such a picture.
    var least: CGFloat = 340
    var hasDrawer = true
    /// What a tap on the picture does.
    var tap: (() -> Void)?
    /// A tap on the picture of a page takes the marker away.
    var marker: Binding<Double?> = .constant(nil)
    var onHeight: (CGFloat) -> Void = { _ in }
    /// The name and the way back. They stay in a bar once the picture has scrolled away.
    var bar: CoverBar?
    /// How much of `more` shows before the page scrolls.
    var peek: CGFloat = 0
    /// Another number brings the page back to its top.
    var returns = 0
    @ViewBuilder let picture: Picture
    @ViewBuilder let keys: Keys
    @ViewBuilder let words: Words
    @ViewBuilder let drawer: Drawer
    /// What stands in the drawer under the first screen.
    @ViewBuilder let more: More
    /// How far the drawer lies over the picture.
    private let lap: CGFloat = 18
    private static var top: String { "top" }
    @State private var isPassed = false

    var body: some View {
        GeometryReader { area in
            let end = area.safeAreaInsets.top + PageBar.height + lap, height = height ?? whole.map { $0 - area.safeAreaInsets.top }
            ScrollViewReader { page in
                ScrollView {
                    VStack(spacing: 0) {
                        VStack(spacing: -lap) {
                            cover
                                .frame(minHeight: height ?? least, maxHeight: height ?? .infinity)
                                .onGeometryChange(for: CGFloat.self) { $0.size.height } action: { onHeight($0) }
                                .onGeometryChange(for: Bool.self) { $0.frame(in: .global).maxY < end } action: { passed in if bar != nil { withAnimation(.arrive) { isPassed = passed } } }
                                .background {
                                    picture.overlay { shade }
                                        .overlayPreferenceValue(MarkedPlace.self) { place in if let place { MarkerDot().position(place).transition(.opacity) } }
                                        .padding(.top, -area.safeAreaInsets.top)
                                }
                            if hasDrawer {
                                VStack(alignment: .leading, spacing: 0) { drawer }.frame(maxWidth: .infinity, maxHeight: height == nil ? nil : .infinity, alignment: .topLeading)
                                    .background {
                                        UnevenRoundedRectangle(topLeadingRadius: 16, topTrailingRadius: 16).fill(Look.parchment)
                                            .shadow(color: .black.opacity(0.25), radius: 12, y: -3)
                                            // The shadow of the lower edge stays out of sight.
                                            .padding(.bottom, -30)
                                    }
                            }
                        }
                        .frame(minHeight: area.size.height - peek, alignment: .top)
                        more.frame(maxWidth: .infinity, alignment: .leading).background(Look.parchment)
                    }
                    .frame(minHeight: area.size.height, alignment: .top).id(Self.top)
                }
                .scrollIndicators(.hidden).scrollBounceBehavior(.basedOnSize)
                .onChange(of: returns) { withAnimation(.settle) { page.scrollTo(Self.top, anchor: .top) } }
            }
        }
        .overlay(alignment: .top) { if isPassed, let bar { PageBar(title: bar.title, back: bar.back).transition(.opacity) } }
        .background { Look.parchment }
    }

    private var cover: some View {
        ZStack(alignment: .top) {
            if let tap { Button(action: tap) { says }.buttonStyle(TapPress()) } else { says.onTapGesture { withAnimation(.arrive) { marker.wrappedValue = nil } } }
            HStack(spacing: 0) { keys }.padding(.horizontal, Look.edge).padding(.top, 6)
        }
    }
    private var says: some View {
        VStack(alignment: .leading, spacing: 4) { words }
            .foregroundStyle(.white).shadow(color: .black.opacity(0.4), radius: 3, y: 1)
            .padding(.horizontal, Look.edge).padding(.bottom, hasDrawer ? lap + 22 : 22)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
            .contentShape(Rectangle())
    }
    /// The status bar and the words stand on a darker part of the picture.
    private var shade: some View {
        LinearGradient(stops: [.init(color: .black.opacity(0.35), location: 0), .init(color: .clear, location: 0.2),
                               .init(color: .clear, location: 0.48), .init(color: .black.opacity(0.72), location: 1)],
                       startPoint: .top, endPoint: .bottom)
    }
}

struct CoverBar {
    let title: String
    let back: () -> Void
}

/// Where a picture shows the place of the marker in the profile. A picture tells it to its page, which draws the dot over its shades.
struct MarkedPlace: PreferenceKey {
    static let defaultValue: CGPoint? = nil
    static func reduce(value: inout CGPoint?, nextValue: () -> CGPoint?) { value = value ?? nextValue() }
}

/// The same dot as in the profile.
private struct MarkerDot: View {
    var body: some View { Circle().fill(Look.amber).stroke(Look.onAmber, lineWidth: 2).frame(width: 14, height: 14).accessibilityHidden(true) }
}

/// The land before the first ride: Rigi Kulm in TrailView. It is part of the app, so the first start needs no signal.
struct StartPicture: View {
    private static let image = UIImage(contentsOfFile: Bundle.module.url(forResource: "start", withExtension: "heic", subdirectory: "Pictures")!.path)!

    var body: some View {
        Color.clear.overlay { Image(uiImage: Self.image).resizable().scaledToFill() }.clipped().accessibilityHidden(true)
    }
}

/// Where the picture is. The "i" shows whose data it is made of.
struct StartCaption: View {
    private static let credits = """
        TrailView. Data © swisstopo, LGL (dl-de/by-2-0), IGN (Licence Ouverte), Regione Piemonte, BEV and INGV (CC BY 4.0), OpenStreetMap \
        contributors, ESA WorldCover, BKG, BGR, EuroGeoSurveys, ISPRA, Resolve, Price et al. (WSL), NASA, and European Union, Copernicus Land \
        Monitoring Service. Contains modified Copernicus Sentinel data 2025. Produced using Copernicus WorldDEM-30 © DLR e.V. 2010-2014 and \
        © Airbus Defence and Space GmbH 2014-2018.
        """

    var body: some View { CreditCaption(words: "Rigi Kulm at sunset", credits: Self.credits) }
}

/// Words over a picture with an "i", which shows whose data the picture is made of.
struct CreditCaption: View {
    let words: String
    let credits: String
    @State private var showsCredits = false

    var body: some View {
        Button { withAnimation(.arrive) { showsCredits.toggle() } } label: {
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 7) { Text(words).font(.look(17)).lineLimit(1).minimumScaleFactor(0.8); Icon(.info, 17).opacity(0.85) }
                if showsCredits { Text(credits).font(.look(12)).multilineTextAlignment(.leading).transition(.opacity) }
            }
            .padding(.vertical, 4).contentShape(Rectangle())
        }
        .buttonStyle(QuietPress()).accessibilityHint("Shows the credits of the picture")
    }
}

/// The line of a ride or a route on the dark map. The lower part is darker still, so no name of the map shows through the words.
struct RideCover: View {
    let pieces: [[Coordinate]]
    var look = StillLook.page
    /// The name over it. One of two lines leaves less room.
    let name: String
    /// The place of the marker in the profile.
    var mark: Coordinate?
    /// Each piece is a day, in its colour.
    var byDay = false
    /// The chosen day.
    var lit: RouteStill.DayLine?
    let stills: RouteStills

    var body: some View {
        RouteStill(pieces: pieces, look: look, name: name, mark: mark, byDay: byDay, lit: lit, stills: stills).environment(\.colorScheme, .dark)
            .overlay { LinearGradient(stops: [.init(color: .clear, location: 0.42), .init(color: .black.opacity(0.6), location: 0.75)], startPoint: .top, endPoint: .bottom) }
    }
}

/// Distance, climb and time in white, for the words over a picture.
struct CoverNumbers: View {
    let meters, climb: Double
    let seconds: Double?
    var grade: String?

    var body: some View {
        HStack(spacing: 20) {
            figure(LookNumber.length(meters), LookNumber.lengthUnit)
            HStack(spacing: 6) { Icon(.up, 12); figure(LookNumber.height(climb), LookNumber.heightUnit) }
            if let seconds { figure(LookNumber.time(seconds), "h") }
            if let grade { Text(grade).font(.figures(20)).accessibilityLabel("Grade \(grade)") }
        }
    }
    private func figure(_ value: String, _ unit: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 3) { Text(value).font(.figures(20)); Text(unit).font(.figures(13)) }
    }
}

extension View {
    /// As on every page of iOS, a pull from the left edge leads back.
    func pullsBack(_ close: @escaping () -> Void) -> some View { modifier(PullBack(close: close)) }
}

private struct PullBack: ViewModifier {
    let close: () -> Void
    @State private var pull: CGFloat = 0

    func body(content: Content) -> some View {
        content.offset(x: pull)
            .overlay(alignment: .leading) {
                Color.clear.frame(width: 18).contentShape(Rectangle())
                    .gesture(DragGesture(minimumDistance: 8).onChanged { pull = max(0, $0.translation.width) }.onEnded { drag in
                        if drag.predictedEndTranslation.width > 140 { close() } else { withAnimation(.settle) { pull = 0 } }
                    })
            }
    }
}
#endif
