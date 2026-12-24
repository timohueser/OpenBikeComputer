import CoreTransferable
import Foundation
import OBCDomain
import UniformTypeIdentifiers

/// A route or a ride as a GPX 1.1 file. The text is made when the rider picks where it goes.
struct GPXFile: Transferable, Sendable {
    let name: String
    let text: @Sendable () -> String?

    static var transferRepresentation: some TransferRepresentation {
        FileRepresentation(exportedContentType: UTType(importedAs: "com.topografix.gpx", conformingTo: .xml)) { file in
            guard let text = file.text() else { throw CocoaError(.fileReadUnknown) }
            // A folder of its own, so two files with the same name do not overwrite each other.
            let folder = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let url = folder.appending(path: fileName(for: file.name))
            try Data(text.utf8).write(to: url, options: .atomic)
            return SentTransferredFile(url)
        }
    }

    /// `name` as a file name that every file system accepts: path separators, reserved characters and control characters
    /// become "-", leading dots go, so the file is never hidden, and it stays under the 255 bytes of the file systems.
    static func fileName(for name: String) -> String {
        let reserved = CharacterSet(charactersIn: "/\\:?%*|\"<>").union(.controlCharacters), edges = CharacterSet.whitespaces.union(["."])
        var base = String(String.UnicodeScalarView(name.unicodeScalars.map { reserved.contains($0) ? "-" : $0 })).trimmingCharacters(in: edges)
        while base.utf8.count > 200 { base.removeLast() }
        base = base.trimmingCharacters(in: edges)
        return (base.isEmpty ? "Route" : base) + ".gpx"
    }

    /// A planned route: its line, and its named points as waypoints.
    static func text(of route: RouteGeometry, name: String) -> String {
        var xml = head(name: name, time: nil)
        for point in route.waypoints { xml += "<wpt \(place(point.coordinate))><name>\(escaped(point.name))</name></wpt>\n" }
        xml += "<trk><name>\(escaped(name))</name>\n<trkseg>\n"
        for point in route.points { xml += "<trkpt \(place(point.coordinate))>\(point.elevationMeters.map(height) ?? "")</trkpt>\n" }
        return xml + "</trkseg>\n</trk>\n</gpx>\n"
    }
    /// A ride with its times and what its sensors measured. A pause starts a new part.
    static func text(of points: [RidePoint], name: String) -> String {
        var xml = head(name: name, time: points.first?.timestamp) + "<trk><name>\(escaped(name))</name>\n<trkseg>\n"
        for (index, point) in points.enumerated() {
            if index > 0, point.segmentStart { xml += "</trkseg>\n<trkseg>\n" }
            xml += "<trkpt \(place(point.coordinate))>\(point.elevationMeters.map(height) ?? "")<time>\(point.timestamp.formatted(.iso8601))</time>\(sensors(point))</trkpt>\n"
        }
        return xml + "</trkseg>\n</trk>\n</gpx>\n"
    }

    private static func head(name: String, time: Date?) -> String {
        """
        <?xml version="1.0" encoding="UTF-8"?>
        <gpx version="1.1" creator="OpenBikeComputer" xmlns="http://www.topografix.com/GPX/1/1" xmlns:gpxtpx="http://www.garmin.com/xmlschemas/TrackPointExtension/v1">
        <metadata><name>\(escaped(name))</name>\(time.map { "<time>\($0.formatted(.iso8601))</time>" } ?? "")</metadata>

        """
    }
    private static func sensors(_ point: RidePoint) -> String {
        let track = [point.heartRate.map { "<gpxtpx:hr>\($0)</gpxtpx:hr>" }, point.cadence.map { "<gpxtpx:cad>\($0)</gpxtpx:cad>" }].compactMap { $0 }.joined()
        let all = (track.isEmpty ? "" : "<gpxtpx:TrackPointExtension>\(track)</gpxtpx:TrackPointExtension>") + (point.power.map { "<power>\($0)</power>" } ?? "")
        return all.isEmpty ? "" : "<extensions>\(all)</extensions>"
    }
    private static func place(_ at: Coordinate) -> String { "lat=\"\(degrees(at.latitude))\" lon=\"\(degrees(at.longitude))\"" }
    private static func degrees(_ value: Double) -> String { String(format: "%.6f", locale: Locale(identifier: "en_US_POSIX"), value) }
    private static func height(_ meters: Double) -> String { "<ele>\(String(format: "%.1f", locale: Locale(identifier: "en_US_POSIX"), meters))</ele>" }
    private static func escaped(_ text: String) -> String {
        [("&", "&amp;"), ("<", "&lt;"), (">", "&gt;")].reduce(text) { $0.replacingOccurrences(of: $1.0, with: $1.1) }
    }
}
