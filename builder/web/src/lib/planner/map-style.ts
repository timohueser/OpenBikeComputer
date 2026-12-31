import { layers, namedFlavor, type Flavor } from "@protomaps/basemaps";
import type { ExpressionSpecification, StyleSpecification, LayerSpecification, Map } from "maplibre-gl";
import type { BasemapConfig } from "../map/basemap-config";
import type { PlannerConfig } from "./config";

/** The terrain tiles: their pixel size and deepest zoom. */
export const DEM_TILE = 512, DEM_MAX_ZOOM = 12;

export const shadeUrl = (theme: string, snow = false) => `relief://${theme}${snow ? "-snow" : ""}/{z}/{x}/{y}`;
const contourUrl = "relief://contours/{z}/{x}/{y}";

/** The credits are the release's: the OSM data, then the basemap's land cover. Protomaps draws the style. */
const basemapSource = (config: BasemapConfig) => ({
    type: "vector",
    url: config.basemap,
    attribution: [`<a href="https://www.openstreetmap.org/copyright">${config.attribution}</a>`, config.landcover_attribution,
        '<a href="https://protomaps.com">Protomaps</a>'].filter(Boolean).join(" · "),
} as const);

type Tier = "ground" | "zone" | "detail" | "structure";

// Every land use kind of the planner tiles, in the colour a rider reads it by. Meadow, scrub,
// forest, rock and ice differ in hue and in depth, so a rider tells them apart under the relief;
// farmland and built-up land stay near the paper. Overlaps resolve the same
// way whatever order the tile stores them in: within a tier a later row draws over an earlier
// one (its row index is the fill sort key), zones draw over the ground, details over the zones,
// and structures over the water. The row order follows what the tiles nest inside what: industry
// in housing, farmland in meadows, woods in fields, gardens in campuses and allotments, plazas in
// parks, playgrounds in kindergartens. A kind missing here gets no fill; none occurs in the
// planner bounds.
const land: { tier: Tier; kinds: string[]; light: string; dark: string }[] = [
    { tier: "ground", kinds: ["residential"], light: "#e9e7e2", dark: "#2b2a26" },
    { tier: "ground", kinds: ["commercial"], light: "#eae4e1", dark: "#2c2826" },
    { tier: "ground", kinds: ["industrial"], light: "#dfe0e2", dark: "#282a2f" },
    { tier: "ground", kinds: ["railway"], light: "#e4e1e5", dark: "#2a272b" },
    { tier: "ground", kinds: ["military"], light: "#eae1e1", dark: "#2d2525" },
    { tier: "ground", kinds: ["aerodrome", "airfield"], light: "#e6e6ea", dark: "#28282f" },
    { tier: "ground", kinds: ["other"], light: "#e8e8df", dark: "#2a2a25" },
    { tier: "ground", kinds: ["meadow", "grass", "grassland"], light: "#e2edcf", dark: "#22261d" },
    { tier: "ground", kinds: ["farmland"], light: "#f6ebcb", dark: "#25231d" },
    { tier: "ground", kinds: ["sand", "beach"], light: "#f2e3b6", dark: "#2c2920" },
    { tier: "ground", kinds: ["glacier"], light: "#d5ebf5", dark: "#3c5558" },
    { tier: "ground", kinds: ["bare_rock"], light: "#d6cfc8", dark: "#282725" },
    { tier: "ground", kinds: ["wetland"], light: "#cbe6dc", dark: "#1f2925" },
    { tier: "ground", kinds: ["scrub"], light: "#ccdeb6", dark: "#23291e" },
    { tier: "ground", kinds: ["wood", "forest"], light: "#b4cea1", dark: "#23392e" },
    { tier: "zone", kinds: ["allotments"], light: "#dde5b6", dark: "#343725" },
    { tier: "zone", kinds: ["cemetery"], light: "#d0dcc4", dark: "#2e3328" },
    { tier: "zone", kinds: ["school", "university", "college"], light: "#f0eadb", dark: "#353127" },
    { tier: "zone", kinds: ["hospital"], light: "#f3e5e2", dark: "#392b28" },
    { tier: "zone", kinds: ["runway", "taxiway"], light: "#d6d6dc", dark: "#383842" },
    { tier: "zone", kinds: ["park", "garden", "village_green", "recreation_ground", "golf_course", "zoo", "dog_park"], light: "#cae6b8", dark: "#2f3e28" },
    { tier: "zone", kinds: ["pedestrian"], light: "#e9e6dd", dark: "#32302a" },
    { tier: "detail", kinds: ["kindergarten"], light: "#f0eadb", dark: "#353127" },
    { tier: "detail", kinds: ["pitch", "playground"], light: "#b2d9a0", dark: "#384d2d" },
    { tier: "structure", kinds: ["platform", "pier", "dam"], light: "#dcdad6", dark: "#3b3935" },
];
// Protected areas lie over other land, so a boundary shows them and a fill would hide it.
const protectedKinds = ["national_park", "nature_reserve", "protected_area"];
// Below zoom 12 the land fades to paper, the strong kinds last; a region view stays calm.
const fade = (strong: string[]): ExpressionSpecification =>
    ["interpolate", ["linear"], ["zoom"], 6, 0, 9, strong.length ? ["match", ["get", "kind"], strong, 0.6, 0] : 0, 12, 1] as unknown as ExpressionSpecification;

function landLayers(dark: boolean): Record<Tier | "protected", LayerSpecification> {
    const byKind = (rows: typeof land, value: (row: (typeof land)[number]) => unknown, fallback: unknown): ExpressionSpecification =>
        ["match", ["get", "kind"], ...rows.flatMap((row) => [row.kinds, value(row)]), fallback] as unknown as ExpressionSpecification;
    const fill = (tier: Tier, opacity?: ExpressionSpecification): LayerSpecification => {
        const rows = land.filter((row) => row.tier === tier);
        return {
            id: `land-${tier}`, type: "fill", source: "basemap", "source-layer": "landuse",
            ...(tier === "detail" || tier === "structure" ? { minzoom: 13 } : {}),
            ...(rows.length > 1 ? { layout: { "fill-sort-key": byKind(rows, (row) => rows.indexOf(row), 0) } } : {}),
            filter: ["in", ["get", "kind"], ["literal", rows.flatMap((row) => row.kinds)]],
            paint: { "fill-color": byKind(rows, (row) => (dark ? row.dark : row.light), "transparent"), ...(opacity ? { "fill-opacity": opacity } : {}) },
        };
    };
    return {
        ground: fill("ground", fade(["wood", "forest"])), zone: fill("zone", fade([])), detail: fill("detail"), structure: fill("structure"),
        protected: {
            id: "land-protected", type: "line", source: "basemap", "source-layer": "landuse", minzoom: 11,
            filter: ["in", ["get", "kind"], ["literal", protectedKinds]],
            paint: { "line-color": dark ? "#86ad72" : "#5f8a4c", "line-opacity": 0.5, "line-dasharray": [4, 2], "line-width": ["interpolate", ["linear"], ["zoom"], 11, 1, 14, 1.6] },
        },
    };
}

/** Cliffs and ferries, which the theme does not draw. */
function cliffAndFerryLayers(dark: boolean): LayerSpecification[] {
    const rock = dark ? "#8d877a" : "#7d766a";
    return [
        {
            id: "cliffs", type: "line", source: "basemap", "source-layer": "earth", minzoom: 12, filter: ["==", ["get", "kind"], "cliff"],
            paint: { "line-color": rock, "line-width": ["interpolate", ["linear"], ["zoom"], 12, 0.6, 16, 1.2] },
        },
        // An OSM cliff way keeps its low side on the right, so the teeth hang off that side.
        {
            id: "cliff-teeth", type: "line", source: "basemap", "source-layer": "earth", minzoom: 13, filter: ["==", ["get", "kind"], "cliff"],
            paint: { "line-color": rock, "line-width": 3, "line-offset": 1.5, "line-dasharray": [0.4, 1.2] },
        },
        {
            id: "ferries", type: "line", source: "basemap", "source-layer": "roads", minzoom: 11, filter: ["==", ["get", "kind"], "ferry"],
            paint: { "line-color": dark ? "#97bdc8" : "#3e6677", "line-width": ["interpolate", ["linear"], ["zoom"], 11, 0.8, 16, 1.5], "line-dasharray": [3, 2] },
        },
    ];
}

/** The lifts that riders take, which the theme does not draw: a thin line with a tick at each step, over the roads and
 * bridges they hang above. The basemap build keeps cable cars, gondolas, mixed lifts and chairlifts (`tools/basemap_tool.py`). */
function cableCarLayers(dark: boolean): LayerSpecification[] {
    const color = dark ? "#b5afa3" : "#5b5750";
    const filter: ExpressionSpecification = ["==", ["get", "kind"], "aerialway"];
    return [
        {
            id: "cable-cars", type: "line", source: "basemap", "source-layer": "roads", minzoom: 11, filter,
            paint: { "line-color": color, "line-width": ["interpolate", ["linear"], ["zoom"], 11, 0.8, 16, 1.4] },
        },
        {
            id: "cable-car-ticks", type: "line", source: "basemap", "source-layer": "roads", minzoom: 13, filter,
            paint: { "line-color": color, "line-width": 5, "line-dasharray": [0.3, 6] },
        },
    ];
}

/** A trail is wider than a contour line from its first zoom, 12 for a track and 13 for a path. The footways of a town stay thin, so its streets stay clear. */
const byPath = (trail: number, other: number) => ["match", ["get", "kind_detail"], ["path", "track", "bridleway", "cycleway"], trail, other];
const pathWidth = ["interpolate", ["exponential", 1.6], ["zoom"], 12, byPath(1.1, 0.5), 14, byPath(1.8, 0.8), 16, byPath(2.8, 1.8), 20, 12] as unknown as ExpressionSpecification;

/** The theme's layers with its land use layers replaced by the planner's, which draw every kind, and with cliffs, ferries and cable cars. */
function baseLayers(dark: boolean): LayerSpecification[] {
    const theme = layers("basemap", flavor(dark), { lang: "en" }) as LayerSpecification[];
    const base = theme.filter((layer) => !layer.id.startsWith("landuse_"));
    const { ground, zone, detail, structure, protected: outline } = landLayers(dark);
    // The land takes the theme's land position, under the relief and the water; structures and
    // the protected boundary sit over the water.
    base.splice(theme.findIndex((layer) => layer.id.startsWith("landuse_")), 0, ground, zone, detail);
    base.splice(base.findIndex((layer) => layer.id === "water") + 1, 0, structure, outline);
    base.splice(base.findIndex((layer) => layer.id === "water_river") + 1, 0, ...cliffAndFerryLayers(dark));
    base.splice(base.findIndex((layer) => layer.id === "roads_bridges_highway") + 1, 0, ...cableCarLayers(dark));
    // The theme draws a path as a hairline below zoom 14 and its bridges with no width at all.
    for (const id of ["roads_tunnels_other", "roads_other", "roads_bridges_other"]) {
        const paths = base.find((layer) => layer.id === id);
        if (paths?.type === "line") paths.paint = { ...paths.paint, "line-width": pathWidth };
        const casing = base.find((layer) => layer.id === `${id}_casing`);
        if (casing?.type === "line") casing.paint = { ...casing.paint, "line-gap-width": pathWidth };
    }
    const river = base.find((layer) => layer.id === "water_river");
    if (river?.type === "line") river.filter = ["in", ["get", "kind"], ["literal", ["river", "canal"]]];
    const waterwayLabel = base.find((layer) => layer.id === "water_waterway_label");
    if (waterwayLabel?.type === "symbol") waterwayLabel.filter = ["in", ["get", "kind"], ["literal", ["river", "stream", "canal"]]];
    // A region view loads one glyph stack: below zoom 10 the Medium and Italic labels draw in Regular.
    for (const layer of base) {
        if (layer.type !== "symbol" || !layer.layout?.["text-font"]) continue;
        const font = layer.layout["text-font"];
        const stack = Array.isArray(font) && font.every((name) => typeof name === "string") ? ["literal", font] : font;
        layer.layout["text-font"] = ["step", ["zoom"], ["literal", ["Noto Sans Regular"]], 10, stack] as unknown as ExpressionSpecification;
    }
    return base;
}

function flavor(dark: boolean): Flavor {
    const paper = dark ? "#181d19" : "#f4f2eb";
    const local = dark ? "#7c8177" : "#ffffff";
    const casing = dark ? "#22291f" : "#c5c0b3";
    const ink = dark ? "#d6dbcc" : "#414a3a";
    const shade = (kind: string) => { const row = land.find((row) => row.kinds.includes(kind))!; return dark ? row.dark : row.light; };
    return {
        ...namedFlavor(dark ? "dark" : "light"),
        background: paper, earth: paper,
        water: dark ? "#183b4b" : "#a9cbd4",
        buildings: dark ? "#3b4242" : "#c9c3b7",
        minor_a: local, minor_b: local, minor_service: local,
        minor_casing: casing, minor_service_casing: casing,
        other: dark ? "#c3aa77" : "#998363", bridges_other: dark ? "#c3aa77" : "#998363",
        major: dark ? "#c2a269" : "#e9c38b", highway: dark ? "#c98658" : "#dfa879",
        link: dark ? "#c2a269" : "#e9c38b", bridges_major: dark ? "#c2a269" : "#e9c38b",
        bridges_highway: dark ? "#c98658" : "#dfa879", bridges_minor: local,
        major_casing_early: casing, major_casing_late: casing,
        highway_casing_early: casing, highway_casing_late: casing,
        roads_label_minor: ink, roads_label_major: ink, city_label: ink, subplace_label: ink,
        roads_label_minor_halo: paper, roads_label_major_halo: paper,
        city_label_halo: paper, subplace_label_halo: paper,
        ocean_label: dark ? "#97bdc8" : "#3e6677",
        landcover: {
            barren: shade("bare_rock"), forest: shade("forest"), farmland: shade("farmland"), grassland: shade("meadow"),
            scrub: shade("scrub"), urban_area: shade("residential"), glacier: shade("glacier"),
        },
    };
}

const multiple = (step: number): ExpressionSpecification => ["==", ["%", ["get", "ele"], step], 0];
const width = (step: number): ExpressionSpecification => ["case", multiple(step), 0.9, 0.45];

/** The basemap with no points of interest. With `relief`, the config gives the bounds of the terrain. The credit of the
 * terrain is not in the style: its long text would cover a page map, which shows it behind a button of credits. */
export function basemapStyle(theme: "light" | "dark", config: BasemapConfig & Partial<Pick<PlannerConfig, "bounds" | "shade" | "contours">>, relief?: "shade" | "contours"): StyleSpecification {
    const dark = theme === "dark";
    const layers = baseLayers(dark).filter((layer) => layer.id !== "pois");
    const sources: StyleSpecification["sources"] = { basemap: basemapSource(config) };
    const display = { minzoom: 10, maxzoom: 12, bounds: config.bounds };
    const position = layers.findIndex(layer => layer.id === "land-detail") + 1;
    const hidden = { visibility: "none" } as const;
    if (relief && config.shade) {
        sources.shade = { type: "raster", tiles: [shadeUrl(theme)], tileSize: 512, ...display };
        layers.splice(position, 0, {
            id: "relief", type: "raster", source: "shade", minzoom: 10, layout: hidden, paint: { "raster-fade-duration": 0 },
        });
    }
    if (relief === "contours" && config.contours) {
        const opacity = dark ? 0.38 : 0.44;
        sources.contours = { type: "vector", tiles: [contourUrl], ...display };
        layers.splice(position + (config.shade ? 1 : 0), 0, {
            id: "contour-lines", type: "line", source: "contours", "source-layer": "contours", minzoom: 10, layout: hidden,
            filter: ["step", ["zoom"], multiple(200), 11, multiple(100), 13, multiple(20)],
            paint: { "line-color": dark ? "#b7b184" : "#647f73",
                "line-opacity": ["interpolate", ["linear"], ["zoom"], 13, ["case", multiple(100), opacity, 0], 14, opacity],
                "line-width": ["step", ["zoom"], width(1000), 11, width(500), 14, width(100)] },
        });
        layers.push({
            id: "contour-labels", type: "symbol", source: "contours", "source-layer": "contours", minzoom: 12,
            filter: ["step", ["zoom"], multiple(500), 14, multiple(100)],
            layout: { ...hidden, "symbol-placement": "line", "symbol-spacing": 500, "text-field": ["concat", ["to-string", ["get", "ele"]], " m"], "text-font": ["Noto Sans Regular"], "text-size": 11 },
            paint: { "text-color": dark ? "#b7b184" : "#596f65", "text-halo-color": dark ? "#20271e" : "#f4f2eb", "text-halo-width": 1 },
        });
    }
    return { version: 8, glyphs: config.glyphs, sprite: `${config.sprites}/${theme}`, sources, layers };
}

/** The first of the planner's own layers, the areas of the towns. The planner draws its lines over the lines of the map
 * and under its symbols, so a label, a blaze or an access sign on a planned route keeps its place and stays readable. */
export const PLANNER_LINES = "towns-fill";

export const firstSymbol = (map: Map) => map.getStyle().layers.find((layer) => layer.type === "symbol")?.id;

/** Where a line of the map data goes: under the planner's lines, or under the symbols before the planner draws any. */
export const underPlannerLines = (map: Map) => (map.getLayer(PLANNER_LINES) ? PLANNER_LINES : firstSymbol(map));

/** The basemap with the relief and the cycleways of the planner. */
export function mapStyle(theme: "light" | "dark", config: PlannerConfig, relief: "shade" | "contours" = "contours"): StyleSpecification {
    const dark = theme === "dark";
    const style = basemapStyle(theme, config, relief), base = style.layers;
    const firstLabel = base.findIndex((layer) => layer.type === "symbol");
    base.splice(firstLabel, 0, {
        id: "obc-cycleways", type: "line", source: "basemap", "source-layer": "roads", minzoom: 12,
        filter: ["==", ["get", "kind_detail"], "cycleway"],
        paint: { "line-color": dark ? "#45a382" : "#14855f", "line-width": ["interpolate", ["linear"], ["zoom"], 12, 1.4, 16, 2.8] },
    });
    // The planner map lists the credit of the terrain behind its own button of credits.
    for (const id of ["shade", "contours"]) {
        const source = style.sources[id];
        if (source && (source.type === "raster" || source.type === "vector")) source.attribution = config.terrain_attribution;
    }
    return style;
}
