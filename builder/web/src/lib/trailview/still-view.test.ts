import { describe, expect, it, vi } from 'vitest';
import type { PlannerConfig } from '../planner/config';
import { latitudeAt } from '../planner/layers/mercator';
import { CURVATURE, frameAt } from './frame/frame';
import { chooseView, coverView, pointCounts, routeLight, type Camera, type HeightGrid } from './still-view';

// The terrain tiles of `coverView`: every tile is flat at 1,000 m (1, 173, 176: code 110000, 10000 decimetres).
vi.mock('./stream/terrain', () => ({ releaseTiles: () => async () => new ArrayBuffer(1) }));
vi.mock('../planner/layers/terrain', async original => ({
    ...(await original<object>()),
    imagePixels: async () => ({ width: 512, data: new Uint8ClampedArray(512 * 512 * 4).map((_, i) => [1, 173, 176, 255][i % 4]) }),
}));

const CENTRE: [number, number] = [8.4, 46.8];
const frame = frameAt(...CENTRE);
const SIZE = { width: 1920, height: 1280 };

/** A grid of 1,024 × 1,024 cells of a zoom about CENTRE, its heights from metres east and north of it. */
function grid(zoom: number, height: (east: number, north: number) => number, cells = 1024): HeightGrid {
    const size = 512 * 2 ** zoom, x0 = Math.round((CENTRE[0] + 180) / 360 * size - cells / 2), y0 = Math.round((0.5 - Math.asinh(Math.tan(CENTRE[1] * Math.PI / 180)) / (2 * Math.PI)) * size - cells / 2);
    const heights = new Float32Array(cells * cells);
    for (let j = 0; j < cells; j++) for (let i = 0; i < cells; i++) {
        heights[j * cells + i] = height(...frame.local((x0 + i + 0.5) / size * 360 - 180, latitudeAt(y0 + j + 0.5, size)));
    }
    return { size, x0, y0, width: cells, height: cells, heights };
}

/** A line from metres east and north of CENTRE. */
const line = (points: [number, number][]) => points.map(([east, north]) => frame.lonLat(east, north));
/** A valley that runs north for 12 km: a floor at 1000 m, 800 m wide, between walls that rise 1500 m. Its road winds on the floor. */
const valley = (east: number) => 1000 + 1500 * Math.min(1, Math.max(0, (Math.abs(east) - 400) / 1500));
const road = line(Array.from({ length: 61 }, (_, i) => [250 * Math.sin(i / 4), -6000 + 200 * i]));

/** The points as the engine draws them from the view, from −1 to 1 across the frame: in the frame of the eye, the ground drops with the curvature. */
function screen(view: Camera, points: [number, number][], height: number): [number, number][] {
    const eye = frameAt(view.lon, view.lat), h = view.heading * Math.PI / 180, p = view.pitch * Math.PI / 180, tan = Math.tan(Math.PI / 6);
    const forward = [Math.sin(h) * Math.cos(p), Math.cos(h) * Math.cos(p), Math.sin(p)], right = [Math.cos(h), -Math.sin(h), 0];
    const up = [-Math.sin(h) * Math.sin(p), -Math.cos(h) * Math.sin(p), Math.cos(p)];
    return points.map(([lon, lat]) => {
        const [x, y] = eye.local(lon, lat), v = [x, y, height - view.height - CURVATURE * (x * x + y * y)];
        const dot = (a: number[]) => a[0] * v[0] + a[1] * v[1] + a[2] * v[2], depth = dot(forward);
        return depth > 0 ? [dot(right) / depth / tan / (SIZE.width / SIZE.height), dot(up) / depth / tan] : [Infinity, Infinity];
    });
}

describe('the cover view', () => {
    it('can side-light a ridge without moving the camera or looking into the afternoon sun', () => {
        const view = { lon: CENTRE[0], lat: CENTRE[1], heading: 300, pitch: -23, height: 3100, mode: 'fly',
            date: '2026-07-15', time: '10:00', weather: 'sunny', debug: 'off', plan: 'off' } as const;
        expect(routeLight(view)).toEqual({ ...view, time: '15:30' });
        expect(routeLight({ ...view, time: '10:00:00' })).toEqual(routeLight(view));
        expect(routeLight({ ...view, heading: 270 }).time).toBe('10:00');
        expect(routeLight({ ...view, date: '2026-12-15', heading: 330 }).time).toBe('10:00');
    });

    it('keeps the valley road in sight, looking along the valley or over its walls', () => {
        const terrain = grid(10, valley);
        for (const sun of [90, 0, 135, 270]) {
            const view = chooseView([road], terrain, { ...SIZE, sun })!;
            const [eye] = frame.local(view.lon, view.lat);
            // The valley has a straight slope up to each lip, so only the lip can block the view from above.
            const lip = Math.sign(eye) * 1900;
            const visible = road.filter(point => {
                const [x] = frame.local(...point);
                return Math.abs(eye) <= Math.abs(lip) || 1000 + (view.height - 1000) * (lip - x) / (eye - x) >= valley(lip);
            });
            expect(view.height).toBeGreaterThan(valley(eye));
            expect(visible.length / road.length, `sun ${sun}`).toBeGreaterThanOrEqual(0.9);
        }
    });

    it('gives no view of a route that has no extent', () => {
        expect(chooseView([line([[0, 0], [0, 0], [2, 1]])], grid(10, () => 1000), { ...SIZE, sun: 180 })).toBeUndefined();
    });

    it('holds each point of a long route inside the frame as the engine draws it, so the height of the eye is above sea level', () => {
        // 120 km across: from the eye, the curvature drops the ground by hundreds of metres.
        const route = line([[-60_000, -30_000], [0, 0], [60_000, 20_000]]);
        for (const sun of [180, 90]) {
            const view = chooseView([route], grid(8, () => 0), { ...SIZE, sun })!;
            expect(view.mode).toBe('fly');
            for (const [x, y] of screen(view, route, 0)) {
                expect(Math.abs(x)).toBeLessThan(0.905);
                expect(Math.abs(y)).toBeLessThan(0.905);
            }
        }
    });

    it('searches a grid of 1,024 × 1,024 cells in less than 200 ms', () => {
        const terrain = grid(10, (east, north) => valley(east) + 300 * Math.sin(north / 900)), start = performance.now();
        expect(chooseView([road], terrain, { ...SIZE, sun: 90 })).toBeDefined();
        const ms = performance.now() - start;
        console.log(`The search of a grid of 1,024 × 1,024 cells took ${ms.toFixed(0)} ms.`);
        expect(ms).toBeLessThan(200);
    });

    it('keeps a short loop large and leaves room above it for the horizon', () => {
        const loop = line([[-1200, -800], [1200, -800], [1200, 800], [-1200, 800], [-1200, -800]]);
        const view = chooseView([loop], grid(12, () => 1000), { ...SIZE, sun: 90 })!;
        const points = screen(view, loop, 1000), xs = points.map(([x]) => x);
        expect(view.pitch).toBeGreaterThan(-30);
        expect(Math.max(...xs) - Math.min(...xs)).toBeGreaterThan(1.3);
        for (const [x, y] of points) {
            expect(Math.abs(x)).toBeLessThan(0.9);
            expect(y).toBeGreaterThan(-0.9);
            expect(y).toBeLessThan(0.55);
        }
    });

    it('holds each point of two lines 6 km apart inside the frame', () => {
        const west = line([[-3000, -2000], [-3000, 2000]]), east = line([[3000, -1000], [3500, 1000]]);
        const view = chooseView([west, east], grid(10, () => 1000), { ...SIZE, sun: 180 })!;
        for (const [x, y] of screen(view, [...west, ...east], 1000)) {
            expect(Math.abs(x)).toBeLessThan(0.905);
            expect(Math.abs(y)).toBeLessThan(0.905);
        }
    });

    it('gives each line its share of the points by its length, and a short loop beside a long line 3', () => {
        const loop = line([[600, 0], [620, 0], [620, 20], [600, 0]]), counts = pointCounts([road, loop]);
        expect(pointCounts([road])).toEqual([200]);
        expect(counts[1]).toBe(3);
        expect(counts[0] + counts[1]).toBeGreaterThan(200);
    });

    it('leaves out a line with a point outside the bounds of the release', async () => {
        const config = { bounds: [8.3, 46.7, 8.5, 46.9] } as PlannerConfig, when = { width: 480, height: 320, date: '2026-08-15', time: '10:00', weather: 'sunny' } as const;
        const inside: [number, number][] = [[8.38, 46.81], [8.42, 46.82]], outside: [number, number][] = [[8.45, 46.85], [8.55, 46.86]];
        const view = await coverView([inside], config, when);
        expect(view).toBeDefined();
        expect(await coverView([inside, outside], config, when)).toEqual(view);
        expect(await coverView([outside], config, when)).toBeUndefined();
    });
});
