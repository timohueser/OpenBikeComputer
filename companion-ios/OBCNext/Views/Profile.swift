import SwiftUI
import OBCDomain

struct PathMetrics {
    let line: [TrackSample]
    var fractions: [Double] = []
    var grades: [Double] = []
    var surface: [Int: Double] = [:]
    var minHeight = 0.0
    var maxHeight = 0.0

    init(_ journey: Journey) {
        line = journey.line
        guard let first = line.first else { return }
        minHeight = first.height ?? 0
        maxHeight = minHeight
        var distance = 0.0
        var previous = first
        for p in line {
            let d = previous.coordinate.routeDistance(to: p.coordinate)
            distance += d
            fractions.append(distance)
            surface[p.surface, default: 0] += d
            if let h = p.height {
                minHeight = min(minHeight, h)
                maxHeight = max(maxHeight, h)
            }
            previous = p
        }
        minHeight = floor(minHeight/50) * 50
        maxHeight = max(minHeight+50, ceil(maxHeight/50)*50)
        var a = 0, b = 0
        for i in line.indices {
            while a+1 < i && fractions[a+1] < fractions[i]-50 { a += 1 }
            while b+1 < line.count && fractions[b] < fractions[i]+50 { b += 1 }
            grades.append(100 * ((line[b].height ?? 0) - (line[a].height ?? 0)) / max(1, fractions[b]-fractions[a]))
        }
        if distance > 0 { fractions = fractions.map { $0/distance } }
    }

    func index(_ fraction: Double) -> Int {
        var a = 0, b = max(0, line.count-1)
        while a < b {
            let mid = (a+b)/2
            if fractions[mid] < fraction { a = mid+1 } else { b = mid }
        }
        return a
    }

    static let materials = ["Unknown", "Paved", "Compacted", "Gravel", "Dirt", "Rough"]
    static let colors: [Color] = [.gray, .indigo, .teal, .orange, .brown, .purple]
    static func paint(_ percent: Double) -> Color {
        switch percent {
        case ..<(-9): Color(red: 0.14, green: 0.51, blue: 0.54)
        case ..<(-5): Color(red: 0.25, green: 0.64, blue: 0.65)
        case ..<(-2): Color(red: 0.51, green: 0.76, blue: 0.72)
        case ..<2: Color(red: 0.87, green: 0.84, blue: 0.62)
        case ..<5: Color(red: 0.95, green: 0.77, blue: 0.37)
        case ..<9: Ink.amber
        case ..<14: Color(red: 0.9, green: 0.47, blue: 0.17)
        default: Color(red: 0.79, green: 0.27, blue: 0.12)
        }
    }
}

struct Profile: View {
    let journey: Journey
    @Binding var fraction: Double?
    var surfaces = false
    var interactive = true
    @State private var zoom = 1.0
    @State private var offset = 0.0
    @State private var origin: Double?
    @GestureState private var magnification = 1.0

    private var span: Double { 1 / min(12, max(1, zoom * magnification)) }

    var body: some View {
        let m = PathMetrics(journey)
        GeometryReader { geo in
            let width = max(1, geo.size.width - 50)
            let height = max(1, geo.size.height - 23)
            let start = min(offset, 1-span)
            Canvas { context, size in
                for level in [0.0, 0.5, 1.0] {
                    let y = 6 + height * (1-level)
                    context.fill(Path(CGRect(x: 47, y: y, width: width, height: 0.8)), with: .color(.rule))
                    if level != 0.5 {
                        let label = Text(Fmt.m(level == 0 ? m.minHeight : m.maxHeight)).font(.system(size: 10, weight: .medium)).foregroundColor(Ink.secondary)
                        context.draw(label, at: CGPoint(x: 43, y: y), anchor: .trailing)
                    }
                }
                guard m.line.count > 1 else { return }
                let count = max(2, Int(width*1.5))
                var path = Path()
                for j in 0...count {
                    let f = Double(j) / Double(count)
                    let i = m.index(start + span*f)
                    let point = m.line[i]
                    let prior = j == 0 || i == 0 ? i : max(0, i-1)
                    let dx = m.fractions[i] - m.fractions[prior]
                    let weight = dx > 0 ? min(1,max(0,(start+span*f-m.fractions[prior])/dx)) : 1
                    let h = (m.line[prior].height ?? 0)*(1-weight)+(point.height ?? 0)*weight
                    let y = 6 + height*(1-(h-m.minHeight)/(m.maxHeight-m.minHeight))
                    let x = 47 + f*width
                    if j == 0 { path.move(to: .init(x: x, y: y)) }
                    else { path.addLine(to: .init(x: x, y: y)) }
                    let color = surfaces ? PathMetrics.colors[min(5, point.surface)] : PathMetrics.paint(m.grades[i])
                    context.fill(Path(CGRect(x: x, y: y, width: width / Double(count)+0.6, height: height+6-y)), with: .color(color))
                }
                context.stroke(path, with: .color(Ink.ink), lineWidth: 1.3)
                for j in 0...4 {
                    let f = Double(j)/4
                    let distance = (start+span*f) * journey.distance
                    let mark = span * journey.distance < 400 ? "\(Int(distance.rounded())) m" : String(format: "%.1f", distance / 1000)
                    context.draw(Text(mark).font(.system(size: 10, weight: .medium, design: .monospaced)).foregroundColor(Ink.secondary),
                                 at: CGPoint(x: 47+width*f, y: size.height-5), anchor: j==4 ? .trailing : j==0 ? .leading : .center)
                }
                if let fraction, (start...start+span).contains(fraction) {
                    let x = 47 + (fraction-start)/span*width
                    context.fill(Path(CGRect(x: x-0.8, y: 5, width: 1.6, height: height+1)), with: .color(Ink.ink))
                    let dot = Path(ellipseIn: CGRect(x: x-4.5, y: 1, width: 9, height: 9))
                    context.fill(dot, with: .color(Ink.amber))
                    context.stroke(dot, with: .color(Ink.ink))
                }
            }
            .contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0).onChanged { value in
                if zoom > 1.01 && abs(value.translation.width) > 5 {
                    let x = origin ?? offset
                    origin = x
                    offset = max(0, min(1-span, x - value.translation.width / width * span))
                } else {
                    fraction = start + span * min(1, max(0, (value.location.x-47)/width))
                }
            }.onEnded { _ in origin = nil })
            .simultaneousGesture(MagnifyGesture().updating($magnification) { value, state, _ in
                state = value.magnification
            }.onEnded { value in
                let center = fraction ?? offset+0.5/zoom
                zoom = min(12, max(1, zoom * value.magnification))
                offset = max(0, min(1-1/zoom, center-0.5/zoom))
            })
            .onTapGesture(count: 2) { zoom = 1; offset = 0; fraction = nil }
            .allowsHitTesting(interactive)
        }
        .accessibilityLabel("Elevation profile, \(Fmt.m(journey.highest)) high point")
        .accessibilityAdjustableAction { direction in
            fraction = min(1,max(0,(fraction ?? 0) + (direction == .increment ? 0.05 : -0.05)))
        }
    }
}

struct SurfaceList: View {
    let journey: Journey
    var body: some View {
        let mix = PathMetrics(journey).surface.sorted { $0.value > $1.value }
        LazyVGrid(columns: [.init(.flexible()), .init(.flexible())], spacing: 10) {
            ForEach(mix, id: \.key) { k, meters in
                HStack(spacing: 5) {
                    RoundedRectangle(cornerRadius: 2).fill(PathMetrics.colors[min(k,5)]).frame(width: 11, height: 11)
                    Text(PathMetrics.materials[min(k,5)])
                    Spacer(minLength: 0)
                    Text(meters > 1000 ? Fmt.km(meters) : Fmt.m(meters)).bold()
                }.font(.caption).lineLimit(1).minimumScaleFactor(0.75)
            }
        }
    }
}
