import { describe, expect, it, vi } from 'vitest';
import { pack, range } from '../../../../test-support/planner/pack';
import { decodedTiles, packReader } from './archive';

/** Tiles of `size` bytes that count their requests; tile 9/9/9 is absent and tile 6/6/6 fails once. */
function source(size: number) {
    const requests: string[] = [];
    let failed = false;
    const tiles = decodedTiles(async (z, x, y) => {
        requests.push(`${z}/${x}/${y}`);
        if (z === 6 && !failed) { failed = true; throw new Error('503'); }
        return z === 9 ? undefined : new ArrayBuffer(size);
    }, body => body, 3 * size, tile => tile.byteLength);
    return { tiles, requests };
}

describe('decoded tiles', () => {
    it('requests each tile once while it stays within the byte budget, least recently used out first', async () => {
        const { tiles, requests } = source(100);
        await Promise.all([tiles.tile(1, 0, 0), tiles.tile(1, 0, 0), tiles.tile(1, 1, 0), tiles.tile(1, 2, 0)]);
        expect(tiles.loaded(1, 0, 0)?.byteLength).toBe(100);
        await tiles.tile(1, 3, 0);
        expect([tiles.loaded(1, 0, 0) !== undefined, tiles.loaded(1, 1, 0)]).toEqual([true, undefined]);
        expect(await tiles.tile(9, 9, 9)).toBeNull();
        expect(tiles.loaded(9, 9, 9)).toBeNull();
        await expect(tiles.tile(6, 6, 6)).rejects.toThrow('503');
        expect(tiles.loaded(6, 6, 6)).toBeUndefined();
        await tiles.tile(6, 6, 6);
        expect(requests).toEqual(['1/0/0', '1/1/0', '1/2/0', '1/3/0', '9/9/9', '6/6/6', '6/6/6']);
    });

    it('stops only the wait of an aborted caller; the tile still arrives for the next one', async () => {
        const { tiles, requests } = source(10);
        const abort = new AbortController();
        const waiting = tiles.tile(2, 0, 0, abort.signal);
        abort.abort();
        await expect(waiting).rejects.toThrow();
        expect((await tiles.tile(2, 0, 0))?.byteLength).toBe(10);
        expect(requests).toEqual(['2/0/0']);
    });
});

describe('direct map reads', () => {
    it('uses the deepest applicable pack at each zoom, shares the header and skips absent tiles', async () => {
        const url = 'https://maps.test/steps/digest/maps/basemap.json';
        const sha256 = 'a'.repeat(64), pointer = { sha256, encoding: 'identity' };
        const file = pack([{ z: 6, x: 8, y: 4, data: Uint8Array.of(42) }]);
        const requests: string[] = [];
        vi.stubGlobal('fetch', async (url: string, init?: RequestInit) => {
            requests.push(new URL(url).pathname);
            if (url.endsWith('0-0-0.json')) return Response.json({ '0-0-0.pmtiles': { ...pointer, sha256: 'b'.repeat(64) }, '5-4-2.pmtiles': pointer });
            if (url.endsWith('.json')) return new Response(null, { status: 404 });
            const part = range(file, new Headers(init?.headers).get('range')!);
            return new Response(new Uint8Array(part.body), part);
        });
        try {
            const read = packReader(), signal = new AbortController().signal;
            const tile = async (z: number, x: number, y: number) => (await read(url, z, x, y, signal))?.tile();
            const [present, absent] = await Promise.all([tile(6, 8, 4), tile(6, 9, 4)]);
            expect(new Uint8Array(present!)).toEqual(Uint8Array.of(42));
            expect(absent).toBeUndefined();
            expect(await tile(8, 32, 16)).toBeUndefined();
            expect(await tile(9, 64, 32)).toBeUndefined();
            const prefix = '/steps/digest/maps/tiles/basemap/';
            expect(requests).toEqual([prefix + '0-0-0.json', '/objects/' + sha256, '/objects/' + sha256, prefix + '5-4-2.json', prefix + '7-16-8.json']);
        } finally { vi.unstubAllGlobals(); }
    });

    it('reads a small pack once and whole, also when the tile that asked first is no longer wanted, and again after a failure', async () => {
        const file = pack([{ z: 6, x: 8, y: 4, data: Uint8Array.of(42) }, { z: 6, x: 9, y: 4, data: Uint8Array.of(43) }]);
        const ranges: (string | null)[] = [];
        let answer = async () => new Response(new Uint8Array(file.subarray(1)));
        vi.stubGlobal('fetch', async (url: string, init?: RequestInit) => {
            if (url.endsWith('.json')) return Response.json({ '0-0-0.pmtiles': { sha256: 'c'.repeat(64), encoding: 'identity', bytes: file.length } });
            ranges.push(new Headers(init?.headers).get('range'));
            return answer();
        });
        try {
            const read = packReader(), gone = new AbortController(), kept = new AbortController();
            const tile = async (x: number, signal: AbortSignal) => (await read('https://maps.test/steps/digest/maps/basemap.json', 6, x, 4, signal))!.tile();
            await expect(tile(8, kept.signal)).rejects.toThrow('Incomplete');
            let arrive = () => {};
            const arrived = new Promise<void>(resolve => arrive = resolve);
            answer = async () => { await arrived; return new Response(new Uint8Array(file)); };
            const first = tile(8, gone.signal), second = tile(9, kept.signal);
            await vi.waitFor(() => expect(ranges).toHaveLength(2));
            gone.abort();
            await expect(first).rejects.toThrow();
            arrive();
            expect(new Uint8Array((await second)!)).toEqual(Uint8Array.of(43));
            expect(new Uint8Array((await tile(8, kept.signal))!)).toEqual(Uint8Array.of(42));
            expect(ranges).toEqual([null, null]);
        } finally { vi.unstubAllGlobals(); }
    });

    it('reads a small pack again after its read failed while no tile waited for it', async () => {
        const file = pack([{ z: 6, x: 8, y: 4, data: Uint8Array.of(42) }]);
        let fail = (_: Error) => {}, reads = 0;
        vi.stubGlobal('fetch', async (url: string) => {
            if (url.endsWith('.json')) return Response.json({ '0-0-0.pmtiles': { sha256: 'd'.repeat(64), encoding: 'identity', bytes: file.length } });
            if (reads++) return new Response(new Uint8Array(file));
            return new Response(new ReadableStream({ start: body => { fail = error => body.error(error); } }));
        });
        try {
            const read = packReader(), gone = new AbortController();
            const tile = async (signal: AbortSignal) => (await read('https://maps.test/steps/digest/maps/basemap.json', 6, 8, 4, signal))!.tile();
            const first = tile(gone.signal);
            await vi.waitFor(() => expect(reads).toBe(1));
            gone.abort();
            await expect(first).rejects.toThrow();
            fail(new TypeError('network error'));
            await new Promise(resolve => setTimeout(resolve));
            expect(new Uint8Array((await tile(new AbortController().signal))!)).toEqual(Uint8Array.of(42));
        } finally { vi.unstubAllGlobals(); }
    });
});
