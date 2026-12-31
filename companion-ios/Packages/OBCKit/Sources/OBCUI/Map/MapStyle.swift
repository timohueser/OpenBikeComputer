import Foundation
import OBCPlanner

/// The style files of the map: a template of the web planner with the addresses of a release.
enum MapStyle {
    /// The files that this run wrote. One of an earlier run can come from another version of the app.
    @MainActor private static var written: Set<URL> = []

    /// A still has the names of villages and lakes only, and no places.
    @MainActor static func url(release: PlannerRelease, dark: Bool, still: Bool = false) throws -> URL {
        let directory = FileManager.default.temporaryDirectory.appending(path: "OBCMapStyles")
        let url = directory.appending(path: "\(release.id)-\(release.isLocal ? "local" : "online")-\(dark ? "dark" : "light")\(still ? "-still" : "").json")
        if written.contains(url), FileManager.default.fileExists(atPath: url.path) { return url }
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let template = Bundle.module.url(forResource: dark ? "dark" : "light", withExtension: "json", subdirectory: "Map")!
        var data = try JSONSerialization.jsonObject(with: Data(contentsOf: template)) as! [String: Any]
        data["glyphs"] = release.glyphs
        data["sprite"] = release.sprites + (dark ? "/dark" : "/light")
        var sources = data["sources"] as! [String: [String: Any]]
        sources["basemap"]?["url"] = release.basemap.absoluteString
        sources["places"]?["url"] = release.places.absoluteString
        sources["places"]?["attribution"] = release.attribution ?? ""
        // A release without a land cover credit drops that part of the credit line.
        let landcover = release.landcover_attribution.map { ($0, "__LANDCOVER_ATTRIBUTION__") } ?? ("", " · __LANDCOVER_ATTRIBUTION__")
        let credit = (sources["basemap"]?["attribution"] as? String)?
            .replacingOccurrences(of: "__ATTRIBUTION__", with: release.attribution ?? "")
            .replacingOccurrences(of: landcover.1, with: landcover.0)
        sources["basemap"]?["attribution"] = credit
        sources["terrain"]?["url"] = release.terrain
        sources["terrain"]?["attribution"] = release.terrain_attribution
        // Each network layer draws one layer of the tiles; the planner map shows one network at a time.
        sources["networks"] = ["type": "vector", "url": release.overlays.absoluteString]
        data["layers"] = (data["layers"] as! [[String: Any]]).flatMap { layer -> [[String: Any]] in
            if still, ["symbol", "circle"].contains(layer["type"] as? String), !["places_locality", "water_label_lakes"].contains(layer["id"] as? String) { return [] }
            guard layer["source"] as? String == "networks" else { return [layer] }
            return RouteNetwork.shown.map(\.rawValue).map { network in
                var copy = layer
                copy["id"] = "\(layer["id"]!)-\(network)"
                copy["source-layer"] = network
                copy["layout"] = (layer["layout"] as? [String: Any] ?? [:]).merging(["visibility": "none"]) { $1 }
                return copy
            }
        }
        data["sources"] = sources
        try JSONSerialization.data(withJSONObject: data).write(to: url, options: .atomic)
        written.insert(url)
        return url
    }
}
