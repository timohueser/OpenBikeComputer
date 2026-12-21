import SwiftUI
import OBCUI
import OBCDomain

struct JourneyPage: View {
    @Environment(NextStore.self) private var store
    let journey: Journey
    var reviewing = false
    @State private var section = "Elevation"
    @State private var fraction: Double?
    @State private var slide = 0
    @State private var gallery = false
    @State private var sending = false
    @State private var rename = false
    @State private var title = ""
    @State private var picked: Int?
    @Environment(\.accessibilityReduceMotion) private var reduced

    private var heading: String {
        if !journey.recorded { return "Planned route" }
        return reviewing ? journey.walking ? "Review hike" : "Review ride" : journey.walking ? "Hike" : "Ride"
    }
    private var focus: Coordinate? {
        guard let fraction, !journey.line.isEmpty else { return nil }
        return journey.line[PathMetrics(journey).index(fraction)].coordinate
    }
    var body: some View {
        VStack(spacing: 0) {
            if reviewing {
                HStack {
                    Button { store.recorder.reopen() } label: { Glyph("arrow.left", "Back to paused activity") }
                    Text(heading).font(.title3.bold())
                    Spacer()
                }.padding(.horizontal, 5).padding(.bottom, 8)
                    .foregroundStyle(Ink.onRust).background(Ink.rust.ignoresSafeArea(edges: .top))
            } else { Header(heading, back: true) }
            GeometryReader { geo in
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        media.frame(height: max(145, geo.size.height - (reviewing ? 302 : 343)))
                        VStack(alignment: .leading, spacing: 12) {
                            VStack(alignment: .leading, spacing: 5) {
                                HStack {
                                    Text(journey.name).font(.title.bold()).tracking(-0.7).lineLimit(2).minimumScaleFactor(0.75)
                                    if reviewing {
                                        Spacer()
                                        Button { title = journey.name; rename = true } label: { Glyph("pencil", "Rename activity") }
                                    }
                                }
                                HStack(spacing: 6) {
                                    Image(systemName: journey.sport.symbol)
                                    Text(journey.sport.label)
                                    Text("·")
                                    Text(journey.recorded ? journey.date.formatted(date: .abbreviated, time: .shortened) : Fmt.day(journey.date))
                                    Spacer(minLength: 0)
                                    if let companion = journey.companion {
                                        Label("With " + companion, systemImage: "person.2").foregroundStyle(Color.action)
                                    }
                                    if reviewing && journey.example { Text("Demo") }
                                }.font(.footnote.weight(.medium)).lineLimit(1).minimumScaleFactor(0.75).foregroundStyle(Ink.secondary)
                            }
                            Numbers(journey: journey).padding(.vertical, 3)
                            if journey.line.count > 1 {
                                if !reviewing {
                                    let third = journey.recorded ? "Splits" : "Stops"
                                    Strip([("Elevation","Elevation"), ("Surface","Surface"),(third,third)], $section)
                                }
                                detail.transition(.opacity)
                            } else if reviewing {
                                Text("No track yet. Go back and resume to record more points.").font(.subheadline).foregroundStyle(Ink.secondary)
                            }
                        }.padding(.horizontal, 16).padding(.top, 14).padding(.bottom, 8)
                    }
                }.scrollBounceBehavior(.basedOnSize)
            }
            if reviewing { reviewActions }
            else if !journey.recorded { routeActions }
        }
        .background(Ink.surface)
        .onChange(of: section) { fraction = nil; picked = nil }
        .fullScreenCover(isPresented: $gallery) { Gallery(journey: journey, index: slide) }
        .alert("Activity name", isPresented: $rename) {
            TextField("Name", text: $title)
            Button("Cancel", role: .cancel) {}
            Button("Done") { store.recorder.review.title = title }.disabled(title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        }
    }

    private var media: some View {
        HStack(spacing: 3) {
            Button { slide = 0; gallery = true } label: {
                RoutePreview(journey: journey, marker: focus)
                    .overlay(alignment: .topTrailing) {
                        Image(systemName: "arrow.up.left.and.arrow.down.right").font(.footnote.bold())
                            .padding(8).background(Ink.surface, in: RoundedRectangle(cornerRadius: 5)).padding(9)
                    }
                    .overlay(alignment: .bottomLeading) {
                        Text("© OSM · swisstopo").font(.system(size: 10)).padding(3).background(Ink.surface.opacity(0.9))
                    }
            }.accessibilityLabel("Expand map").disabled(journey.coordinates.isEmpty)
            if let shot = journey.shots.first {
                Button { slide = 1; gallery = true } label: {
                    Landscape(name: shot)
                        .overlay(alignment: .bottomTrailing) {
                            Label(journey.shots.count == 1 ? "TrailView" : "TrailView · \(journey.shots.count)", systemImage: "binoculars")
                                .font(.caption.bold()).padding(7).background(Ink.surface, in: RoundedRectangle(cornerRadius: 6)).padding(9)
                        }
                }.accessibilityLabel("TrailView shots")
            }
        }
    }

    @ViewBuilder private var detail: some View {
        if section == "Elevation" {
            Profile(journey: journey, fraction: $fraction).frame(height: 110)
            HStack {
                if let fraction {
                    Text(Fmt.km(fraction * journey.distance)).bold()
                    let m = PathMetrics(journey)
                    let i = m.index(fraction)
                    Text(Fmt.m(m.line[i].height ?? 0))
                    Text(String(format: "%+.0f%%", m.grades[i]))
                    Spacer()
                    Text(PathMetrics.materials[min(5, m.line[i].surface)])
                } else {
                    Label("High point " + Fmt.m(journey.highest), systemImage: "mountain.2")
                    Spacer()
                    if journey.recorded {
                        Text(journey.walking ? "\(Fmt.pace(journey.speed)) min/km" : String(format: "Avg. %.1f km/h", journey.speed))
                    } else {
                        Text("\(Fmt.m(journey.line.first?.height ?? 0)) → \(Fmt.m(journey.line.last?.height ?? 0))")
                    }
                }
            }.lineLimit(1).minimumScaleFactor(0.76).foregroundStyle(Ink.secondary).font(.footnote.weight(.medium))
        } else if section == "Surface" {
            Profile(journey: journey, fraction: $fraction, surfaces: true).frame(height: 62)
            SurfaceList(journey: journey)
        } else {
            points.frame(height: 166)
        }
    }

    private var points: some View {
        let metrics = PathMetrics(journey)
        let step = journey.walking ? 1000.0 : 5000.0
        let n = journey.recorded ? Int(ceil(journey.distance / step)) : journey.stops.count
        return ScrollView {
            LazyVStack(spacing: 0) {
                ForEach(0..<n, id: \.self) { i in
                    let line = metrics.line
                    let stop = journey.recorded ? nil : journey.stops[i]
                    let stopIndex = stop.map { s in line.indices.min { line[$0].coordinate.routeDistance(to: s.coordinate) < line[$1].coordinate.routeDistance(to: s.coordinate) } ?? 0 }
                    let f = stopIndex.map { metrics.fractions[$0] } ?? min(1, Double(i+1) * step/max(1,journey.distance))
                    Button { picked = i; fraction = f } label: {
                        HStack {
                            Image(systemName: journey.recorded ? "flag" : "mappin")
                            Text(stop?.label ?? (Fmt.km(Double(i)*step) + " – " + Fmt.km(f*journey.distance)))
                            Spacer()
                            if journey.recorded {
                                let start = metrics.index(Double(i)*step / max(1,journey.distance))
                                let end = metrics.index(f)
                                let gain = zip(line[start...end],line[start...end].dropFirst()).reduce(0.0) {
                                    $0 + max(0, ($1.1.height ?? 0) - ($1.0.height ?? 0))
                                }
                                Label(Fmt.m(gain), systemImage: "arrow.up.right")
                            } else { Text(Fmt.km(f*journey.distance)) }
                        }.padding(.horizontal, 6).font(.subheadline.weight(.medium)).frame(minHeight: 44)
                            .background(picked == i ? Ink.fill : .clear)
                    }
                    Divider()
                }
            }
        }
    }

    var routeActions: some View {
        HStack(spacing: 10) {
            Button { store.start(journey) } label: {
                Label(store.working.id == journey.id ? "Resume plan" : "Edit in Planner", systemImage: NextTab.planner.symbol)
                    .frame(maxWidth: .infinity)
            }.buttonStyle(Key(primary: true))
            if journey.line.count > 1 && !journey.estimated {
                Button { sending = true } label: {
                    Label(store.onDevice(journey) ? "On device" : "Send to device", systemImage: store.onDevice(journey) ? "checkmark" : "ipod")
                        .frame(maxWidth: .infinity)
                }.buttonStyle(Key())
                .confirmationDialog("Send \(journey.name) to \(store.device.name)?", isPresented: $sending, titleVisibility: .visible) {
                    Button("Send") { store.send(journey) }
                    Button("Cancel", role: .cancel) {}
                }
            }
        }.padding(14).background(Ink.surface2).overlay(alignment: .top) { Divider() }
    }

    var reviewActions: some View {
        VStack(spacing: 9) {
            Text("Hold to confirm").font(.footnote.weight(.medium)).foregroundStyle(Ink.secondary)
            HStack(spacing: 12) {
                HoldKey(title: "Discard", icon: "trash", destructive: true) { store.recorder.reset() }
                    .accessibilityIdentifier("hold.discard")
                HoldKey(title: "Save activity", icon: "checkmark") { store.finishRide(journey) }
                    .disabled(journey.line.count < 2)
                    .opacity(journey.line.count < 2 ? 0.45 : 1)
                    .accessibilityIdentifier("hold.save")
            }
        }.padding(.horizontal, 16).padding(.vertical, 12).background(Ink.page).overlay(alignment: .top) { Divider() }
    }
}

private struct Gallery: View {
    let journey: Journey
    @State var index: Int
    @State private var fill = true
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        VStack(spacing: 0) {
            Header(journey.name, back: true)
            if index == 0 {
                DayMap(lines: [journey.coordinates], recording: journey.recorded)
            } else if let image = Atlas.image(journey.shots[index-1]) {
                GeometryReader { geometry in
                    Image(uiImage: image).resizable().aspectRatio(contentMode: fill ? .fill : .fit)
                        .frame(width: geometry.size.width, height: geometry.size.height).clipped()
                        .contentShape(Rectangle()).onTapGesture { fill.toggle() }
                        .gesture(DragGesture(minimumDistance: 28).onEnded { v in swipe(v.translation.width > 0 ? -1 : 1) })
                }.background(Color.black)
            }
            if !journey.shots.isEmpty {
                HStack {
                    Button { swipe(-1) } label: { Glyph("chevron.left","Previous") }
                    Spacer()
                    Text(index == 0 ? "Route map" : "TrailView · \(index) / \(journey.shots.count)").font(.headline)
                    Spacer()
                    Button { swipe(1) } label: { Glyph("chevron.right","Next") }
                }.buttonStyle(Key()).padding()
            }
        }.background(Ink.page)
    }
    private func swipe(_ step: Int) {
        let n = journey.shots.count+1
        index = (index+step+n)%n
    }
}
