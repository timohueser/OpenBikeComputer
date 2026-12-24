/// The settings of the device that a phone can change, under the names of its own menu: the Config object of
/// `specs/ble-interface.md` §7.3. The cases of each choice stand in the order of their numbers there.
public struct DeviceSettings: Equatable, Sendable {
    public static let maxNameUTF8Bytes = 48
    public enum ClimbPanel: String, CaseIterable, Sendable { case off = "Off", manual = "Manual", auto = "Auto" }
    public enum Waypoints: String, CaseIterable, Sendable { case off = "Off", approach = "Near", always = "Always" }
    public enum IdleReturn: String, CaseIterable, Sendable { case s15 = "15 s", s30 = "30 s", m1 = "1 min", m5 = "5 min", never = "Never" }
    public enum Sound: String, CaseIterable, Sendable { case off = "Off", quiet = "Quiet", loud = "Loud" }
    public enum Language: String, CaseIterable, Sendable { case english = "English", german = "Deutsch", french = "Français", spanish = "Español" }
    public enum MapLayer: String, CaseIterable, Sendable { case clock = "Clock", scale = "Scale bar", contours = "Contours", peaks = "Peaks", landmarks = "Landmarks" }
    public enum PlaceKind: String, CaseIterable, Sendable { case water = "Water", campsites = "Campsites", lodging = "Lodging", resupply = "Resupply", pharmacy = "Pharmacy", bikeShops = "Bike shops", trains = "Trains" }

    /// The rider's name for it. A new name is a write like any other.
    public var name: String
    public var fields: [StatField] = [.speed, .averageSpeed, .ridden, .toGo, .climbed, .toClimb]
    /// The numbers of the fields, when the device has one that this app does not know. They stay for as long as `fields` does.
    public var newerFields: [UInt8]?
    /// Seconds until the next page of the fields, 2 to 20.
    public var flip = 5
    public var bikeType = BikeType.road, climbPanel = ClimbPanel.auto, waypoints = Waypoints.approach
    /// Nil while the rider has not set them.
    public var maxHeartRate: Int?, ftp: Int?
    public var layers = Set(MapLayer.allCases)
    /// `kinds` keeps its choice while the device shows no places at all.
    public var showsPlaces = true, kinds = Set(PlaceKind.allCases)
    public var hidesClosed = true, results = 4
    /// 0 to 4.
    public var brightness = 4
    public var isDark = false, idle = IdleReturn.s30
    public var sound = Sound.loud, keyTones = false
    /// Seconds between two positions, 1 to 120.
    public var interval = 1
    public var savesPower = false
    public var isImperial = false, language = Language.english

    public init(name: String = "") { self.name = name }

    public func shows(_ kind: PlaceKind) -> Bool { showsPlaces && kinds.contains(kind) }
    public mutating func toggle(_ kind: PlaceKind) {
        if showsPlaces { kinds.formSymmetricDifference([kind]) } else { showsPlaces = true; kinds = [kind] }
    }

    /// These with what changed from `old` to `new`, so a change on the device stays when the phone changed something else.
    public func taking(from old: DeviceSettings, to new: DeviceSettings) -> DeviceSettings {
        var merged = self
        func take<Value: Equatable>(_ field: WritableKeyPath<DeviceSettings, Value>) {
            if new[keyPath: field] != old[keyPath: field] { merged[keyPath: field] = new[keyPath: field] }
        }
        take(\.name); take(\.fields); take(\.flip); take(\.bikeType); take(\.climbPanel); take(\.waypoints); take(\.maxHeartRate); take(\.ftp)
        take(\.layers); take(\.showsPlaces); take(\.kinds); take(\.hidesClosed); take(\.results); take(\.brightness); take(\.isDark); take(\.idle)
        take(\.sound); take(\.keyTones); take(\.interval); take(\.savesPower); take(\.isImperial); take(\.language)
        return merged
    }
}
