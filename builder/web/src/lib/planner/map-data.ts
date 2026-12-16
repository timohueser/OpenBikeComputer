import { plannerConfig, type Bounds } from "./config";
import { activeRelease, pageRelease, releaseFetch } from "./release";
import type { Activity, CatalogRecord, FactsFile, TrailEntry } from "./signed-routes";
import { cellReader } from "./grid";

const read = cellReader(releaseFetch);
const preview: string | undefined = import.meta.env.VITE_PLANNER_CONFIG;

/** The planner config: the one that a local preview build carries, else the active release at page load. */
export const config = plannerConfig(preview ? JSON.parse(preview) : await activeRelease());
pageRelease(config.id);

/** Whether the zoom 9 cell `9-X-Y`, or the zoom 7 cell `7-X-Y`, overlaps one of the `areas` of a release with a positive area. */
export function coversCell(areas: Bounds[], id: string): boolean {
    const match = /^([79])-(\d+)-(\d+)$/.exec(id);
    const n = 2 ** Number(match?.[1]), x = Number(match?.[2]), y = Number(match?.[3]);
    if (!match || x >= n || y >= n) throw new Error(`Invalid route catalog cell ${id}`);
    const latitude = (row: number) => Math.atan(Math.sinh(Math.PI * (1 - 2 * row / n))) * 180 / Math.PI;
    // Cell-aligned bounds are the edges of their cells. The margin keeps a neighbour that only touches
    // such an edge outside, also when its edge latitude differs from the release builder's in the last bit.
    const margin = 1e-9;
    return areas.some(area => Math.min(area[2], (x + 1) / n * 360 - 180) - Math.max(area[0], x / n * 360 - 180) > margin
        && Math.min(area[3], latitude(y)) - Math.max(area[1], latitude(y + 1)) > margin);
}

/** The list `key` of a route catalog file; with `absent`, a missing file (404) gives it. */
async function catalogFile<T>(url: string, key: "routes" | "trails", absent?: T[]): Promise<T[]> {
    const response = await read(url);
    if (response.status === 404 && absent) return absent;
    if (!response.ok) throw new Error(`Route catalog request failed with status ${response.status}`);
    const document = await response.json();
    if (document?.format !== 1 || !Array.isArray(document[key])) throw new Error("Unsupported route catalog");
    return document[key];
}

const routeFile = (url: string) => catalogFile<CatalogRecord>(url, "routes");

let regionRoutes: Promise<CatalogRecord[]> | undefined;

function regionFile(url: string): Promise<CatalogRecord[]> {
    regionRoutes ??= routeFile(url).catch((error) => {
        regionRoutes = undefined;
        throw error;
    });
    return regionRoutes;
}

/**
 * The catalog records of the file of one activity of the zoom 9 cell `9-X-Y`: the routes of the activity, and those of
 * others that share a long route with them. A region file gives every record of the cell. A covered cell with no routes gives an empty list.
 * A cell outside the areas of the release gives null and is not fetched.
 */
export async function loadRouteCell(id: string, activity: Activity): Promise<CatalogRecord[] | null> {
    const url = config.routes;
    if (!url || !coversCell(config.areas, id)) return null;
    if (url.includes("{cell}")) return routeFile(url.replace("{activity}", activity).replace("{cell}", id));
    return (await regionFile(url)).filter((record) => record.cells.includes(id));
}

/**
 * The trails of the far file of the zoom 7 cell `7-X-Y`. A covered cell with no trails gives an empty list.
 * A cell outside the areas of the release, or a release with no trail files, gives null and is not fetched.
 */
export async function loadTrailCell(id: string): Promise<TrailEntry[] | null> {
    const url = config.trails;
    if (!url || !coversCell(config.areas, id)) return null;
    return catalogFile<TrailEntry>(url.replace("{cell}", id), "trails");
}

const isObject = (value: unknown) => !!value && typeof value === "object" && !Array.isArray(value);

/**
 * The facts file of the zoom 9 cell `9-X-Y`. Each covered cell has one, so a missing file is an error. A cell outside the
 * areas of the release, or a release with no facts files, gives null and is not fetched.
 */
export async function loadFactsCell(id: string): Promise<FactsFile | null> {
    const url = config.facts;
    if (!url || !coversCell(config.areas, id)) return null;
    const response = await read(url.replace("{cell}", id));
    if (!response.ok) throw new Error(`Route facts request failed with status ${response.status}`);
    const document = await response.json();
    if (document?.format !== 1 || !isObject(document.places) || !isObject(document.routes)) throw new Error("Unsupported route facts");
    return document;
}

/** The whole record of the trail `id`: its trail record file, or the record of the region file of a regional release. Null
 * when the release has no such trail. */
export async function loadTrailRecord(id: number): Promise<CatalogRecord | null> {
    const { trail, routes } = config;
    const records = trail ? await catalogFile<CatalogRecord>(trail.replace("{id}", String(id)), "routes", [])
        : routes && !routes.includes("{cell}") ? await regionFile(routes) : null;
    return records?.find((record) => record.id === id) ?? null;
}
