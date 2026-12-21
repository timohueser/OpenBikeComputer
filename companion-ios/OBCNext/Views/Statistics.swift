import SwiftUI
import OBCPlanner
import OBCUI

struct StatisticsPage: View {
    @Environment(NextStore.self) private var store
    @State var walk: Bool
    @State private var year = Calendar.current.component(.year, from: Date())
    @State private var measure = 0
    @State private var picked: Int?
    @Environment(\.accessibilityReduceMotion) private var reduced
    private let cal = Calendar.current

    private var sports: [RouteActivity] { walk ? [.hiking] : [.gravel, .road, .touring, .mtb] }
    private var paints: [Color] { walk ? [.init(red: 0.39, green: 0.51, blue: 0.22)] :
        [.init(red: 0.04, green: 0.54, blue: 0.52), .init(red: 0.35, green: 0.56, blue: 0.68),
         .init(red: 0.47, green: 0.6, blue: 0.36), .init(red: 0.71, green: 0.79, blue: 0.62)] }
    private var activities: [Journey] { store.rides.filter { $0.walking == walk } }
    private var years: [Int] {
        let dates = activities.map { cal.component(.year, from: $0.date) }
        return Set(dates + [cal.component(.year, from: Date())]).sorted()
    }
    private var shown: [Journey] { activities.filter { year == 0 || cal.component(.year, from: $0.date) == year } }
    private var names: [String] { ["Distance", "Climb", "Time", walk ? "Hikes" : "Rides"] }
    private func sum(_ rides: [Journey], _ i: Int) -> Double {
        rides.reduce(0.0) { $0 + [ $1.distance/1000, $1.ascent, $1.seconds/3600, 1 ][i] }
    }
    private func value(_ rides: [Journey], _ i: Int) -> String {
        if i == 2, sum(rides, i) < 1 { return Fmt.time(sum(rides,i)*3600) }
        return Fmt.number(sum(rides,i)) + [" km", " m", " h", ""][i]
    }

    var body: some View {
        VStack(spacing: 0) {
            Header("Statistics", back: true)
            ScrollView {
                VStack(spacing: 16) {
                    HStack(spacing: 14) {
                        Strip([(false,"By bike"),(true,"On foot")], $walk)
                        Menu {
                            Button("All years") { year = 0 }
                            ForEach(years.reversed(), id: \.self) { y in Button(String(y)) { year = y } }
                        } label: {
                            HStack { Text(year == 0 ? "All years" : String(year)); Image(systemName: "chevron.down") }
                                .padding(.horizontal, 12)
                        }.buttonStyle(Key(height: 44))
                    }
                    let list = shown
                    HStack(spacing: 3) {
                        ForEach(names.indices, id: \.self) { n in
                            Button { measure = n } label: {
                                VStack(spacing: 4) {
                                    Text(names[n]).font(.footnote.weight(.medium)).foregroundStyle(Ink.secondary)
                                    Text(value(list,n)).font(.subheadline.bold()).monospacedDigit()
                                }.frame(maxWidth: .infinity, minHeight: 60)
                                    .background(RoundedRectangle(cornerRadius: 6).fill(n == measure ? Ink.amber.opacity(0.21) : .clear))
                                    .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(n == measure ? Ink.amber : .clear))
                            }.accessibilityIdentifier("measure.\(n)")
                        }
                    }.lineLimit(1).minimumScaleFactor(0.73)
                    chart(list)
                    if !walk { breakdown(list) }
                    if !list.isEmpty {
                        Divider()
                        VStack(alignment: .leading, spacing: 2) {
                            Text("Personal bests").font(.title3.bold())
                            if let longest = list.max(by: { $0.distance < $1.distance }) {
                                best(walk ? "Longest hike" : "Longest ride", longest, Fmt.km(longest.distance), "point.topleft.down.to.point.bottomright.curvepath")
                            }
                            let days = Dictionary(grouping: list) { cal.startOfDay(for: $0.date) }
                            if let most = days.values.max(by: { sum($0,1) < sum($1,1) }),
                               let climb = most.max(by: { $0.ascent < $1.ascent }) {
                                best("Most climb in a day", climb, Fmt.m(sum(most,1)), "arrow.up.right")
                            }
                            if let high = list.max(by: { $0.highest < $1.highest }) {
                                best("Highest point", high, Fmt.m(high.highest), "mountain.2")
                            }
                        }
                    } else { Text("No activities for this period.").foregroundStyle(Ink.secondary) }
                }.padding(16)
            }
        }
        .onChange(of: walk) { picked = nil; if !years.contains(year) { year = 0 } }
        .onChange(of: year) { picked = nil }
    }

    private func chart(_ list: [Journey]) -> some View {
        let annual = year == 0
        let labels = annual ? years.map(String.init) : cal.monthSymbols
        let groups = Dictionary(grouping: list) { cal.component(annual ? .year : .month, from: $0.date) }
        let bars = (annual ? years : Array(1...12)).map { groups[$0] ?? [] }
        let peak = max(0.01,bars.map { sum($0,measure) }.max() ?? 1)
        return VStack(spacing: 7) {
            HStack {
                if let picked, !annual, bars.indices.contains(picked) {
                    Text(labels[picked]).bold()
                    Spacer()
                    Text(value(bars[picked], measure)).monospacedDigit()
                } else {
                    Text(names[measure] + (annual ? " by year" : " by month")).bold()
                    Spacer()
                    if let top = bars.max(by: { sum($0,measure) < sum($1,measure) }) {
                        Text(value(top,measure) + " peak").foregroundStyle(Ink.secondary)
                    }
                }
            }.font(.subheadline)
            HStack(alignment: .bottom, spacing: 0) {
                ForEach(bars.indices, id: \.self) { i in
                    Button {
                        if annual { year = years[i] } else { picked = i }
                    } label: {
                        VStack(spacing: 0) {
                            Spacer(minLength: 0)
                            ForEach(sports.indices.reversed(), id: \.self) { n in
                                let count = sum(bars[i].filter { $0.sport == sports[n] }, measure)
                                Rectangle().fill(paints[n]).frame(maxWidth: annual ? 72 : 17)
                                    .frame(height: count * 122 / peak)
                            }
                            Text(annual ? labels[i] : String(labels[i].prefix(1))).font(.caption.weight(.medium)).padding(.top, 6)
                        }
                        .frame(maxWidth: .infinity).background(picked == i ? Ink.amber.opacity(0.21) : .clear)
                    }.accessibilityLabel(labels[i] + ", " + value(bars[i],measure))
                }
            }
            .frame(height: 149)
            .background(VStack { Divider(); Spacer(); Divider(); Spacer(); Divider() }.padding(.bottom, 21))
            .animation(reduced ? nil : .easeOut(duration: 0.21), value: measure)
            .overlay {
                if !annual {
                    GeometryReader { geo in
                        Color.clear.contentShape(Rectangle()).gesture(DragGesture(minimumDistance: 0).onChanged {
                            picked = min(11,max(0,Int(12 * $0.location.x / max(1,geo.size.width))))
                        })
                    }.accessibilityHidden(true)
                }
            }
        }
    }

    private func breakdown(_ list: [Journey]) -> some View {
        Grid(alignment: .trailing, horizontalSpacing: 12, verticalSpacing: 9) {
            GridRow {
                Text("Bike type").gridColumnAlignment(.leading)
                Text("km"); Text("m up"); Text("Rides")
            }.font(.caption.bold()).foregroundStyle(Ink.secondary)
            Divider()
            ForEach(sports.indices, id: \.self) { i in
                let subset = list.filter { $0.sport == sports[i] }
                GridRow {
                    HStack {
                        RoundedRectangle(cornerRadius: 2).fill(paints[i]).frame(width: 11, height: 11)
                        Text(sports[i].label).fontWeight(.semibold)
                        Spacer(minLength: 2)
                    }
                    ForEach([0,1,3], id: \.self) { n in
                        Text(Fmt.number(sum(subset,n))).frame(minWidth: 48, alignment: .trailing)
                    }
                }
            }
        }.font(.subheadline).monospacedDigit()
    }

    private func best(_ label: String, _ ride: Journey, _ value: String, _ icon: String) -> some View {
        Button { store.show(ride) } label: {
            HStack(spacing: 10) {
                Image(systemName: icon).foregroundStyle(Ink.secondary).frame(width: 23)
                VStack(alignment: .leading, spacing: 3) {
                    Text(label).font(.subheadline.bold())
                    Text(ride.name).font(.footnote).foregroundStyle(Ink.secondary)
                }.lineLimit(1)
                Spacer()
                Text(value).font(.headline)
                Image(systemName: "chevron.right").font(.caption)
            }.frame(minHeight: 59)
        }
    }
}
