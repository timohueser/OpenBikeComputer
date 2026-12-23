#if os(iOS)
import SwiftUI

/// The tab of a ride: a red lamp that blinks while the ride is recorded, the sign of a pause while it is not, and the time on the move.
struct RideClock: View {
    let ride: RideRecording
    let isOpen: Bool
    @Environment(\.accessibilityReduceMotion) private var isStill

    var body: some View {
        let time = Figure.moving(ride)
        HStack(spacing: 5) {
            if ride.isPaused { Icon(.pause, 15) } else { lamp }
            Text(time.value).font(.figures(16)).lineLimit(1).minimumScaleFactor(0.6)
        }
        .foregroundStyle(isOpen ? Look.ink : Look.cream)
        .accessibilityElement(children: .ignore).accessibilityLabel(ride.isPaused ? "Ride paused" : "Recording").accessibilityValue("\(time.value) \(time.unit)")
    }

    /// It goes on and off in steps, because a phone on the handlebar shows it all day.
    private var lamp: some View {
        TimelineView(.periodic(from: .now, by: 0.6)) { time in
            let isLit = isStill || Int(time.date.timeIntervalSinceReferenceDate / 0.6).isMultiple(of: 2)
            Circle().fill(Color(day: 0xD62A1E, tent: 0xE5483B)).opacity(isLit ? 1 : 0.15).frame(width: 9, height: 9)
                // Red alone does not show on rust.
                .padding(2).overlay { Circle().strokeBorder(Look.cream, lineWidth: 1.5).opacity(isOpen ? 0 : 1) }
        }
    }
}
#endif
