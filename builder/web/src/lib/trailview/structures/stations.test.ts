import { describe, expect, it } from 'vitest';
import { metresPerUnit, type Line } from '../terrain/bins';
import { curveOf, pointOn, ROAD_SAG, spanOf } from '../stream/curve';
import type { FeaturePart } from '../stream/features';
import { reachOf, STEP_M, stationsOf } from './stations';

/** A line along a circle of `radius` metres from east to the south (world y runs south), `turn` radians long, level, through vertices `chord` metres apart, with its alignment. */
function bend(radius: number, turn: number, chord: number, y = 2 ** 29): Line {
    const unit = metresPerUnit(y), count = Math.max(2, Math.ceil(radius * turn / chord)), xy: number[] = [], tangent: number[] = [];
    for (let v = 0; v <= count; v++) {
        const a = turn * v / count;
        xy.push(Math.round(2 ** 28 + radius * Math.sin(a) / unit), Math.round(y + radius * (1 - Math.cos(a)) / unit));
        tangent.push(a);
    }
    const zero = tangent.map(() => 0);
    return { kind: 1, xy, z: zero.map(() => 1000), h: 3, code: 2, ford: false, profile: 0, anchors: tangent.map(() => true), plan: { tangent, grade: zero, bank: zero, widen: zero } };
}
const half = () => 3;

describe('the stations of a line', () => {
    it('keep to 2 m and 2° and hold 1 m apart inside a line, on the curve that the stamp cuts into chords', () => {
        const line = bend(30, Math.PI / 2, 12), stations = stationsOf(line, half), unit = metresPerUnit(2 ** 29);
        expect(stations[0]).toMatchObject({ x: line.xy[0], y: line.xy[1] });
        expect(stations.at(-1)).toMatchObject({ x: line.xy.at(-2), y: line.xy.at(-1) });
        for (let j = 0; j + 1 < stations.length; j++) {
            const s = stations[j], t = stations[j + 1], step = Math.hypot(t.x - s.x, t.y - s.y) * unit, turn = Math.acos(Math.min(1, (s.ax * t.ax + s.ay * t.ay) / Math.hypot(s.ax, s.ay) / Math.hypot(t.ax, t.ay)));
            expect(step).toBeLessThanOrEqual(STEP_M + 1e-3);
            // A step short of a vertex of the tile may be shorter.
            if (!line.xy.some((_, i) => i % 2 === 0 && line.xy[i] === t.x && line.xy[i + 1] === t.y)) expect(step).toBeGreaterThan(0.9);
            expect(turn).toBeLessThan(2.2 * Math.PI / 180);
            expect(t.along - s.along).toBeCloseTo(step, 1);
        }
        for (const s of stations) expect(Math.abs(Math.hypot(s.x - line.xy[0], s.y - line.xy[1] - 30 / unit) * unit - 30)).toBeLessThan(0.03);
    });

    it('lie on the curve of the alignment, between the points of the chords that the stamp holds', () => {
        const part: FeaturePart = { outer: false, xy: Float32Array.from([0, 0, 500, 500]), z: Float32Array.from([100, 100]), plan: { along: 0, backward: false, tangent: Float32Array.from([0, Math.PI / 2]), grade: new Float32Array(2), bank: new Float32Array(2), widen: new Float32Array(2), side: new Float32Array(2), walk: new Float32Array(2) } };
        const scale = 8, unit = metresPerUnit(2 ** 29), { xy, z, anchors, plan } = curveOf(part, 0, ROAD_SAG, scale, () => scale * unit);
        const line: Line = { kind: 1, xy: xy.map((value, i) => value * scale + (i % 2) * 2 ** 29), z, h: 3, code: 2, ford: false, profile: 0, anchors, plan };
        const stations = stationsOf(line, half);
        expect(stations.length).toBeGreaterThan(z.length);
        const span = spanOf(4000, 4000, 0, Math.PI / 2, 100, 100, 0, 0, 4000 * Math.SQRT2 * unit), curve = Array.from({ length: 20001 }, (_, k) => pointOn(span, k / 20000));
        for (const s of stations) expect(Math.min(...curve.map(({ x, y }) => Math.hypot(x - s.x, y + 2 ** 29 - s.y))) * unit).toBeLessThan(0.03);
    });

    it('take the bank of the stamp, whose tilts rise to the right', () => {
        const line = bend(1000, 0.01, 20), rising = { ...line, plan: { ...line.plan!, bank: line.plan!.bank.map(() => 0.05) } };
        expect(stationsOf(rising, half)[1].bank).toBeCloseTo(0.05);
    });

    it('start again on each vertex of the tile, so a line cut short at its start keeps the stations of the rest', () => {
        const line = bend(40, Math.PI / 2, 9), from = 3, rest: Line = {
            ...line, xy: line.xy.slice(2 * from), z: line.z.slice(from), anchors: line.anchors!.slice(from),
            plan: { tangent: line.plan!.tangent.slice(from), grade: line.plan!.grade.slice(from), bank: line.plan!.bank.slice(from), widen: line.plan!.widen.slice(from) },
        };
        const whole = stationsOf(line, half), part = stationsOf(rest, half), at = whole.findIndex(({ x, y }) => x === rest.xy[0] && y === rest.xy[1]);
        expect(at).toBeGreaterThan(0);
        expect(part.map(({ x, y }) => [x, y])).toEqual(whole.slice(at).map(({ x, y }) => [x, y]));
    });

    it('stand at each change of the sidewalks, so a side ends on a station', () => {
        const line = { ...bend(10000, 0.01, 20), sidewalks: [0, 3, 3, 0, 0] };
        const stations = stationsOf(line, half), change = stations.findIndex((s, j) => j > 0 && line.sidewalks[s.v] !== line.sidewalks[stations[j - 1].v]);
        const at = stations[change - 1];
        expect([at.x, at.y]).toEqual(line.xy.slice(2 * (at.v + 1), 2 * (at.v + 1) + 2));
    });
});

describe('the reach of a station', () => {
    it('stops a side short of a tight bend\'s middle on its inside, and leaves its outside free', () => {
        const stations = stationsOf(bend(4, Math.PI, 2), () => 1.5), reach = reachOf(stations), middle = 2 * (stations.length >> 1);
        // The bend turns right: its inside is on the right.
        expect(reach[middle + 1]).toBeGreaterThan(3);
        expect(reach[middle + 1]).toBeLessThan(4);
        expect(reach[middle]).toBe(Infinity);
    });
});
