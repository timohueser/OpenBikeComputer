import CoreGraphics

/// The three positions of the planner's drawer.
enum DrawerPosition: CaseIterable, Equatable { case folded, half, full }

/// The heights of the drawer. A drag moves between them, and a flick goes on to the next one.
struct DrawerHeights: Equatable {
    var folded: CGFloat
    var half: CGFloat
    var full: CGFloat
    /// The room of the grip.
    static let grip: CGFloat = 18

    /// The positions with a height of their own.
    var positions: [DrawerPosition] { full > half ? DrawerPosition.allCases : [.folded, .half] }
    subscript(_ position: DrawerPosition) -> CGFloat {
        switch position { case .folded: folded; case .half: half; case .full: max(half, full) }
    }

    /// The height under a finger that has moved the drawer by `drag`. Past the ends it follows less and less.
    func height(from position: DrawerPosition, drag: CGFloat) -> CGFloat {
        let height = self[position] + drag, top = self[.full]
        if height > top { return top + (height - top) / 5 }
        if height < folded { return folded - (folded - height) / 5 }
        return height
    }

    /// Where the drawer settles: the position nearest to where the flick would carry it.
    func position(from position: DrawerPosition, drag: CGFloat, predicted: CGFloat) -> DrawerPosition {
        let target = self[position] + predicted
        return positions.min { abs(self[$0] - target) < abs(self[$1] - target) } ?? position
    }
}
