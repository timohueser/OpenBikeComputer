#if os(iOS)
import SwiftUI

/// How far the keyboard reaches over the bottom edge of a page.
private struct KeyboardRoom: ViewModifier {
    @Binding var room: CGFloat
    @State private var edge: CGFloat = 0

    func body(content: Content) -> some View {
        content
            .onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).maxY } action: { edge = $0 }
            .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillChangeFrameNotification)) { note in
                guard let frame = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
                withAnimation(.settle) { room = max(0, edge - frame.minY) }
            }
    }
}

extension View {
    func keyboardRoom(_ room: Binding<CGFloat>) -> some View { modifier(KeyboardRoom(room: room)) }
}
#endif
