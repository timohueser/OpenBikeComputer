import { expect, it } from "vitest";
import { CONTENTS, judged, keptLayers, layerFlags, needs, TERRAIN, toggled, unshown } from "./contents";
import type { Need, RegionSource, RegionSources } from "./holding";
import type { Layer } from "./shapes";

const card = (id: string) => CONTENTS.find((content) => content.id === id)!;
/** A source of the answer of `sources --region`: prepared where the area needs nothing of it. */
const source = (id: string, need: Need, { read_by = null as string | null, credential_missing = false } = {}) =>
    ({ source: id, held: { status: need === "held" ? "prepared" : "missing", date: "2026-10-24", covers: "CH" }, credential_missing, for_region: { need, read_by } }) as RegionSource;
const region = (sources: RegionSource[], layers: RegionSources["layers"] = []) => ({ sources, layers }) as RegionSources;

it("a card that needs a reference cannot bake until a version exists and a national model meets the area", () => {
    const canopy = source("canopy-ch", "held", { read_by: "forest" });
    expect(needs(card("trailview-canopy"), region([source("forest", "prepare"), canopy]))).toMatchObject({ ready: false, models: [canopy] });
    expect(needs(card("trailview-canopy"), region([source("forest", "held"), canopy])).ready).toBe(true);
    expect(needs(card("trailview-canopy"), region([source("forest", "held")]))).toMatchObject({ ready: false, models: [] });
    const everywhere = source("canopy-global", "held", { read_by: "forest" });
    expect(needs(card("trailview-canopy"), region([source("forest", "held"), everywhere])).ready).toBe(true);
    expect(needs(card("climate"), region([source("climate", "prepare")])).ready, "a reference without models needs a version").toBe(false);
    expect(needs(TERRAIN, region([])).ready, "the terrain falls back to Copernicus").toBe(true);
});

it("a card needs the credentials of what the area still needs of it, and says what its layers still need", () => {
    const layers = [{ layer: "planner/snow", need: "download" as Need, sources: ["hr-wsi", "snow"], reason: null }];
    const key = (need: Need) => region([source("snow", "held"), source("hr-wsi", need, { credential_missing: true })], layers);
    expect(needs(card("snow"), key("download"))).toMatchObject({ ready: false, credentials: ["hr-wsi"], need: "download" });
    expect(needs(card("snow"), key("held"))).toMatchObject({ ready: true, credentials: [] });
    const dk = source("dtm-dk", "prepare", { read_by: "terrain", credential_missing: true });
    expect(needs(TERRAIN, region([source("terrain", "prepare"), dk])).credentials).toEqual(["dtm-dk"]);
});

it("the flags switch exactly the layers of the cards that are on, and off the others", () => {
    expect(layerFlags(["map", "snow"]).filter(([flag]) => flag === "--add").map(([, layer]) => layer)).toEqual(["map", "snow"]);
    const flags = layerFlags(["trailview", "climate"]);
    expect(flags.filter(([flag]) => flag === "--add").map(([, layer]) => layer)).toEqual([
        "trailview-features",
        "trailview-rules",
        "trailview-ground",
        "trailview-colour",
        "climate",
    ]);
    expect(flags.filter(([flag]) => flag === "--remove").map(([, layer]) => layer)).toEqual([
        "device",
        "map",
        "routing",
        "search",
        "trailview-canopy",
        "snow",
    ]);
});

it("a card needs a card that shows it, and goes when the last one goes", () => {
    expect(unshown(card("climate"), ["routing"])).toBe("Shows in the planner map: switch it on first.");
    expect(unshown(card("snow"), ["trailview"])).toBeNull();
    expect(toggled(["map", "trailview", "climate", "snow", "trailview-canopy"], "map", false)).toEqual(["trailview", "snow", "trailview-canopy"]);
    expect(toggled(["trailview", "snow", "trailview-canopy"], "trailview", false)).toEqual([]);
});

const layer = (name: string, cause: Layer["cause"], text = "") => ({ layer: name, state: cause ? "stale" : "ok", cause, text }) as Layer;

it("keep holds a newer source, a revision and an input, never a new format, and names the layers of the kept cards that are on", () => {
    const roads = { kind: "source", source: "geofabrik-extracts", from: "2026-11-01", to: "2026-12-01" } as const;
    const layers = [
        layer("device/map", { kind: "version", field: "format", from: 19, to: 20 }, "format 19 → 20: readers need new data"),
        layer("device/catalog", { kind: "input", name: "device/map" }, "follows device/map"),
        layer("planner/trailview-features", roads, "geofabrik-extracts 2026-11-01 → 2026-12-01"),
        layer("planner/trailview-ground", { kind: "version", field: "revision", from: 1, to: 2 }),
        layer("planner/terrain", roads),
        layer("planner/basemap", null),
    ];
    expect(judged("device", layers)).toEqual({ stale: true, text: "format 19 → 20: readers need new data", keepable: false });
    expect(judged("trailview", layers)).toMatchObject({ stale: true, keepable: true });
    expect(judged("map", layers)).toEqual({ stale: false, text: "", keepable: false });
    expect(judged("climate", layers), "a card that the release lacks").toBeNull();
    expect(keptLayers(["trailview", "terrain"], ["map", "trailview"], layers)).toEqual(["planner/trailview-features", "planner/trailview-ground", "planner/terrain"]);
    expect(keptLayers(["trailview", "terrain"], ["device"], layers), "no planner card is on").toEqual([]);
});

it("keep holds an input only while what it follows stays as baked", () => {
    const layers = [
        layer("planner/search", { kind: "source", source: "wiki", from: "2026-06-01", to: "2026-09-01" }, "wiki 2026-06-01 → 2026-09-01"),
        layer("planner/places", { kind: "input", name: "planner/search" }, "follows planner/search"),
        layer("planner/basemap", null),
        layer("device/catalog", { kind: "input", name: "device/osm" }, "follows device/osm"),
    ];
    expect(judged("map", layers)?.keepable, "places bakes while search bakes").toBe(false);
    expect(judged("map", layers, ["search"])?.keepable, "search stays as baked").toBe(true);
    expect(judged("device", layers)?.keepable, "an operator layer bakes with what it reads").toBe(false);
});
