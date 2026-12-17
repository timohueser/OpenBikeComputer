import { VectorTile } from '@mapbox/vector-tile';
import { PbfReader } from 'pbf';
import { isWaypointLabel, planTitle, type PlaceRef, type RoutePoint, type Trip } from './editor';
import { kilometres, kmPerDegree, type Coordinate } from './geo';
import { openSource, requestSignal, type Source } from './layers/archive';
import { config } from './map-data';
import { placeAt, tileColumn, tileRow } from './place-index';
import { releaseFetch } from './release';

/** The name that the first save of a route offers: its title, or '' while its start or finish has no place name. */
export function offeredName(trip: Trip): string {
    const unnamed = (point?: RoutePoint) => !point || ['Start', 'Finish'].includes(point.label) || isWaypointLabel(point.label);
    const [start, finish] = (['start', 'finish'] as const).map(kind => trip.points.find(p => p.kind === kind));
    return trip.name || (unnamed(start) || (!trip.loop && unnamed(finish)) ? '' : planTitle(trip));
}

/** A visit is on a mapped place within this distance of it. */
const PLACE_M = 30;

/** The name of a visit at `coordinate`: the named place it is on, else the nearest address, else null. */
export async function visitName(coordinate: Coordinate): Promise<{ label: string; place?: PlaceRef } | null> {
    const place = await placeAt(config.places, coordinate, PLACE_M).catch(() => null);
    if (place) return { label: place.label, place: { placeId: place.id, placeKind: place.placeKind } };
    const label = await addressName(coordinate);
    return label ? { label } : null;
}

async function addressName(coordinate: Coordinate): Promise<string | null> {
    try {
        const response = await releaseFetch(`${config.search}/reverse`, { method: 'POST', headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify({ coordinate }), signal: AbortSignal.timeout(2000) });
        if (response.ok) {
            const { label } = await response.json();
            if (typeof label === 'string' && label.trim()) return label;
        }
    } catch { /* Coordinates remain usable when search is unavailable. */ }
    return null;
}

/** The basemap tiles of zoom 11 hold each city, town and village. */
const TOWN_ZOOM = 11, TOWN_KM = 3, TOWNS = ['city', 'town', 'village'];
type Town = { name: string; at: Coordinate };
let basemap: Promise<Source> | undefined;
const townTiles = new Map<string, Promise<Town[]>>(), townNames = new Map<string, Promise<string | null>>();

/** The towns of one basemap tile. A tile loads once while the app lives; a tile that fails loads again on the next call. */
function townTile(x: number, y: number): Promise<Town[]> {
    const key = `${x}/${y}`;
    if (!townTiles.has(key)) townTiles.set(key, readTowns(x, y).catch(error => { townTiles.delete(key); throw error; }));
    return townTiles.get(key)!;
}

async function readTowns(x: number, y: number): Promise<Town[]> {
    basemap ??= openSource(config.basemap).catch(error => { basemap = undefined; throw error; });
    const body = await (await basemap).get(TOWN_ZOOM, x, y, requestSignal());
    const layer = body && new VectorTile(new PbfReader(new Uint8Array(body))).layers.places, towns: Town[] = [];
    for (let i = 0; i < (layer?.length ?? 0); i++) {
        const feature = layer!.feature(i), { kind, kind_detail: detail, name } = feature.properties, { geometry } = feature.toGeoJSON(x, y, TOWN_ZOOM);
        if (kind === 'locality' && TOWNS.includes(String(detail)) && typeof name === 'string' && geometry.type === 'Point') towns.push({ name, at: geometry.coordinates as Coordinate });
    }
    return towns;
}

async function nearestTown(coordinate: Coordinate): Promise<string | null> {
    const [lon, lat] = coordinate, dLat = TOWN_KM / kmPerDegree, dLon = dLat / Math.cos(lat * Math.PI / 180);
    const column = (lon: number) => Math.floor(tileColumn(lon, TOWN_ZOOM)), row = (lat: number) => Math.floor(tileRow(lat, TOWN_ZOOM));
    const tiles: Promise<Town[]>[] = [];
    for (let x = column(lon - dLon); x <= column(lon + dLon); x++) {
        for (let y = row(lat + dLat); y <= row(lat - dLat); y++) tiles.push(townTile(x, y));
    }
    let best: { name: string; km: number } | undefined;
    for (const { name, at } of (await Promise.all(tiles)).flat()) {
        const km = kilometres(at, coordinate);
        if (km <= TOWN_KM && (!best || km < best.km)) best = { name, km };
    }
    return best?.name ?? null;
}

/**
 * The nearest city, town or village within 3 km of `coordinate`, from the basemap tiles that this distance touches; null
 * when there is none or a tile fails. A coordinate keeps its promise while the app lives; a failed lookup runs again.
 */
export function townName(coordinate: Coordinate): Promise<string | null> {
    const key = coordinate.join();
    if (!townNames.has(key)) townNames.set(key, nearestTown(coordinate).catch(() => { townNames.delete(key); return null; }));
    return townNames.get(key)!;
}
