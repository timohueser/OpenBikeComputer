import type * as maplibre from 'maplibre-gl';
import { patientFetch } from '../download';
import type { PlannerConfig } from './config';
import { cachedTiles, fetchTile } from './layers/archive';
import { imagePixels } from './layers/terrain';

const TILE_TIMEOUT_MS = 20_000;
const RELIEF_SOURCES = new Set(['shade', 'contours']);
const FIRST_RETRY_MS = 5_000;
const RETRIES = 3;
type TileEvent = { sourceId?: string; tile?: { tileID: { canonical: { x: number; y: number; z: number } } } };
type Retry = { source: string; key: string; x: number; y: number; z: number };

function reliefTile({ sourceId: source, tile }: TileEvent): Retry | undefined {
    if (!source || !RELIEF_SOURCES.has(source) || !tile) return;
    const { x, y, z } = tile.tileID.canonical;
    return { source, key: `${source}/${z}/${x}/${y}`, x, y, z };
}

/** The neutral WebP stores half contrast about 128. Alpha masks unknown ground. */
export function tint(data: Uint8ClampedArray, look: string) {
    const dark = look.startsWith('dark'), snow = look.endsWith('-snow');
    const shadow = snow ? (dark ? 0x070b12 : 0x3f5770) : dark ? 0x0c120f : 0x657363;
    const highlight = snow ? (dark ? 0x8a98a6 : 0xffffff) : dark ? 0x6c7d68 : 0xfffdf5;
    const opacity = (dark ? 0.58 : 0.46) / 64;
    for (let i = 0; i < data.length; i += 4) {
        const value = data[i] - 128, rgb = value < 0 ? shadow : highlight;
        data[i] = rgb >> 16;
        data[i + 1] = (rgb >> 8) & 255;
        data[i + 2] = rgb & 255;
        data[i + 3] *= Math.abs(value) * opacity;
    }
}

/** One cache per product for all maps on the page. Only the neutral bytes survive a change of look. */
export function reliefProtocol(config: Pick<PlannerConfig, 'shade' | 'contours'>) {
    const cache = (template?: string) => cachedTiles(
        // A missing decoration must never trigger the release reload.
        async (z, x, y, signal) => template ? await fetchTile(template, z, x, y, signal, patientFetch) ?? null : null,
        4 * 1024 * 1024, tile => tile.byteLength, { cancelUnused: true, maxEntries: 256 },
    );
    const shade = cache(config.shade), contours = cache(config.contours);
    return async ({ url }: maplibre.RequestParameters, { signal }: AbortController) => {
        const [, , look, z, x, y] = url.split('/');
        const vector = look === 'contours';
        const bytes = await (vector ? contours : shade).tile(+z, +x, +y, signal);
        if (!bytes) return { data: new ArrayBuffer(0) };
        // MapLibre transfers the vector buffer to its worker.
        if (vector) return { data: bytes.slice(0) };
        const image = await imagePixels(new Uint8Array(bytes)).catch(error => {
            shade.discard(+z, +x, +y, bytes);
            throw error;
        });
        signal.throwIfAborted();
        tint(image.data, look);
        // MapLibre blends premultiplied colours. Firefox can keep straight RGB for an ImageData bitmap.
        const data = await createImageBitmap(image, { premultiplyAlpha: 'premultiply' });
        if (signal.aborted) data.close();
        signal.throwIfAborted();
        return { data };
    };
}

export function showRelief(map: maplibre.Map, shown: boolean, contours = true) {
    for (const id of ['relief', 'contour-lines', 'contour-labels']) {
        if (map.getLayer(id)) map.setLayoutProperty(id, 'visibility', shown && (id === 'relief' || contours) ? 'visible' : 'none');
    }
}

export function isReliefError(event: maplibre.ErrorEvent & TileEvent) {
    return !!event.sourceId && RELIEF_SOURCES.has(event.sourceId);
}

/**
 * Relief and contours are decoration, so a terrain error is never a map failure. A failed terrain
 * tile loads again a few times, each wait twice the last, because a slow link usually recovers.
 * Only one retry runs at a time: tiles that failed together would otherwise split the link again.
 * The returned check is true when an error belongs to a terrain source.
 */
export function terrainRetry(map: maplibre.Map) {
    const attempts = new Map<string, number>();
    const due: Retry[] = [];
    const timers = new Set<ReturnType<typeof setTimeout>>();
    let running: Retry | undefined;
    const later = (ms: number, action: () => void) => {
        const timer = setTimeout(() => { timers.delete(timer); action(); }, ms);
        timers.add(timer);
    };
    const next = () => {
        if (running) return;
        running = due.shift();
        if (!running) return;
        const retry = running;
        // A tile that loaded since it failed needs no retry.
        const layer = retry.source === 'shade' ? 'relief' : 'contour-lines';
        if (!attempts.has(retry.key) || !map.getSource(retry.source) || map.getLayoutProperty(layer, 'visibility') === 'none') {
            attempts.delete(retry.key);
            return settle(retry.key);
        }
        map.refreshTiles(retry.source, [retry]);
        // A tile that left the view neither loads nor fails; every request ends within the tile timeout.
        later(TILE_TIMEOUT_MS, () => { if (running === retry) settle(retry.key); });
    };
    const settle = (key: string) => {
        if (running?.key !== key) return;
        running = undefined;
        next();
    };
    map.on('sourcedata', (event) => {
        const tile = reliefTile(event as TileEvent);
        if (!tile) return;
        attempts.delete(tile.key);
        settle(tile.key);
    });
    const reset = () => {
        timers.forEach(clearTimeout);
        timers.clear();
        attempts.clear();
        due.length = 0;
        running = undefined;
    };
    map.on('style.load', reset);
    map.once('remove', reset);
    return (event: maplibre.ErrorEvent & TileEvent) => {
        if (!isReliefError(event)) return false;
        const tile = reliefTile(event);
        if (!tile) return true;
        settle(tile.key);
        const attempt = attempts.get(tile.key) ?? 0;
        if (attempt === RETRIES) return true;
        attempts.set(tile.key, attempt + 1);
        later(FIRST_RETRY_MS * 2 ** attempt, () => { due.push(tile); next(); });
        return true;
    };
}
