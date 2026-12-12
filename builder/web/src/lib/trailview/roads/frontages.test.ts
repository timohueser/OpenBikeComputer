import { describe, expect, it } from 'vitest';
import { features, metresPerUnit, PATH, PROFILES, ROAD, type Line, type Shapes } from '../terrain/bins';
import { coresOf } from './cores';
import type { Feature } from '../stream/features';
import { gardens } from './gardens';
import { frontages, CENTRE, GARDEN, PAVING } from './frontages';

const origin = 2 ** 29, m = 1 / metresPerUnit(origin);
const xy = (...metres: number[]) => metres.map(k => origin + k * m);
const road = (start: number): Line => ({
    kind: ROAD, xy: xy(start, 0, 100, 0), z: [0, 0], h: 2.5, code: 2,
    profile: Object.keys(PROFILES).indexOf('residential'), stroke: { at: start, sign: 1 },
});
const homes = Array.from({ length: 60 }, (_, i) => {
    const x = (i % 10 - 5) * 21, y = [-28, 12, -48, 32, -68, 52][Math.floor(i / 10)];
    return { rings: [xy(x, y, x + 17, y, x + 17, y + 16, x, y + 16)], outer: [true] };
});
const tile = (lines: Line[], buildings = homes): Shapes => ({
    zoom: 13, lines, buildings, lakes: [], seas: [], areas: [], pads: [], crossings: [], bridges: [],
});
const sites = (shapes: Shapes, owns = (_x: number) => true) =>
    frontages({ shapes, cores: coresOf(shapes), owns, cornered: () => false, taken: [] });

describe('street frontages', () => {
    it('opens a garden at the facing wall, leaving the field opposite and existing entrances alone', () => {
        const node = { level: 13, x: 4286, y: 2882 };
        const road: Feature = { kind: 'road', tags: { highway: 'residential' }, geometry: 'line',
            parts: [{ outer: false, xy: new Int32Array([3100, 4000, 4900, 4000]), z: new Float32Array([460, 460]) }] };
        const row: Feature[] = [3700, 3800, 3900, 4000, 4100, 4200].map(x => ({
            kind: 'building', tags: { building: 'house' }, geometry: 'area',
            parts: [{ outer: true, xy: new Int32Array([x, 4060, x + 75, 4060, x + 75, 4130, x, 4130]), z: null }],
        }));
        const yard = (list: Feature[]) => {
            const shapes = features(list, node);
            return gardens({ shapes, cores: coresOf(shapes), owns: () => true, taken: [], cornered: () => false }, list, node, []);
        };
        const plots = yard([road, ...row]), paths = plots.filter(p => p.model === PAVING);
        expect(paths).toHaveLength(row.length);
        expect(plots.some(p => p.model === GARDEN)).toBe(true);
        const y = node.y * 2 ** 17 + 4000 * 8;
        expect(plots.every(p => p.y > y)).toBe(true);
        for (const p of paths) {
            const atDoor = p.y - Math.cos(p.yaw) * p.height! / (2 * metresPerUnit(y));
            expect(atDoor).toBeCloseTo(y + 60 * 8, 0);
        }
        const access: Feature = { ...road, kind: 'path', tags: { highway: 'footway' },
            parts: [{ ...road.parts[0], xy: new Int32Array([4030, 4000, 4030, 4060]) }] };
        expect(yard([road, access, ...row]).filter(p => p.model === PAVING)).toHaveLength(row.length - 1);
    });

    it('agrees across clipped strokes and gives a boundary point to exactly one owner', () => {
        const a = tile([road(-100)]), b = tile([road(-35)]);
        const left = (x: number) => x < origin;
        const both = sites(a).filter(p => Math.abs(p.x - origin) < 24 * m);
        expect(both.length).toBeGreaterThan(0);
        const split = [...sites(a, left), ...sites(b, x => !left(x))].filter(p => Math.abs(p.x - origin) < 24 * m);
        const key = (s: typeof both) => s.map(p => [Math.round(p.x), Math.round(p.y), p.model]);
        expect(key(split)).toEqual(key(both));
        expect(both.every(p => p.model === CENTRE)).toBe(true);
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
