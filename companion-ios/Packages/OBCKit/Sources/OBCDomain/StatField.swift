/// A field of the statistics screen of the device. The raw value is its name in the firmware's tools.
public enum StatField: String, CaseIterable, Codable, Sendable {
    case speed, averageSpeed = "avg-speed", ridden = "dist-done", toGo = "dist-to-go", tripToGo = "trip-to-go"
    case climbed, toClimb = "to-climb", grade, elevation
    case moving = "ride-time", timeToGo = "time-to-go", arrival = "eta", clock
    case heartRate = "heart-rate", power, cadence, energy = "kj", heartGraph = "hr-graph", powerGraph = "power-graph"
    case waypoint = "next-waypoint", water = "next-water", campsite = "next-campsite", lodging = "next-lodging", resupply = "next-resupply"
    case pharmacy = "next-pharmacy", bikeShop = "next-bike-shop", waypoints = "waypoint-list"

    public var name: String {
        switch self {
        case .speed: "Speed"; case .averageSpeed: "Average speed"; case .ridden: "Distance ridden"; case .toGo: "Distance to go"; case .tripToGo: "Trip to go"
        case .climbed: "Climbed"; case .toClimb: "To climb"; case .grade: "Grade"; case .elevation: "Elevation"
        case .moving: "Time moving"; case .timeToGo: "Time to go"; case .arrival: "Arrival"; case .clock: "Clock"
        case .heartRate: "Heart rate"; case .power: "Power"; case .cadence: "Cadence"; case .energy: "Energy"
        case .heartGraph: "Heart rate graph"; case .powerGraph: "Power graph"
        case .waypoint: "Next waypoint"; case .water: "Next water"; case .campsite: "Next campsites"; case .lodging: "Next hotels & huts"
        case .resupply: "Next groceries"; case .pharmacy: "Next pharmacies"; case .bikeShop: "Next bike repair"; case .waypoints: "Waypoint list"
        }
    }

    /// Its number in the settings of the device (`specs/ble-interface.md` §7.3).
    public var id: UInt8 { UInt8(Self.numbered.firstIndex(of: self)!) }
    public init?(id: UInt8) {
        guard Self.numbered.indices.contains(Int(id)) else { return nil }
        self = Self.numbered[Int(id)]
    }
    private static let numbered: [StatField] = [
        .speed, .averageSpeed, .ridden, .toGo, .climbed, .toClimb, .grade, .elevation, .moving, .clock, .waypoint, .waypoints, .heartRate, .power, .cadence,
        .water, .campsite, .lodging, .resupply, .pharmacy, .bikeShop, .timeToGo, .arrival, .tripToGo, .energy, .heartGraph, .powerGraph,
    ]

    /// How many of the six cells of a page it takes: one, a row of two, or all.
    public var cells: Int {
        switch self {
        case .clock, .heartGraph, .powerGraph, .waypoint, .water, .campsite, .lodging, .resupply, .pharmacy, .bikeShop: 2
        case .waypoints: 6
        default: 1
        }
    }
}

/// Where the fields stand on the pages of the device, by the rule of its firmware: a wide field starts a row, and the list starts a page.
public struct StatPages: Equatable, Sendable {
    public static let cells = 6, most = 12
    public let fields: [StatField]
    /// The first cell of each field. Page `n` starts at the cell `6 n`.
    public let starts: [Int]
    /// The first free cell.
    public let end: Int

    public init(_ fields: [StatField]) {
        var end = 0, starts: [Int] = []
        for field in fields {
            let start = Self.start(of: field, from: end)
            starts.append(start); end = start + field.cells
        }
        self.fields = fields; self.starts = starts; self.end = end
    }
    public var count: Int { max(1, (end + Self.cells - 1) / Self.cells) }
    public func start(of field: StatField) -> Int? { fields.firstIndex(of: field).map { starts[$0] } }

    /// The cells without a field, up to the end of the last page.
    public var free: [Int] {
        let taken = Set(zip(starts, fields).flatMap { start, field in start..<start + field.cells })
        return (0..<count * Self.cells).filter { !taken.contains($0) }
    }

    /// The fields with one more, in a free cell if it fits there, else at the end.
    public static func adding(_ field: StatField, at cell: Int, to fields: [StatField]) -> [StatField] {
        let start = cell / field.cells * field.cells
        guard Set(StatPages(fields).free).isSuperset(of: start..<start + field.cells) else { return fields + [field] }
        return moving(field, to: start, in: fields)
    }
    /// The fields with `field` as near to `cell` as they allow, and with few gaps.
    public static func moving(_ field: StatField, to cell: Int, in fields: [StatField]) -> [StatField] {
        let others = fields.filter { $0 != field }
        let orders = (0...others.count).map { index in var order = others; order.insert(field, at: index); return StatPages(order) }
        return orders.min { (abs($0.start(of: field)! - cell), $0.end) < (abs($1.start(of: field)! - cell), $1.end) }?.fields ?? fields
    }
    private static func start(of field: StatField, from cell: Int) -> Int { (cell + field.cells - 1) / field.cells * field.cells }
}
