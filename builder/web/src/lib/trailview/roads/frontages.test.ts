import { describe, expect, it } from 'vitest';
import { metresPerUnit, PATH, PROFILES, ROAD, type Line, type Shapes } from '../terrain/bins';
import { coresOf } from './cores';
import { frontages, GARDEN } from './frontages';

const origin = 2 ** 29, m = 1 / metresPerUnit(origin);
const xy = (...metres: number[]) => metres.map(k => origin + k * m);
const road = (start: number): Line => ({
    kind: ROAD, xy: xy(start, 0, 100, 0), z: [0, 0], h: 2.5, code: 2,
    profile: Object.keys(PROFILES).indexOf('residential'), stroke: { at: start, sign: 1 },
});
const homes = Array.from({ length: 14 }, (_, i) => {
    const x = (i % 7 - 2) * 21, y = i < 7 ? -28 : 12;
    return { rings: [xy(x, y, x + 17, y, x + 17, y + 16, x, y + 16)], outer: [true] };
});
const tile = (lines: Line[], buildings = homes): Shapes => ({
    zoom: 13, lines, buildings, lakes: [], seas: [], areas: [], pads: [], crossings: [], bridges: [],
});
const sites = (shapes: Shapes, owns = (_x: number) => true) =>
    frontages({ shapes, cores: coresOf(shapes), owns, cornered: () => false, taken: [] });

describe('street frontages', () => {
    it('agrees across clipped strokes and gives a boundary point to exactly one owner', () => {
        const a = tile([road(-100)]), b = tile([road(-35)]);
        const left = (x: number) => x < origin;
        const both = sites(a).filter(p => Math.abs(p.x - origin) < 24 * m);
        expect(both.length).toBeGreaterThan(0);
        const split = [...sites(a, left), ...sites(b, x => !left(x))].filter(p => Math.abs(p.x - origin) < 24 * m);
        const key = (s: typeof both) => s.map(p => [Math.round(p.x), Math.round(p.y), p.model]);
        expect(key(split)).toEqual(key(both));
        expect(both.every(p => p.model === GARDEN)).toBe(true);
    });

    it('keeps the path to the houses clear and skips water, steep roads and open country', () => {
        const main = road(-100), path = { ...main, kind: PATH, h: 1, xy: xy(-90, 4, 90, 4) };
        const across = { ...path, xy: xy(0, -12, 0, 12) };
        const block = tile([main, path, across]);
        block.areas.push({ rings: [xy(-85, -9, 85, -9, 85, -3, -85, -3)], outer: [true] });
        const near = sites(block).filter(p => Math.abs(p.x - origin) < 32 * m);
        expect(near.length).toBeGreaterThan(0);
        expect(near.every(p => p.y > origin + 6 * m && Math.abs(p.x - origin) > 3 * m)).toBe(true);
        expect(sites(tile([{ ...main, z: [0, 40] }]))).toEqual([]);
        expect(sites(tile([main], []))).toEqual([]);
    });
});
