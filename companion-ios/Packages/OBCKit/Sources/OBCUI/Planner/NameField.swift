#if os(iOS)
import SwiftUI

/// A name while the rider writes it. The field stands in the place of the text, with all of it selected.
struct NameField: View {
    @Binding var text: String
    let font: Font
    let done: () -> Void
    @FocusState private var isWriting: Bool

    var body: some View {
        TextField("Name", text: $text)
            .font(font).foregroundStyle(Look.ink).tint(Look.route)
            .focused($isWriting).submitLabel(.done).autocorrectionDisabled()
            .frame(maxWidth: .infinity)
            .onAppear { isWriting = true }
            .selectsAll()
            .onChange(of: isWriting) { _, isWriting in if !isWriting { withAnimation(.arrive) { done() } } }
    }
}

extension View {
    /// The text of a field is selected when the rider starts to write, so the first letter takes its place.
    func selectsAll() -> some View {
        onReceive(NotificationCenter.default.publisher(for: UITextField.textDidBeginEditingNotification)) { note in
            guard let field = note.object as? UITextField else { return }
            // The field puts its own mark at the end right after this.
            DispatchQueue.main.async { field.selectAll(nil) }
        }
    }
}

/// The pencil beside a name. While the rider writes, it is the check that ends it.
struct RenameKey: View {
    let isWriting: Bool
    let name: String
    let toggle: () -> Void

    var body: some View {
        Button { withAnimation(.arrive) { toggle() } } label: {
            Icon(isWriting ? .check : .pencil, 17).foregroundStyle(isWriting ? Look.ink : Look.inkSoft).frame(width: 40, height: 40).contentShape(FingerShape())
        }
        .buttonStyle(QuietPress()).accessibilityLabel(isWriting ? "Done" : "Rename \(name)")
    }
}

/// The names in the plan.
extension NameField {
    init(session: PlannerSession, font: Font) { self.init(text: Bindable(session).newName, font: font) { session.rename() } }
}
extension RenameKey {
    init(session: PlannerSession, named: PlannerSession.Named, name: String) {
        let isWriting = session.renaming == named
        self.init(isWriting: isWriting, name: name) { if isWriting { session.rename() } else { session.startRenaming(named) } }
    }
}
#endif
