import { expect, it } from 'vitest';
import type { Feature } from '../stream/features';
import { BRIDGE, features, metresPerUnit, ROAD, type Line } from '../terrain/bins';
import { galleries } from './galleries';
import { MeshBuilder, STRUCTURE_VERTEX } from './mesh';

it('keeps the uphill wall and moves the valley sill and every post beyond the shared path', () => {
    const tile = { level: 13, x: 4287, y: 2887 };
    const gallery = (highway: string, valley_m: string, uphill: string): Feature => ({
        kind: 'gallery', tags: { highway, valley_m, uphill }, geometry: 'line',
        parts: [{ outer: false, xy: Int32Array.of(8000, 8000, 8040, 8000), z: Float32Array.of(500, 500) }],
    });
    for (const hill of ['left', 'right']) {
        const { lines } = features([gallery('primary', '7', hill), gallery('cycleway', '0', hill)], tile);
        expect(lines).toHaveLength(2);
        const mesh = new MeshBuilder(), path = new MeshBuilder();
        galleries(path, lines.slice(1), () => true);
        expect(path.mesh()).toBeNull();
        galleries(mesh, lines, () => true);
        const vertices = mesh.mesh()!.vertices, words = new Int32Array(vertices), z = new Float32Array(vertices);
        const y = lines[0].xy[1], unit = metresPerUnit(y), sides: number[] = [];
        for (let i = 0; i < words.length; i += STRUCTURE_VERTEX) {
            if (z[i + 2] > 500 && z[i + 2] < 503) sides.push((words[i + 1] - y) * unit * (hill === 'left' ? 1 : -1));
        }
        expect(Math.min(...sides.filter(d => d > 0))).toBeCloseTo(7.4, 1);
        expect(Math.max(...sides.filter(d => d < 0))).toBeCloseTo(-lines[0].h - 0.4, 1);
    }
});

it('tapers to a narrow bridge without pulling shared posts into the path', () => {
    const y = 2 ** 29, unit = metresPerUnit(y);
    for (const hill of [1, -1] as const) {
        const road: Line = { kind: ROAD, xy: [0, y, 1000, y], z: [5, 5], h: 3, profile: 0, code: 2, deck: 6.2, gallery: hill };
        const bridge: Line = { ...road, kind: BRIDGE, xy: [-1000, y, 0, y], h: 2, gallery: undefined };
        const sill = (valley?: number) => {
            const b = new MeshBuilder();
            galleries(b, [{ ...road, valley }, bridge], () => true);
            const vertices = b.mesh()!.vertices, words = new Int32Array(vertices), z = new Float32Array(vertices);
            let wall = Infinity, post = Infinity;
            for (let i = 0; i < words.length; i += STRUCTURE_VERTEX) {
                if (words[i] !== 0 || z[i + 2] >= 6) continue;
                const d = (words[i + 1] - y) * unit * hill;
                wall = Math.min(wall, d);
                if (d > 0 && z[i + 2] > 5) post = Math.min(post, d);
            }
            return [wall, post];
        };
        const [wall, post] = sill(7);
        expect(wall).toBeCloseTo(-3.05, 1);
        expect(post).toBeCloseTo(7.4, 1);
        expect(sill()[1]).toBeCloseTo(3.4 * 3.05 / 4.05, 1);
    }
});
