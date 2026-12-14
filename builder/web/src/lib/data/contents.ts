// Display names for release contents and the layers that report progress.
import type { RegionSource, RegionSources } from "./sources";

const TITLES: Record<string, string> = {
    device: "Device maps",
    map: "Planner map",
    routing: "Routing",
    search: "Search",
    terrain: "Terrain",
    trailview: "TrailView",
    "partial-trailview": "Partial TrailView",
    "trailview-canopy": "Forest",
    "trailview-features": "Features",
    "trailview-rules": "Rules",
    "trailview-ground": "Ground",
    "trailview-colour": "Colour",
    snow: "Snow",
    climate: "Climate",
    "route-sources": "Route sources",
    "route-facts": "Route facts",
};

export const titleOf = (id: string): string => TITLES[id] ?? id;

export function cardOf(layer: string): string | null {
    const [scope, name] = layer.split("/");
    if (scope === "device") return "device";
    if (name === "basemap" || name === "places") return "map";
    if (name?.startsWith("trailview-") && name !== "trailview-canopy") return "trailview";
    return TITLES[name] ? name : null;
}

export function contentsOf(region: RegionSources, source: RegionSource): string[] {
    const by = source.for_region.read_by ?? source.source;
    return [...new Set(region.layers.filter((layer) => layer.sources.includes(by)).flatMap((layer) => cardOf(layer.layer) ?? []))];
}

export function named(ids: string[], article = true): string {
    const name = (id: string) => {
        const title = titleOf(id);
        if (title.includes("TrailView")) return title;
        return `${article && /map|terrain/i.test(title) ? "the " : ""}${title.toLowerCase()}`;
    };
    return new Intl.ListFormat("en-GB").format(ids.map(name));
}
