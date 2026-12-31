#if os(iOS)
import SwiftUI

/// What helps to judge the app on a phone. "Try-outs" in Settings has it.
@MainActor @Observable final class Trials {
    static let shared = Trials()

    /// What the app is filled with. The rider's own files stay as they are.
    enum Filling: String, CaseIterable { case mine, new, few, many }

    var filling: Filling { didSet { UserDefaults.standard.set(filling.rawValue, forKey: "trials.filling") } }
    /// The samples are on their way.
    var isFilling = false

    private init() { filling = UserDefaults.standard.string(forKey: "trials.filling").flatMap(Filling.init) ?? .mine }
}

struct TryOutsPage: View {
    let close: () -> Void
    @Bindable private var trials = Trials.shared

    init(close: @escaping () -> Void) { self.close = close }

    var body: some View {
        VStack(spacing: 0) {
            PageBar(title: "Try-outs", back: close)
            ScrollView {
                VStack(alignment: .leading, spacing: 4) {
                    Text("Fill the app with").font(.look(19, .bold)).foregroundStyle(Look.ink).accessibilityAddTraits(.isHeader)
                    Text(trials.isFilling ? "One moment …" : "Your own routes and rides stay safe. What you save meanwhile goes to them too.").font(.look(15)).foregroundStyle(Look.inkSoft).fixedSize(horizontal: false, vertical: true)
                    JoinedKeys(items: [("My data", .mine), ("Nothing", .new), ("A few", .few), ("Hundreds", .many)].map { (name: String, filling: Trials.Filling) in
                        .init(name: name, isOn: trials.filling == filling) { withAnimation(.arrive) { trials.filling = filling } }
                    }, height: 44)
                    .padding(.top, 8)
                }
                .padding(.horizontal, Look.edge).padding(.vertical, 20)
            }
        }
        .background { Look.parchment }.pullsBack(close)
    }
}
#endif
