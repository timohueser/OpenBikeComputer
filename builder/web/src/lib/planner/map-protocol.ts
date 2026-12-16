import type { RequestParameters } from 'maplibre-gl';
import { fetchTile } from './layers/archive';
import { PLANNER_CATALOG, releaseFetch } from './release';

const SCHEME = 'release://';
const OBJECTS = new URL(PLANNER_CATALOG).protocol + '//';

export const releaseUrl = (url: string) => url.startsWith(OBJECTS) ? SCHEME + url.slice(OBJECTS.length) : url;
export const tileTemplate = (url: string) => releaseUrl(url) + '/{z}/{x}/{y}';

/** MapLibre requests the layer metadata, then calls the same protocol with tile coordinates. */
export async function releaseProtocol({ url, type }: RequestParameters, { signal }: AbortController) {
    const file = OBJECTS + url.slice(SCHEME.length);
    const tile = /^(.*\.json)\/(\d+)\/(\d+)\/(\d+)$/.exec(file);
    if (tile) {
        const data = await fetchTile(tile[1], +tile[2], +tile[3], +tile[4], signal);
        return { data: data ?? new ArrayBuffer(0) };
    }
    const response = await releaseFetch(file, { signal });
    if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
    if (type !== 'json') return { data: await response.arrayBuffer() };
    const json = await response.json();
    return { data: json.tilejson ? { ...json, tiles: [tileTemplate(file)] } : json };
}
