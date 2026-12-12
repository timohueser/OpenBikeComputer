import { findTile, zxyToTileId, type PMTiles } from 'pmtiles';
import STAMP_VERSION from 'virtual:stamp-version';
import { patientFetch } from '../../download';
import type { PlannerConfig } from '../../planner/config';
import { decodedTiles, fetchTile, openSource, patientArchive, requestSignal, type Source } from '../../planner/layers/archive';
import { worldPixel } from '../../planner/layers/mercator';
import { DEEPEST, FORMAT } from './features';
import type { PageData } from './heights';
import { CAPS, DeviceCache } from '../terrain/device-cache';
import { BUDGETS, MiB, type Budget } from '../budget';

/** The deepest stored zoom: the planner's zooms 0 to 12, and zoom 13 where a national model holds the ground. */
export const TILE_ZOOM = 13;
const WORKERS = 2;

/** Where the stored terrain comes from: the body of tile z/x/y (undefined where it is absent) and its pages. */
export interface TerrainSource {
    fetch(z: number, x: number, y: number): Promise<ArrayBuffer | undefined>;
    decode(body: ArrayBuffer): Promise<(PageData | null)[]>;
}

/** Whether a load ended because its engine stopped: `destroy()` aborts without a reason, a timeout aborts with one. */
export const stopped = (error: unknown) => error instanceof DOMException && error.name === 'AbortError';

/** The pack zooms of zoom 13 in grid format 4, deepest first: a pack starts at zoom 9 and splits down to zoom 13. */
const LEVELS = [13, 12, 11, 10, 9];

interface Pack {
    sha256: string;
    archive: PMTiles;
    forget(): void;
}

/**
 * The packs of zoom 13 of a release: PMTiles archives (specs/planner-release.md), read with range requests through
 * their pointers in the block index of a zoom 7 square beside the manifest. Grid format 3 has a pack per zoom 11 tile.
 * Grid format 4 reads the deepest pack from zoom 13 back to zoom 9. The answer for tile x/y is the pack that can hold
 * it, undefined where the index names none. An abort of `stop` ends the reads of the packs.
 */
function terrainPacks(manifest: string, signal: () => AbortSignal, stop?: AbortSignal): (x: number, y: number) => Promise<Pack | undefined> {
    type Pointer = { sha256: string; encoding: string };
    const files = new Map<string, Promise<unknown>>();
    // A public file of the release, undefined where it is absent: not `releaseFetch`, as an area without zoom
    // 13 has no pointer, and that 404 is no reason to read the catalogue again.
    const file = (path: string): Promise<unknown> => {
        let entry = files.get(path);
        if (!entry) {
            entry = patientFetch(new URL(`public/${path}`, manifest), { signal: signal() }).then(async response => {
                if (response.status === 404) return undefined;
                if (!response.ok) throw new Error(`The public file ${path} answered ${response.status}.`);
                return response.json();
            });
            files.set(path, entry);
            entry.catch(() => files.delete(path));
        }
        return entry;
    };
    // One PMTiles per pack, so that its header and directories are read once; a pack whose header failed leaves.
    const packs = new Map<string, Pack>();
    return async (x, y) => {
        const grid = (await file('grid.json')) as { format?: number } | undefined;
        const index = (await file(`maps/tiles/terrain/13/7-${x >> 6}-${y >> 6}.json`)) as Record<string, Pointer> | undefined;
        const name = (grid?.format === 4 ? LEVELS : [11]).map(level => `${level}-${x >> (TILE_ZOOM - level)}-${y >> (TILE_ZOOM - level)}.pmtiles`)
            .find(name => index && Object.hasOwn(index, name));
        if (!name) return undefined;
        let entry = packs.get(name);
        if (!entry) {
            const pointer = index![name];
            if (pointer.encoding !== 'identity') throw new Error(`Terrain pack ${name} is not stored for range requests.`);
            const archive = patientArchive(new URL(`../../objects/${pointer.sha256}`, manifest).href, stop);
            entry = { sha256: pointer.sha256, archive, forget: () => {
                if (packs.get(name)?.archive === archive) packs.delete(name);
            } };
            packs.set(name, entry);
        }
        return entry;
    };
}

/**
 * The stored tiles of a release. The tile service serves zooms 0 to 12. Zoom 13 is in the packs of `terrainPacks`.
 * A config without a manifest reads zoom 13 from the tile template too. An abort of `stop` ends every request.
 */
export function releaseTiles(config: PlannerConfig, stop = new AbortController().signal): TerrainSource['fetch'] {
    const signal = () => AbortSignal.any([requestSignal(), stop]);
    const pack = config.manifest ? terrainPacks(config.manifest, signal, stop) : undefined;
    const cache = pack && DeviceCache.open('terrain', '', 'z13-v1', CAPS.terrain).catch(() => undefined);
    const pending = new Map<string, Promise<ArrayBuffer | undefined>>();
    const read = async (x: number, y: number) => {
        const source = await pack!(x, y);
        if (!source) return undefined;
        const store = /^[0-9a-f]{64}$/.test(source.sha256) ? await cache : undefined;
        const key = `${source.sha256}/${x}/${y}`;
        // The byte count before the padded words distinguishes a sparse tile (zero) from a cache miss.
        const [words] = await store?.read(key).catch(() => undefined) ?? [];
        stop.throwIfAborted();
        if (words?.length && words.length === 1 + Math.ceil(words[0] / 4)) return words[0] ? words.buffer.slice(4, 4 + words[0]) : undefined;
        let data;
        try {
            data = (await source.archive.getZxy(TILE_ZOOM, x, y, signal()))?.data;
        } catch (error) {
            source.forget();
            throw error;
        }
        stop.throwIfAborted();
        if (store) {
            const size = data?.byteLength ?? 0, bytes = new Uint32Array(1 + Math.ceil(size / 4));
            bytes[0] = size;
            if (data) new Uint8Array(bytes.buffer, 4).set(new Uint8Array(data));
            void store.write(key, [bytes]).catch(() => {});
        }
        return data;
    };
    return async (z, x, y) => {
        stop.throwIfAborted();
        if (z !== TILE_ZOOM || !pack) return fetchTile(config.terrain, z, x, y, signal());
        // A release reader shares one lifetime. A second consumer can transfer its own copy.
        const key = `${x}/${y}`, loading = pending.get(key);
        if (loading) return (await loading)?.slice(0);
        const first = read(x, y).finally(() => pending.delete(key));
        pending.set(key, first);
        return first;
    };
}

/**
 * Whether a release holds the terrain tile of zoom 13 at a coordinate: there a national model holds the ground, and
 * elsewhere the heights come from the 30 m model alone. The directories of the pack answer, so no tile loads. A config
 * without a manifest has no block index and answers true.
 */
export function fineTerrain(config: PlannerConfig): (lonLat: [number, number]) => Promise<boolean> {
    const pack = config.manifest ? terrainPacks(config.manifest, requestSignal) : undefined;
    return async lonLat => {
        if (!pack) return true;
        const [x, y] = worldPixel(lonLat, 2 ** TILE_ZOOM).map(Math.floor), source = await pack(x, y);
        if (!source) return false;
        const { archive } = source;
        // The steps of `PMTiles.getZxy` up to the entry of the tile: the walk depends on the directory layout of the pmtiles library.
        const header = await archive.getHeader().catch(error => { source.forget(); throw error; }), id = zxyToTileId(TILE_ZOOM, x, y);
        let offset = header.rootDirectoryOffset, length = header.rootDirectoryLength;
        for (let depth = 0; depth <= 3; depth++) {
            const directory = await archive.cache.getDirectory(archive.source, offset, length, header, requestSignal())
                .catch(error => { source.forget(); throw error; });
            const entry = findTile(directory, id);
            if (!entry || entry.runLength > 0) return !!entry;
            offset = header.leafDirectoryOffset + entry.offset;
            length = entry.length;
        }
        return false;
    };
}

/** The stored terrain and the feature tiles of a release. */
export interface EyeTiles {
    terrain: TerrainSource['fetch'];
    features: ReturnType<typeof featureTiles>;
    stamps: ReturnType<typeof bakedNodes>;
    /** Settles when both tiles under the eye have arrived or failed. */
    arrived: Promise<unknown>;
}

/**
 * The tiles of a release, with the deepest terrain tile and the feature tile under the eye started at
 * once: they load while the engine opens the ground and compiles its pipelines. The first fetch of the
 * terrain tile takes its body. `caps` of the budget size the feature bodies kept. An abort of `stop` ends every request.
 */
export function eyeTiles(config: PlannerConfig, lonLat: [number, number], caps: Budget['caps'], stop: AbortSignal, features = featureTiles(config, stop, caps.featureBodies)): EyeTiles {
    const fetch = releaseTiles(config, stop), at = (z: number) => worldPixel(lonLat, 2 ** z).map(Math.floor);
    const [ex, ey] = at(TILE_ZOOM), [fx, fy] = at(DEEPEST);
    let early: Promise<ArrayBuffer | undefined> | undefined = fetch(TILE_ZOOM, ex, ey);
    // The features keep their body; a view that never asks for the terrain tile leaves its failure unseen.
    const arrived = Promise.allSettled([early, features?.(DEEPEST, fx, fy)]);
    const terrain: TerrainSource['fetch'] = (z, x, y) => {
        const body = z === TILE_ZOOM && x === ex && y === ey ? early : undefined;
        if (body) early = undefined;
        return body ?? fetch(z, x, y);
    };
    return { terrain, features, stamps: bakedNodes(config, stop), arrived };
}

/** The pages of tile bodies, decoded in workers until `stop` aborts. */
export function pageDecoder(stop: AbortSignal): TerrainSource['decode'] {
    const workers = Array.from({ length: WORKERS }, () => new Worker(new URL('./decode-worker.ts', import.meta.url), { type: 'module' }));
    stop.addEventListener('abort', () => workers.forEach(worker => worker.terminate()));
    const waiting = new Map<number, { resolve: (pages: (PageData | null)[]) => void; reject: (error: Error) => void }>();
    for (const worker of workers) {
        worker.onmessage = ({ data }) => {
            const wait = waiting.get(data.id);
            waiting.delete(data.id);
            if (data.error) wait?.reject(new Error(data.error));
            else wait?.resolve(data.pages);
        };
    }
    let next = 0;
    return body => {
        const id = next++;
        return new Promise((resolve, reject) => {
            waiting.set(id, { resolve, reject });
            workers[id % WORKERS].postMessage({ id, body });
        });
    };
}

/**
 * The feature tiles of a release: a copy of the body of tile z/x/y, undefined where it is absent.
 * Undefined when the release has no feature layer. It keeps `keptMiB` of bodies for the terrain and the houses, which
 * read the same tiles. An abort of `stop` ends every request.
 */
export function featureTiles(config: PlannerConfig, stop = new AbortController().signal, keptMiB = BUDGETS.desktop.caps.featureBodies): ((z: number, x: number, y: number) => Promise<ArrayBuffer | undefined>) | undefined {
    const url = (config.layers as Record<string, string | undefined>)['trailview-features'];
    if (!url) return undefined;
    let source: Promise<Source | undefined> | undefined;
    const open = async () => {
        const opened = await openSource(url, stop);
        // Format 4 is format 5 with no `level`: its words decode alike.
        if (opened.metadata.features_format === FORMAT || opened.metadata.features_format === 4) return opened;
        // Tiles of another format lie at another scale and zoom: drawn, they would be in the wrong place.
        console.warn(`The TrailView feature archive has features_format ${opened.metadata.features_format}, not ${FORMAT}. TrailView shows no features.`);
        return undefined;
    };
    const tiles = decodedTiles(async (z, x, y, signal) => {
        source ??= open();
        source.catch(() => (source = undefined));
        return (await source)?.get(z, x, y, AbortSignal.any([signal, stop]));
    }, body => body.buffer, keptMiB * MiB, body => body.byteLength);
    return async (z, x, y) => (await tiles.tile(z, x, y))?.slice(0);
}

/**
 * The nodes of a release's stamp layer: the bytes of node z/x/y as the stamp worker posts them (terrain/node-bytes.ts),
 * undefined where the layer holds none. Undefined when the release has no stamp layer. A layer of another stamp
 * version holds none. An abort of `stop` ends every request.
 */
export function bakedNodes(config: PlannerConfig, stop: AbortSignal): ((z: number, x: number, y: number) => Promise<Uint8Array | undefined>) | undefined {
    const url = (config.layers as Record<string, string | undefined>)['trailview-stamps'];
    if (!url) return undefined;
    const open = async () => {
        const opened = await openSource(url, stop);
        if (opened.metadata.stamp_version === STAMP_VERSION) return opened;
        console.warn(`The TrailView stamp layer has stamp_version ${opened.metadata.stamp_version}, not ${STAMP_VERSION}. The stamp worker makes every node.`);
        return undefined;
    };
    // A layer that fails to open holds nothing: the stamp worker makes every node.
    const source = open().catch(() => undefined);
    return async (z, x, y) => {
        const opened = await source;
        if (!opened || z < opened.minZoom || z > opened.maxZoom) return undefined;
        const body = await opened.get(z, x, y, stop).catch(() => undefined);
        return body && new Uint8Array(body);
    };
}
