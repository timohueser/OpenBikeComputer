import SwiftUI
import OBCUI
import OBCDomain
import OBCPlanner

struct PlannerPage: View {
    @Environment(NextStore.self) private var store
    @AppStorage("routePlaces") private var showPlaces = true
    @State private var categories = Set(DayMap.placeGroups.map(\.id))
    @State private var places = false
    @State private var mode = "Profile"
    @State private var fit = 0
    @State private var hidden = false
    @State private var selected: String?
    @State private var candidate: PlannerPreviewPlace?
    @State private var moving = false
    @State private var fraction: Double?
    @State private var text = ""
    @State private var searching = false
    @State private var results: [PlannerPreviewPlace] = []
    @State private var trail = false
    @State private var title = ""
    @State private var naming: Naming?
    @State private var confirmDiscard = false
    @FocusState private var focused: Bool
    private enum Naming: String, Identifiable {
        case save = "Save route", copy = "Make a copy", point = "Rename waypoint", rename = "Rename route"
        var id: String { rawValue }
    }
    private var item: Journey { store.working }
    private var points: [PlanPoint] { item.plan.routePoints }
    private var point: PlanPoint? { item.plan.points.first { $0.id == selected } }
    private var focus: [Coordinate] {
        if searching && !results.isEmpty { return results.map(\.coordinate) }
        if let candidate, !text.isEmpty { return [candidate.coordinate] }
        if item.coordinates.isEmpty {
            return store.samples.first?.coordinates ?? DayPlanner.example.routePoints.map(\.coordinate)
        }
        return item.coordinates
    }
    private var cursor: Coordinate? {
        guard let fraction, !item.line.isEmpty else { return nil }
        return item.line[PathMetrics(item).index(fraction)].coordinate
    }
    var body: some View {
        VStack(spacing: 0) {
            topbar
            ZStack(alignment: .topTrailing) {
                map
                if !searching { mapKeys }
                if moving {
                    Button("Tap the new position · Cancel") { clear() }
                        .buttonStyle(Key()).padding().frame(maxWidth: .infinity)
                }
            }.clipped()
            if searching {
                PlannerSearch(journey: item, text: $text, results: $results, choose: select)
            } else {
                bottom
                    .frame(height: mode == "Waypoints" ? 298 : 207, alignment: .top)
                    .padding(.horizontal, 14)
                    .background(Ink.surface)
                    .overlay(alignment: .top) { Divider() }
            }
        }
        .onChange(of: results.map(\.coordinate)) { if !results.isEmpty { fit += 1 } }
        .onChange(of: searching) { store.plannerExpanded = searching }
        .onChange(of: item.id) { clear(); mode = "Profile"; hidden = false; fit += 1 }
        .onChange(of: store.tab) { if store.tab != .planner { endSearch() } }
        .onChange(of: item.plan) { fraction = nil }
        .onChange(of: mode) { fraction = nil }
        .sheet(isPresented: $places) { PlacesPanel(categories: $categories) }
        .fullScreenCover(isPresented: $trail) { TrailView(journey: item, fraction: fraction ?? 0.48) }
        .alert(naming?.rawValue ?? "", isPresented: Binding(get: { naming != nil }, set: { if !$0 { naming = nil } }),
               presenting: naming) { action in
            TextField("Name", text: $title)
            Button("Cancel", role: .cancel) {}
            Button(action == .save ? "Save to Library" : "Done") {
                if action == .point, let selected {
                    store.edit { plan in
                        if let i = plan.points.firstIndex(where: { $0.id == selected }) { plan.points[i].label = title }
                    }
                    clear()
                } else { store.save(title, copy: action == .copy) }
            }.disabled(title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
        .confirmationDialog("Discard changes?", isPresented: $confirmDiscard, titleVisibility: .visible) {
            Button("Discard changes", role: .destructive) { clear(); store.discard() }
            Button("Keep editing", role: .cancel) {}
        }
    }

    private var map: some View {
        DayMap(lines: [item.coordinates], points: item.plan.points,
               places: searching ? results : candidate.map { [$0] } ?? [],
               selected: selected ?? candidate?.id, cursor: cursor, focus: focus, revision: fit,
               showsLine: !hidden, categories: showPlaces ? categories : [],
               select: { id in
                   endSearch()
                   candidate = nil
                   selected = selected == id ? nil : id
                   moving = false
               }, choose: select, drag: { id, target in relocate(id, target) })
    }

    private var topbar: some View {
        HStack(spacing: 10) {
            if searching {
                Button { endSearch() } label: { Glyph("arrow.left", "Back to map") }
            } else { Signpost() }
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass")
                if searching {
                    TextField("Search or ask…", text: $text, prompt: Text("Search or ask…").foregroundColor(Ink.onRust.opacity(0.85)))
                        .accessibilityIdentifier("planner.query")
                        .onAppear { focused = true }
                        .focused($focused).tint(Ink.onRust).autocorrectionDisabled().submitLabel(.search)
                        .onSubmit { focused = false }
                    if !text.isEmpty {
                        Button { text = ""; focused = true } label: { Image(systemName: "xmark.circle.fill") }.accessibilityLabel("Clear")
                    }
                } else {
                    Button {
                        clear()
                        searching = true
                        focused = true
                    } label: {
                        Text("Search or ask…").frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    }.accessibilityIdentifier("planner.search")
                }
            }
            .font(.subheadline.weight(.medium)).padding(.horizontal, 11).frame(height: 44)
            .background(.black.opacity(0.21), in: RoundedRectangle(cornerRadius: 7))
            .overlay(RoundedRectangle(cornerRadius: 7).strokeBorder(Ink.onRust.opacity(0.4)))
            .contentShape(Rectangle()).onTapGesture {
                if !searching { clear(); searching = true; focused = true }
            }
            if !searching { saveMenu }
        }
        .padding(.horizontal, 13).padding(.bottom, 7).padding(.top, 4)
        .foregroundStyle(Ink.onRust)
        .background(Ink.rust.ignoresSafeArea(edges: .top))
    }

    private var saveMenu: some View {
        Menu {
            if points.count > 0 {
                Button(store.dirty ? "Save" : "Rename route", systemImage: "square.and.arrow.down") {
                    title = item.name; naming = store.dirty ? .save : .rename
                }.disabled(store.routing)
                if item.line.count > 1 {
                    Button("Make a copy",systemImage: "doc.on.doc") {
                        title = item.name + " (copy)"; naming = .copy
                    }.disabled(store.routing)
                    if !store.dirty && !item.estimated {
                        Button("Send to device",systemImage: "ipod") { store.send(item) }
                    }
                }
            }
            Menu("Activity · " + item.sport.label) {
                ForEach(RouteActivity.allCases, id: \.self) { sport in
                    Button(sport.label,systemImage: sport.symbol) { store.edit { $0.bike = sport.rawValue } }
                }
            }
            Button("New route",systemImage: "plus") { store.start() }
            if store.dirty {
                Button("Discard changes", systemImage: "trash", role: .destructive) { confirmDiscard = true }
            }
        } label: {
            HStack(spacing: 5) {
                Text(store.dirty || points.isEmpty ? "Save" : "Saved")
                Image(systemName: "chevron.down").font(.caption.bold())
            }.padding(.horizontal, 10)
        }.buttonStyle(Key(primary: store.dirty || points.isEmpty, height: 42))
            .tint(.action).accessibilityIdentifier("planner.save")
    }

    private var mapKeys: some View {
        VStack(spacing: 10) {
            Button { fit += 1 } label: { Glyph("arrow.up.left.and.arrow.down.right","Fit route") }
            Button { hidden.toggle() } label: { Glyph(hidden ? "eye.slash" : "eye", hidden ? "Show route" : "Hide route") }
            Button { showPlaces = true; places = true } label: { Glyph("mappin.and.ellipse","Places") }
            Button { trail = true } label: { Glyph("binoculars","TrailView") }.disabled(item.line.count < 2)
        }.buttonStyle(Key(height: 44)).padding(12)
    }

    @ViewBuilder private var bottom: some View {
        if candidate != nil || point != nil {
            choice
        } else {
            VStack(spacing: 9) {
                HStack(spacing: 4) {
                    Strip(["Profile","Surface","Waypoints"].map { ($0,$0) },$mode)
                    Button { store.rewind(forward: false) } label: { Glyph("arrow.uturn.backward", "Undo") }.disabled(store.undo.isEmpty)
                    Button { store.rewind(forward: true) } label: { Glyph("arrow.uturn.forward","Redo") }.disabled(store.redo.isEmpty)
                }.padding(.top, 9)
                if points.count < 2 {
                    VStack(spacing: 10) {
                        Image(systemName: points.isEmpty ? "mappin.and.ellipse" : "flag").font(.title2)
                        Text(points.isEmpty ? "Choose your start" : "Where to?").font(.headline)
                        Text(points.isEmpty ? "Tap the map or search for a place." : "Starting at \(points[0].label)")
                            .font(.subheadline).foregroundStyle(Ink.secondary).lineLimit(1)
                    }.frame(maxHeight: .infinity)
                } else {
                    summary
                    switch mode {
                    case "Waypoints": waypointList
                    case "Surface":
                        Profile(journey: item, fraction: $fraction, surfaces: true).frame(height: 52)
                        SurfaceList(journey: item)
                    default: Profile(journey: item, fraction: $fraction).frame(height: 101)
                    }
                }
            }
        }
    }

    @ViewBuilder private var summary: some View {
        if store.routing {
            HStack { ProgressView(); Text("Finding a route…") }.font(.subheadline).frame(height: 29)
        } else if let problem = store.routingIssue {
            Button {
                store.route()
            } label: {
                Text(problem).lineLimit(1); Text("Retry").bold()
            }.font(.footnote).foregroundStyle(Ink.danger).frame(height: 29)
        } else if let fraction, !item.line.isEmpty {
            let metrics = PathMetrics(item)
            let i = metrics.index(fraction)
            Button { self.fraction = nil } label: {
                HStack {
                    Text(Fmt.km(item.distance * fraction))
                    Text(Fmt.m(metrics.line[i].height ?? 0))
                    Text(String(format: "%+.0f%%",metrics.grades[i]))
                    Spacer()
                    Text(PathMetrics.materials[min(5,metrics.line[i].surface)])
                    Image(systemName: "xmark.circle.fill")
                }.font(.footnote.bold()).lineLimit(1).frame(height: 29)
            }
        } else {
            HStack(spacing: 4) {
                Text(Fmt.km(item.distance))
                Spacer()
                Image(systemName: "arrow.up.right"); Text(Fmt.m(item.ascent))
                Spacer()
                Image(systemName: "arrow.down.right"); Text(Fmt.m(item.descent))
                Spacer()
                Image(systemName: "clock"); Text(Fmt.time(item.seconds))
            }.font(.footnote.bold()).monospacedDigit().lineLimit(1).minimumScaleFactor(0.74).frame(height: 29)
        }
    }

    private var waypointList: some View {
        List {
            ForEach(Array(item.stops.enumerated()), id: \.element.id) { index, p in
                HStack {
                    Text("\(index+1)").font(.caption.bold()).foregroundStyle(Color.action)
                    Text(p.label).font(.subheadline.bold()).lineLimit(1)
                    Spacer()
                    Button { selected = p.id; title = p.label; naming = .point } label: { Glyph("pencil","Rename " + p.label) }
                    Button { remove(p.id) } label: { Glyph("trash","Remove " + p.label) }
                }
                .buttonStyle(.borderless)
                .listRowInsets(.init(top: 0, leading: 5, bottom: 0, trailing: 0))
                .listRowBackground(Ink.surface)
            }.onMove { offsets, target in
                var stops = item.stops
                stops.move(fromOffsets: offsets, toOffset: target)
                var ordered: [PlanPoint] = []
                for stop in stops {
                    if let pos = points.firstIndex(where: { $0.id == stop.id }), pos > 0 {
                        let group = points[..<pos].reversed().prefix { $0.kind == .via }
                        if pos > group.count, ordered.last?.id == points[pos-group.count-1].id { ordered += group.reversed() }
                    }
                    ordered.append(stop)
                }
                update(ordered)
            }
        }.listStyle(.plain).environment(\.editMode,.constant(.active)).scrollContentBackground(.hidden)
    }

    private var choice: some View {
        VStack(spacing: 15) {
            HStack {
                Image(systemName: "mappin.and.ellipse").foregroundStyle(Color.action)
                Text(candidate?.name ?? point?.label ?? "Map point").font(.headline).lineLimit(1)
                Spacer()
                Button { clear() } label: { Glyph("xmark", "Cancel") }
            }
            if let candidate {
                if points.count > 1 {
                    HStack {
                        Button { insert(candidate, .via) } label: { Label("Shape",systemImage: NextTab.planner.symbol).frame(maxWidth: .infinity) }
                            .buttonStyle(Key(primary: true))
                        Button { insert(candidate, .waypoint) } label: { Label("Visit",systemImage: "flag").frame(maxWidth: .infinity) }.buttonStyle(Key())
                    }
                }
                HStack {
                    Button { insert(candidate, .start) } label: { Label("Start here",systemImage: "play").frame(maxWidth: .infinity) }
                        .buttonStyle(Key(primary: points.isEmpty))
                    if !points.isEmpty {
                        Button { insert(candidate, .finish) } label: { Label("Finish here",systemImage: "flag.checkered").frame(maxWidth: .infinity) }
                            .buttonStyle(Key(primary: points.count == 1))
                    }
                }
            } else if let point {
                HStack(spacing: 12) {
                    Button { moving = true } label: { Label("Move",systemImage: "arrow.up.and.down.and.arrow.left.and.right").frame(maxWidth: .infinity) }
                    Button { title = point.label; naming = .point } label: { Label("Rename",systemImage: "pencil").frame(maxWidth: .infinity) }
                }.buttonStyle(Key())
                HStack {
                    if ![.start,.finish].contains(point.kind) {
                        Button(point.kind == .via ? "Make waypoint" : "Make shaping point") {
                            var all = points
                            if let i = all.firstIndex(where: { $0.id == point.id }) {
                                all[i].kind = point.kind == .via ? .waypoint : .via
                                update(all)
                            }
                        }
                    }
                    Spacer()
                    Button { remove(point.id) } label: { Label("Remove",systemImage: "trash").foregroundStyle(Ink.danger) }
                }.font(.subheadline.bold()).frame(minHeight: 44)
            }
        }.padding(.top, 9)
    }

    private func endSearch() {
        focused = false
        searching = false
        results = []
        text = ""
    }
    private func clear() {
        selected = nil
        candidate = nil
        moving = false
        fraction = nil
        endSearch()
    }
    private func select(_ place: PlannerPreviewPlace) {
        if moving, let selected { relocate(selected, place.coordinate); return }
        let fromSearch = searching
        clear()
        if place.name == "Map point",
           let nearest = store.samples.flatMap(\.stops).min(by: {
               $0.coordinate.routeDistance(to: place.coordinate) < $1.coordinate.routeDistance(to: place.coordinate)
           }), nearest.coordinate.routeDistance(to: place.coordinate) < 2000 {
            candidate = .init(id: place.id, name: nearest.label, coordinate: place.coordinate)
        } else {
            candidate = place
        }
        if fromSearch { text = place.name; fit += 1 }
    }
    private func update(_ input: [PlanPoint]) {
        var next = input
        for i in next.indices {
            if i == 0 { next[i].kind = .start }
            else if i == next.count-1 { next[i].kind = .finish }
            else if next[i].kind != .via { next[i].kind = .waypoint }
        }
        store.edit {
            $0.points = next + $0.markers
            $0.loop = nil
            $0.routeOrder = next.dropFirst().dropLast().map(\.id)
        }
        clear()
    }
    private func insert(_ p: PlannerPreviewPlace,_ kind: PlanPoint.Kind) {
        var all = points
        let point = PlanPoint(id: UUID().uuidString, label: p.name, coordinate: p.coordinate, kind: kind)
        if kind == .start { all.insert(point, at: 0) }
        else if kind == .finish { all.append(point) }
        else {
            let line = MeasuredLine(routePoints: item.coordinates.map { RoutePoint(coordinate: $0) })
            func order(_ c: Coordinate) -> Double { line.projection(of: c, near: line.length/2, window: line.length).distance }
            let at = order(p.coordinate)
            let i = all.dropFirst().firstIndex { order($0.coordinate) >= at } ?? all.count-1
            all.insert(point,at: i)
        }
        update(all)
    }
    private func remove(_ id: String) { update(points.filter { $0.id != id }) }
    private func relocate(_ id: String,_ coordinate: Coordinate) {
        var all = points
        if let i = all.firstIndex(where: { $0.id == id }) {
            all[i].coordinate = coordinate
            update(all)
        }
    }
}
