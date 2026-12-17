import { VectorTile } from '@mapbox/vector-tile';
import { PbfReader } from 'pbf';
import type { Place } from './editor';
import { kilometres, kmPerDegree, routeDistance, type Coordinate } from './geo';
import { openArchive } from './layers/archive';
import type { TilePlace } from './place-groups';
import { placeCategories, poiKinds, type PlaceCategory } from './poi-kinds';

/** Place tile IDs use namespaces 1–3 for OSM elements and 4 for Wikidata, above the 44-bit ID. */
export function placeSource(id: string | number | undefined): string | undefined {
    if (typeof id === 'string' && /^[nwrQ][1-9]\d*$/.test(id)) return id;
    const value = Number(id), unit = 2 ** 44, type = Math.floor(value / unit), identity = value % unit;
    return Number.isSafeInteger(value) && type >= 1 && type <= 4 && identity > 0 ? `${'nwrQ'[type - 1]}${identity}` : undefined;
}

/** The planner id of a place of the search or of the place tiles. */
export const placeId = (id: string | number | undefined) => placeSource(id) ?? `poi-${id}`;

/** A searchable place as a planner place, or null when the planner does not show its kind. */
export function poiPlace(id: string | number | undefined, kind: string, name: unknown, coordinate: Coordinate): Place | null {
    const known = poiKinds[kind];
    if (!known) return null;
    return {
        id: placeId(id), kind: 'place', placeKind: kind, label: String(name ?? known.label), coordinate,
        category: known.category, description: '',
    };
}

/** The fractional Web Mercator tile column of a longitude and row of a latitude at `zoom`. */
export const tileColumn = (lon: number, zoom: number) => (lon + 180) / 360 * 2 ** zoom;
export const tileRow = (lat: number, zoom: number) => {
    const rad = lat * Math.PI / 180;
    return (1 - Math.log(Math.tan(rad) + 1 / Math.cos(rad)) / Math.PI) / 2 * 2 ** zoom;
};

/** Keys `z/x/y` of the tiles at `zoom` that a square buffer of `bufferKm` around the route touches. */
export function corridorTiles(coordinates: Coordinate[], bufferKm: number, zoom: number): string[] {
    const n = 2 ** zoom;
    const column = (lon: number) => Math.floor(tileColumn(lon, zoom));
    const row = (lat: number) => Math.floor(tileRow(lat, zoom));
    const keys = new Set<string>();
    const dLat = bufferKm / kmPerDegree;
    // Samples no further apart than half a box or a quarter tile leave no gap between boxes.
    const step = Math.max(1e-6, Math.min(dLat, 90 / n));
    coordinates.forEach((b, i) => {
        const a = coordinates[Math.max(0, i - 1)];
        const count = Math.max(1, Math.ceil(Math.hypot(b[0] - a[0], b[1] - a[1]) / step));
        for (let s = 0; s <= count; s++) {
            const lon = a[0] + (b[0] - a[0]) * s / count;
            const lat = a[1] + (b[1] - a[1]) * s / count;
            const dLon = bufferKm / (kmPerDegree * Math.cos(lat * Math.PI / 180));
            for (let x = column(lon - dLon); x <= column(lon + dLon); x++) {
                for (let y = row(lat + dLat); y <= row(lat - dLat); y++) keys.add(`${zoom}/${x}/${y}`);
            }
        }
    });
    return [...keys];
}

async function placeArchive(url: string) {
    // A wide TrailView can cover many dense tiles. Bound the shared cache by estimated decoded size.
    const archive = await openArchive(url, {
        meta: () => null, decode: decodePlaces, budgetBytes: 16 * 2 ** 20, bytes: places => 128 + 192 * places.length,
    });
    // The maximum zoom sets how many tiles a corridor loads; place archives go to zoom 14 at most.
    if (!Number.isInteger(archive.maxZoom) || archive.maxZoom < 0 || archive.maxZoom > 14) throw new Error('Invalid place tile source.');
    return archive;
}

/** The rider places of the place tile `z/x/y`. The map and TrailView share decoded tiles. */
export async function placeTile(url: string, key: string): Promise<TilePlace[]> {
    const archive = await placeArchive(url);
    const [z, x, y] = key.split('/').map(Number);
    return await archive.tile(z, x, y) ?? [];
}

/** Keys `z/x/y` of the tiles of the place archive that the bounds `[west, south, east, north]` touch. */
export async function placeTileKeys(url: string, [west, south, east, north]: [number, number, number, number]): Promise<string[]> {
    const zoom = (await placeArchive(url)).maxZoom, last = 2 ** zoom - 1;
    const clamp = (value: number) => Math.min(last, Math.max(0, Math.floor(value)));
    const keys: string[] = [];
    for (let x = clamp(tileColumn(west, zoom)); x <= clamp(tileColumn(east, zoom)); x++) {
        for (let y = clamp(tileRow(north, zoom)); y <= clamp(tileRow(south, zoom)); y++) keys.push(`${zoom}/${x}/${y}`);
    }
    return keys;
}

/** The nearest named place of the place tiles within `reachM` of `coordinate`, or null. */
export async function placeAt(url: string, coordinate: Coordinate, reachM: number): Promise<Place | null> {
    const [lon, lat] = coordinate, dLat = reachM / 1000 / kmPerDegree, dLon = dLat / Math.cos(lat * Math.PI / 180);
    const keys = await placeTileKeys(url, [lon - dLon, lat - dLat, lon + dLon, lat + dLat]);
    let best: { place: Place; m: number } | undefined;
    for (const { id, kind, name, lon, lat } of (await Promise.all(keys.map(key => placeTile(url, key)))).flat()) {
        const m = kilometres([lon, lat], coordinate) * 1000, place = name && m <= reachM && (!best || m < best.m) && poiPlace(id, kind, name, [lon, lat]);
        if (place) best = { place, m };
    }
    return best?.place ?? null;
}

export type CorridorPlace = { place: Place; offM: number };
/** A place along the route of the Route page, `alongM` from its start. */
export type RoutePlace = CorridorPlace & { alongM: number };

/** The places of `category` within its `routeM` of the route, each with its distance from the route, from the archive's
 * most detailed tiles. */
export async function corridorPlaces(url: string, coordinates: Coordinate[], category: PlaceCategory): Promise<CorridorPlace[]> {
    const archive = await placeArchive(url), km = placeCategories[category].routeM / 1000;
    const loaded = await Promise.all(corridorTiles(coordinates, km, archive.maxZoom).map(key => placeTile(url, key)));
    const distance = routeDistance(coordinates, km), found = new Map<string, CorridorPlace>();
    for (const { id, kind, name, lon, lat, category: of } of loaded.flat()) {
        if (of !== category) continue;
        const place = poiPlace(id, kind, name, [lon, lat])!, offKm = distance(place.coordinate);
        if (Number.isFinite(offKm)) found.set(place.id, { place, offM: offKm * 1000 });
    }
    return [...found.values()];
}

function decodePlaces(tile: Uint8Array<ArrayBuffer>, _: unknown, z: number, x: number, y: number): TilePlace[] {
    const layer = new VectorTile(new PbfReader(tile)).layers.pois;
    if (!layer) return [];
    const found: TilePlace[] = [];
    for (let i = 0; i < layer.length; i++) {
        const feature = layer.feature(i);
        const { kind, name, lon, lat, ele } = feature.properties, label = feature.properties['name:en'] ?? name;
        const known = poiKinds[String(kind)];
        if (!known || typeof feature.id !== 'number' || feature.toGeoJSON(x, y, z).geometry.type !== 'Point') continue;
        found.push({
            id: feature.id, kind: String(kind), category: known.category, ...label !== undefined && { name: String(label) },
            lon: Number(lon), lat: Number(lat), ...typeof ele === 'number' && { ele },
        });
    }
    return found;
}
