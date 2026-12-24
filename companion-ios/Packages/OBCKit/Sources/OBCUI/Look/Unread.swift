import SwiftUI

extension View {
    /// Keeps a part from VoiceOver. `accessibilityHidden(false)` would also show what is hidden further inside.
    @ViewBuilder func unread(_ isGone: Bool) -> some View {
        if #available(iOS 18, macOS 15, *) { accessibilityHidden(true, isEnabled: isGone) } else { accessibilityHidden(isGone) }
    }
}
