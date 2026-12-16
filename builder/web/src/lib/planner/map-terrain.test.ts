import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type * as maplibre from 'maplibre-gl';
import { reliefProtocol, terrainRetry, tint } from './map-terrain';
import { gzipSync } from 'node:zlib';
import { pack, range } from '../../../test-support/planner/pack';
import { pageRelease } from './release';

beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { pageRelease(undefined); vi.useRealTimers(); vi.unstubAllGlobals(); });

it('does not recheck the active release when optional decoration is missing', async () => {
    pageRelease('loaded');
    const fetch = vi.fn(async () => new Response(null, { status: 404 }));
    vi.stubGlobal('fetch', fetch);
    const protocol = reliefProtocol({ shade: 'https://test/shade.json' });
    expect((await protocol({ url: 'relief://light/12/123/456' }, new AbortController())).data).toHaveProperty('byteLength', 0);
    expect(fetch).toHaveBeenCalledTimes(1);
});

function fixture(body: Uint8Array, key: string) {
    const file = pack([{ z: 12, x: 123, y: 456, data: gzipSync(body) }], {}, true);
    const fetch = vi.fn(async (url: string, init?: RequestInit) => {
        if (url.endsWith('.json')) return Response.json({ '9-15-57.pmtiles': { sha256: key.repeat(64), encoding: 'identity' } });
        const part = range(file, new Headers(init?.headers).get('range')!);
        return new Response(new Uint8Array(part.body), part);
    });
    vi.stubGlobal('fetch', fetch);
    return fetch;
}

it('discards unreadable shade before the next retry', async () => {
    const fetch = fixture(Buffer.from('broken'), 'a');
    vi.stubGlobal('createImageBitmap', vi.fn().mockRejectedValue(new Error('bad WebP')));
    const protocol = reliefProtocol({ shade: 'https://test/broken.json' });
    for (let i = 0; i < 2; i++) {
        await expect(protocol({ url: 'relief://light/12/123/456' }, new AbortController())).rejects.toThrow('bad WebP');
    }
    expect(fetch).toHaveBeenCalledTimes(4);
});

it('shares one load across maps and remounts, even after the vector buffer transferred', async () => {
    const fetch = fixture(new Uint8Array([1, 2, 3]), 'b');
    const protocol = reliefProtocol({ contours: 'https://test/lines.json' });
    const read = () => protocol({ url: 'relief://contours/12/123/456' }, new AbortController());
    const [first, second] = await Promise.all([read(), read()]);
    structuredClone(first.data, { transfer: [first.data] });
    expect(second.data).toHaveProperty('byteLength', 3);
    expect((await read()).data).toHaveProperty('byteLength', 3);
    expect(fetch).toHaveBeenCalledTimes(3);
    expect(fetch.mock.calls[0][0]).toBe('https://test/tiles/lines/7-3-14.json');
});

it('tints neutral shade for each look and keeps flat and unknown ground clear', () => {
    for (const [look, red, peak] of [['light', 101, 255], ['dark', 12, 108], ['light-snow', 63, 255], ['dark-snow', 7, 138]]) {
        const pixels = new Uint8ClampedArray([64,0,0,255, 192,0,0,255, 128,0,0,255, 64,0,0,0]);
        tint(pixels, String(look));
        expect([pixels[0], pixels[4], pixels[11], pixels[15]]).toEqual([red, peak, 0, 0]);
        expect(pixels[3]).toBe(pixels[7]);
        expect(pixels[3]).toBeGreaterThan(0);
    }
});

it('cancels only the last reader, retries failed loads and remembers missing tiles', async () => {
    const fetch = fixture(new Uint8Array([1]), 'c');
    const protocol = reliefProtocol({ contours: 'https://test/cancel.json' });
    const tile = vi.spyOn((await import('pmtiles')).PMTiles.prototype, 'getZxy')
        .mockImplementationOnce(() => new Promise(() => {}))
        .mockRejectedValueOnce(new Error('500')).mockResolvedValue(undefined);
    const read = (stop = new AbortController()) => protocol({ url: 'relief://contours/12/123/456' }, stop);
    const a = new AbortController(), b = new AbortController();
    const first = read(a), last = read(b);
    await vi.waitFor(() => expect(tile).toHaveBeenCalledOnce());
    const signal = tile.mock.calls[0][3]!;
    a.abort();
    await expect(first).rejects.toMatchObject({ name: 'AbortError' });
    expect(signal.aborted).toBe(false);
    b.abort();
    await expect(last).rejects.toMatchObject({ name: 'AbortError' });
    expect(signal.aborted).toBe(true);
    await expect(read()).rejects.toThrow('500');
    for (let n = 0; n < 2; n++) expect((await read()).data).toHaveProperty('byteLength', 0);
    expect(tile).toHaveBeenCalledTimes(3);
    expect(fetch).toHaveBeenCalledOnce();
    tile.mockRestore();
});

function fakeMap() {
    const handlers: Record<string, (event: object) => void> = {};
    const refreshTiles = vi.fn();
    const on = (type: string, handler: (event: object) => void) => { handlers[type] = handler; };
    const absorb = terrainRetry({ refreshTiles, getSource: () => ({}), getLayoutProperty: () => 'visible', on, once: on } as unknown as maplibre.Map);
    const event = (sourceId: string, x: number) => ({ type: 'error', error: new Error('timed out'), sourceId, tile: { tileID: { canonical: { x, y: 5, z: 7 } } } });
    return {
        handlers,
        fail: (sourceId: string, x = 3) => absorb(event(sourceId, x) as Parameters<typeof absorb>[0]),
        load: (x: number) => handlers.sourcedata(event('shade', x)),
        /** The tiles reloaded since the last call, as `x` of each. */
        refreshed: () => {
            const xs = refreshTiles.mock.calls.map(([, [tile]]) => tile.x);
            refreshTiles.mockClear();
            return xs;
        },
    };
}

it('premultiplies the tinted hillshade for MapLibre even when the browser defaults to straight alpha', async () => {
    const image = { data: new Uint8ClampedArray([120, 120, 120, 255]) } as ImageData;
    const tile = vi.spyOn(await import('./layers/archive'), 'fetchTile').mockResolvedValueOnce(new ArrayBuffer(1));
    const pixels = vi.spyOn(await import('./layers/terrain'), 'imagePixels').mockResolvedValueOnce(image);
    const bitmap = vi.fn().mockResolvedValue({});
    vi.stubGlobal('createImageBitmap', bitmap);
    try {
        const protocol = reliefProtocol({ shade: 'https://test/shade.json' });
        await protocol({ url: 'relief://light/12/123/456' }, new AbortController());
        expect(image.data[3]).toBe(15);
        expect(bitmap).toHaveBeenCalledWith(image, { premultiplyAlpha: 'premultiply' });
    } finally {
        tile.mockRestore();
        pixels.mockRestore();
    }
});

it('keeps terrain errors off the map failure and reloads the tile with a growing wait', () => {
    const map = fakeMap();
    expect(map.fail('basemap')).toBe(false);
    for (const wait of [5_000, 10_000, 20_000]) {
        expect(map.fail('shade')).toBe(true);
        vi.advanceTimersByTime(wait - 1);
        expect(map.refreshed()).toEqual([]);
        vi.advanceTimersByTime(1);
        expect(map.refreshed()).toEqual([3]);
    }
    expect(map.fail('shade')).toBe(true);
    expect(map.fail('contours')).toBe(true);
    map.handlers.remove({});
    vi.runAllTimers();
    expect(map.refreshed()).toEqual([]);
});

it('runs one retry at a time and gives a tile that loaded fresh retries', () => {
    const map = fakeMap();
    map.fail('shade', 1);
    map.fail('shade', 2);
    vi.advanceTimersByTime(5_000);
    expect(map.refreshed()).toEqual([1]);
    map.load(1);
    expect(map.refreshed()).toEqual([2]);
    map.fail('shade', 1);
    map.fail('shade', 2);
    vi.advanceTimersByTime(5_000);
    expect(map.refreshed()).toEqual([1]);
    // Tile 2 is due after 10 s but waits until the retry of tile 1 ends or reaches the tile timeout.
    vi.advanceTimersByTime(19_999);
    expect(map.refreshed()).toEqual([]);
    vi.advanceTimersByTime(1);
    expect(map.refreshed()).toEqual([2]);
});
