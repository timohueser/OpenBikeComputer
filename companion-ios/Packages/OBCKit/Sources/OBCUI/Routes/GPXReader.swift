import CryptoKit
import Foundation
import OBCDomain

/// Reads the route of a GPX 1.0 or 1.1 file: the line of its tracks, or of its routes without a track, and its waypoints.
final class GPXReader: NSObject, XMLParserDelegate {
    private var name: String?, kind: String?
    private var track: [RoutePoint] = [], route: [RoutePoint] = [], places: [Waypoint] = []
    private var times: (first: Date?, last: Date?) = (nil, nil)
    /// The point that is open, and what is known of it.
    private var at: Coordinate?, height: Double?, title: String?, note: String?
    private var path: [String] = [], text = ""

    /// Nil when the file has no line.
    static func plan(_ data: Data, named file: String) -> (id: RouteID, plan: PlannerPlan)? {
        let reader = GPXReader(), parser = XMLParser(data: data)
        parser.delegate = reader
        let line = parser.parse() ? reader.track.isEmpty ? reader.route : reader.track : []
        guard var plan = PlannerPlan.keptLine(line, waypoints: reader.places) else { return nil }
        plan.name = reader.name ?? file
        plan.bike = reader.activity(on: line)?.rawValue
        // The same file is the same route, so it does not come in twice.
        return (RouteID("gpx-" + SHA256.hash(data: data).prefix(8).map { String(format: "%02x", $0) }.joined()), plan)
    }

    /// What the file calls it. Without a word, a track at the speed of a walk is one.
    private func activity(on line: [RoutePoint]) -> RouteActivity? {
        let words: [(String, RouteActivity)] = [("hik", .hiking), ("walk", .hiking), ("foot", .hiking), ("run", .hiking), ("mountain", .mtb), ("mtb", .mtb), ("gravel", .gravel), ("road", .road), ("tour", .touring)]
        if let kind = kind?.lowercased(), let known = words.first(where: { kind.contains($0.0) }) { return known.1 }
        guard let first = times.first, let last = times.last, last > first else { return nil }
        return MeasuredLine(routePoints: line).length / last.timeIntervalSince(first) < 6 / 3.6 ? .hiking : nil
    }

    func parser(_ parser: XMLParser, didStartElement element: String, namespaceURI: String?, qualifiedName: String?, attributes: [String: String]) {
        path.append(element); text = ""
        guard ["trkpt", "rtept", "wpt"].contains(element) else { return }
        (at, height, title, note) = (nil, nil, nil, nil)
        if let latitude = attributes["lat"].flatMap(Double.init), let longitude = attributes["lon"].flatMap(Double.init) {
            let place = Coordinate(latitude: latitude, longitude: longitude)
            if place.isValidGeographic { at = place }
        }
    }
    func parser(_ parser: XMLParser, foundCharacters string: String) { text += string }
    func parser(_ parser: XMLParser, foundCDATA block: Data) { text += String(decoding: block, as: UTF8.self) }

    func parser(_ parser: XMLParser, didEndElement element: String, namespaceURI: String?, qualifiedName: String?) {
        path.removeLast()
        let value = text.trimmingCharacters(in: .whitespacesAndNewlines), parent = path.last
        text = ""
        switch element {
        case "ele": height = Double(value).flatMap { $0.isFinite ? $0 : nil }
        case "name" where parent == "wpt": title = value
        case "name" where ["metadata", "trk", "rte", "gpx"].contains(parent) && !value.isEmpty: name = name ?? value
        case "desc" where parent == "wpt" && !value.isEmpty: note = value
        case "type" where parent == "trk" || parent == "rte": kind = kind ?? value
        case "time" where parent == "trkpt":
            if let time = try? Date(value, strategy: .iso8601) { times = (times.first ?? time, time) }
        case "trkpt": if let at { track.append(RoutePoint(coordinate: at, elevationMeters: height)) }
        case "rtept": if let at { route.append(RoutePoint(coordinate: at, elevationMeters: height)) }
        case "wpt": if let at { places.append(Waypoint(index: places.count, name: title.flatMap { $0.isEmpty ? nil : $0 } ?? "Waypoint", note: note, distanceAlongMeters: 0, coordinate: at)) }
        default: break
        }
    }
}
