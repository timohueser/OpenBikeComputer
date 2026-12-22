import { findTile, zxyToTileId } from 'pmtiles';
import STAMP_VERSION from 'virtual:stamp-version';
import type { PlannerConfig } from '../../planner/config';
import { decodedTiles, openSource, packReader, requestSignal, type Source } from '../../planner/layers/archive';
import { worldPixel } from '../../planner/layers/mercator';
import { DEEPEST, FORMAT } from './features';
import type { PageData } from './heights';
import { CAPS, DeviceCache } from '../terrain/device-cache';
import type { FeatureTiles } from '../terrain/stamps';
import { BUDGETS, MiB, type Budget } from '../budget';

/** The deepest stored zoom: the planner's zooms 0 to 12, and zoom 13 where a national model holds the ground. */
export const TILE_ZOOM = 13;
const WORKERS = 2;
/** Remember failures for one records retry interval (terrain/model.ts), spacing repeated reads half an interval apart. */
const FEATURE_WINDOW_MS = 1000;

/** Where the stored terrain comes from: the body of tile z/x/y (undefined where it is absent) and its pages. */
export interface TerrainSource {
    fetch(z: number, x: number, y: number): Promise<ArrayBuffer | undefined>;
    decode(body: ArrayBuffer): Promise<(PageData | null)[]>;
}

/** Whether a load ended because its engine stopped: `destroy()` aborts without a reason, a timeout aborts with one. */
export const stopped = (error: unknown) => error instanceof DOMException && error.name === 'AbortError';

/** The device cache keeps fine terrain tiles across releases by the digest of their pack. */
export function releaseTiles(config: PlannerConfig, stop = new AbortController().signal): TerrainSource['fetch'] {
    const signal = () => AbortSignal.any([requestSignal(), stop]);
    const pack = packReader(stop);
    const cache = config.terrain.endsWith('.json') && DeviceCache.open('terrain', '', 'z13-v2', CAPS.terrain).catch(() => undefined);
    const pending = new Map<string, Promise<ArrayBuffer | undefined>>();
    const read = async (x: number, y: number) => {
        const source = await pack(config.terrain, TILE_ZOOM, x, y, signal());
        if (!source) return undefined;
        const store = cache ? await cache : undefined;
        const key = `${source.sha256}/${x}/${y}`;
        // The byte count before the padded words distinguishes a sparse tile (zero) from a cache miss.
        const [words] = await store?.read(key).catch(() => undefined) ?? [];
        stop.throwIfAborted();
        if (words?.length && words.length === 1 + Math.ceil(words[0] / 4)) return words[0] ? words.buffer.slice(4, 4 + words[0]) : undefined;
        const data = await source.tile();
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
        if (z !== TILE_ZOOM || !cache) return (await pack(config.terrain, z, x, y, signal()))?.tile();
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
 * with a standalone archive has no block index and answers true.
 */
export function fineTerrain(config: PlannerConfig): (lonLat: [number, number]) => Promise<boolean> {
    const pack = config.terrain.endsWith('.json') ? packReader() : undefined;
    return async lonLat => {
        if (!pack) return true;
        const [x, y] = worldPixel(lonLat, 2 ** TILE_ZOOM).map(Math.floor), source = await pack(config.terrain, TILE_ZOOM, x, y, requestSignal());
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
    /** Settles when the deepest terrain tile and the feature tile under the eye have arrived or failed. */
    arrived: Promise<unknown>;
}

/**
 * The tiles of a release, with the terrain tiles of the two deepest zooms and the feature tile under the eye started at
 * once: they load while the engine opens the ground and compiles its pipelines. The ground plan cells about the eye wait
 * for both terrain tiles. The first fetch of a terrain tile takes its body. `caps` of the budget size the feature bodies
 * kept. An abort of `stop` ends every request.
 */
export function eyeTiles(config: PlannerConfig, lonLat: [number, number], caps: Budget['caps'], stop: AbortSignal, features = featureTiles(config, stop, caps.featureBodies)): EyeTiles {
    const fetch = releaseTiles(config, stop), at = (z: number) => worldPixel(lonLat, 2 ** z).map(Math.floor);
    const [fx, fy] = at(DEEPEST);
    const early = new Map([TILE_ZOOM, TILE_ZOOM - 1].map(z => {
        const [x, y] = at(z);
        return [`${z}/${x}/${y}`, fetch(z, x, y)];
    }));
    const bodies = [...early.values()];
    // A view that never asks for a terrain tile leaves its failure unseen.
    void Promise.allSettled(bodies);
    // The features keep their body.
    const arrived = Promise.allSettled([bodies[0], features?.(DEEPEST, fx, fy)]);
    const terrain: TerrainSource['fetch'] = (z, x, y) => {
        const name = `${z}/${x}/${y}`, body = early.get(name);
        early.delete(name);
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
export function featureTiles(config: PlannerConfig, stop = new AbortController().signal, keptMiB = BUDGETS.desktop.caps.featureBodies): FeatureTiles | undefined {
    const url = (config.layers as Record<string, string | undefined>)['trailview-features'];
    if (!url) return undefined;
    let source: Promise<Source | undefined> | undefined;
    const open = async () => {
        const opened = await openSource(url, stop);
        // Format 5 uses the same vertex words, with no deck walks or landed ends.
        const format = opened.metadata.features_format;
        if (format === FORMAT || format === 5) return opened;
        console.warn(`Unsupported TrailView features_format ${format}. TrailView shows no features.`);
        return undefined;
    };
    // Let the next reader retry an isolated failure immediately. During an outage, nodes share
    // the error without holding a worker or extending the wait with each read.
    const failed = new Map<string, { timer: ReturnType<typeof setTimeout>; retryAt: number; error: unknown }>();
    const tiles = decodedTiles(async (z, x, y, signal) => {
        stop.throwIfAborted();
        const key = `${z}/${x}/${y}`, prior = failed.get(key);
        if (prior) {
            if (performance.now() < prior.retryAt) throw prior.error;
            clearTimeout(prior.timer);
            failed.delete(key);
        }
        source ??= open();
        source.catch(() => (source = undefined));
        try {
            return await (await source)?.get(z, x, y, AbortSignal.any([signal, stop]));
        } catch (error) {
            if (!stop.aborted && !stopped(error)) {
                const retryAt = prior ? performance.now() + FEATURE_WINDOW_MS / 2 : 0;
                failed.set(key, { error, retryAt, timer: setTimeout(() => failed.delete(key), FEATURE_WINDOW_MS) });
            }
            throw error;
        }
    }, body => body.buffer, keptMiB * MiB, body => body.byteLength);
    const read: FeatureTiles = async (z, x, y) => (await tiles.tile(z, x, y))?.slice(0);
    read.loaded = (z, x, y) => tiles.loaded(z, x, y) !== undefined;
    return read;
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
