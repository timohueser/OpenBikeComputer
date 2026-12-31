import SwiftUI

/// The figures of a ride, three in a row. All have the same size and share the width evenly.
struct FigureGrid: View {
    let figures: [Figure]

    var body: some View {
        VStack(spacing: 12) {
            ForEach(Array(stride(from: 0, to: figures.count, by: 3)), id: \.self) { row in
                HStack(spacing: 12) {
                    ForEach(row..<min(row + 3, figures.count), id: \.self) { index in
                        if index > row { Rectangle().fill(Look.line).frame(width: 1, height: 42) }
                        figures[index].frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
            }
        }
        .animation(.arrive, value: figures.map(\.value))
    }
}

extension Figure {
    private static func large(_ value: String, _ unit: String, _ name: String) -> Figure { Figure(value: value, unit: unit, name: name, size: 27) }
    /// `value` is in metres per second.
    static func speed(_ value: Double?) -> Figure { large(value.map { LookNumber.grouped(LookNumber.speed($0)) } ?? "–", LookNumber.speedUnit, "Speed") }
    static func average(_ ride: RideRecording) -> Figure {
        large(ride.moving > 0 ? LookNumber.tenths(LookNumber.speed(ride.average)) : "–", LookNumber.speedUnit, "Avg speed")
    }
    static func distance(_ ride: RideRecording) -> Figure { large(LookNumber.length(ride.distance), LookNumber.lengthUnit, "Distance") }
    static func height(_ meters: Double?, _ name: String) -> Figure { large(meters.map(LookNumber.height) ?? "–", LookNumber.heightUnit, name) }
    /// In the first hour the seconds count, so the rider sees that the ride is recorded.
    static func moving(_ ride: RideRecording) -> Figure {
        let seconds = Int(ride.moving)
        return seconds < 3600 ? large(String(format: "%d:%02d", seconds / 60, seconds % 60), "min", "Time moving") : large(LookNumber.time(ride.moving), "h", "Time moving")
    }
}
