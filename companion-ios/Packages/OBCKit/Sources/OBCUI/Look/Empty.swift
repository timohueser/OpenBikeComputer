#if os(iOS)
import OBCDomain
import SwiftUI

/// The compass turns while something loads. It shows only when that takes a moment.
struct Turning: View {
    let words: String
    @State private var isLate = false
    @Environment(\.accessibilityReduceMotion) private var isStill

    var body: some View {
        VStack(spacing: 12) {
            TimelineView(.animation(paused: isStill || !isLate)) { time in
                Compass(heading: isStill ? 20 : -time.date.timeIntervalSinceReferenceDate.remainder(dividingBy: 3) * 120).frame(width: 44, height: 44).scaleEffect(1.5)
            }
            .frame(width: 66, height: 66)
            Text(words).font(.look(16)).foregroundStyle(Look.inkSoft)
        }
        .opacity(isLate ? 1 : 0)
        .task { try? await Task.sleep(for: .milliseconds(350)); withAnimation(.arrive) { isLate = true } }
    }
}

/// What a page says when it has nothing to show, and what the rider can do about it.
struct Empty<Action: View>: View {
    let title: String
    var words: String?
    /// An example of what will be here, in this colour.
    var line: Color?
    @ViewBuilder let action: Action

    var body: some View {
        VStack(spacing: 6) {
            if let line {
                // Two such pages beside each other begin at the same height.
                Spacer(minLength: 0).frame(maxHeight: 84).layoutPriority(1)
                LineTile(preview: .example, color: line).frame(width: 112, height: 112).padding(.bottom, 14)
            }
            Text(title).font(.look(22, .bold)).foregroundStyle(Look.ink).accessibilityAddTraits(.isHeader)
            if let words { Text(words).font(.look(16)).foregroundStyle(Look.inkSoft) }
            action.padding(.top, 14)
            if line != nil { Spacer(minLength: 0) }
        }
        .multilineTextAlignment(.center).padding(.horizontal, 36).frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}
#endif
