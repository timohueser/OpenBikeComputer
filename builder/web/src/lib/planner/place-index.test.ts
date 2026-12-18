import { afterEach, describe, expect, it, vi } from 'vitest';
import { PMTiles } from 'pmtiles';
import { PbfWriter } from 'pbf';
import table from '../../../../../planner/search/place-kinds.json';
import { corridorTiles, placeSource, poiPlace } from './place-index';
import { kmPerDegree, routeDistance } from './geo';

afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); vi.resetModules(); });

describe('place identities', () => {
    it('gives every rider-place kind one category and a label, and every place to sleep a stay', () => {
        const kinds = Object.values(table.categories).flatMap(category => Object.keys(category.kinds));
        expect(new Set(kinds).size).toBe(kinds.length);
        for (const kind of table.on) expect(Object.keys(table.categories)).toContain(kind);
        for (const [category, { kinds }] of Object.entries(table.categories)) {
            for (const [kind, label] of Object.entries(kinds)) expect(poiPlace('n1', kind, undefined, [8, 48])).toMatchObject({ category, label });
            const stays = Object.keys(kinds).filter(kind => Object.hasOwn(table.stay, kind));
            expect([0, Object.keys(kinds).length]).toContain(stays.length);
        }
        for (const kind of Object.keys(table.stay)) expect(kinds).toContain(kind);
    });
    it('keeps OSM elements and curated Wikidata identities distinct for detail lookup', () => {
        for (const [type, letter] of [[1,'n'],[2,'w'],[3,'r'],[4,'Q']] as const) {
            const id = type * 2 ** 44 + 123;
            expect(placeSource(id)).toBe(`${letter}123`);
            expect(poiPlace(id, 'campsite', 'Camp', [8,48])?.id).toBe(`${letter}123`);
        }
        expect(placeSource('n123')).toBe('n123');
        expect(placeSource(123)).toBeUndefined();
        expect(placeSource(undefined)).toBeUndefined();
    });
});
describe('hosted corridor places', () => {
    function places() {
        vi.stubGlobal('fetch', vi.fn(async (url: string) => url.endsWith('/places.json')
            ? Response.json({ maxzoom: 11 }) : Response.json({ '9-266-178.pmtiles': { sha256: 'e'.repeat(64), encoding: 'identity' }, '9-268-176.pmtiles': { sha256: 'f'.repeat(64), encoding: 'identity' } })));
        return vi.spyOn(PMTiles.prototype, 'getZxy');
    }

    it('includes the exact edge of each mapped corridor at the latitude of the place', () => {
        for (const { routeM } of Object.values(table.categories)) {
            const km = routeM / 1000, off = routeDistance([[7, 47], [7, 48]], km);
            const east = (m: number) => 7 + m / 1000 / (kmPerDegree * Math.cos(47.5 * Math.PI / 180));
            expect(off([east(routeM - 1), 47.5])).toBeCloseTo(km - .001, 8);
            expect(off([east(routeM), 47.5])).toBeCloseTo(km, 8);
            expect(off([east(routeM + 1), 47.5])).toBe(Infinity);
        }
    });

    it('keeps the places of a category within its distance from the route, with that distance', async () => {
        // A restaurant and a tap 400 m north of the route, a restaurant at 700 m: food reaches 500 m, water 250 m.
        const north = (metres: number) => 47.557 + metres / 1000 / kmPerDegree;
        const tile = placeTile([['restaurant', north(400)], ['drinking_water', north(400)], ['restaurant', north(700)]]);
        places().mockResolvedValue({ data: new Uint8Array(tile).buffer });
        const { corridorPlaces } = await import('./place-index');
        const route: [number, number][] = [[7.58, 47.557], [7.6, 47.557]];
        const food = await corridorPlaces('https://tiles.example/places.json', route, 'food');
        expect(food.map(({ place }) => place.id)).toEqual(['poi-1']);
        expect(food[0].offM).toBeCloseTo(400, 0);
        expect(await corridorPlaces('https://tiles.example/places.json', route, 'water')).toEqual([]);
    });

    it('fetches a loaded key once, and a key whose fetch failed again', async () => {
        let failed = false;
        const fetch = places().mockImplementation(async (_, x, y) => {
            if (x === 1074 && y === 705 && !failed) { failed = true; throw new Error('HTTP 500'); }
            return undefined;
        });
        const { placeTile } = await import('./place-index');
        const url = 'https://tiles.example/places.json';
        // Each key comes more than once, as the place marks ask for the keys of each view while the map pans.
        for (const key of ['11/1075/705', '11/1075/706', '11/1075/705', '11/1075/706']) await placeTile(url, key);
        await expect(placeTile(url, '11/1074/705')).rejects.toThrow('500');
        for (const key of ['11/1074/705', '11/1074/706', '11/1075/705', '11/1075/706', '11/1074/705']) await placeTile(url, key);
        const tiles = fetch.mock.calls.map(([, x, y]) => `${x}/${y}`);
        expect(tiles).toEqual(['1075/705', '1075/706', '1074/705', '1074/705', '1074/706']);
    });
});

/** A vector tile with a layer `pois`: a point for each place, with its kind and its coordinate at 7.59° E. */
function placeTile(places: [string, number][]) {
    const pbf = new PbfWriter(), keys = ['kind', 'lon', 'lat'];
    pbf.writeMessage(3, (_, layer) => {
        layer.writeVarintField(15, 2);
        layer.writeStringField(1, 'pois');
        places.forEach((_, i) => layer.writeMessage(2, (__, feature) => {
            feature.writeVarintField(1, i + 1);
            feature.writePackedVarint(2, keys.flatMap((___, k) => [k, i * keys.length + k]));
            feature.writeVarintField(3, 1);
            feature.writePackedVarint(4, [9, 4096, 4096]);
        }, undefined));
        for (const key of keys) layer.writeStringField(3, key);
        for (const [kind, lat] of places) {
            layer.writeMessage(4, (__, value) => value.writeStringField(1, kind), undefined);
            for (const number of [7.59, lat]) layer.writeMessage(4, (__, value) => value.writeDoubleField(3, number), undefined);
        }
        layer.writeVarintField(5, 4096);
    }, undefined);
    return pbf.finish();
}

// Basel lies in z12 tile 2134/1431, which spans 7.559–7.646° E and 47.517–47.577° N.
describe('corridor tiles', () => {
    it('adds the neighbouring tiles a buffer reaches into', () => {
        expect(corridorTiles([[7.589, 47.557]], .5, 12)).toEqual(['12/2134/1431']);
        expect(corridorTiles([[7.589, 47.557]], 3, 12).sort()).toEqual(['12/2133/1430', '12/2133/1431', '12/2134/1430', '12/2134/1431']);
    });

    it('covers every tile along a line without gaps', () => {
        expect(corridorTiles([[7.4, 47.55], [7.8, 47.55]], 1, 12).sort()).toEqual([2132, 2133, 2134, 2135, 2136].map(x => `12/${x}/1431`));
    });
});
