import { describe, expect, it } from 'vitest';
import { EXTENT, type Feature } from '../stream/features';
import { metresPerUnit } from '../terrain/bins';
import { BARN, CHURCH, FARMHOUSE, GRANARY, GREENHOUSE, INDUSTRIAL, OUTLINE, OUTLINE_WORDS, RECORD_WORDS, TEMPLATE, tileHouses } from './house-records';

/** A zoom 13 tile at Wengen; 8 world units per tile unit. */
const TILE = { level: 13, x: 4276, y: 2907 };
const building = (tag: string, xy: number[]): Feature => ({ kind: 'building', tags: { building: tag }, geometry: 'area', parts: [{ outer: true, xy: new Int32Array(xy), z: null }] });

/** A rectangle of w × d tile units about (x, y), turned by `angle`. */
function rectangle(x: number, y: number, w: number, d: number, angle: number): number[] {
    const c = Math.cos(angle), s = Math.sin(angle);
    return [[-1, -1], [1, -1], [1, 1], [-1, 1]].flatMap(([u, v]) => [Math.round(x + c * u * w / 2 - s * v * d / 2), Math.round(y + s * u * w / 2 + c * v * d / 2)]);
}

describe('the house records of a feature tile', () => {
    it('fits a turned footprint with its long side and middle, and keeps only the houses whose middle lies in the square that it owns', () => {
        const { records, outlines } = tileHouses([
            building('church', rectangle(4000, 4000, 400, 160, 0.5)),
            building('yes', rectangle(-30, 4000, 20, 20, 0)),
        ], TILE);
        expect(records.length).toBe(RECORD_WORDS);
        expect(outlines.length).toBe(0);
        expect(tileHouses([building('church', rectangle(4000, 4000, 400, 160, 0.5))], TILE, { level: 14, x: 2 * TILE.x + 1, y: 2 * TILE.y }).records.length).toBe(0);
        const southEast = [building('yes', rectangle(12000, 12000, 20, 20, 0))];
        expect(tileHouses(southEast, TILE, { level: 14, x: 2 * TILE.x + 1, y: 2 * TILE.y + 1 }).records.length).toBe(RECORD_WORDS);
        expect(tileHouses(southEast, TILE, { level: 14, x: 2 * TILE.x, y: 2 * TILE.y }).records.length).toBe(0);
        const floats = new Float32Array(records.buffer), metres = 8 * metresPerUnit(TILE.y * EXTENT * 8 + 4000 * 8);
        expect(records[0] / 8 - TILE.x * EXTENT).toBeCloseTo(4000, 0);
        expect(records[1] / 8 - TILE.y * EXTENT).toBeCloseTo(4000, 0);
        // Tile y runs south: the turn is the other way in metres east and north, and the long side has two directions.
        expect(Math.abs(Math.cos(floats[2]))).toBeCloseTo(Math.cos(0.5), 2);
        expect(Math.abs(Math.sin(floats[2]))).toBeCloseTo(Math.sin(0.5), 2);
        expect(floats[3] / metres).toBeCloseTo(400, -1);
        expect(floats[4] / metres).toBeCloseTo(160, -1);
        expect(records[7] & 15).toBe(CHURCH);
        expect((records[7] >> 6) & 1).toBe(TEMPLATE);
    });

    it('keeps a recessed corner that a ground road enters, without cutting the house for a bridge', () => {
        const ell = building('house', [3000, 3080, 3080, 3080, 3080, 3000, 3200, 3000, 3200, 3200, 3000, 3200]);
        const road: Feature = { kind: 'road', tags: { highway: 'residential' }, geometry: 'line',
            parts: [{ outer: false, xy: new Int32Array([2700, 3050, 3050, 3050]), z: new Float32Array([1000, 1000]) }] };
        expect(tileHouses([ell], TILE).records.length).toBe(RECORD_WORDS);
        expect(tileHouses([ell, road], TILE).records.length).toBe(2 * RECORD_WORDS);
        expect(tileHouses([ell, { ...road, tags: { ...road.tags, bridge: 'yes' } }], TILE).records.length).toBe(RECORD_WORDS);
    });

    it('checks a rotated corner against a path more than 2 m outside the original bounds', () => {
        const house = building('house', [3000, 2900, 3100, 3000, 3000, 3100, 2950, 3050, 2950, 2950]);
        const path: Feature = { kind: 'path', tags: { highway: 'path' }, geometry: 'line',
            parts: [{ outer: false, xy: new Int32Array([2920, 2800, 2920, 3200]), z: new Float32Array([1000, 1000]) }] };
        expect(tileHouses([house], TILE).outlines.length).toBe(0);
        const { outlines } = tileHouses([house, path], TILE);
        expect(outlines.length).toBeGreaterThan(0);
        const walls = outlines.filter((_, i) => i % OUTLINE_WORDS === 0 && !(outlines[i + 2] & (1 << 30)));
        expect(Math.min(...walls) / 8 - TILE.x * EXTENT).toBe(2950);
    });

    it('keeps both wings of a deep notch and their shared seed, roof and levels', () => {
        const ell = building('house', [2950, 3050, 3050, 3050, 3050, 2950, 3150, 2950, 3150, 3150, 2950, 3150]);
        ell.tags['roof:shape'] = 'gabled';
        ell.tags['building:levels'] = '3';
        const { records } = tileHouses([ell], TILE);
        expect(records.length).toBe(2 * RECORD_WORDS);
        expect(records[7] >>> 16).toBe(records[RECORD_WORDS + 7] >>> 16);
        for (const i of [0, RECORD_WORDS]) {
            expect((records[i + 7] >> 4) & 15).toBe(1);
            expect(new Float32Array(records.buffer)[i + 5]).toBeCloseTo(8.4);
        }
        const other = building('yes', rectangle(12000, 12000, 50, 50, 0));
        expect(tileHouses([other, ell], TILE, { level: 14, x: TILE.x * 2, y: TILE.y * 2 }).records).toEqual(records);
    });

    it('distinguishes residential blocks from public buildings with the same footprint', () => {
        const flags = (use: string) => tileHouses([building(use, rectangle(4000, 4000, 200, 200, 0))], TILE).records[7];
        expect(flags('apartments') ^ flags('school')).toBe(1 << 12);
    });

    it('leaves a courtyard open through a flat roof and gives it inner walls', () => {
        const block = building('apartments', rectangle(3000, 3000, 200, 200, 0));
        block.tags['roof:shape'] = 'flat';
        block.parts.push({ outer: false, xy: new Int32Array(rectangle(3000, 3000, 80, 80, 0)), z: null });
        const road: Feature = { kind: 'road', tags: { highway: 'residential' }, geometry: 'line',
            parts: [{ outer: false, xy: new Int32Array([2700, 3150, 3300, 3150]), z: new Float32Array([1000, 1000]) }] };
        const { outlines, records } = tileHouses([block, road], TILE);
        const entranceY = outlines.filter((_, i) => i % OUTLINE_WORDS === 1 && (outlines[i + 1] & (1 << 29)) !== 0);
        expect([...entranceY]).toEqual(Array(6).fill((TILE.y * EXTENT + 3100) * 8));
        expect((records[7] >> 6) & 3).toBe(3);
        let walls = 0, roof = 0;
        for (let i = 0; i < outlines.length; i += OUTLINE_WORDS * 3) {
            if (!(outlines[i + 2] & (1 << 30))) { walls++; continue; }
            const [a, b, c] = [i, i + OUTLINE_WORDS, i + 2 * OUTLINE_WORDS];
            const area = (outlines[b] - outlines[a]) * (outlines[c + 1] - outlines[a + 1]) - (outlines[c] - outlines[a]) * (outlines[b + 1] - outlines[a + 1]);
            roof += Math.abs(area) / (2 * 8 ** 2);
        }
        expect(walls).toBe(16);
        expect(roof).toBe(200 ** 2 - 80 ** 2);
    });

    it('marks a house whose footprint comes near the room of a tunnel part, and no other', () => {
        const tube = (xy: number[]): Feature => ({ kind: 'tunnel-tube', tags: { half: '3' }, geometry: 'line', parts: [{ outer: false, xy: new Int32Array(xy), z: null }] });
        const house = building('yes', rectangle(3000, 3000, 20, 20, 0));
        const over = (list: Feature[]) => (tileHouses(list, TILE).records[7] >> 11) & 1;
        expect(over([house, tube([2900, 3000, 3100, 3000])])).toBe(1);
        expect(over([house, tube([5000, 5000, 5200, 5000])])).toBe(0);
        expect(over([house])).toBe(0);
    });

    it('covers a footprint whose sides meet at right angles with rectangles that share its seed, and draws any other along its outline', () => {
        const ell = [3000, 3000, 3100, 3000, 3100, 3030, 3030, 3030, 3030, 3100, 3000, 3100];
        const { records } = tileHouses([building('barn', ell)], TILE);
        expect(records.length).toBe(2 * RECORD_WORDS);
        expect((records[7] >> 6) & 1).toBe(TEMPLATE);
        expect(records[7] >> 16).toBe(records[RECORD_WORDS + 7] >> 16);
        const floats = new Float32Array(records.buffer), metres = 8 * metresPerUnit(TILE.y * EXTENT * 8 + 3050 * 8);
        // Both arms of the L, whole: they overlap in its corner.
        expect([floats[3], floats[RECORD_WORDS + 3]].map(L => Math.round(L / metres)).sort()).toEqual([100, 100]);
        const star = [3000, 3000, 3060, 3040, 3100, 3000, 3070, 3060, 3100, 3100, 3050, 3070, 3000, 3100, 3030, 3050];
        const { records: one, outlines } = tileHouses([building('barn', star)], TILE);
        expect((one[7] >> 6) & 1).toBe(OUTLINE);
        expect(one[7] & 15).toBe(BARN);
        // Six vertices of wall per edge, and three per roof triangle.
        expect(outlines.length / OUTLINE_WORDS).toBe(6 * 8 + 3 * 6);
    });

    it('roofs an outline with slopes that follow it, from the eaves past its walls inward to a ridge', () => {
        // Two long sides 20 units apart, the other two at 45 degrees.
        const slanted = [3000, 3020, 3040, 3020, 3060, 3000, 3020, 3000];
        const { records, outlines } = tileHouses([building('barn', slanted)], TILE);
        expect((records[7] >> 6) & 1).toBe(OUTLINE);
        const depth = 20 * 8 * metresPerUnit(TILE.y * EXTENT * 8 + 3010 * 8), floats = new Float32Array(outlines.buffer);
        const inward = Array.from({ length: outlines.length / OUTLINE_WORDS }, (_, v) => v * OUTLINE_WORDS).filter(v => (outlines[v + 2] >>> 30) & 1).map(v => floats[v + 3]);
        expect(Math.min(...inward)).toBeCloseTo(-0.4);
        // The long sides meet in the middle: the ridge.
        expect(Math.max(...inward)).toBeCloseTo(depth / 2, 1);
    });

    it('draws a building in an industrial area as a hall, and the buildings of a farmyard as its house and its barns', () => {
        const kind = (tags: Record<string, string>, side: number) =>
            tileHouses([{ ...building('yes', rectangle(4000, 4000, side, side, 0)), tags: { building: 'yes', ...tags } }], TILE).records[7] & 15;
        // A tile unit is about 0.2 m at Wengen: 60 units square are about 150 m², 300 units about 3800 m².
        expect(kind({ landuse: 'industrial' }, 100)).toBe(INDUSTRIAL);
        expect(kind({ building: 'warehouse' }, 100)).toBe(INDUSTRIAL);
        expect(kind({ landuse: 'farmyard' }, 60)).toBe(FARMHOUSE);
        expect(kind({ landuse: 'farmyard' }, 300)).toBe(BARN);
    });

    it('raises a small granary on pillars and keeps a large one a barn; a greenhouse is a greenhouse at any size', () => {
        const kind = (tag: string, side: number) => tileHouses([building(tag, rectangle(4000, 4000, side, side, 0))], TILE).records[7] & 15;
        // 36 units square are about 54 m², 40 units about 67 m².
        expect(kind('granary', 36)).toBe(GRANARY);
        expect(kind('horreo', 40)).toBe(BARN);
        expect(kind('greenhouse', 20)).toBe(GREENHOUSE);
        expect(kind('greenhouse', 300)).toBe(GREENHOUSE);
    });
});
