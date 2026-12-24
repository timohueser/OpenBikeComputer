import OBCDomain
import SwiftUI

/// What a point is on the map and in the list. `night` ends a day and has the day's number.
enum PointFace: Equatable { case start, finish, stop(Int), shape, marker, night(Int) }

/// A point as the list of the plan shows it.
struct PlanRow: Identifiable, Equatable {
    let id: String
    let name: String
    let face: PointFace
    /// Metres along the route.
    let along: Double?
    /// The finish of a loop is its start, so it has no point of its own to move.
    var canMove = true
}

extension PlannerModel {
    func face(of point: PlannerPoint) -> PointFace {
        if point.kind == .marker { return .marker }
        if point.id == points.first?.id { return .start }
        if !isLoop, point.id == points.last?.id { return .finish }
        if let night = nights.firstIndex(where: { $0.id == point.id }) { return .night(night + 1) }
        if point.kind == .shape { return .shape }
        let ends = Set(nights.map(\.id)), stops = points.dropFirst().filter { $0.kind != .shape && !ends.contains($0.id) }
        return .stop((stops.firstIndex { $0.id == point.id }.map { stops.distance(from: stops.startIndex, to: $0) } ?? 0) + 1)
    }

    /// Every place of the plan in the order of the ride, then the markers. Shaping points have no row.
    var planRows: [PlanRow] {
        var rows = points.map { ($0, face(of: $0)) }.filter { $0.1 != .shape }
            .map { PlanRow(id: $0.id, name: $0.place.name, face: $1, along: pointDistances[$0.id], canMove: !(isLoop && $1 == .start)) }
        if isLoop, let start = points.first {
            rows.append(PlanRow(id: "loop", name: start.place.name, face: .finish, along: routeLine.length > 0 ? routeLine.length : nil, canMove: false))
        }
        return rows + markers.map { PlanRow(id: $0.id, name: $0.place.name, face: .marker, along: nil, canMove: false) }
    }
}

/// The face of a point in the list. `PlannerPin` draws the same on the map.
struct PointBadge: View {
    let face: PointFace
    var isOn = false
    /// What stands there. A marker shows its sign.
    var kind: MapPlace.Kind?

    var body: some View {
        let ink = isOn ? Look.onAmber : Look.ink, fill = isOn ? Look.amber : Look.panel
        ZStack {
            if case .night(let day) = face { Circle().fill(Look.day(day - 1)) }
            else if face == .finish { RoundedRectangle(cornerRadius: 5).fill(fill).strokeBorder(ink, lineWidth: 1.5) }
            else { Circle().fill(fill).strokeBorder(ink, lineWidth: 1.5) }
            switch face {
            case .start: Icon(.play, 13)
            case .finish: Icon(.finish, 16)
            case .stop(let number): Text("\(number)").font(.figures(14))
            case .shape: Icon(.route, 15)
            case .marker: if let category = kind?.category { Icon(category, 16) } else { Icon(.place, 16) }
            case .night(let day): Text("\(day)").font(.figures(14)).foregroundStyle(Look.panel)
            }
        }
        .foregroundStyle(ink)
        .frame(width: 28, height: 28)
    }
}

#if os(iOS)
/// The points of the plan. The grip at the end of a row moves it, and the others make room at once.
struct PointList: View {
    let session: PlannerSession
    static let rowHeight: CGFloat = 42
    private static let space = "points", grip: CGFloat = 60

    /// Brings a row into sight.
    var reveal: (String) -> Void = { _ in }

    /// The row under the finger: where it was, the row it is over now, where the finger took it, and how far the finger went.
    @State private var moving: (id: String, from: Int, to: Int, start: CGFloat, by: CGFloat)?

    var body: some View {
        let model = session.model, rows = model.planRows
        let shown = moving.map { rows.moving($0.from, to: $0.to) } ?? rows
        let last = rows.lastIndex { $0.face != .marker } ?? 0
        VStack(spacing: 0) {
            ForEach(Array(shown.enumerated()), id: \.element.id) { index, row in
                let isOpen = session.pointCard?.id == row.id, isMoving = moving?.id == row.id
                VStack(spacing: 0) {
                    line(row, isOpen: isOpen)
                        .background(alignment: .leading) {
                            if row.face != .marker { thread(above: index > 0, below: index < last).opacity(moving == nil ? 1 : 0.35) }
                        }
                        .background {
                            RoundedRectangle(cornerRadius: Look.radius + 1).fill(Look.tint)
                                .overlay { RoundedRectangle(cornerRadius: Look.radius + 1).strokeBorder(Look.ink, lineWidth: 1.5) }
                                .padding(.horizontal, -8)
                                .opacity(isOpen || isMoving ? 1 : 0)
                        }
                    if isOpen {
                        PointKeys(session: session).padding(.top, 6).padding(.bottom, 10)
                            .transition(.opacity.combined(with: .offset(y: -10)))
                    }
                }
                .offset(y: isMoving ? offset : 0)
                .zIndex(isMoving ? 1 : 0)
            }
            HStack(spacing: 0) {
                Button { withAnimation(.settle) { session.openSearch() } } label: {
                    HStack(spacing: 12) {
                        Icon(.plus, 18).frame(width: 28)
                        Text("Add a stop").font(.look(17))
                        Spacer()
                    }
                    .frame(height: Self.rowHeight).contentShape(Rectangle())
                }
                Button { withAnimation(.settle) { model.reverse() } } label: { Icon(.sync, 20).frame(width: 44, height: Self.rowHeight).contentShape(Rectangle()) }
                    .accessibilityLabel("Turn the route around").padding(.trailing, -12)
            }
            .foregroundStyle(Look.inkSoft).buttonStyle(QuietPress())
        }
        .coordinateSpace(name: Self.space)
        .sensoryFeedback(.selection, trigger: moving?.to) { old, new in old != nil && new != nil }
        .sensoryFeedback(.impact(weight: .medium), trigger: moving?.id) { _, new in new != nil }
    }

    /// The finger moves the row, less the places it has already changed.
    private var offset: CGFloat { moving.map { $0.by - CGFloat($0.to - $0.from) * Self.rowHeight } ?? 0 }

    private func line(_ row: PlanRow, isOpen: Bool) -> some View {
        let isRenaming = session.renaming == .point(row.id)
        return HStack(spacing: 0) {
            if isRenaming {
                PointBadge(face: row.face, isOn: isOpen).padding(.trailing, 12)
                NameField(session: session, font: .look(17, .semibold))
            } else {
                Button {
                    withAnimation(.settle) { session.show(isOpen ? nil : .point(row.id == "loop" ? session.model.points[0].id : row.id)) }
                } label: {
                    HStack(spacing: 12) {
                        PointBadge(face: row.face, isOn: isOpen)
                        Text(row.name).font(.look(17, isOpen ? .semibold : .regular)).foregroundStyle(Look.ink).lineLimit(1)
                        Spacer(minLength: 8)
                    }
                    .frame(maxHeight: .infinity).contentShape(Rectangle())
                }
                .buttonStyle(QuietPress())
            }
            if isOpen { RenameKey(session: session, named: .point(row.id), name: row.name) }
            Text(row.face == .start ? "Start" : row.along.map { LookNumber.along($0) } ?? "")
                .font(.figures(13)).foregroundStyle(Look.inkSoft).contentTransition(.numericText())
            if row.canMove {
                // The finger may land beside the grip, on both sides of it.
                Icon(.grip, 22).foregroundStyle(Look.inkSoft).frame(width: Self.grip, height: Self.rowHeight).contentShape(Rectangle())
                    .highPriorityGesture(move(row)).padding(.trailing, -Look.edge)
                    .accessibilityLabel("Move \(row.name)")
                    .accessibilityAdjustableAction { shift(row, by: $0 == .increment ? 1 : -1) }
            } else {
                Color.clear.frame(width: Self.grip - Look.edge, height: 1)
            }
        }
        .frame(height: Self.rowHeight)
    }

    private func thread(above: Bool, below: Bool) -> some View {
        VStack(spacing: 0) {
            Rectangle().fill(above ? Look.route : .clear)
            Rectangle().fill(below ? Look.route : .clear)
        }
        .frame(width: 3).padding(.leading, 12.5)
    }

    private func move(_ row: PlanRow) -> some Gesture {
        // The space of the list, so the row stays under the finger while the list scrolls.
        DragGesture(minimumDistance: 2, coordinateSpace: .named(Self.space))
            .onChanged { drag in
                let rows = session.model.planRows
                guard let from = moving?.from ?? rows.firstIndex(where: { $0.id == row.id }) else { return }
                if moving == nil, session.card != nil { withAnimation(.settle) { session.show(nil) } }
                let movable = rows.indices.filter { rows[$0].canMove }
                let start = moving?.start ?? drag.location.y, by = drag.location.y - start
                let to = min(movable.last ?? from, max(movable.first ?? from, from + Int((by / Self.rowHeight).rounded())))
                if let before = moving?.to, before != to {
                    // The row after the next place, so there is always one more to go to.
                    let next = rows.moving(from, to: to), ahead = to + (to > before ? 1 : -1)
                    if next.indices.contains(ahead) { withAnimation(.arrive) { reveal(next[ahead].id) } }
                }
                if moving?.to != to { withAnimation(.arrive) { moving = (row.id, from, to, start, by) } }
                else { moving?.by = by }
            }
            .onEnded { _ in
                guard let done = moving else { return }
                withAnimation(.settle) {
                    drop(from: done.from, to: done.to)
                    moving = nil
                }
            }
    }
    private func shift(_ row: PlanRow, by step: Int) {
        let rows = session.model.planRows
        guard let from = rows.firstIndex(where: { $0.id == row.id }), rows.indices.contains(from + step), rows[from + step].canMove else { return }
        withAnimation(.settle) { drop(from: from, to: from + step) }
    }
    private func drop(from: Int, to: Int) {
        guard from != to else { return }
        let rows = session.model.planRows.moving(from, to: to)
        session.model.movePoint(id: rows[to].id, after: to > 0 ? rows[to - 1].id : nil)
    }
}

private extension Array {
    func moving(_ from: Int, to: Int) -> Self {
        guard indices.contains(from), indices.contains(to) else { return self }
        var next = self
        next.insert(next.remove(at: from), at: to)
        return next
    }
}
#endif
