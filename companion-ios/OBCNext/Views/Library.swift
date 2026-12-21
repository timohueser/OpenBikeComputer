import SwiftUI
import OBCUI
import OBCDomain
import OBCFormats
import OBCPlanner
import UniformTypeIdentifiers

struct LibraryFilter {
    var sport = 0
    var bikes: Set<RouteActivity> = []
    var shared = false
    var minimum = 0.0
    var maximum = 200.0
    var sort = "Recent"
    var active: Bool { sport != 0 || shared || minimum > 0 || maximum < 200 || sort != "Recent" }
    func accepts(_ r: Journey) -> Bool {
        guard sport == 0 || (sport == 2 ? r.walking : !r.walking && (bikes.isEmpty || bikes.contains(r.sport))) else { return false }
        let km = r.distance/1000
        return (!shared || r.companion != nil) && km >= minimum && (maximum == 200 || km <= maximum)
    }
}

struct LibraryPage: View {
    @Environment(NextStore.self) private var store
    @State private var map = false
    @State private var search = ""
    @State private var filter = LibraryFilter()
    @State private var showingFilter = false
    @State private var importing = false
    @State private var selected = 0
    @State private var fit = 0
    @FocusState private var searching: Bool

    private var results: [Journey] {
        let list = store.activities ? store.rides : store.visiblePlans
        let rows = list.filter { item in
            filter.accepts(item) && (search.isEmpty || ([item.name, item.companion ?? "", item.sport.label] + item.stops.map(\.label))
                .contains { $0.localizedCaseInsensitiveContains(search) })
        }
        switch filter.sort {
        case "Distance": return rows.sorted { $0.distance > $1.distance }
        case "Ascent": return rows.sorted { $0.ascent > $1.ascent }
        case "Name": return rows.sorted { $0.name < $1.name }
        default: return rows
        }
    }

    var body: some View {
        @Bindable var store = store
        let rows = results
        VStack(spacing: 0) {
            Header("Library") {
                Menu {
                    Button("Plan a route", systemImage: "point.topleft.down.to.point.bottomright.curvepath") { store.start() }
                    Button("Import GPX", systemImage: "square.and.arrow.down") { importing = true }
                } label: { Label("Add", systemImage: "plus").padding(.horizontal, 12) }
                    .buttonStyle(Key(primary: true, height: 40))
            }
            VStack(spacing: 12) {
                HStack(spacing: 14) {
                    Strip([(false,"Routes"),(true,"Activities")], $store.activities)
                    HStack(spacing: 0) {
                        ForEach([false,true], id: \.self) { on in
                            Button { map = on; searching = false } label: {
                                Glyph(on ? "map" : "list.bullet", on ? "Map" : "List")
                                    .foregroundStyle(on == map ? Color.action : Ink.secondary)
                                    .background(on == map ? Ink.amber.opacity(0.23) : Ink.surface)
                            }.accessibilityAddTraits(map == on ? .isSelected : [])
                            if !on { Divider().frame(height: 44) }
                        }
                    }
                    .clipShape(RoundedRectangle(cornerRadius: 7))
                    .overlay(RoundedRectangle(cornerRadius: 7).strokeBorder(Color.rule))
                    .shadow(color: Color.rule, radius: 0, y: 1)
                }
                HStack(spacing: 10) {
                    HStack(spacing: 8) {
                        Image(systemName: "magnifyingglass").foregroundStyle(Ink.secondary)
                        TextField(store.activities ? "Search activities" : "Search routes or places", text: $search)
                            .focused($searching).autocorrectionDisabled().submitLabel(.search)
                            .font(.subheadline)
                        if !search.isEmpty { Button { search = "" } label: { Image(systemName: "xmark.circle.fill") }.accessibilityLabel("Clear") }
                    }.padding(.horizontal, 12).frame(height: 44)
                        .background(Ink.surface, in: RoundedRectangle(cornerRadius: 7))
                        .overlay(RoundedRectangle(cornerRadius: 7).strokeBorder(Color.rule))
                    Button { searching = false; showingFilter = true } label: { Glyph("slider.horizontal.3", "Filter and sort") }
                        .buttonStyle(Key(primary: filter.active, height: 44))
                }
            }.padding(.horizontal, 16).padding(.vertical, 13).background(Ink.surface2)
            if store.activities && store.device.connected && (!store.waiting.isEmpty || store.device.syncing) {
                HStack {
                    Label(store.device.syncing ? "Syncing activities…" : "\(store.waiting.count) new on device", systemImage: "ipod")
                        .font(.subheadline)
                    Spacer()
                    Button { store.sync() } label: { Label("Sync", systemImage: "arrow.triangle.2.circlepath").padding(.horizontal, 12) }
                        .buttonStyle(Key(height: 40)).disabled(store.device.syncing)
                }.padding(.horizontal, 16).padding(.bottom, 14)
            }
            Divider()
            if rows.isEmpty {
                if !search.isEmpty || filter.active {
                    ContentUnavailableView {
                        Label("No matches", systemImage: "magnifyingglass")
                    } actions: {
                        Button("Clear filters and search") { filter = LibraryFilter(); search = "" }
                    }
                } else {
                    ContentUnavailableView {
                        Label(store.activities ? "No activities yet" : "No saved routes",
                              systemImage: store.activities ? "record.circle" : NextTab.planner.symbol)
                    } actions: {
                        Button {
                            if store.activities { store.switchTab(.record) } else { store.start() }
                        } label: {
                            Text(store.activities ? "Go to Record" : "Plan a route").padding(.horizontal, 22)
                        }.buttonStyle(Key(primary: true))
                    }
                }
            } else if map {
                mapView(rows)
            } else {
                ScrollView {
                    LazyVStack(spacing: 0) {
                        ForEach(rows) { JourneyRow(journey: $0) }
                    }.padding(.horizontal, 16)
                }.scrollDismissesKeyboard(.immediately).background(Ink.surface)
            }
        }
        .onChange(of: rows.map(\.id)) { selected = 0; fit += 1 }
        .onChange(of: store.activities) { search = ""; filter = LibraryFilter() }
        .sheet(isPresented: $showingFilter) { FilterPage(filters: $filter, draft: filter, plans: !store.activities) }
        .fileImporter(isPresented: $importing, allowedContentTypes: [UTType(filenameExtension: "gpx") ?? .xml]) { result in
            do {
                let url = try result.get()
                let access = url.startAccessingSecurityScopedResource()
                defer { if access { url.stopAccessingSecurityScopedResource() } }
                let route = try GPXRouteDecoder().decode(Data(contentsOf: url))
                let line = route.points
                guard let plan = PlannerPlan.keptLine(line) else { store.error = "No track in this file."; return }
                var item = Journey(title: route.name ?? url.deletingPathExtension().lastPathComponent,
                                   plan: plan, line: line.map { TrackSample($0.coordinate, $0.elevationMeters) })
                item.measure()
                item.seconds = item.distance / 4.5
                store.start(item)
            } catch { store.error = error.localizedDescription }
        }
    }

    private func mapView(_ rows: [Journey]) -> some View {
        let index = min(selected, rows.count-1)
        let item = rows[index]
        return VStack(spacing: 0) {
            DayMap(lines: rows.map(\.coordinates), focus: fit == 0 ? rows.flatMap(\.coordinates) : item.coordinates, revision: fit)
                .overlay(alignment: .topTrailing) {
                    Button { fit = 0 } label: { Glyph("arrow.up.left.and.arrow.down.right", "Fit all") }
                        .buttonStyle(Key()).padding()
                }
            HStack(spacing: 3) {
                Button { selected = (index+rows.count-1)%rows.count; fit += 1 } label: { Glyph("chevron.left","Previous") }
                JourneyRow(journey: item, compact: true)
                Button { selected = (index+1)%rows.count; fit += 1 } label: { Glyph("chevron.right","Next") }
            }
        }
    }
}

private struct FilterPage: View {
    @Binding var filters: LibraryFilter
    @State var draft: LibraryFilter
    let plans: Bool
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        NavigationStack {
            Form {
                Section("Activity") {
                    Strip([(0,"All"),(1,"Cycling"),(2,"Hiking")], $draft.sport)
                    if draft.sport != 2 {
                        ForEach(RouteActivity.allCases.filter { $0 != .hiking }, id: \.rawValue) { sport in
                            Button {
                                draft.sport = 1
                                if !draft.bikes.insert(sport).inserted { draft.bikes.remove(sport) }
                            } label: {
                                HStack {
                                    Label(sport.label, systemImage: sport.symbol)
                                    Spacer()
                                    if draft.bikes.contains(sport) { Image(systemName: "checkmark") }
                                }.frame(minHeight: 44)
                            }
                        }
                    }
                    if plans { Toggle("Shared routes only", isOn: $draft.shared) }
                }
                Section("Distance · \(Int(draft.minimum)) – \(Int(draft.maximum))\(draft.maximum == 200 ? "+" : "") km") {
                    Slider(value: $draft.minimum, in: 0...200, step: 1).accessibilityLabel("Minimum distance")
                        .onChange(of: draft.minimum) { draft.maximum = max(draft.minimum, draft.maximum) }
                    Slider(value: $draft.maximum, in: 0...200, step: 1).accessibilityLabel("Maximum distance")
                        .onChange(of: draft.maximum) { draft.minimum = min(draft.minimum,draft.maximum) }
                }
                Picker("Sort by", selection: $draft.sort) {
                    ForEach(["Recent","Name","Distance","Ascent"], id: \.self) { Text($0) }
                }
            }.navigationTitle("Filter & sort").navigationBarTitleDisplayMode(.inline)
                .onChange(of: draft.sport) { if draft.sport != 1 { draft.bikes.removeAll() } }
                .toolbar { Button("Reset") { draft = LibraryFilter() } }
                .safeAreaInset(edge: .bottom) {
                    Button { filters = draft; dismiss() } label: { Text("Show results").frame(maxWidth: .infinity) }
                        .buttonStyle(Key(primary: true)).padding()
                }
        }.tint(.action)
    }
}

struct ExplorePage: View {
    @Environment(NextStore.self) private var store
    @State private var hiking = false
    var body: some View {
        VStack(spacing: 0) {
            Header("Explore")
            ScrollView {
                Landscape(name: "trailview").frame(height: 205)
                VStack(alignment: .leading, spacing: 14) {
                    Text("Central Switzerland").font(.title.bold())
                    Strip([(false, "Cycling"),(true,"Hiking")], $hiking)
                    if store.samples.isEmpty {
                        Text("Enable examples to browse the sample region.").foregroundStyle(Ink.secondary)
                    }
                    ForEach(store.samples.prefix(12).filter { $0.walking == hiking }) { JourneyRow(journey: $0) }
                }.padding()
            }
        }
    }
}
