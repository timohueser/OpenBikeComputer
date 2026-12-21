#if os(iOS)
import OBCDomain
import SwiftUI

/// Keep the last complete line and profile together while a new route is in flight.
struct DayTrace {
    let coordinates: [Coordinate]
    let line: MeasuredLine
    let grade: PlannerPreviewGrade
    let summary: String

    @MainActor init(model: PlannerPreviewModel) {
        coordinates = model.geometry
        line = model.routeLine
        grade = model.profile
        let stats = model.stats
        summary = [OBCFormat.distance(meters: stats.distanceMeters), OBCFormat.climb(meters: stats.ascentMeters),
                   OBCFormat.estimatedDuration(stats.seconds)].joined(separator: "  ·  ")
    }

    init(ride: ImportedRoute) {
        coordinates = ride.points.map(\.coordinate)
        line = MeasuredLine(routePoints: ride.points)
        grade = PlannerPreviewGrade(routePoints: ride.points, line: line)
        let stats = RouteStats.compute(from: ride.points)
        summary = "\(OBCFormat.distance(meters: stats.distanceMeters))  ·  \(OBCFormat.climb(meters: stats.elevationGainMeters))"
    }

    @MainActor func profile(fraction: Binding<Double?>) -> some View {
        VStack(spacing: 8) {
            Text(summary).font(.headline.monospacedDigit()).foregroundStyle(OBCTheme.ink)
            PlannerPreviewProfile(profile: grade, height: 72, visibleRange: nil, selectedFraction: fraction)
        }
    }
}

public struct RideTraceView: View {
    private let title: String
    private let trace: DayTrace
    @State private var fraction: Double?
    @State private var fit = 0

    public init(ride: ImportedRoute) {
        title = ride.name ?? "Recorded ride"
        trace = DayTrace(ride: ride)
    }

    public var body: some View {
        VStack(spacing: 0) {
            PlannerPreviewMap(
                coordinates: trace.coordinates, routeLine: trace.line, pins: [], selectedID: nil,
                cursor: fraction.map { trace.line.coordinate(at: $0 * trace.line.length) },
                bottomInset: 0, fitRevision: fit, onSelect: { _, _ in }, onMapPoint: { _, _ in },
                strokes: [.init(coordinates: trace.coordinates, color: OBCTheme.ride, cased: false)]
            )
            trace.profile(fraction: $fraction).padding()
        }
        .navigationTitle(title)
        .navigationBarTitleDisplayMode(.inline)
        .background(OBCTheme.page)
        .toolbar {
            Button("Fit ride", systemImage: "arrow.up.left.and.arrow.down.right") { fit += 1 }
        }
    }
}
#endif
