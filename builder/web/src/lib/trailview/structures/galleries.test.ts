import { expect, it } from 'vitest';
import type { Feature } from '../stream/features';
import { features, metresPerUnit } from '../terrain/bins';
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
