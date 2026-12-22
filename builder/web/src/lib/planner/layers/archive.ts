import { PMTiles, type RangeResponse, type Source as RangeSource } from 'pmtiles';
import { patientFetch } from '../../download';
import { blockReader, objectUrl, type Pointer } from '../grid';
import { releaseFetch } from '../release';

export type Bounds = [number, number, number, number];

const agent = globalThis.navigator?.userAgent ?? '';
/** Chrome on Windows fails range requests that its cache holds; the pmtiles FetchSource does not cache there either. */
const NO_STORE = agent.includes('Windows') && /Chrome|Chromium|Edg|OPR|Brave/.test(agent);

/** A pack of at most this many bytes is read whole: one request in place of two or more, which every browser caches. */
const WHOLE_BYTES = 256 * 1024;

/** The range reads of a PMTiles archive, which wait out a refusal as `patientFetch` does. An abort of `stop` ends every read, also one that PMTiles makes without a signal, such as of the header. */
class PatientSource implements RangeSource {
    private body?: Promise<ArrayBuffer>;

    /** `size` is the length of the archive, when it is known. */
    constructor(private readonly url: string, private readonly stop?: AbortSignal, private readonly read: (url: string, init?: RequestInit) => Promise<Response> = patientFetch, private readonly size = Infinity) {}

    getKey(): string {
        return this.url;
    }

    /** No tile's signal ends this read: the other tiles of the pack wait for it too. */
    private async whole(): Promise<ArrayBuffer> {
        const response = await this.read(this.url, { signal: this.stop ? AbortSignal.any([requestSignal(), this.stop]) : requestSignal() });
        if (!response.ok) throw new Error(`${this.url} answered ${response.status}.`);
        const body = await response.arrayBuffer();
        if (body.byteLength !== this.size) throw new Error(`Incomplete archive from ${this.url}.`);
        return body;
    }

    async getBytes(offset: number, length: number, own?: AbortSignal): Promise<RangeResponse> {
        if (this.size <= WHOLE_BYTES) return { data: (await waiting(this.body ??= this.whole(), own)).slice(offset, offset + length) };
        const timeout = own ?? requestSignal();
        const signal = this.stop ? AbortSignal.any([timeout, this.stop]) : timeout;
        const read = (last: number, cache: RequestCache | undefined) => this.read(this.url, { signal, cache, headers: { range: `bytes=${offset}-${last}` } });
        let response = await read(offset + length - 1, NO_STORE ? 'no-store' : undefined);
        // An archive shorter than the first read answers 416 with its size.
        const size = /^bytes \*\/(\d+)$/.exec(response.headers.get('Content-Range') ?? '')?.[1];
        if (offset === 0 && response.status === 416 && size) response = await read(Number(size) - 1, 'reload');
        if (!response.ok) throw new Error(`${this.url} answered ${response.status}.`);
        // A server that ignores the range answers 200 with the whole archive: its body is not read.
        const bytes = response.headers.get('Content-Length');
        if (response.status === 200 && (!bytes || Number(bytes) > length)) {
            void response.body?.cancel().catch(() => {});
            throw new Error(`${this.url} does not serve byte ranges.`);
        }
        const data = await response.arrayBuffer();
        // Only the initial header probe can legitimately extend past the end of the archive.
        if (offset > 0 && data.byteLength !== length) throw new Error(`Incomplete range from ${this.url}.`);
        return { data };
    }
}

/**
 * A PMTiles archive whose reads wait out a refusal, until `stop` aborts. PMTiles keeps a failed header read for good: an
 * archive whose header failed is replaced by a new one.
 */
export const patientArchive = (url: string, stop?: AbortSignal) => new PMTiles(new PatientSource(url, stop));
/** The body of tile z/x/y, or undefined for an absent tile. */
export type TileGetter = (z: number, x: number, y: number, signal: AbortSignal) => Promise<ArrayBuffer | undefined>;

/**
 * The signal of one request. A request fails after the same limit as the map's terrain tiles, so its
 * load leaves the cache and runs again on the next read instead of waiting forever.
 */
export const requestSignal = () => AbortSignal.timeout(20_000);

/**
 * One directory cache for the lifetime of a viewer or a page. Requests can share a block and a
 * pack header without one tile's cancellation aborting its neighbours.
 */
export function packReader(stop?: AbortSignal, optional = false) {
    const read = optional ? patientFetch : releaseFetch;
    const block = blockReader(read, stop);
    const packs = new Map<string, PMTiles>();
    return async (url: string, z: number, x: number, y: number, signal: AbortSignal) => {
        signal.throwIfAborted();
        let pack: Pointer | undefined;
        if (url.endsWith('.json')) {
            const base = z >= 9 ? 9 : z >= 7 ? 7 : 0;
            const key = (level: number) => `${level}-${x >> (z - level)}-${y >> (z - level)}`;
            const kind = url.slice(url.lastIndexOf('/') + 1, -5);
            const folder = kind === 'terrain' && z === 13 ? 'terrain/13' : kind;
            const index = new URL(`tiles/${folder}/${key(Math.max(0, base - 2))}.json`, url);
            const files = await waiting(block(index.href), signal);
            for (let level = z; level >= base; level--) {
                const pointer = files[key(level) + '.pmtiles'];
                if (!pointer) continue;
                if (pointer.encoding !== 'identity') throw new Error(`Pack at ${index} must support ranges.`);
                url = objectUrl(url, pointer);
                pack = pointer;
                break;
            }
            if (!pack) return undefined;
        }
        const archive = packs.get(url) ?? new PMTiles(new PatientSource(url, stop, read, pack?.bytes));
        packs.delete(url);
        packs.set(url, archive);
        if (packs.size > 64) packs.delete(packs.keys().next().value!);
        // PMTiles retains rejected directory promises. Let a retry open a clean archive.
        const forget = () => { if (packs.get(url) === archive) packs.delete(url); };
        const tile = async () => {
            const read = archive.getZxy(z, x, y, signal);
            // Also after an abort: the header read has no signal, and may fail when no tile waits for it.
            read.catch(error => { if (error !== signal.reason) forget(); });
            return (await waiting(read, signal))?.data;
        };
        return { archive, sha256: pack?.sha256 ?? '', forget, tile };
    };
}

const mapPacks = packReader();
const reliefPacks = packReader(undefined, true);

export async function fetchTile(url: string, z: number, x: number, y: number, signal: AbortSignal, optional = false) {
    const pack = await (optional ? reliefPacks : mapPacks)(url, z, x, y, signal);
    return pack?.tile();
}

/** Decoded tiles; an absent tile is null. */
export interface Tiles<T> {
    /** By default an abort stops this wait only. With cancelUnused the last waiter stops the load too. */
    tile(z: number, x: number, y: number, signal?: AbortSignal): Promise<T | null>;
    /** The tile if it has arrived: null for an absent tile, undefined before it arrives. */
    loaded(z: number, x: number, y: number): T | null | undefined;
    /** Changes when a tile arrives or leaves. */
    readonly version: number;
}

function waiting<T>(load: Promise<T>, signal?: AbortSignal): Promise<T> {
    if (!signal) return load;
    return new Promise((resolve, reject) => {
        const abort = () => reject(signal.reason);
        if (signal.aborted) return abort();
        signal.addEventListener('abort', abort, { once: true });
        load.then(resolve, reject).finally(() => signal.removeEventListener('abort', abort));
    });
}

/**
 * Each tile is loaded once while it stays cached. The cache keeps at most `budget` bytes of tiles;
 * the least recently used tiles leave first. A failed load is not kept, and a tile that `keep` refuses goes to its
 * waiting readers only: the next reader loads it again.
 */
export function cachedTiles<T>(load: (z: number, x: number, y: number, signal: AbortSignal) => Promise<T | null>, budget: number, bytes: (tile: T) => number,
    { keep = () => true, cancelUnused = false, maxEntries = Infinity }: {
        keep?: (tile: T) => boolean; cancelUnused?: boolean; maxEntries?: number;
    } = {}): Tiles<T> & { discard(z: number, x: number, y: number, tile: T): void } {
    type Entry = { load: Promise<T | null>; tile?: T | null; bytes: number; stop?: AbortController; readers: number };
    const entries = new Map<string, Entry>();
    let held = 0, version = 0;
    const touch = (key: string, entry: Entry) => { entries.delete(key); entries.set(key, entry); };
    const arrive = (key: string, entry: Entry, tile: T | null) => {
        if (entries.get(key) !== entry) return;
        if (tile !== null && !keep(tile)) { entries.delete(key); return; }
        entry.tile = tile;
        entry.bytes = tile === null ? 0 : bytes(tile);
        held += entry.bytes;
        version++;
        for (const [old, item] of entries) {
            if (held <= budget && entries.size <= maxEntries) break;
            if (item === entry || item.tile === undefined) continue;
            entries.delete(old);
            held -= item.bytes;
        }
    };
    return {
        tile(z, x, y, signal) {
            if (signal?.aborted) return Promise.reject(signal.reason);
            const key = `${z}/${x}/${y}`;
            let entry = entries.get(key);
            if (entry) touch(key, entry);
            else {
                const stop = cancelUnused ? new AbortController() : undefined;
                const signal = stop ? AbortSignal.any([stop.signal, requestSignal()]) : requestSignal();
                const created: Entry = entry = { load: waiting(load(z, x, y, signal), signal), bytes: 0, stop, readers: 0 };
                entries.set(key, created);
                created.load.then(tile => arrive(key, created, tile), () => { if (entries.get(key) === created) entries.delete(key); });
            }
            if (!entry.stop || entry.tile !== undefined) return waiting(entry.load, signal);
            const pending = entry;
            pending.readers++;
            return waiting(pending.load, signal).finally(() => {
                if (--pending.readers === 0 && pending.tile === undefined && entries.get(key) === pending) {
                    entries.delete(key);
                    pending.stop?.abort();
                }
            });
        },
        discard(z, x, y, tile) {
            const key = `${z}/${x}/${y}`, entry = entries.get(key);
            if (entry && entry.tile === tile) {
                entries.delete(key);
                held -= entry.bytes;
                version++;
            }
        },
        loaded(z, x, y) {
            const key = `${z}/${x}/${y}`, entry = entries.get(key);
            if (entry?.tile === undefined) return undefined;
            touch(key, entry);
            return entry.tile;
        },
        get version() { return version; },
    };
}

/** Each tile is requested and decoded once while it stays cached, as `cachedTiles` keeps it. */
export function decodedTiles<T>(get: TileGetter, decode: (body: Uint8Array<ArrayBuffer>, z: number, x: number, y: number) => T | Promise<T>, budget: number, bytes: (tile: T) => number): Tiles<T> {
    return cachedTiles(async (z, x, y, signal) => {
        const body = await get(z, x, y, signal);
        return body ? decode(new Uint8Array(body), z, x, y) : null;
    }, budget, bytes);
}

/** The raw tiles of an archive and its header. */
export interface Source { metadata: Record<string, unknown>; minZoom: number; maxZoom: number; bounds: Bounds; get: TileGetter }

/**
 * A release names a TileJSON beside its pack indexes. Local scenes name a whole archive.
 */
export async function openSource(url: string, stop?: AbortSignal): Promise<Source> {
    const signal = stop ? AbortSignal.any([requestSignal(), stop]) : requestSignal();
    if (new URL(url).pathname.endsWith('.json')) {
        const response = await releaseFetch(url, { signal });
        if (!response.ok) throw new Error(`TileJSON answered ${response.status}.`);
        const json = await response.json();
        const packs = stop ? packReader(stop) : mapPacks;
        return { metadata: json, minZoom: json.minzoom, maxZoom: json.maxzoom, bounds: json.bounds, get: async (z, x, y, signal) => (await packs(url, z, x, y, signal))?.tile() };
    }
    const tiles = patientArchive(url, stop);
    // PMTiles reads its header without a signal.
    const [header, metadata] = await waiting(Promise.all([tiles.getHeader(), tiles.getMetadata() as Promise<Record<string, unknown>>]), signal);
    return {
        metadata, minZoom: header.minZoom, maxZoom: header.maxZoom, bounds: [header.minLon, header.minLat, header.maxLon, header.maxLat],
        get: async (z, x, y, signal) => (await tiles.getZxy(z, x, y, signal))?.data,
    };
}

/** How a data layer reads its archive. */
export interface Decoding<M, T> {
    meta(json: Record<string, unknown>): M;
    decode(body: Uint8Array<ArrayBuffer>, meta: M, z: number, x: number, y: number): T | Promise<T>;
    bytes(tile: T): number;
    budgetBytes: number;
}

export interface TileArchive<M, T> extends Tiles<T> { meta: M; minZoom: number; maxZoom: number; bounds: Bounds }

export function archiveOf<M, T>(source: Source, decoding: Decoding<M, T>): TileArchive<M, T> {
    const meta = decoding.meta(source.metadata);
    const tiles = decodedTiles(source.get, (body, z, x, y) => decoding.decode(body, meta, z, x, y), decoding.budgetBytes, decoding.bytes);
    // Assigned onto the tiles, which keeps their getters live.
    return Object.assign(tiles, { meta, minZoom: source.minZoom, maxZoom: source.maxZoom, bounds: source.bounds });
}

const opened = new Map<string, Promise<TileArchive<unknown, unknown>>>();

/** One archive per URL, so the layers of one archive share its tiles; a failed open is retried on the next call. */
export function openArchive<M, T>(url: string, decoding: Decoding<M, T>): Promise<TileArchive<M, T>> {
    let entry = opened.get(url) as Promise<TileArchive<M, T>> | undefined;
    if (!entry) {
        entry = openSource(url).then(source => archiveOf(source, decoding));
        opened.set(url, entry);
        entry.catch(() => opened.delete(url));
    }
    return entry;
}

/**
 * Loads each tile under the points of a line once and hands it to `read` with the indexes of its
 * points. A long route crosses tens of tiles, so a few load at a time and the map keeps the network.
 */
export async function eachTile<T>(spots: readonly { x: number; y: number }[], load: (x: number, y: number) => Promise<T>, read: (tile: T, indexes: number[]) => void, signal?: AbortSignal): Promise<void> {
    const groups = new Map<string, number[]>();
    spots.forEach(({ x, y }, i) => {
        const key = `${x}/${y}`;
        groups.get(key)?.push(i) ?? groups.set(key, [i]);
    });
    const queue = [...groups.values()];
    let next = 0;
    await Promise.all(Array.from({ length: 4 }, async () => {
        while (next < queue.length) {
            const indexes = queue[next++], { x, y } = spots[indexes[0]];
            const tile = await load(x, y);
            signal?.throwIfAborted();
            read(tile, indexes);
        }
    }));
}
