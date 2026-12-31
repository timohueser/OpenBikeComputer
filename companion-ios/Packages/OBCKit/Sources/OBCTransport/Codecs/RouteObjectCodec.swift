import Foundation
import OBCDomain
import OBCHost

/// The Rust OBCR v5 encoder. The exact bytes are in specs/obcr-route.md.
public enum RouteObjectCodec {
    /// Header route-name cap (matches the device `NAME_CAP`).
    static let nameCap = 48
    /// Waypoint short-name cap.
    static let waypointNameCap = 24

    /// The CRC-32 of the payload an upload of this library record would send: the record's
    /// geometry and waypoints under its display name. One definition, which is what makes "up to date" mean byte-identical.
    public static func payloadCRC(for record: PlannedRouteRecord) -> UInt32 {
        CRC32.checksum(encode(
            points: record.route.points, waypoints: record.route.waypoints, name: record.summary.name,
            bikeType: record.bikeType))
    }

    /// Encode geometry and waypoints into an OBCR v5 file. `waypoints` are stored verbatim,
    /// already placed along the route; `points` carry the geometry and drive the header stats.
    /// Invalid, empty or unsupported input yields empty `Data`. No partial object is returned.
    public static func encode(points: [RoutePoint], waypoints: [Waypoint], name: String, bikeType: BikeType) -> Data {
        guard !points.isEmpty, points.allSatisfy({ $0.coordinate.isValidGeographic
            && ($0.elevationMeters?.isFinite ?? true) }),
              waypoints.allSatisfy({ $0.coordinate.isValidGeographic }) else { return Data() }
        let rawPoints = points.map { point in
            ObcRoutePoint(lon: toMicrodegrees(point.coordinate.longitude),
                lat: toMicrodegrees(point.coordinate.latitude),
                elevation: point.elevationMeters.map(roundToInt16) ?? Int16.min,
                surface: point.surface, elevation_incomplete: point.elevationIncomplete ? 1 : 0)
        }
        let rawWaypoints = waypoints.map { waypoint in
            var raw = ObcRouteWaypoint()
            raw.raw_distance_m = waypoint.distanceAlongMeters
            raw.lon = toMicrodegrees(waypoint.coordinate.longitude)
            raw.lat = toMicrodegrees(waypoint.coordinate.latitude)
            raw.lateral_offset_m = lateralOffsetInt16(waypoint.lateralOffsetMeters)
            raw.category = WaypointCategory.wireID(waypoint.category)
            let name = Array(waypoint.name.truncatedToUTF8Bytes(waypointNameCap).utf8)
            raw.name_len = UInt8(name.count)
            withUnsafeMutableBytes(of: &raw.name) { $0.copyBytes(from: name) }
            return raw
        }
        let name = Array(name.truncatedToUTF8Bytes(nameCap).utf8)
        return rawPoints.withUnsafeBufferPointer { points in
            rawWaypoints.withUnsafeBufferPointer { waypoints in
                name.withUnsafeBufferPointer { name in
                    var error: Int32 = 0
                    guard let encoded = obc_format_route_encode(points.baseAddress, points.count,
                        waypoints.baseAddress, waypoints.count, name.baseAddress, name.count,
                        bikeType.rawValue, &error) else { return Data() }
                    defer { obc_format_route_free(encoded) }
                    guard let bytes = obc_format_route_data(encoded) else { return Data() }
                    return Data(bytes: bytes, count: obc_format_route_len(encoded))
                }
            }
        }
    }

    private static func lateralOffsetInt16(_ meters: Double) -> Int16 {
        guard meters.isFinite else { return 0 }
        let magnitude = min(Double(Int16.max), abs(meters).rounded())
        return Int16(meters < 0 ? -magnitude : magnitude)
    }

    private static func toMicrodegrees(_ degrees: Double) -> Int32 {
        Int32(clamping: Int64((degrees * 1_000_000).rounded()))
    }

    private static func roundToInt16(_ meters: Double) -> Int16 {
        Int16(max(Double(Int16.min) + 1, min(Double(Int16.max), meters.rounded())))
    }
}
