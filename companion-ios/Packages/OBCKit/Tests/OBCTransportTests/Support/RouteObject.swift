import Foundation
import OBCDomain

/// Reads an OBCR v5 file, for the tests of its encoder. The layout is in specs/obcr-route.md.
struct RouteObject {
    let version: UInt8
    let bikeType: BikeType?
    let name: String
    let totalDistanceMeters, totalAscentMeters, totalDescentMeters: UInt32
    private(set) var points: [RoutePoint] = []
    private(set) var waypoints: [Waypoint] = []

    init(_ data: Data) {
        let bytes = [UInt8](data)
        func number<T: FixedWidthInteger>(_ offset: Int, as type: T.Type = T.self) -> T {
            bytes.withUnsafeBytes { T(littleEndian: $0.loadUnaligned(fromByteOffset: offset, as: T.self)) }
        }
        func text(_ offset: Int, _ count: UInt8) -> String { String(decoding: bytes[offset..<offset + Int(count)], as: UTF8.self) }
        func coordinate(_ lon: Int32, _ lat: Int32) -> Coordinate {
            Coordinate(latitude: Double(lat) / 1_000_000, longitude: Double(lon) / 1_000_000)
        }
        func point(_ lon: Int32, _ lat: Int32, _ elevation: Int16, _ surface: UInt8) -> RoutePoint {
            RoutePoint(coordinate: coordinate(lon, lat), elevationMeters: elevation == .min ? nil : Double(elevation),
                       surface: surface & 7, elevationIncomplete: surface & 8 != 0)
        }
        version = bytes[4]
        bikeType = BikeType(rawValue: bytes[7])
        name = text(64, bytes[6])
        (totalDistanceMeters, totalAscentMeters, totalDescentMeters) = (number(36), number(40), number(44))

        let chunks = Int(number(52, as: UInt32.self)), index = Int(number(56, as: UInt32.self))
        for chunk in 0..<chunks {
            let meta = index + chunk * 44
            var lon: Int32 = number(meta + 16), lat: Int32 = number(meta + 20)
            // The first point of a later chunk is the last one of the chunk before it.
            if chunk == 0 { points.append(point(lon, lat, number(meta + 24), 0)) }
            let count = Int(number(meta + 26, as: UInt16.self)), body = Int(number(meta + 36, as: UInt32.self))
            for record in stride(from: body, to: body + (count - 1) * 7, by: 7) {
                lon += Int32(number(record, as: Int16.self)); lat += Int32(number(record + 2, as: Int16.self))
                points.append(point(lon, lat, number(record + 4), bytes[record + 6]))
            }
        }
        let table = Int(number(112, as: UInt32.self))
        for k in 0..<Int(number(116, as: UInt16.self)) {
            let at = table + k * 80
            waypoints.append(Waypoint(
                index: k, name: text(at + 20, bytes[at + 15]), distanceAlongMeters: Double(number(at, as: UInt32.self)),
                coordinate: coordinate(number(at + 4), number(at + 8)), category: WaypointCategory(wireID: bytes[at + 14]),
                lateralOffsetMeters: Double(number(at + 16, as: Int16.self))))
        }
    }
}
