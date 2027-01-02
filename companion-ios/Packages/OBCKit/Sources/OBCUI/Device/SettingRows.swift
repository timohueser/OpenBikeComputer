#if os(iOS)
import OBCDomain
import SwiftUI

/// The settings of the device in five groups.
enum SettingTab: String, CaseIterable {
    case stats = "Stats", map = "Map", ride = "Ride", display = "Display", system = "System"

    var glyph: Glyph { switch self { case .stats: .points; case .map: .map; case .ride: .gravel; case .display: .sun; case .system: .gear } }
    /// The screen of the device that shows what the group changes.
    func screen(page: Int) -> PanelScreen.Page { switch self { case .stats, .display: .stats(page); case .map: .map; case .ride: .climb; case .system: .clock } }
}

/// The rows of a group.
struct SettingRows: View {
    let tab: SettingTab
    @Binding var now: DeviceSettings
    let arrange: () -> Void
    @Environment(DeviceSession.self) private var device

    var body: some View {
        VStack(spacing: 14) {
            switch tab {
            case .stats: stats
            case .map: map
            case .ride: ride
            case .display: display
            case .system: system
            }
        }
    }

    @ViewBuilder private var stats: some View {
        let pages = StatPages(now.fields).count
        RowSheet {
            Row { RowText(title: "Fields", words: "\(now.fields.count)" + (pages > 1 ? " on \(pages) pages" : " on the panel")); RowKey(name: "Arrange", tone: .amber, action: arrange) }
            if pages > 1 { Row { RowText(title: "Turn the page after"); StepKeys(name: "Seconds for each page", steps: Array(2...20), value: $now.flip) { "\($0) s" } } }
        }
        RowSheet {
            Row { RowText(title: "Max heart rate"); StepKeys(name: "Max heart rate", steps: Array(120...220), value: $now.maxHeartRate, first: 180) { "\($0)" } }
            Row { RowText(title: "FTP"); StepKeys(name: "FTP", steps: Array(stride(from: 50, through: 600, by: 5)), value: $now.ftp, first: 200) { "\($0) W" } }
            Row { RowText(title: "Sensors", words: "Pair them on the device, in Settings, Connections.") }
        }
    }

    private var ride: some View {
        RowSheet {
            below("Bike") { bikes }
            below("Climb screen") { ChoiceKeys(all: DeviceSettings.ClimbPanel.allCases, chosen: $now.climbPanel) { $0.rawValue } }
            below("Waypoint card") { ChoiceKeys(all: DeviceSettings.Waypoints.allCases, chosen: $now.waypoints) { $0.rawValue } }
        }
    }

    @ViewBuilder private var display: some View {
        RowSheet {
            Row { RowText(title: "Brightness"); LevelBars(name: "Brightness", level: $now.brightness) }
            below("Colours") { ChoiceKeys(all: DeviceSettings.Theme.allCases, chosen: $now.theme) { $0.rawValue } }
            Row { RowText(title: "Units"); UnitKeys(isMiles: now.isImperial) { now.isImperial = $0 } }
            below("Back to the clock after") { ChoiceKeys(all: DeviceSettings.IdleReturn.allCases, chosen: $now.idle, size: 15) { $0.rawValue } }
        }
        RowSheet {
            below("Alerts") { ChoiceKeys(all: DeviceSettings.Sound.allCases, chosen: $now.sound) { $0.rawValue } }
            Row { RowText(title: "Key tones"); SwitchKey(name: "Key tones", isOn: $now.keyTones) }
        }
    }

    @ViewBuilder private var system: some View {
        RowSheet {
            Row { RowText(title: "Position every", words: "Longer saves battery"); StepKeys(name: "Seconds between positions", steps: [1, 2, 3, 5, 10, 15, 30, 60, 120], value: $now.interval) { "\($0) s" } }
            Row { RowText(title: "Power save"); SwitchKey(name: "Power save", isOn: $now.savesPower) }
        }
        RowSheet {
            below("Language") { ChoiceKeys(all: DeviceSettings.Language.allCases, chosen: $now.language, size: 15) { $0.rawValue } }
            FirmwareRows(firmware: device.firmware)
        }
    }

    /// What the map shows: a key for each thing, all in one grid.
    @ViewBuilder private var map: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8), count: 4), spacing: 10) {
            ForEach(DeviceSettings.MapLayer.allCases, id: \.self) { layer in
                LightKey(name: layer.rawValue, isOn: now.layers.contains(layer)) { now.layers.formSymmetricDifference([layer]) } sign: { layer.sign }
            }
            ForEach(DeviceSettings.PlaceKind.allCases, id: \.self) { kind in
                LightKey(name: kind.category.title, isOn: now.shows(kind)) { now.toggle(kind) } sign: { Icon(kind.category, 22) }
            }
        }
        RowSheet {
            Row { RowText(title: "Hide closed places", words: "When you look for one"); SwitchKey(name: "Hide closed places", isOn: $now.hidesClosed) }
            Row { RowText(title: "Places found"); ChoiceKeys(all: [2, 4, 6], chosen: $now.results) { "\($0)" }.frame(width: 150) }
        }
    }

    private var bikes: some View {
        HStack(spacing: -1) {
            ForEach(Array(BikeType.allCases.enumerated()), id: \.element) { index, bike in
                Button { withAnimation(.arrive) { now.bikeType = bike } } label: {
                    VStack(spacing: 1) { Icon(RouteActivity(bike).glyph, 24); Text(bike.name).font(.look(13, .semibold)) }.frame(maxWidth: .infinity).frame(height: ActivityKeys.height)
                }
                .buttonStyle(.key(.plain, index == 0 ? .leading : index == 3 ? .trailing : .middle, isOn: now.bikeType == bike)).accessibilityAddTraits(now.bikeType == bike ? .isSelected : [])
            }
        }
    }

    /// A choice that needs the whole width stands under its name.
    private func below(_ title: String, @ViewBuilder _ keys: () -> some View) -> some View {
        Row { VStack(alignment: .leading, spacing: 8) { RowText(title: title); keys() }.padding(.vertical, 4).padding(.trailing, 4) }
    }
}

private extension DeviceSettings.MapLayer {
    @MainActor @ViewBuilder var sign: some View {
        switch self {
        case .clock: Icon(.clock, 22)
        case .scale: Path(SVGPath.path("M3 9v6h18V9")).stroke(style: StrokeStyle(lineWidth: 1.7, lineCap: .round, lineJoin: .round)).frame(width: 24, height: 24).scaleEffect(0.92)
        case .contours: Path(SVGPath.path("M3 13c1-6 6-9 11-8s8 6 6 10-8 6-12 5-5.500-3-5-7ZM7.500 13c.5-3.200 3-4.800 6-4.300s4 3 3 5-4 3-6 2.500-3.200-1.400-3-3.200Z")).stroke(style: StrokeStyle(lineWidth: 1.7, lineCap: .round, lineJoin: .round)).frame(width: 24, height: 24).scaleEffect(0.92)
        case .peaks: Icon(PlaceCategory.peak, 22)
        case .landmarks: Path(SVGPath.path("M3 9.500 12 4l9 5.500H3ZM5.500 10v7M9.800 10v7M14.200 10v7M18.500 10v7M3.500 19.500h17")).stroke(style: StrokeStyle(lineWidth: 1.7, lineCap: .round, lineJoin: .round)).frame(width: 24, height: 24).scaleEffect(0.92)
        }
    }
}
private extension DeviceSettings.PlaceKind {
    var category: PlaceCategory {
        switch self {
        case .water: .water
        case .groceries: .shop
        case .food: .food
        case .campsites: .camp
        case .lodging: .hotel
        case .bikeRepair: .bike
        case .trains: .station
        case .cableCars: .lift
        case .passes: .pass
        case .shelters: .shelter
        case .toilets: .toilets
        case .pharmacies: .pharmacy
        case .restStops: .rest
        case .viewpoints: .viewpoint
        }
    }
}
#endif
