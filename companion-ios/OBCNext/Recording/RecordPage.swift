import SwiftUI
import OBCUI
import OBCPlanner
import OBCDomain

struct RecordPage: View {
    @Environment(NextStore.self) private var store
    @Environment(\.accessibilityReduceMotion) private var reduce
    @AppStorage("demoRecord") private var demo = true
    @State private var choosing = false
    @State private var data = false
    @State private var graph = false
    @State private var fit = 0
    @State private var follow = true
    private var recorder: Recorder { store.recorder }
    private var walking: Bool { recorder.sport == .hiking }
    private var simulated: Bool { store.examples && demo }
    private var sample: Journey? { store.samples.first { $0.sport == recorder.sport } }

    var body: some View {
        VStack(spacing: 0) {
            switch recorder.phase {
            case .ready: ready
            case .running, .paused:
                TimelineView(.periodic(from: .now, by: 1)) { _ in
                    active(recorder.track())
                }
            case .review: JourneyPage(journey: recorder.review, reviewing: true)
            }
        }
        .background(Ink.surface)
        .animation(reduce ? nil : .easeInOut(duration: 0.18), value: recorder.phase)
        .onChange(of: recorder.phase) {
            if recorder.phase == .ready { data = false; graph = false; follow = true }
        }
        .sheet(isPresented: $choosing) { chooseCourse }
        .alert("Location", isPresented: Binding(get: { recorder.problem != nil }, set: { if !$0 { recorder.problem = nil } })) {
            Button("OK") { recorder.problem = nil }
        } message: { Text(recorder.problem ?? "") }
    }

    private var ready: some View {
        VStack(spacing: 0) {
            Header("Record")
            GeometryReader { geo in
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        Group {
                            if let route = recorder.course {
                                RoutePreview(journey: route)
                            } else {
                                Landscape(name: sample?.shots.first ?? (walking ? "trailview" : "vista-main-0"))
                            }
                        }.frame(height: max(150, geo.size.height-353)).clipped()
                            .animation(reduce ? nil : .easeInOut(duration: 0.18), value: recorder.sport)
                        VStack(alignment: .leading, spacing: 16) {
                            HStack(alignment: .firstTextBaseline) {
                                Text(walking ? "Ready to hike?" : "Ready to ride?").font(.title2.bold()).tracking(-0.45)
                                Spacer(minLength: 4)
                                if store.examples {
                                    Menu {
                                        Button("Demo · 30×", systemImage: "play.circle") { demo = true }
                                        Button("Phone GPS", systemImage: "location") { demo = false }
                                    } label: {
                                        HStack(spacing: 4) {
                                            Image(systemName: simulated ? "play.circle" : "location")
                                            Text(simulated ? "Demo · 30×" : "GPS")
                                            Image(systemName: "chevron.down").font(.caption2)
                                        }.font(.footnote.weight(.semibold)).foregroundStyle(Color.action).frame(minHeight: 44)
                                    }
                                    .accessibilityLabel("Recording source")
                                }
                            }.lineLimit(1).minimumScaleFactor(0.82)
                            HStack(spacing: 6) {
                                ForEach(RouteActivity.allCases, id: \.self) { sport in
                                    let chosen = recorder.sport == sport
                                    Button { recorder.sport = sport } label: {
                                        VStack(spacing: 7) {
                                            Image(systemName: sport.symbol).font(.system(size: 22, weight: .medium))
                                            Text(sport.label).font(.caption.weight(.semibold))
                                        }.frame(maxWidth: .infinity, minHeight: 71)
                                    }.buttonStyle(Key(primary: chosen, height: 71))
                                        .accessibilityAddTraits(chosen ? .isSelected : [])
                                }
                            }
                            Button { choosing = true } label: {
                                VStack {
                                    Divider()
                                    TitleRow(symbol: NextTab.planner.symbol,
                                             title: recorder.course?.name ?? "Choose a route",
                                             detail: recorder.course.map { Fmt.km($0.distance) + " · " + Fmt.m($0.ascent) + " ascent" } ?? "Optional · record freely")
                                    Divider()
                                }
                            }.accessibilityIdentifier("record.course")
                            Button {
                                recorder.begin(example: simulated ? sample : nil)
                            } label: {
                                HStack(spacing: 9) {
                                    Image(systemName: "record.circle.fill").foregroundStyle(Ink.danger)
                                    Text(walking ? "Start hike" : "Start ride")
                                }.font(.headline).frame(maxWidth: .infinity)
                            }.buttonStyle(Key(primary: true, height: 55)).accessibilityIdentifier("record.start")
                            Text(simulated ? "Demo mode · your GPS stays off." : "Keep OBC Next open while recording with GPS.")
                                .font(.footnote).foregroundStyle(Ink.secondary).frame(maxWidth: .infinity)
                        }.padding(.horizontal, 16).padding(.top, 8).padding(.bottom, 10)
                    }
                }.scrollBounceBehavior(.basedOnSize)
            }
        }
    }

    private var chooseCourse: some View {
        NavigationStack {
            List {
                Button { recorder.choose(nil); choosing = false } label: {
                    TitleRow(symbol: "location", title: "No route", detail: "Record freely")
                }
                ForEach(store.visiblePlans.filter { $0.line.count > 1 && !$0.estimated }) { item in
                    Button { recorder.choose(item); choosing = false } label: {
                        HStack(spacing: 12) {
                            RoutePicture(journey: item).frame(width: 76,height: 57).clipShape(RoundedRectangle(cornerRadius: 6))
                            VStack(alignment: .leading) {
                                Text(item.name).font(.headline)
                                Text(Fmt.km(item.distance) + " · " + item.sport.label).font(.subheadline)
                            }
                        }
                    }
                }
            }.navigationTitle("Choose a route").navigationBarTitleDisplayMode(.inline)
                .toolbar { Button("Cancel") { choosing = false } }
        }
    }

    private func active(_ ride: Journey) -> some View {
        let q = ride.line.last
        let live = recorder.phase == .running
        let speed = live ? recorder.reading.flatMap { $0.speed >= 0 ? $0.speed * 3.6 : nil } ?? ride.speed : 0
        let focus = follow ? q.map { [$0.coordinate] } : nil
        let history = ride.coordinates
        let route = recorder.course?.coordinates ?? []
        return VStack(spacing: 0) {
            HStack(spacing: 10) {
                Image(systemName: live ? "record.circle" : "pause.fill")
                Text(Fmt.clock(ride.seconds)).font(.title3.monospaced().bold())
                Spacer()
                Text(live ? ride.example ? "Demo · 30×" : recorder.reading == nil ? "Finding GPS" : "GPS" : "Paused")
                    .font(.footnote.bold())
                Button { recorder.locked = true } label: { Glyph("lock.open", "Lock screen") }
            }.padding(.leading, 17).padding(.trailing, 7).padding(.bottom, 9)
                .foregroundStyle(Ink.onRust).background(Ink.rust.ignoresSafeArea(edges: .top))
            if data {
                metric(walking ? Fmt.pace(speed) : String(format: "%.1f",speed), walking ? "Pace · min/km" : "Speed · km/h", hero: true)
                    .background(Ink.page)
                Divider()
                HStack {
                    metric(String(format: "%.2f",ride.distance/1000), "Distance · km")
                    Divider()
                    metric(Fmt.number(ride.ascent), "Ascent · m")
                }
                Divider()
                HStack {
                    metric(walking ? Fmt.pace(ride.speed) : String(format: "%.1f",ride.speed),walking ? "Avg. pace · min/km" : "Avg. speed · km/h")
                    Divider()
                    metric(q?.height.map(Fmt.number) ?? "—", "Elevation · m")
                }
                Divider()
                smallGraph(ride)
            } else {
                DayMap(lines: [route,history], cursor: q?.coordinate,
                       focus: focus ?? (route.isEmpty ? (history.isEmpty ? DayPlanner.example.routePoints.map(\.coordinate) : history) : route),
                       revision: fit + (follow ? (history.isEmpty ? 0 : 1 + history.count / 12) : 0), recording: true)
                    .simultaneousGesture(DragGesture(minimumDistance: 15).onChanged { _ in
                        if follow { fit += history.isEmpty ? 0 : 1 + history.count / 12; follow = false }
                    })
                    .overlay(alignment: .topTrailing) {
                        VStack(spacing: 10) {
                            Button { follow = true; fit += 1 } label: { Glyph("location", "Follow") }
                            Button { follow = false; fit += 1000 } label: { Glyph("arrow.up.left.and.arrow.down.right","Fit track") }
                        }.buttonStyle(Key(height: 44)).padding(12)
                    }
                if let course = recorder.course {
                    HStack {
                        Image(systemName: "flag")
                        Text(course.name).lineLimit(1)
                        Spacer()
                        Text(Fmt.km(max(0,course.distance - ride.distance)) + " left")
                    }.font(.footnote.bold()).padding(12).background(Ink.page)
                }
                HStack(spacing: 4) {
                    if graph { smallGraph(ride) }
                    else {
                        metric(walking ? Fmt.pace(speed) : String(format: "%.1f",speed), walking ? "min/km" : "km/h")
                        Divider()
                        metric(String(format: "%.2f",ride.distance/1000), "km")
                        Divider()
                        metric(Fmt.number(ride.ascent), "Ascent · m")
                    }
                    Button { graph.toggle() } label: { Glyph(graph ? "speedometer" : "mountain.2","Toggle elevation") }
                        .buttonStyle(Key())
                }.frame(height: graph ? 100 : 75).padding(.horizontal, 12)
            }
            HStack(spacing: 10) {
                Button { live ? recorder.pause() : recorder.resume() } label: {
                    Label(live ? "Pause" : "Resume", systemImage: live ? "pause.fill" : "play.fill").frame(maxWidth: .infinity)
                }.buttonStyle(Key(primary: true, height: 51)).accessibilityIdentifier("record.pause")
                if !live {
                    Button { recorder.finish() } label: { Label("Finish",systemImage: "flag").frame(maxWidth: .infinity) }
                        .accessibilityIdentifier("record.finish")
                }
                Button { data.toggle() } label: {
                    Label(data ? "Map" : "Data", systemImage: data ? "map" : "speedometer").frame(maxWidth: .infinity)
                }.accessibilityIdentifier("record.data")
            }.buttonStyle(Key(height: 51)).padding(13).background(Ink.page)
        }
        .disabled(recorder.locked)
        .overlay {
            if recorder.locked {
                ZStack(alignment: .bottom) {
                    Color.black.opacity(0.15)
                    HoldKey(title: "Hold to unlock", icon: "lock") { recorder.locked = false }.padding()
                }
            }
        }
    }

    private func metric(_ value: String, _ label: String, hero: Bool = false) -> some View {
        VStack(spacing: 4) {
            Text(value).font(.system(size: hero ? 62 : data ? 35 : 22, weight: .bold, design: .monospaced))
            Text(label).font(.caption.weight(.medium)).foregroundStyle(Ink.secondary)
        }.lineLimit(1).minimumScaleFactor(0.67).frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    @ViewBuilder private func smallGraph(_ ride: Journey) -> some View {
        let line = recorder.course ?? ride
        if line.line.count > 1 {
            Profile(journey: line, fraction: .constant(min(1,ride.distance/max(1,line.distance))), interactive: false)
                .frame(height: 90).padding(.horizontal, 8)
        } else { Text("Waiting for elevation").frame(maxWidth: .infinity, minHeight: 70) }
    }
}
