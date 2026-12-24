#if os(iOS)
import OBCDomain
import SwiftUI

/// The ride that the rider wants to end, and the question what becomes of it. It is still recorded, so the rider can go back to it.
struct RideEnd: View {
    let ride: RideRecording
    private let pieces: [[Coordinate]]
    let stills: RouteStills
    let problem: String?
    let save: (String) -> Bool
    let discard: () -> Bool
    let back: () -> Void
    @State private var name: String
    /// The page goes up until the name is over the keyboard.
    @State private var lift: CGFloat = 0
    @State private var nameEdge: CGFloat = 0

    init(ride: RideRecording, name: String, stills: RouteStills, problem: String?, save: @escaping (String) -> Bool, discard: @escaping () -> Bool, back: @escaping () -> Void) {
        self.ride = ride; self.stills = stills; self.problem = problem; self.save = save; self.discard = discard; self.back = back
        pieces = RideMapLine(id: ride.id, points: ride.points).pieces
        _name = State(initialValue: name)
    }

    var body: some View {
        CoverPage {
            RideCover(pieces: pieces, name: name, stills: stills)
        } keys: {
            IconKey(glyph: .back, label: "Back to the ride", action: back)
            Spacer()
        } words: {
            CoverName(name: name, size: 28, isLive: true) { name = $0 }.onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).maxY } action: { nameEdge = $0 }
        } drawer: {
            VStack(alignment: .leading, spacing: 0) {
                FigureGrid(figures: [
                    .distance(ride), .moving(ride), .height(ride.ascent, "Ascent"),
                    .average(ride), .height(ride.highest, "Highest"), .height(ride.descent, "Descent"),
                ])
                if ride.line.hasElevation, ride.line.length > 0 {
                    RouteProfile(line: ride.line, surfaces: [], lit: nil, from: 0, to: ride.line.length, strip: 0).frame(height: 104).padding(.top, 12)
                }
                Text(problem ?? "Save this \(ride.activity.isOnFoot ? "hike" : "ride")?").font(.look(problem == nil ? 21 : 17, .bold))
                    .foregroundStyle(problem == nil ? Look.ink : Look.danger).accessibilityAddTraits(.isHeader).padding(.top, 18).padding(.bottom, 10)
                HStack(spacing: 12) {
                    HoldKey(name: "Discard", loses: true, action: discard)
                    HoldKey(name: "Save") { save(name) }
                }
            }
            .padding(.horizontal, Look.edge).padding(.top, 18).padding(.bottom, 16)
        } more: {}
        .pullsBack(back)
        .offset(y: -lift)
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillChangeFrameNotification)) { note in
            guard let keys = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
            withAnimation(.settle) { lift = max(0, nameEdge + lift + 12 - keys.minY) }
        }
    }
}
#endif
