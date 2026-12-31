#if os(iOS)
import OBCDomain
import SwiftUI

/// The fields of the statistics screen, arranged on the screen itself. A tap below puts a field in the next free place, or in the place
/// of the chosen one. A field that is held moves with the finger.
struct StatsEditor: View {
    private static let rim: CGFloat = 10, step: CGFloat = 240 + 2 * rim + 14

    @Binding var settings: DeviceSettings
    let close: () -> Void
    @State private var page = 0
    @State private var chosen: StatField?
    /// The free cell that the rider tapped.
    @State private var aim: Int?
    @State private var group = StatGroup.ride
    @State private var held: Held?
    /// The side of the page where the held field waits for the next page.
    @State private var edge: Int?
    @GestureState(resetTransaction: Transaction(animation: .settle)) private var pull: CGFloat = 0

    private struct Held: Equatable { let field: StatField; var finger: CGPoint; let grip: CGSize }

    var body: some View {
        VStack(spacing: 0) {
            PageBar(title: "Stats panel", back: close)
            GeometryReader { area in screens(in: area.size.width) }.frame(height: PanelScreen.size.height + 2 * Self.rim).padding(.top, 12).clipped()
            VStack(spacing: 0) {
                line.frame(height: 44).padding(.top, 6).padding(.bottom, 8)
                ChoiceKeys(all: StatGroup.allCases, chosen: $group, size: 15) { $0.rawValue }
                tray.padding(.top, 12)
            }
            .padding(.horizontal, Look.edge)
            Spacer(minLength: 0)
        }
        .background { Look.parchment }
        .sensoryFeedback(.impact(weight: .light), trigger: held == nil).sensoryFeedback(.selection, trigger: settings.fields)
    }

    private var pages: StatPages { StatPages(settings.fields) }
    /// The free cells, with those of a new page once the last one is full.
    private var free: [Int] {
        guard settings.fields.count < StatPages.most else { return [] }
        return pages.free.isEmpty ? Array(pages.count * StatPages.cells..<(pages.count + 1) * StatPages.cells) : pages.free
    }

    /// Where a tap in the tray puts a field.
    private var next: Int? { free.first { $0 == aim } ?? free.first { $0 / StatPages.cells == page } ?? free.first }

    /// The device fills its cells in order, so a field lands in the first cell of a gap.
    private func first(of cell: Int) -> Int { free.contains(cell - 1) ? first(of: cell - 1) : cell }

    // MARK: The screen

    private func screens(in width: CGFloat) -> some View {
        let start = (width - PanelScreen.size.width) / 2 - Self.rim, shift = start - CGFloat(page) * Self.step
        let free = free, count = max(pages.count, (free.last ?? 0) / StatPages.cells + 1)
        return ZStack(alignment: .topLeading) {
            ForEach(0..<count, id: \.self) { index in
                var empty = settings
                let _ = empty.fields = []
                PanelScreen(page: .stats(0), settings: empty).clipShape(RoundedRectangle(cornerRadius: 6)).padding(Self.rim)
                    .background(DeviceDrawing.bezel, in: RoundedRectangle(cornerRadius: 16))
                    .offset(x: CGFloat(index) * Self.step).transition(.opacity)
                    .onTapGesture { withAnimation(.settle) { page = index; chosen = nil } }
            }
            ForEach(free, id: \.self) { cell in place(cell, isNext: chosen == nil && held == nil && cell == next) }
            ForEach(settings.fields, id: \.self) { field in if let start = pages.start(of: field) { tile(field, at: start, shift: shift) } }
        }
        .offset(x: shift + pull)
        .frame(width: width, alignment: .topLeading)
        .contentShape(Rectangle())
        .coordinateSpace(.named("screens"))
        .gesture(DragGesture(minimumDistance: 10).updating($pull) { finger, pull, _ in if held == nil { pull = finger.translation.width } }.onEnded { finger in
            guard held == nil else { return }
            let next = page - Int((finger.predictedEndTranslation.width / Self.step).rounded())
            withAnimation(.settle) { page = min(count - 1, max(0, min(page + 1, max(page - 1, next)))) }
        })
        .task(id: edge) {
            while let edge, (try? await Task.sleep(for: .milliseconds(500))) != nil {
                withAnimation(.settle) { page = min(count - 1, max(0, page + edge)) }
                follow()
            }
        }
        .onChange(of: count) { withAnimation(.settle) { page = min(page, count - 1) } }
    }

    private func place(_ cell: Int, isNext: Bool) -> some View {
        let at = point(of: cell)
        return RoundedRectangle(cornerRadius: 5).strokeBorder(isNext ? Look.amber : Self.tan.opacity(0.7), lineWidth: isNext ? 3 : 1.5)
            .overlay { Path(SVGPath.path("M5 12h14M12 5v14")).stroke(isNext ? Look.amberDeep : Self.tan, style: StrokeStyle(lineWidth: 3)).frame(width: 24, height: 24) }
            .frame(width: StatGrid.cell.width, height: StatGrid.cell.height).contentShape(Rectangle())
            .onTapGesture { withAnimation(.settle) { chosen = nil; aim = first(of: cell); page = cell / StatPages.cells } }
            .offset(x: at.x, y: at.y).transition(.opacity)
            .accessibilityElement().accessibilityLabel("Free place").accessibilityAddTraits(.isButton)
    }

    private func tile(_ field: StatField, at start: Int, shift: CGFloat) -> some View {
        let size = StatGrid.size(of: field), isHeld = held?.field == field
        let at = isHeld ? CGPoint(x: held!.finger.x - held!.grip.width - shift, y: held!.finger.y - held!.grip.height) : point(of: start)
        return PanelPicture("tile-\(field.rawValue)", settings).frame(width: size.width, height: size.height)
            .clipShape(RoundedRectangle(cornerRadius: 5))
            .overlay { if chosen == field { RoundedRectangle(cornerRadius: 7).strokeBorder(Look.amber, lineWidth: 3).padding(-3) } }
            .scaleEffect(isHeld ? 1.06 : 1).shadow(color: .black.opacity(isHeld ? 0.35 : 0), radius: 6, y: 4)
            .contentShape(Rectangle())
            .onTapGesture { withAnimation(.arrive) { chosen = chosen == field ? nil : field; page = start / StatPages.cells } }
            .gesture(LongPressGesture(minimumDuration: 0.22).sequenced(before: DragGesture(minimumDistance: 0, coordinateSpace: .named("screens"))).onChanged { value in
                guard case .second(true, let finger) = value, let finger else { return }
                if held == nil {
                    let from = point(of: start)
                    withAnimation(.arrive) { chosen = nil; held = Held(field: field, finger: finger.location, grip: CGSize(width: finger.startLocation.x - shift - from.x, height: finger.startLocation.y - from.y)) }
                }
                held?.finger = finger.location
                follow()
            }.onEnded { _ in withAnimation(.settle) { held = nil; edge = nil } })
            .offset(x: at.x, y: at.y).zIndex(isHeld ? 1 : 0)
            .transition(.scale(scale: 0.8).combined(with: .opacity))
            .accessibilityElement().accessibilityLabel(field.name).accessibilityAddTraits(chosen == field ? [.isButton, .isSelected] : .isButton)
            .accessibilityAction(named: "Earlier") { move(field, to: start - 1) }.accessibilityAction(named: "Later") { move(field, to: start + field.cells + 1) }
    }

    /// The other fields make room where the held one is.
    private func follow() {
        guard let held else { return }
        let width = UIScreen.main.bounds.width, start = (width - PanelScreen.size.width) / 2
        edge = held.finger.x < 26 ? -1 : held.finger.x > width - 26 ? 1 : nil
        let size = StatGrid.size(of: held.field)
        let middle = CGPoint(x: held.finger.x - held.grip.width + size.width / 2 - start, y: held.finger.y - held.grip.height + 27 - Self.rim)
        move(held.field, to: page * StatPages.cells + StatGrid.cell(at: middle) / held.field.cells * held.field.cells)
    }
    private func move(_ field: StatField, to cell: Int) {
        let new = StatPages.moving(field, to: max(0, cell), in: settings.fields)
        if new != settings.fields { withAnimation(.settle) { settings.fields = new } }
    }
    private func point(of cell: Int) -> CGPoint {
        let at = StatGrid.point(cell % StatPages.cells)
        return CGPoint(x: at.x + Self.rim + CGFloat(cell / StatPages.cells) * Self.step, y: at.y + Self.rim)
    }
    private static let tan = Color(hex: 0xAAAA55)

    // MARK: Below it

    private var line: some View {
        HStack(spacing: 10) {
            if pages.count > 1 {
                Text("Turns after").font(.look(15)).foregroundStyle(Look.inkSoft)
                StepKeys(name: "Seconds for each page", steps: Array(2...20), value: $settings.flip) { "\($0) s" }
            } else {
                Text(settings.fields.count == StatPages.most ? "It holds twelve fields" : "Hold a field to move it").font(.look(15)).foregroundStyle(Look.inkSoft)
            }
            Spacer(minLength: 0)
            if let chosen {
                RowKey(name: "Remove") { withAnimation(.settle) { settings.fields.removeAll { $0 == chosen }; self.chosen = nil } }
                    .disabled(settings.fields.count == 1).transition(.opacity)
            }
        }
        .animation(.arrive, value: pages.count > 1)
    }

    private var tray: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(group.rows, id: \.self) { row in HStack(spacing: 8) { ForEach(row, id: \.self) { sample($0) } } }
        }
        .frame(maxWidth: .infinity).id(group).transition(.opacity)
    }

    private func sample(_ field: StatField) -> some View {
        let isUsed = settings.fields.contains(field), size = StatGrid.size(of: field), scale: CGFloat = group == .ahead ? 2 / 3 : 1
        return Button { pick(field) } label: {
            PanelPicture("tile-\(field.rawValue)", settings).frame(width: size.width * scale, height: size.height * scale)
                // The list shows its first lines.
                .frame(height: StatGrid.cell.height * scale, alignment: .top).clipShape(RoundedRectangle(cornerRadius: 5 * scale))
                .opacity(isUsed ? 0.32 : 1)
                .overlay { if chosen == field { RoundedRectangle(cornerRadius: 7).strokeBorder(Look.amber, lineWidth: 3).padding(-3) } }
        }
        .buttonStyle(QuietPress()).disabled(!isUsed && chosen == nil && settings.fields.count >= StatPages.most)
        .accessibilityLabel(field.name).accessibilityValue(isUsed ? "On the panel" : "")
    }

    private func pick(_ field: StatField) {
        withAnimation(.settle) {
            if settings.fields.contains(field) {
                chosen = chosen == field ? nil : field
            } else if let old = chosen, let index = settings.fields.firstIndex(of: old) {
                settings.fields[index] = field; chosen = field
            } else if let next {
                settings.fields = StatPages.adding(field, at: next, to: settings.fields); aim = nil
            }
            page = (StatPages(settings.fields).start(of: field) ?? 0) / StatPages.cells
        }
    }
}

/// The fields in the tray, in the rows as they stand there.
enum StatGroup: String, CaseIterable {
    case ride = "Ride", time = "Time", body = "Body", ahead = "Ahead"
    var rows: [[StatField]] {
        switch self {
        case .ride: [[.speed, .averageSpeed, .grade], [.ridden, .toGo, .tripToGo], [.climbed, .toClimb, .elevation]]
        case .time: [[.moving, .timeToGo, .arrival], [.clock]]
        case .body: [[.heartRate, .power, .cadence], [.energy, .heartGraph], [.powerGraph]]
        case .ahead: [[.waypoint, .water], [.campsite, .lodging], [.resupply, .pharmacy], [.bikeShop, .waypoints]]
        }
    }
}
#endif
