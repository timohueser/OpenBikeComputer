import { describe, expect, it } from 'vitest';
import { metresPerUnit } from '../frame/frame';
import { EXTENT, type Feature } from '../stream/features';
import { RideLine } from './ride';
import { Roads, STREET_M, tileRoads } from './roads';
import { drivesLeft } from './roads-ahead';

const TILE = { level: 13, x: 4284, y: 2893 }, SIDE = 2 ** 17, Y = (TILE.y + 0.5) * SIDE, UNIT = metresPerUnit(Y), HALF = { tertiary: 3, service: 2 };
/** Metres from the west edge of the tile and north of its middle, as its features count and in world units. */
const inTile = (east: number, north: number) => [east / UNIT / SIDE * EXTENT, (0.5 - north / UNIT / SIDE) * EXTENT], world = (east: number, north: number) => [TILE.x * SIDE + east / UNIT, Y - north / UNIT];
/** A road through points in metres at a height of 1000 m, which rises by `bank` per metre to its left. */
function road(tags: Record<string, string>, points: [number, number][], bank = 0): Feature {
    const n = points.length, plan = { along: 0, backward: false, tangent: new Float32Array(n), grade: new Float32Array(n), bank: new Float32Array(n).fill(bank), widen: new Float32Array(n), side: new Float32Array(n), walk: new Float32Array(n) };
    return { kind: 'road', tags, geometry: 'line', parts: [{ outer: false, xy: Float32Array.from(points.flatMap(([east, north]) => inTile(east, north))), z: new Float32Array(n).fill(1000), plan }] } as Feature;
}
/** A route along the middle of the tile, in points 2 m apart. */
const along = (from: number, to: number) => Float64Array.from(Array.from({ length: Math.abs(to - from) / 2 + 1 }, (_, i) => world(from + 2 * i * Math.sign(to - from), 0)).flat());
const lane = (list: Feature[], route: Float64Array, left = false) => {
    const flat = new Roads(tileRoads(list, TILE)).lane(route, 0, route.length / 2, left);
    return (i: number) => Array.from(flat.subarray(3 * i, 3 * i + 3), v => Math.round(v * 100) / 100 + 0);
};
const EAST: [number, number][] = [[200, 0], [900, 0], [1700, 0]];

describe('the lane of the rider', () => {
    it('is the side of the traffic on a road for two cars, at the height of the road there', () => {
        const list = [road({ highway: 'tertiary' }, EAST, 0.05)], off = HALF.tertiary - 1.2;
        expect(lane(list, along(400, 800))(100)).toEqual([0, -off, 1000 - 0.05 * off]);
        expect(lane(list, along(800, 400))(100)).toEqual([0, off, 1000 + 0.05 * off]);
        expect(lane(list, along(400, 800), true)(100)).toEqual([0, off, 1000 + 0.05 * off]);
        expect(lane([road({ highway: 'service', surface: 'asphalt' }, EAST)], along(400, 800))(100)[1]).toBeCloseTo(1.2 - HALF.service, 6);
    });

    it('is the middle of a track, of a narrow road and of a cycleway', () => {
        for (const tags of [{ highway: 'track', surface: 'gravel' }, { highway: 'unclassified', surface: 'gravel' }, { highway: 'tertiary', width: '3' }, { highway: 'cycleway', surface: 'asphalt', width: '5' }]) {
            // The planned line may lie beside the mapped way.
            const [east, north, height] = lane([road(tags as unknown as Record<string, string>, [[200, 1.5], [1700, 1.5]])], along(400, 800))(100);
            expect([east, north, height], JSON.stringify(tags)).toEqual([0, 1.5, 1000]);
        }
    });

    it('is on the floor that a tunnel draws', () => {
        const points: [number, number][] = [[200, 0], [1700, 0]], tunnel = { ...road({ highway: 'tertiary' }, points), kind: 'tunnel' };
        const tube = (from: number, to: number, low: number, high: number, north = 0) => ({ ...road({ class: 'tertiary' }, [[from, north], [to, north]]), kind: 'tunnel-tube', parts: [{ outer: false, xy: Float32Array.from([...inTile(from, north), ...inTile(to, north)]), z: Float32Array.of(low, high) }] }) as Feature;
        expect(lane([tunnel], along(400, 800))(100)).toEqual([0, -1.8, 1000]);
        // The tube of a deeper tunnel crosses it.
        const floor = lane([tunnel, tube(200, 600, 1000, 996), tube(600, 1700, 996, 996), tube(595, 605, 960, 960)], along(400, 800));
        expect(floor(50)).toEqual([0, -1.8, 997]);
        expect(floor(100)[2]).toBeCloseTo(996, 1);
        expect(floor(150)[2]).toBe(996);
    });

    it('goes straight on over a short gap, and has no height where no road is', () => {
        const gap = lane([road({ highway: 'tertiary' }, [[200, 0], [600, 0]]), road({ highway: 'tertiary' }, [[620, 0], [1700, 0]])], along(400, 800));
        expect(gap(105)).toEqual([0, -1.8, 1000]);
        const none = lane([road({ highway: 'tertiary' }, [[200, 0], [600, 0]])], along(400, 800));
        expect(none(50)).toEqual([0, -1.8, 1000]);
        expect(none(150)).toEqual([0, 0, NaN]);
        // Another road that crosses is none of the rider's.
        expect(lane([road({ highway: 'tertiary' }, [[600, -300], [600, 300]])], along(400, 800))(100)).toEqual([0, 0, NaN]);
    });
});

describe('the streets with traffic', () => {
    const streets = (list: Feature[]) => new Roads(tileRoads(list, TILE)).streets(along(400, 800), 0, 201);

    it('runs both ways on a road for two cars, and one way where that is the rule', () => {
        const two = streets([road({ highway: 'tertiary' }, EAST)]);
        expect(two.map(({ xy }) => Math.sign(xy.at(-2)! - xy[0]))).toEqual([1, -1]);
        expect(two[0].z).toHaveLength(Math.floor(1499.9 / STREET_M) + 1);
        expect(two[0].half[50]).toBe(HALF.tertiary);
        expect(streets([road({ highway: 'track', surface: 'gravel' }, EAST)])).toEqual([]);
        // The feature's bend gives its line more points than the way has.
        const bend: [number, number][] = [[200, 0], [900, 0], [1300, 60], [1700, 300]];
        for (const highway of ['primary', 'tertiary', 'residential']) for (const [oneway, ways] of [['yes', [1]], ['-1', [-1]], ['no', [1, -1]]] as const) {
            expect(streets([road({ highway, oneway }, bend)]).map(({ xy }) => Math.sign(xy.at(-2)! - xy[0])), `${highway} ${oneway}`).toEqual(ways);
        }
    });

    it('does not turn into a road against its one-way rule', () => {
        const ways = (oneway: string) => streets([road({ highway: 'tertiary' }, [[200, 0], [1200, 0]]), road({ highway: 'tertiary', oneway }, [[1200, 0], [2200, 0]])]).map(({ xy }) => Math.round(Math.abs(xy.at(-2)! - xy[0]) * UNIT / 100));
        expect([ways('no'), ways('yes'), ways('-1')]).toEqual([[20, 20], [20, 10], [10, 20]]);
    });

    it('goes straight on where a road of one segment meets two others', () => {
        const list = [[[200, 0], [900, 0]], [[900, 0], [900, 900]], [[900, 0], [1700, 0]]].map(points => road({ highway: 'tertiary' }, points as [number, number][]));
        expect(streets(list).map(({ xy }) => [xy.at(-2)! - xy[0], xy.at(-1)! - xy[1]].map(way => Math.round(way * UNIT / 100) + 0))).toEqual([[15, 0], [-15, 0]]);
    });

    it('goes on from road to road, and is slow in a bend', () => {
        const [there] = streets([road({ highway: 'tertiary' }, [[200, 0], [900, 0]]), road({ highway: 'tertiary' }, [[900, 0], [915, 5], [920, 20], [920, 900]])]), corner = 700 / STREET_M;
        expect(there.xy.length / 2 * STREET_M).toBeGreaterThan(1550);
        expect(Math.min(...there.limit.subarray(corner - 5, corner + 15))).toBeLessThan(8);
        expect(there.limit[corner - 60]).toBeGreaterThan(15);
    });
});

it('knows where the traffic drives on the left', () => {
    for (const [name, place, left] of [['Dover', [1.31, 51.13], true], ['Dublin', [-6.26, 53.35], true], ['Lerwick', [-1.14, 60.15], true], ['Jersey', [-2.1, 49.2], true], ['Valletta', [14.51, 35.9], true], ['Nicosia', [33.36, 35.17], true],
        ['Calais', [1.85, 50.95], false], ['Cherbourg', [-1.62, 49.64], false], ['Brest', [-4.49, 48.39], false], ['Ostend', [2.92, 51.23], false], ['the Grimsel pass', [8.34, 46.56], false], ['Sicily', [14.7, 36.75], false]] as const) expect(drivesLeft([...place]), name).toBe(left);
});

it('keeps the lane that it knows, and asks again where no road was', () => {
    const line = new RideLine([[8.3, 46.6], [8.31, 46.6]], []), first = line.lane(100);
    expect(line.ground(100)).toBeUndefined();
    line.keepTo(0, Float32Array.from({ length: 300 }, (_, k) => [0, -2, k < 180 ? 1500 : NaN][k % 3]));
    expect(line.ground(100)).toBe(1500);
    expect(line.ground(150)).toBeUndefined();
    expect((line.lane(100)[1] - first[1]) * 111_195).toBeCloseTo(-2, 2);
    line.keepTo(0, Float32Array.from({ length: 300 }, (_, k) => [0, 3, 1600][k % 3]));
    expect([line.ground(100), line.ground(150)]).toEqual([1500, 1600]);
    expect((line.lane(100)[1] - first[1]) * 111_195).toBeCloseTo(-2, 2);
});
