import SwiftUI
import OBCUI
import OBCPlanner

struct Home: View {
    @Environment(NextStore.self) private var store
    @Environment(\.dynamicTypeSize) private var type
    var body: some View {
        VStack(spacing: 0) {
            Header("OpenBikeComputer") {
                Button { store.homePath.append(.settings) } label: { Glyph("gearshape", "Settings") }
            }
            GeometryReader { geo in
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        let cover = max(142, min(273, geo.size.height - 468))
                        if let ride = store.rides.first {
                            Button { store.show(ride) } label: {
                                VStack(alignment: .leading, spacing: 0) {
                                    Group {
                                        if let photo = ride.shots.first { Landscape(name: photo) }
                                        else { RoutePreview(journey: ride) }
                                    }.frame(height: cover).clipped()
                                    VStack(alignment: .leading, spacing: 5) {
                                        HStack {
                                            Image(systemName: ride.sport.symbol).font(.body)
                                            Text(ride.walking ? "LATEST HIKE" : "LATEST RIDE")
                                                .font(.caption2.bold()).tracking(1.1)
                                            Spacer()
                                            Text(Fmt.day(ride.date)).font(.subheadline.weight(.medium))
                                        }.foregroundStyle(Ink.secondary)
                                        HStack {
                                            Text(ride.name).font(.title.bold()).tracking(-0.7)
                                                .lineLimit(1).minimumScaleFactor(0.7)
                                            Spacer()
                                            Image(systemName: "chevron.right").foregroundStyle(Ink.secondary)
                                        }
                                        Numbers(journey: ride, compact: true)
                                    }.padding(.horizontal, 18).padding(.top, 16).padding(.bottom, 17)
                                }
                            }.accessibilityIdentifier("home.latest")
                        } else {
                            Landscape(name: "trailview").frame(height: cover + 45)
                            VStack(alignment: .leading, spacing: 6) {
                                Text("Where to?").font(.largeTitle.bold())
                                Text("Plan a route or record a ride or hike with your phone.").foregroundStyle(Ink.secondary)
                            }.padding(18)
                        }
                        VStack(alignment: .leading, spacing: 0) {
                            let layout = type.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: 12)) : AnyLayout(HStackLayout(spacing: 12))
                            layout {
                                Button { store.start() } label: {
                                    Label("New route", systemImage: NextTab.planner.symbol)
                                        .frame(maxWidth: .infinity)
                                }
                                .buttonStyle(Key(primary: true, height: 50))
                                .frame(width: type.isAccessibilitySize ? nil : (geo.size.width - 36) * 0.39)
                                DeviceShortcut()
                            }
                            .padding(.bottom, 18)
                            if !store.rides.isEmpty {
                                Divider()
                                Text("THIS YEAR").tracking(1.1).font(.caption2.bold()).foregroundStyle(Ink.secondary)
                                    .padding(.top, 11)
                                layout {
                                    year(walk: false)
                                    Divider().frame(height: type.isAccessibilitySize ? 1 : 35)
                                    year(walk: true)
                                }.padding(.top, 3).padding(.bottom, 8)
                            }
                            Divider()
                            HStack {
                                Text("Recent routes").font(.headline)
                                Spacer()
                                Button {
                                    store.activities = false
                                    store.libraryPath = []
                                    store.switchTab(.library)
                                } label: {
                                    HStack(spacing: 4) {
                                        Text("All routes")
                                        Image(systemName: "chevron.right").font(.caption)
                                    }.font(.subheadline.bold()).foregroundStyle(Color.action).frame(minHeight: 44)
                                }
                            }
                            if store.visiblePlans.isEmpty {
                                Text("Your saved routes will appear here.").foregroundStyle(Ink.secondary)
                            }
                            ForEach(store.visiblePlans.prefix(2)) { route in
                                JourneyRow(journey: route, compact: true)
                            }
                        }.padding(.horizontal, 18)
                    }.padding(.bottom, 8)
                }.scrollBounceBehavior(.basedOnSize)
            }
        }.background(Ink.surface2)
    }

    private func year(walk: Bool) -> some View {
        let rides = store.rides.filter { $0.walking == walk && Calendar.current.isDate($0.date, equalTo: .now, toGranularity: .year) }
        let total = rides.reduce(0) { $0 + $1.distance } / 1000
        return Button { store.homePath.append(.stats(walk)) } label: {
            HStack(spacing: 9) {
                Image(systemName: walk ? "figure.hiking" : "bicycle")
                    .font(.title3.weight(.medium)).frame(width: 26).foregroundStyle(Ink.secondary)
                VStack(alignment: .leading, spacing: 0) {
                    HStack(alignment: .firstTextBaseline, spacing: 3) {
                        Text(Fmt.number(total)).font(.title3.bold()).monospacedDigit()
                        Text("km").font(.footnote.weight(.semibold))
                    }.lineLimit(1).minimumScaleFactor(0.75)
                    Text("\(rides.count) " + (walk ? (rides.count == 1 ? "hike" : "hikes") : (rides.count == 1 ? "ride" : "rides")))
                        .font(.footnote).foregroundStyle(Ink.secondary)
                }
                Spacer(minLength: 0)
                Image(systemName: "chevron.right").font(.caption.weight(.medium)).foregroundStyle(Ink.secondary)
            }.padding(.horizontal, 4).frame(maxWidth: .infinity, minHeight: 55)
        }.buttonStyle(Touch()).accessibilityIdentifier(walk ? "stats.hike" : "stats.ride")
    }
}

struct DeviceShortcut: View {
    @Environment(NextStore.self) private var store
    var body: some View {
        let linked = store.device.connected
        let sync = linked && (!store.waiting.isEmpty || store.device.syncing)
        let shape = RoundedRectangle(cornerRadius: 7)
        HStack(spacing: 0) {
            Button { store.homePath.append(.device) } label: {
                HStack(spacing: 8) {
                    ComputerGlyph()
                        .overlay(alignment: .bottomTrailing) {
                            Circle().fill(linked ? Ink.open : Ink.secondary)
                                .frame(width: 8, height: 8).overlay(Circle().stroke(Ink.surface, lineWidth: 1.5)).offset(x: 2, y: 1)
                        }
                    VStack(alignment: .leading, spacing: 1) {
                        Text("Device").font(.subheadline.bold())
                        Text(linked ? "Connected · 82%" : store.examples ? "Out of range" : "Not paired")
                            .font(.caption2.weight(.medium)).foregroundStyle(Ink.secondary)
                    }.lineLimit(1).minimumScaleFactor(0.75)
                    if !sync { Image(systemName: "chevron.right").font(.caption) }
                }.frame(maxWidth: .infinity, minHeight: 50)
            }.accessibilityIdentifier("home.device")
            if sync {
                Divider().frame(height: 32)
                Button { store.sync() } label: {
                    VStack(spacing: 2) {
                        if store.device.syncing {
                            ProgressView().controlSize(.small)
                            Text("\(store.device.progress + 1)/\(store.device.total)")
                        } else {
                            Image(systemName: "arrow.triangle.2.circlepath").font(.system(size: 16, weight: .semibold))
                            Text("Sync \(store.waiting.count)")
                        }
                    }.font(.caption2.bold()).foregroundStyle(Color.action).frame(width: 57, height: 50)
                }
                .disabled(store.device.syncing).accessibilityIdentifier("home.sync")
            }
        }
        .background(shape.fill(Ink.surface).shadow(color: Color.rule, radius: 0, y: 2))
        .overlay(shape.strokeBorder(Color.rule))
        .animation(.easeOut(duration: 0.18), value: sync)
    }
}

struct JourneyRow: View {
    @Environment(NextStore.self) private var store
    var journey: Journey
    var compact = false
    var body: some View {
        VStack(spacing: 0) {
            Button { store.show(journey) } label: {
                HStack(spacing: 12) {
                    Group {
                        if journey.recorded, let image = journey.shots.first {
                            Landscape(name: image)
                        } else { RoutePicture(journey: journey, tight: compact) }
                    }.frame(width: compact ? 86 : 94, height: compact ? 49 : 68).clipShape(RoundedRectangle(cornerRadius: 6))
                    VStack(alignment: .leading, spacing: 4) {
                        Text(journey.name).foregroundStyle(Ink.ink).font(.body.weight(.semibold)).lineLimit(1)
                        HStack(spacing: 5) {
                            if journey.line.count < 2 { Text(journey.stops.count < 2 ? "Choose a finish" : "Continue planning") }
                            else {
                                Text(Fmt.km(journey.distance))
                                Image(systemName: "arrow.up.right")
                                Text(Fmt.m(journey.ascent))
                            }
                            if compact { sharing }
                        }.font(.footnote.weight(.medium)).lineLimit(1).minimumScaleFactor(0.72)
                        if !compact {
                            HStack(spacing: 5) {
                                Image(systemName: journey.sport.symbol)
                                Text(journey.sport.label + " · " + Fmt.day(journey.date))
                                sharing
                            }.font(.caption).lineLimit(1).minimumScaleFactor(0.75)
                        }
                    }.foregroundStyle(Ink.secondary).multilineTextAlignment(.leading)
                    Spacer(minLength: 0)
                    Image(systemName: "chevron.right").font(.caption.weight(.semibold)).foregroundStyle(Ink.secondary)
                }.padding(.vertical, compact ? 8 : 12)
            }.accessibilityIdentifier("row." + journey.id)
            Divider()
        }
    }
    @ViewBuilder private var sharing: some View {
        if let person = journey.companion {
            HStack(spacing: 3) {
                Image(systemName: "person.2")
                Text("With " + person)
            }.foregroundStyle(Color.action).font(.caption.bold())
        }
    }
}
