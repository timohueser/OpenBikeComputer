import SwiftUI
import OBCUI
import OBCDomain

enum Atlas {
    static func image(_ name: String) -> UIImage? {
        guard let url = Bundle.main.url(forResource: name, withExtension: "webp") else { return nil }
        return UIImage(contentsOfFile: url.path)
    }
    static let map = image("SwissAtlas")
    static let world = 512 * pow(2.0, 11.15)
    static func point(_ location: Coordinate, origin: Coordinate = .init(latitude: 46.736, longitude: 8.165)) -> CGPoint {
        func merc(_ lat: Double) -> Double { asinh(tan(lat * .pi / 180)) }
        return CGPoint(x: (location.longitude - origin.longitude) * world / 360,
                       y: (merc(origin.latitude) - merc(location.latitude)) * world / (.pi * 2))
    }
}

struct Landscape: View {
    let name: String
    @State private var image: UIImage?
    var body: some View {
        GeometryReader { geo in
            ZStack {
                if let image {
                    Image(uiImage: image).resizable().scaledToFill()
                        .overlay { if name == "trailview-pass" { PassTrace() } }
                } else { Ink.sketchGround }
            }
            .frame(width: geo.size.width, height: geo.size.height)
            .clipped()
        }
        .task(id: name) { image = Atlas.image(name) }
    }
}

/// The line follows the switchbacks in the bundled Grimsel TrailView still.
private struct PassTrace: View {
    var body: some View {
        Canvas { context, size in
            var path = Path()
            path.move(to: .init(x: 470, y: 641))
            path.addCurve(to: .init(x: 545,y: 559), control1: .init(x: 471,y: 606), control2: .init(x: 505,y: 587))
            path.addQuadCurve(to: .init(x: 574,y: 502), control: .init(x: 582,y: 532))
            path.addCurve(to: .init(x: 517,y: 463), control1: .init(x: 572,y: 478), control2: .init(x: 517,y: 463))
            path.addLine(to: .init(x: 441,y: 444))
            path.addCurve(to: .init(x: 427,y: 396), control1: .init(x: 411,y: 428), control2: .init(x: 463,y: 409))
            path.addLine(to: .init(x: 403,y: 373))
            path.addQuadCurve(to: .init(x: 443,y: 323), control: .init(x: 446,y: 337))
            path.addCurve(to: .init(x: 509,y: 382), control1: .init(x: 467,y: 344), control2: .init(x: 479,y: 366))
            path.addCurve(to: .init(x: 562,y: 452), control1: .init(x: 540,y: 400), control2: .init(x: 537,y: 436))
            path.addCurve(to: .init(x: 579,y: 399), control1: .init(x: 560,y: 443), control2: .init(x: 549,y: 391))
            path.addCurve(to: .init(x: 625,y: 471), control1: .init(x: 584,y: 412), control2: .init(x: 608,y: 442))
            context.scaleBy(x: size.width/1120,y: size.height/630)
            for (color,weight) in [(Color.white,9.0),(Ink.route,5.3)] {
                context.stroke(path, with: .color(color), style: StrokeStyle(lineWidth: weight,lineCap: .round,lineJoin: .round))
            }
        }
    }
}

struct RoutePreview: View {
    let journey: Journey
    var marker: Coordinate?

    var body: some View {
        if journey.coordinates.isEmpty {
            Landscape(name: journey.walking ? "trailview" : "vista-main-0")
        } else if journey.shots.isEmpty {
            DayMap(lines: [journey.coordinates], cursor: marker, recording: journey.recorded, categories: [])
                .id(journey.id).allowsHitTesting(false).accessibilityHidden(true)
        } else {
            RoutePicture(journey: journey, marker: marker)
        }
    }
}

struct RoutePicture: View {
    let journey: Journey
    var marker: Coordinate?
    var tight = false
    var body: some View {
        let path = journey.coordinates.map { Atlas.point($0) }
        Canvas { context, size in
            guard let first = path.first else { return }
            let bounds = path.reduce(CGRect(origin: first, size: .zero)) {
                $0.union(CGRect(origin: $1, size: CGSize(width: 0.1, height: 0.1)))
            }
            let small = size.width < 150
            let pad: CGFloat = small ? 6 : 22
            let cropped = tight && max(bounds.width, bounds.height) > 280
            let scale = cropped ? size.width / 280 :
                min(small ? 12 : 3.2, (size.width - 2*pad)/max(1, bounds.width), (size.height - 2*pad)/max(1, bounds.height))
            let center = cropped ? path[path.count / 3] : CGPoint(x: bounds.midX, y: bounds.midY)
            func pos(_ p: CGPoint) -> CGPoint {
                CGPoint(x: size.width/2 + (p.x-center.x)*scale, y: size.height/2 + (p.y-center.y)*scale)
            }
            let origin = pos(CGPoint(x: -1090, y: -1340))
            if let map = Atlas.map, scale <= 3.2 {
                context.draw(Image(uiImage: map), in: CGRect(origin: origin, size: .init(width: 2180*scale, height: 2680*scale)))
            }
            var trace = Path()
            trace.addLines(path.map(pos))
            for (color, weight) in [(Color.white, small ? 4.5 : 6.5), (Ink.route, small ? 2.4 : 3.8)] {
                context.stroke(trace, with: .color(color), style: .init(lineWidth: weight, lineCap: .round, lineJoin: .round))
            }
            if !small {
                for (index, stop) in journey.stops.enumerated() {
                    let p = pos(Atlas.point(stop.coordinate))
                    let side = p.x < size.width/2
                    if index == 0 || index == journey.stops.count-1 || journey.stops.count <= 4 {
                        let label = Text(stop.label).font(.system(size: 11, weight: .semibold)).foregroundColor(.black)
                        let pt = CGPoint(x: p.x + (side ? 9 : -9), y: p.y)
                        let anchor: UnitPoint = side ? .leading : .trailing
                        let width = min(context.resolve(label).measure(in: size).width, size.width * 0.5)
                        context.fill(Path(roundedRect: CGRect(x: pt.x - (side ? 2 : width + 2), y: p.y-7, width: width+4, height: 14), cornerRadius: 3), with: .color(.white.opacity(0.82)))
                        context.draw(label, at: pt, anchor: anchor)
                    }
                }
            }
            for p in [first, path.last!].map(pos) {
                let r: CGFloat = small ? 2.6 : 4.6
                let dot = Path(ellipseIn: CGRect(x: p.x-r, y: p.y-r, width: r*2, height: r*2))
                context.stroke(dot, with: .color(.white), lineWidth: 3)
                context.fill(dot, with: .color(Ink.route))
            }
            if let marker {
                let p = pos(Atlas.point(marker))
                let dot = Path(ellipseIn: CGRect(x: p.x-7, y: p.y-7, width: 14, height: 14))
                context.stroke(dot, with: .color(.black), lineWidth: 4)
                context.fill(dot, with: .color(Ink.amber))
            }
        }
        .background(Ink.sketchGround).clipped().accessibilityHidden(true)
    }
}
