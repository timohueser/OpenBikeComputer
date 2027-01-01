import { describe, expect, it } from 'vitest';
import { CARS } from './cars';
import { cross, sub } from './flat';
import { POSES } from '../ride/leader';
import { figure, PIECES, riderSkin } from './rider';
import { dot, placed, VERTEX_BYTES, type Skin } from './skin';

const corners = (skin: Skin) => Array.from({ length: skin.triangles }, (_, t) => skin.triangle(t)).flat();
const box = (skin: Skin) => [0, 1, 2].map(k => corners(skin).reduce(([low, high], p) => [Math.min(low, p[k]), Math.max(high, p[k])], [Infinity, -Infinity]));
/** The share of the triangles that wind the way that their normals point. */
const outward = (skin: Skin) => Array.from({ length: skin.triangles }, (_, t) => {
    const [a, b, c] = skin.triangle(t), n = cross(sub(b, a), sub(c, a)), normals = skin.at(t).map(v => skin.normal(v));
    return normals.reduce((sum, normal) => sum + dot(normal, n), 0) > 0;
}).filter(Boolean).length / skin.triangles;

/** The length of the shortest normal: one of no length draws black. */
const shortest = (skin: Skin) => Math.min(...Array.from({ length: skin.vertices }, (_, v) => Math.hypot(...skin.normal(v))));

describe.each(CARS)('$name', car => {
    it.each([[0, 2700, 2100], [1, 800, 700]])('keeps the budget of tier %i, on the ground at its stated size', (tier, triangles, vertices) => {
        const skin = car.build(tier), [[left, right], [back, front], [low, high]] = box(skin);
        expect(skin.triangles).toBeLessThanOrEqual(triangles);
        expect(skin.vertices).toBeLessThanOrEqual(vertices);
        expect(low).toBeCloseTo(0, 1);
        expect(left).toBeCloseTo(-right, 6);
        expect(front - back - car.length).toBeLessThan(0.2);
        // The mirrors stand out over the sides, and the load over the roof.
        expect(2 * right - car.width).toBeLessThan(0.4);
        expect(high - car.height).toBeGreaterThan(-0.01);
        expect(car.axle).toBeLessThan(front);
    });

    it.each([0, 1])('turns its faces outward at tier %i', tier => {
        expect(outward(car.build(tier))).toBe(1);
        expect(shortest(car.build(tier))).toBeCloseTo(1, 6);
    });
});

describe('the rider ahead', () => {
    it('keeps the budget and turns the faces outward', () => {
        const skin = riderSkin();
        expect(skin.triangles).toBeLessThanOrEqual(4000);
        expect(skin.vertices).toBeLessThanOrEqual(3000);
        expect(outward(skin)).toBe(1);
        expect(shortest(skin)).toBeCloseTo(1, 6);
    });

    it.each(Object.entries(POSES))('keeps the feet on the pedals and the hands on the bar: %s', (_, pose) => {
        for (let turn = 0; turn < 2 * Math.PI; turn += 0.1) {
            const { frames } = figure(pose, turn, 0, 0, 0), crank = frames[PIECES.indexOf('crank')];
            const apart = (a: number[], b: number[]) => Math.hypot(...a.map((v, k) => v - b[k]));
            for (const [k, side] of [-1, 1].entries()) {
                const [pedal, shoe, shank, fore, upper] = (['pedal', 'shoe', 'shank', 'fore', 'upper'] as const).map(piece => frames[PIECES.indexOf(piece) + k]);
                // The pedal turns at the end of its crank, its top is under the ball of the foot, and the leg reaches the shoe.
                expect(apart(pedal[3], placed(crank, [side * 0.125, 0, -side * 0.17]))).toBeLessThan(1e-6);
                expect(apart(placed(pedal, [0, 0, 0.01]), placed(shoe, [0, -0.041, 0.118]))).toBeLessThan(0.012);
                expect(apart(placed(shank, [0, 0, 0.41]), placed(shoe, [0, 0.045, 0]))).toBeLessThan(0.002);
                expect(apart(placed(upper, [0, 0, 0.29]), fore[3])).toBeLessThan(0.002);
                // The wrist is 2 cm before the place of the hand on the leaning bike: the arm is long enough for it.
                const [across, along, over] = pose.hand, hand = placed(frames[PIECES.indexOf('bike')], [side * across, along - 0.02, over + 0.018]);
                expect(apart(placed(fore, [0, 0, 0.26]), hand)).toBeCloseTo(0.02, 3);
            }
        }
    });

    it('takes, with all the cars, less than 400 KiB of the graphics memory', () => {
        const all = [...CARS.flatMap(car => [0, 1].map(tier => car.build(tier))), riderSkin()];
        expect(all.reduce((sum, skin) => sum + skin.vertices * VERTEX_BYTES + skin.triangles * 6, 0)).toBeLessThan(400 * 1024);
        // The index is 16 bits wide, and each model counts from its own first vertex.
        for (const skin of all) expect(skin.vertices).toBeLessThan(65_536);
    });
});
