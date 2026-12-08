import { afterEach, describe, expect, it, vi } from 'vitest';
import { PbfWriter } from 'pbf';
import { kmPerDegree, type Coordinate } from './geo';
import { tileColumn, tileRow } from './place-index';

afterEach(() => { vi.unstubAllGlobals(); vi.resetModules(); });

const ZOOM = 11, TILES = 'https://tiles.test/basemap/11/';
type TilePlace = [name: string, kind: string, detail: string, at: Coordinate];

/** A vector tile x/y with a layer `places`: a point for each place, with its name, kind and kind detail. */
function placesTile(x: number, y: number, places: TilePlace[]) {
    const pbf = new PbfWriter(), keys = ['name', 'kind', 'kind_detail'], zigzag = (n: number) => n << 1 ^ n >> 31;
    pbf.writeMessage(3, (_, layer) => {
        layer.writeVarintField(15, 2);
        layer.writeStringField(1, 'places');
        places.forEach(([, , , [lon, lat]], i) => layer.writeMessage(2, (__, feature) => {
            feature.writePackedVarint(2, keys.flatMap((___, k) => [k, i * keys.length + k]));
            feature.writeVarintField(3, 1);
            feature.writePackedVarint(4, [9, zigzag(Math.round((tileColumn(lon, ZOOM) - x) * 4096)), zigzag(Math.round((tileRow(lat, ZOOM) - y) * 4096))]);
        }, undefined));
        for (const key of keys) layer.writeStringField(3, key);
        for (const text of places.flatMap(place => place.slice(0, 3) as string[])) layer.writeMessage(4, (__, value) => value.writeStringField(1, text), undefined);
        layer.writeVarintField(5, 4096);
    }, undefined);
    return pbf.finish();
}

/** The basemap of the test config, with `places` in the tile of each. A tile with no place answers 204. */
function basemap(places: TilePlace[]) {
    const fetch = vi.fn(async (url: string) => {
        if (url.endsWith('.json')) return new Response(JSON.stringify({ maxzoom: 14, tiles: [`${TILES.slice(0, -3)}{z}/{x}/{y}`] }));
        const [x, y] = url.slice(TILES.length).split('/').map(Number);
        const inside = places.filter(([, , , [lon, lat]]) => Math.floor(tileColumn(lon, ZOOM)) === x && Math.floor(tileRow(lat, ZOOM)) === y);
        return inside.length ? new Response(new Uint8Array(placesTile(x, y, inside))) : new Response(null, { status: 204 });
    });
    vi.stubGlobal('fetch', fetch);
    return fetch;
}

describe('town names', () => {
    // Tile 11/1070/711 spans 8.086–8.262° E and 47.99–48.107° N.
    const at: Coordinate = [8.17, 48.05], north = (km: number): Coordinate => [at[0], at[1] + km / kmPerDegree];

    it('names a point after the nearest city, town or village within 3 km, from the basemap tiles alone', async () => {
        const fetch = basemap([['Oberneuhäuser', 'locality', 'hamlet', north(.4)], ['Altstadt', 'macrohood', 'quarter', north(.5)],
            ['Kirchzarten', 'locality', 'village', north(.8)], ['Freiburg', 'locality', 'city', north(2.9)]]);
        const { townName } = await import('./point-names');
        expect(await townName(at)).toBe('Kirchzarten');
        expect(await townName(north(-2.5))).toBeNull();
        expect(fetch.mock.calls.map(call => call[0])).toEqual(['https://tiles.test/basemap.json', `${TILES}1070/711`]);
    });

    it('finds a town across the edge of a tile', async () => {
        // 1 km south of the edge at 48.107° N; the town lies 2 km north of the point, in tile 1070/710.
        const point: Coordinate = [8.17, 48.107 - 1 / kmPerDegree];
        const fetch = basemap([['Stegen', 'locality', 'town', [point[0], point[1] + 2 / kmPerDegree]]]);
        const { townName } = await import('./point-names');
        expect(await townName(point)).toBe('Stegen');
        expect(fetch.mock.calls.map(call => call[0]).slice(1).sort()).toEqual([`${TILES}1070/710`, `${TILES}1070/711`]);
    });

    it('reads a tile once, and a tile that failed again', async () => {
        let failed = false;
        const tiles = basemap([['Kirchzarten', 'locality', 'village', north(.8)]]), fetch = vi.fn(async (url: string) => {
            if (url.endsWith('.json') || failed) return tiles(url);
            failed = true;
            return new Response(null, { status: 500 });
        });
        vi.stubGlobal('fetch', fetch);
        const { townName } = await import('./point-names');
        expect(await townName(at)).toBeNull();
        expect(await townName(at)).toBe('Kirchzarten');
        expect(await townName(north(.1))).toBe('Kirchzarten');
        expect(fetch.mock.calls.filter(call => call[0].startsWith(TILES))).toHaveLength(2);
    });
});
