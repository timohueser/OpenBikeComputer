#if os(iOS)
import SwiftUI

/// The date, the time, the weather and the labels of TrailView.
struct TrailLightPanel: View {
    @Bindable var scene: TrailScene
    /// The month of the open calendar.
    @State private var month: Date?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 8) {
                head("Date") { Button("Today") { change { $0.day = TrailLight.today(); month = month.map { _ in TrailLight.today() } } }.font(.look(15, .semibold)).buttonStyle(QuietPress()) }
                days
                if let month { TrailCalendar(month: month, chosen: scene.light.day) { day in change { $0.day = day }; withAnimation(.arrive) { self.month = nil } } }
            }
            if month == nil {
                VStack(alignment: .leading, spacing: 8) {
                    head("Time") { Text(TrailLight.clock(scene.light.minute)).font(.figures(16)) }
                    TimeSlider(minute: $scene.light.minute, daylight: scene.daylight)
                }
                choices("Weather") {
                    ForEach(Array(TrailLight.Weather.allCases.enumerated()), id: \.element) { index, weather in
                        Button { change { $0.weather = weather } } label: {
                            HStack(spacing: 6) { Icon(weather.glyph, 18); Text(weather.name) }.font(.look(15, .semibold)).frame(maxWidth: .infinity).frame(height: 42)
                        }
                        .buttonStyle(.key(.plain, place(index), isOn: scene.light.weather == weather))
                        .accessibilityAddTraits(scene.light.weather == weather ? .isSelected : [])
                    }
                }
                choices("Labels") {
                    label("Towns", 0, \.towns); label("Peaks", 1, \.peaks); label("Places", 2, \.places)
                }
            }
        }
        .padding(14).frame(maxWidth: 350).floatPanel()
    }

    private func change(_ edit: (inout TrailLight) -> Void) { edit(&scene.light) }
    private func place(_ index: Int) -> KeyStyle.Place { index == 0 ? .leading : index == 2 ? .trailing : .middle }

    private func head(_ name: String, @ViewBuilder trailing: () -> some View) -> some View {
        HStack { Text(name).font(.look(15, .bold)); Spacer(); trailing() }
    }
    private func choices(_ name: String, @ViewBuilder keys: () -> some View) -> some View {
        VStack(alignment: .leading, spacing: 8) { Text(name).font(.look(15, .bold)); HStack(spacing: -1) { keys() } }
    }
    private func label(_ name: String, _ index: Int, _ shown: WritableKeyPath<TrailScene.Labels, Bool>) -> some View {
        let isOn = scene.labels[keyPath: shown]
        return Button { scene.labels[keyPath: shown].toggle() } label: { Text(name).font(.look(15, .semibold)).frame(maxWidth: .infinity).frame(height: 42) }
            .buttonStyle(.key(.plain, place(index), isOn: isOn)).accessibilityAddTraits(isOn ? .isSelected : [])
    }

    /// The outer keys skip a month, or turn the page of the open calendar.
    private var days: some View {
        HStack(spacing: -1) {
            step("Previous month", .leading, months: -1)
            if month == nil { day("Previous day", -1) }
            Button { withAnimation(.arrive) { month = month == nil ? scene.light.day : nil } } label: {
                HStack(spacing: 7) {
                    Text(month.map(TrailLight.month) ?? TrailLight.words(scene.light.day, year: true)).lineLimit(1).minimumScaleFactor(0.8)
                    Icon(.calendar, 17)
                }
                .font(.look(15, .semibold)).padding(.horizontal, 6).frame(maxWidth: .infinity).frame(height: 44)
            }
            .buttonStyle(.key(.plain, .middle, isOn: month != nil)).accessibilityHint("Opens the calendar")
            if month == nil { day("Next day", 1) }
            step("Next month", .trailing, months: 1)
        }
    }
    private func step(_ name: String, _ place: KeyStyle.Place, months: Int) -> some View {
        arrow(.skip, name, place, back: months < 0) {
            if let month { var page = TrailLight(day: month, minute: 0); page.skip(months: months); self.month = page.day } else { change { $0.skip(months: months) } }
        }
    }
    private func day(_ name: String, _ days: Int) -> some View {
        arrow(.chevron, name, .middle, back: days < 0) { change { $0.skip(days: days) } }
    }
    private func arrow(_ glyph: Glyph, _ name: String, _ place: KeyStyle.Place, back: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) { Icon(glyph, 18).scaleEffect(x: back ? -1 : 1).frame(width: 40, height: 44) }
            .buttonStyle(.key(.plain, place)).accessibilityLabel(name)
    }
}

/// One month. It always has six rows, so the keys of the months stay in place.
private struct TrailCalendar: View {
    let month: Date
    let chosen: Date
    let choose: (Date) -> Void

    var body: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 2), count: 7), spacing: 2) {
            ForEach(["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"], id: \.self) { Text($0).font(.look(12, .semibold)).foregroundStyle(Look.inkSoft).frame(height: 22).accessibilityHidden(true) }
            ForEach(Array(TrailLight.weeks(ofMonthWith: month).enumerated()), id: \.offset) { _, day in
                if let day {
                    let isChosen = day == chosen
                    Button { choose(day) } label: {
                        Text("\(TrailLight.calendar.component(.day, from: day))").font(.look(16, isChosen || day == TrailLight.today() ? .bold : .regular)).monospacedDigit()
                            .foregroundStyle(isChosen ? Look.onAmber : day == TrailLight.today() ? Look.rust : Look.ink)
                            .frame(maxWidth: .infinity).frame(height: 36)
                            .background(isChosen ? Look.amber : .clear, in: RoundedRectangle(cornerRadius: Look.radius)).contentShape(Rectangle())
                    }
                    .buttonStyle(QuietPress()).accessibilityLabel(TrailLight.words(day, year: true)).accessibilityAddTraits(isChosen ? .isSelected : [])
                } else { Color.clear.frame(height: 36) }
            }
        }
    }
}

/// The hours of the day: the track is amber while the sun is up.
private struct TimeSlider: View {
    @Binding var minute: Int
    let daylight: ClosedRange<Int>?
    private static let last = 1435.0, knob: CGFloat = 26

    var body: some View {
        GeometryReader { area in
            let way = area.size.width - Self.knob
            ZStack(alignment: .leading) {
                Capsule().fill(track).frame(height: 8)
                RoundedRectangle(cornerRadius: Look.radius).fill(Look.key).overlay { RoundedRectangle(cornerRadius: Look.radius).strokeBorder(Look.line) }
                    .background { RoundedRectangle(cornerRadius: Look.radius).fill(Look.ledge).offset(y: 2) }
                    .frame(width: Self.knob, height: 30).offset(x: Double(minute) / Self.last * way)
            }
            .frame(maxHeight: .infinity).contentShape(Rectangle())
            .gesture(DragGesture(minimumDistance: 0).onChanged { finger in
                let share = min(1, max(0, (finger.location.x - Self.knob / 2) / way))
                minute = Int((share * Self.last / 5).rounded()) * 5
            })
        }
        .frame(height: 38)
        .accessibilityElement().accessibilityLabel("Time").accessibilityValue(TrailLight.clock(minute))
        .accessibilityAdjustableAction { minute = min(Int(Self.last), max(0, minute + ($0 == .increment ? 30 : -30))) }
    }

    private var track: LinearGradient {
        func stop(_ color: Color, _ minute: Int) -> Gradient.Stop { .init(color: color, location: min(1, max(0, Double(minute) / Self.last))) }
        let stops = daylight.map { [stop(Look.water, $0.lowerBound - 15), stop(Look.amber, $0.lowerBound + 15), stop(Look.amber, $0.upperBound - 15), stop(Look.water, $0.upperBound + 15)] }
        return LinearGradient(stops: stops ?? [stop(Look.water, 0)], startPoint: .leading, endPoint: .trailing)
    }
}
#endif
