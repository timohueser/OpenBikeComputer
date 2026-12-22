import { afterEach, describe, expect, it, vi } from 'vitest';
import type { Source } from '../../planner/layers/archive';
import { FakeCaches } from '../../../../test-support/fake-caches';
import { DeviceCache } from '../terrain/device-cache';
import { FORMAT } from './features';
import { zxyToTileId } from 'pmtiles';
import { BUDGETS } from '../budget';
import { eyeTiles, featureTiles, fineTerrain, releaseTiles } from './terrain';

const gets = vi.hoisted(() => ({ tile: vi.fn<Source['get']>(async () => new Uint8Array([1, 2, 3]).buffer), format: 0 }));
vi.mock('../../planner/layers/archive', async original => ({
    ...(await original<typeof import('../../planner/layers/archive')>()),
    openSource: async () => ({ metadata: { features_format: gets.format }, get: gets.tile }) as unknown as Source,
}));

const RELEASE = 'https://maps.test/releases/abc';
const config = { terrain: `${RELEASE}/maps/terrain.json`, manifest: `${RELEASE}/release.json` } as Parameters<typeof releaseTiles>[0];

function storage() {
    const cache = new FakeCaches(), locks = new Map<string, Promise<void>>();
    vi.stubGlobal('caches', cache);
    vi.stubGlobal('navigator', { locks: {
        request(name: string, work: () => Promise<void>) {
            const next = (locks.get(name) ?? Promise.resolve()).then(work);
            locks.set(name, next.catch(() => {}));
            return next;
        },
    } });
    return cache;
}

/**
 * A PMTiles archive of version 3 with no compression: a root directory that names one leaf directory for each list of
 * tile IDs, and a tile of one byte for each ID. `leaves` are the offsets where the leaf directories start and end.
 */
function archive(leafIds: number[][]): { bytes: Uint8Array; leaves: number[] } {
    const varint = (value: number) => { const out = []; for (; value > 127; value = Math.floor(value / 128)) out.push((value % 128) | 128); out.push(value); return out; };
    // A directory: the count of its entries, then the step of each tile ID, each run length, each length and each offset plus one.
    const directory = (entries: { id: number; run: number; length: number; offset: number }[]) => [varint(entries.length), ...entries.map((entry, i) => varint(entry.id - (i ? entries[i - 1].id : 0))),
        ...entries.map(entry => varint(entry.run)), ...entries.map(entry => varint(entry.length)), ...entries.map(entry => varint(entry.offset + 1))].flat();
    let tiles = 0;
    const leaves = leafIds.map(ids => directory(ids.map(id => ({ id, run: 1, length: 1, offset: tiles++ }))));
    const starts = leaves.map((_, i) => leaves.slice(0, i).reduce((sum, leaf) => sum + leaf.length, 0));
    const root = directory(leafIds.map((ids, i) => ({ id: ids[0], run: 0, length: leaves[i].length, offset: starts[i] })));
    const leafStart = 127 + root.length, tileStart = leafStart + leaves.flat().length;
    const bytes = new Uint8Array(tileStart + tiles), view = new DataView(bytes.buffer);
    bytes.set([...new TextEncoder().encode('PMTiles'), 3]);
    // The offset and the length of the root directory, the metadata, the leaf directories and the tiles, as 64 bit numbers.
    [127, root.length, 0, 0, leafStart, tileStart - leafStart, tileStart, tiles].forEach((value, i) => view.setUint32(8 + 8 * i, value, true));
    bytes.set([1, 1], 97);
    bytes[101] = 13;
    bytes.set([...root, ...leaves.flat()], 127);
    return { bytes, leaves: [...starts, tileStart - leafStart].map(start => leafStart + start) };
}

describe('the stored terrain of a release', () => {
    afterEach(() => vi.unstubAllGlobals());

    it('keeps the terrain overview and the fine terrain in separate indexes', async () => {
        const fetched: string[] = [];
        vi.stubGlobal('fetch', async (url: URL | string) => {
            fetched.push(String(url));
            return String(url).endsWith('/7-66-45.json') ? new Response('{}') : new Response(null, { status: 404 });
        });
        const tiles = releaseTiles(config);
        expect(await tiles(12, 2143, 1444)).toBeUndefined();
        // A block without zoom 13 has no index, and a block index without the pack has none of it: the
        // tiles are absent, and one request answers all of a block.
        expect(await tiles(13, 4287, 2889)).toBeUndefined();
        expect(await tiles(13, 4224, 2880)).toBeUndefined();
        expect(await tiles(13, 4160, 2880)).toBeUndefined();
        expect(fetched).toEqual([`${RELEASE}/maps/tiles/terrain/7-66-45.json`,
            `${RELEASE}/maps/tiles/terrain/13/7-66-45.json`, `${RELEASE}/maps/tiles/terrain/13/7-65-45.json`]);
    });

    it('reads zoom 13 from the deepest pack of the block index of its zoom 9 square', async () => {
        const fetched: string[] = [];
        const index = { '12-2143-1444.pmtiles': { sha256: 'c'.repeat(64), encoding: 'identity' }, '9-267-180.pmtiles': { sha256: 'd'.repeat(64), encoding: 'identity' } };
        vi.stubGlobal('fetch', async (url: URL | string) => {
            fetched.push(String(url));
            return String(url).endsWith('/7-66-45.json') ? new Response(JSON.stringify(index)) : new Response(null, { status: 404 });
        });
        const tiles = releaseTiles(config);
        // The object store of this stub has no packs, so each read of a pack fails after its first request.
        await expect(tiles(13, 4287, 2889)).rejects.toThrow();
        await expect(tiles(13, 4280, 2880)).rejects.toThrow();
        expect(await tiles(13, 4224, 2880)).toBeUndefined();
        expect(fetched).toEqual([`${RELEASE}/maps/tiles/terrain/13/7-66-45.json`,
            `https://maps.test/objects/${'c'.repeat(64)}`, `https://maps.test/objects/${'d'.repeat(64)}`]);
    });

    it('shares one terrain budget across concurrent writers and ignores hits evicted by another reader', async () => {
        storage();
        // Two entries of 48 bytes fit.
        const open = async () => (await DeviceCache.open('terrain', '', 'test', 96))!;
        const [a, b] = await Promise.all([open(), open()]), tile = [Uint32Array.of(1)];
        await a.write('old', tile);
        await a.read('old');
        await b.write('second', tile);
        await b.write('third', tile);
        expect(await a.read('old')).toBeUndefined();
        await a.write('fourth', tile);
        expect(await a.read('third')).toEqual(tile);
        await Promise.all([a.write('fifth', tile), b.write('sixth', tile)]);
        const reader = await open();
        const keys = ['old', 'second', 'third', 'fourth', 'fifth', 'sixth'];
        expect(await Promise.all(keys.map(key => reader.read(key)))).toEqual([undefined, undefined, undefined, undefined, tile, tile]);
    });

    it('shares in-flight ranges and reuses an immutable pack across releases, including sparse tiles', async () => {
        const cache = storage();
        const pack = archive([[zxyToTileId(13, 4283, 2882)]]);
        let ranges = 0, hash = 'a'.repeat(64), truncated = false;
        vi.stubGlobal('fetch', async (_url: URL | string, init?: RequestInit) => {
            const range = /bytes=(\d+)-(\d+)/.exec(new Headers(init?.headers).get('range') ?? '');
            if (range) {
                ranges++;
                if (truncated && +range[1] > 0) return new Response(null, { status: 204 });
                return new Response(pack.bytes.slice(+range[1], +range[2] + 1), { status: 206 });
            }
            return Response.json({ '9-267-180.pmtiles': { sha256: hash, encoding: 'identity' } });
        });
        const fetch = releaseTiles(config);
        const [one, two] = await Promise.all([fetch(13, 4283, 2882), fetch(13, 4283, 2882)]);
        expect(one).not.toBe(two);
        expect(new Uint8Array(two!)).toEqual(new Uint8Array([0]));
        expect(await fetch(13, 4284, 2882)).toBeUndefined();
        expect(ranges).toBe(3);
        await vi.waitFor(() => expect([...cache.caches.values()][0].size).toBe(3));
        const other = releaseTiles({ ...config, manifest: 'https://maps.test/releases/def/release.json' });
        expect(await other(13, 4283, 2882)).toEqual(one);
        expect(await other(13, 4284, 2882)).toBeUndefined();
        expect(ranges).toBe(3);
        hash = 'b'.repeat(64);
        const retry = releaseTiles(config);
        truncated = true;
        await expect(retry(13, 4283, 2882)).rejects.toThrow('Incomplete range');
        truncated = false;
        expect(await retry(13, 4283, 2882)).toEqual(one);
        expect(ranges).toBe(8);
    });

    it('answers whether a national model holds the ground at a coordinate from the directories of the pack, with no tile', async () => {
        // The pack holds tile 13/4283/2882, around Pilatus, and not the tile to its east.
        const pack = archive([[1, 2], [zxyToTileId(13, 4283, 2882)]]), fetched: string[] = [];
        vi.stubGlobal('fetch', async (url: URL | string, init?: RequestInit) => {
            const range = /bytes=(\d+)-(\d+)/.exec(new Headers(init?.headers).get('range') ?? '');
            fetched.push(String(url).slice(String(url).lastIndexOf('/') + 1, String(url).lastIndexOf('/') + 14) + (range ? ` ${range[1]}-${range[2]}` : ''));
            if (range) return new Response(pack.bytes.slice(+range[1], +range[2] + 1), { status: 206 });
            return String(url).endsWith('/7-66-45.json') ? new Response(JSON.stringify({ '9-267-180.pmtiles': { sha256: 'd'.repeat(64), encoding: 'identity' } })) : new Response(null, { status: 404 });
        });
        const fine = fineTerrain(config);
        expect([await fine([8.255, 46.98]), await fine([8.3, 46.98]), await fine([5.2, 46.98])]).toEqual([true, false, false]);
        // One read of the header with the root directory and one of the second leaf directory: no tile.
        expect(fetched).toEqual(['7-66-45.json', 'ddddddddddddd 0-16383', `ddddddddddddd ${pack.leaves[1]}-${pack.leaves[2] - 1}`, '7-65-45.json']);
        expect(await fineTerrain({ ...config, terrain: 'https://maps.test/terrain.pmtiles' })([5.2, 46.98])).toBe(true);
    });

    it('starts the terrain tiles of the two deepest zooms under the eye at once, and hands each body to its first reader', async () => {
        const fetched: string[] = [];
        vi.stubGlobal('fetch', async (url: URL | string) => {
            fetched.push(String(url).slice(RELEASE.length));
            return new Response(null, { status: 404 });
        });
        const stop = new AbortController(), { terrain, arrived } = eyeTiles({ ...config, layers: {} } as typeof config, [8.4, 46.8], BUDGETS.desktop.caps, stop.signal);
        await arrived;
        const early = [...fetched];
        expect(early).toEqual(['/maps/tiles/terrain/13/7-66-45.json', '/maps/tiles/terrain/7-66-45.json']);
        expect([await terrain(13, 4287, 2889), await terrain(12, 2143, 1444)]).toEqual([undefined, undefined]);
        expect(fetched).toEqual(early);
    });

    it('ends a request when its stop aborts', async () => {
        vi.stubGlobal('fetch', (_: string, { signal }: RequestInit) => new Promise((_, reject) => signal!.addEventListener('abort', () => reject(signal!.reason))));
        const stop = new AbortController(), tile = releaseTiles(config, stop.signal)(12, 2143, 1444);
        stop.abort();
        await expect(tile).rejects.toThrow('aborted');
    });
});

describe('the feature tiles of a release', () => {
    const release = { layers: { 'trailview-features': 'https://maps.test/features.pmtiles' } } as unknown as Parameters<typeof featureTiles>[0];
    afterEach(() => {
        gets.tile.mockReset();
        vi.useRealTimers();
    });

    it.each([5, FORMAT])('fetches a format %i tile once and gives three readers independent buffers', async format => {
        gets.format = format;
        const tiles = featureTiles(release)!;
        const [a, b, c] = await Promise.all([tiles(14, 1, 2), tiles(14, 1, 2), tiles(14, 1, 2)]);
        expect(gets.tile).toHaveBeenCalledOnce();
        structuredClone(a, { transfer: [a!] });
        expect(a!.byteLength).toBe(0);
        expect([new Uint8Array(b!), new Uint8Array(c!)]).toEqual([new Uint8Array([1, 2, 3]), new Uint8Array([1, 2, 3])]);
    });

    it('shares a repeated failure across nodes, leaving other tiles usable', async () => {
        vi.useFakeTimers();
        gets.format = FORMAT;
        const tiles = featureTiles(release)!, read = () => tiles(13, 1, 2);
        const error = new Error('incomplete range');
        gets.tile.mockRejectedValueOnce(new Error('offline')).mockRejectedValueOnce(error);
        await expect(read()).rejects.toThrow('offline');
        await vi.advanceTimersByTimeAsync(200);
        await Promise.all([read(), read()].map(request => expect(request).rejects.toBe(error)));
        await vi.advanceTimersByTimeAsync(499);
        await expect(read()).rejects.toBe(error);
        expect(tiles.loaded!(13, 1, 2)).toBe(false);
        expect(gets.tile).toHaveBeenCalledTimes(2);
        expect(await tiles(13, 2, 2)).toBeInstanceOf(ArrayBuffer);
        gets.tile.mockResolvedValueOnce(undefined);
        expect(await tiles(12, 1, 2)).toBeUndefined();
        expect(tiles.loaded!(12, 1, 2)).toBe(true);
        expect(tiles.loaded!(13, 1, 2)).toBe(false);
        expect(await tiles(12, 1, 2)).toBeUndefined();
        await vi.advanceTimersByTimeAsync(1);
        expect(gets.tile).toHaveBeenCalledTimes(4);
        const [a, b] = await Promise.all([read(), read()]);
        expect(tiles.loaded!(13, 1, 2)).toBe(true);
        expect(gets.tile).toHaveBeenCalledTimes(5);
        expect(a).toBeInstanceOf(ArrayBuffer);
        expect(b).not.toBe(a);
    });

    it('forgets a burst after a quiet interval without scheduling any network work', async () => {
        vi.useFakeTimers();
        gets.format = FORMAT;
        const tiles = featureTiles(release)!, read = () => tiles(13, 1, 2);
        gets.tile.mockRejectedValue(new Error('offline'));
        await expect(read()).rejects.toThrow('offline');
        await expect(read()).rejects.toThrow('offline');
        await vi.advanceTimersByTimeAsync(500);
        await expect(read()).rejects.toThrow('offline');
        await expect(read()).rejects.toThrow('offline');
        await vi.advanceTimersByTimeAsync(1000);
        expect(gets.tile).toHaveBeenCalledTimes(3);
        await expect(read()).rejects.toThrow('offline');
        gets.tile.mockReset();
        expect(await read()).toBeInstanceOf(ArrayBuffer);
    });

    it('retries a single failure immediately and stops even during a shared failure', async () => {
        vi.useFakeTimers();
        gets.format = FORMAT;
        const stop = new AbortController(), tiles = featureTiles(release, stop.signal)!;
        gets.tile.mockRejectedValueOnce(new Error('offline'));
        await expect(tiles(13, 1, 2)).rejects.toThrow('offline');
        expect(await tiles(13, 1, 2)).toBeInstanceOf(ArrayBuffer);
        gets.tile.mockRejectedValue(new Error('offline'));
        for (let i = 0; i < 2; i++) await expect(tiles(13, 2, 2)).rejects.toThrow('offline');
        stop.abort();
        await expect(tiles(13, 2, 2)).rejects.toMatchObject({ name: 'AbortError' });
        expect(gets.tile).toHaveBeenCalledTimes(4);
    });
});
