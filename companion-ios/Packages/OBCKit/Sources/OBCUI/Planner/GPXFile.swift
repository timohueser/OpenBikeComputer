import Foundation

enum GPXFile {
    /// Well under the 255-byte limit of the file systems, with room for ".gpx".
    static let maxBaseBytes = 200

    /// `name` as a file name that every file system accepts: path separators, reserved characters and control characters
    /// become "-", and leading dots go, so the file is never hidden.
    static func fileName(for name: String) -> String {
        let reserved = CharacterSet(charactersIn: "/\\:?%*|\"<>").union(.controlCharacters)
        let edges = CharacterSet.whitespaces.union(["."])
        var base = String(String.UnicodeScalarView(name.unicodeScalars.map { reserved.contains($0) ? "-" : $0 })).trimmingCharacters(in: edges)
        while base.utf8.count > maxBaseBytes { base.removeLast() }
        base = base.trimmingCharacters(in: edges)
        return (base.isEmpty ? "Route" : base) + ".gpx"
    }
}
