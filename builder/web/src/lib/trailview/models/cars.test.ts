import { describe, expect, it } from 'vitest';
import { CARS } from './cars';
import { cross, sub, type Vec } from './flat';
import { mesh, Sculpt } from './sculpt';

const built = (car: (typeof CARS)[number], tier: number) => {
    const s = new Sculpt(tier);
    car.build(s, car.paints[0]);
    return s.model;
};

describe.each(CARS)('$name', car => {
    it.each([[0, 1000, 3000], [1, 250, 750]])('keeps the budget of tier %i', (tier, triangles, vertices) => {
        const m = mesh(built(car, tier));
        expect(m.index.length / 3).toBeLessThanOrEqual(triangles);
        expect(m.position.length / 3).toBeLessThanOrEqual(vertices);
    });

    it.each([0, 1])('stands on the ground at its stated size at tier %i', tier => {
        const { points } = built(car, tier), low = [Infinity, Infinity, Infinity], high = [-Infinity, -Infinity, -Infinity];
        points.forEach((v, i) => {
            low[i % 3] = Math.min(low[i % 3], v);
            high[i % 3] = Math.max(high[i % 3], v);
        });
        expect(low[2]).toBeCloseTo(0, 6);
        [car.width, car.length, car.height].forEach((size, k) => expect(Math.abs(high[k] - low[k] - size) / size).toBeLessThan(0.02));
        expect(low[0]).toBeCloseTo(-high[0], 6);
        // The overhangs: a nose and a tail lie past their axles.
        expect(high[1]).toBeGreaterThan(car.axle);
        expect(low[1]).toBeLessThan(-car.axle);
    });

    it.each([0, 1])('paints glass and lights the lamps at tier %i', tier => {
        const m = built(car, tier);
        expect(m.glows.filter(Boolean).length).toBeGreaterThanOrEqual(8);
        expect(new Set(m.colours).size).toBeGreaterThanOrEqual(5);
    });

    // A face winds outward when a ray from it along its normal leaves its part: it crosses the part's faces an even
    // number of times. Triangles that share a corner are one part. An open part passes however it winds.
    it.each([0, 1])('turns every face outward at tier %i', tier => {
        const { points } = built(car, tier), count = points.length / 9;
        const corner = (t: number, k: number): Vec => [points[9 * t + 3 * k], points[9 * t + 3 * k + 1], points[9 * t + 3 * k + 2]];
        const part = Array.from({ length: count }, (_, t) => t), seen = new Map<string, number>();
        const root = (t: number): number => (part[t] === t ? t : (part[t] = root(part[t])));
        for (let t = 0; t < count; t++) for (let k = 0; k < 3; k++) {
            const key = corner(t, k).join(), other = seen.get(key);
            if (other === undefined) seen.set(key, t);
            else part[root(t)] = root(other);
        }
        const dot = (a: Vec, b: Vec) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        for (let t = 0; t < count; t++) {
            const [a, b, c] = [0, 1, 2].map(k => corner(t, k)), n = cross(sub(b, a), sub(c, a)), from: Vec = [(a[0] + b[0] + c[0]) / 3, (a[1] + b[1] + c[1]) / 3, (a[2] + b[2] + c[2]) / 3];
            expect(Math.hypot(...n)).toBeGreaterThan(1e-7);
            let crossings = 0;
            for (let o = 0; o < count; o++) {
                if (o === t || root(o) !== root(t)) continue;
                // Möller–Trumbore.
                const [p, q, r] = [0, 1, 2].map(k => corner(o, k)), e1 = sub(q, p), e2 = sub(r, p), h = cross(n, e2), det = dot(e1, h);
                if (Math.abs(det) < 1e-12) continue;
                const to = sub(from, p), u = dot(to, h) / det, g = cross(to, e1), v = dot(n, g) / det;
                if (u >= 0 && v >= 0 && u + v <= 1 && dot(e2, g) / det > 1e-9) crossings++;
            }
            expect(crossings % 2, `triangle ${t}`).toBe(0);
        }
    });
});
