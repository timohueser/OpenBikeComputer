#if os(iOS)
import OBCDomain
import OBCPlanner
import SwiftUI

/// The heights of a line under a finger: a marker that says what the way is like at its place, and two fingers to look closer.
struct LiveProfile: View {
    let line: MeasuredLine
    var surfaces: [PlannerSurfaceRun] = []
    var lit: RouteSurface?
    var strip = 0.0
    @Binding var marker: Double?
    /// The part that shows, in metres. Nil for the whole line.
    @Binding var window: ClosedRange<Double>?
    var onRest: () -> Void = {}

    var body: some View {
        let part = window ?? 0...max(line.length, 1)
        RouteProfile(line: line, surfaces: surfaces, lit: lit, from: part.lowerBound, to: part.upperBound, strip: strip, head: RouteProfile.flagHead, marker: marker, flag: marker.map(flag))
            .accessibilityAdjustableAction { way in
                let step = line.length / 20
                marker = min(line.length, max(0, (marker ?? 0) + (way == .increment ? step : -step)))
            }
            .overlay {
                GeometryReader { area in
                    ProfileTouch(length: line.length, width: area.size.width, marker: $marker, window: $window, onRest: onRest).padding(.horizontal, -ProfileTouch.margin)
                }
            }
    }

    /// What the way is like at a place.
    private func flag(at place: Double) -> String {
        let a = max(0, place - 50), b = min(line.length, place + 50)
        let grade = b > a ? (line.elevation(at: b) - line.elevation(at: a)) / (b - a) * 100 : 0
        let heights = line.hasElevation ? [LookNumber.altitude(line.elevation(at: place)), "\(grade < -0.5 ? "−" : "")\(Int(abs(grade).rounded())) %"] : []
        let surface = surfaces.first { $0.to >= place }?.surface ?? .unknown
        return ([LookNumber.distance(place)] + heights + (surface == .unknown ? [] : [surface.rawValue])).joined(separator: "  ")
    }
}

/// The heights and the ground on a page. The picture over them shows the place of the marker too.
struct PageProfile: View {
    let line: MeasuredLine
    /// Empty where nobody knows them.
    var surfaces: [PlannerSurfaceRun] = []
    @Binding var marker: Double?
    @State private var window: ClosedRange<Double>?
    @State private var lit: RouteSurface?
    /// The height of the strip of the surfaces and of their names.
    static let ground: CGFloat = 10 + 34

    var body: some View {
        VStack(spacing: 0) {
            LiveProfile(line: line, surfaces: surfaces, lit: lit, strip: surfaces.isEmpty ? 0 : 1, marker: $marker, window: $window)
            if !surfaces.isEmpty { SurfaceKeys(surfaces: surfaces, window: window ?? 0...max(line.length, 1), lit: $lit).padding(.horizontal, -Look.edge) }
        }
        .onChange(of: line.length) { marker = nil; window = nil; lit = nil }
    }
}
#endif
