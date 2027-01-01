import { readFileSync } from 'node:fs';
import { gunzipSync } from 'node:zlib';
import { beforeAll, describe, expect, it } from 'vitest';
import { decodeFeatures } from '../stream/features';
import { metresPerUnit, worldPoint } from '../terrain/bins';
import { OWNER, size, type Node } from '../terrain/lod';
import type { Stamps } from '../terrain/stamps';
import { FLOOR, floorsOf, type NodeMeshes } from './node';
import { initSync } from './pkg/obc_trailview_parts_bridge';
import { Structures } from './structures';

beforeAll(() => initSync({ module: readFileSync(new URL('./pkg/obc_trailview_parts_bridge_bg.wasm', import.meta.url)) }));

describe('the structures', () => {
    it('starts on the highest span directly at the point and follows either level in motion', () => {
        const y = 2 ** 29, unit = metresPerUnit(y);
        const floors = new Float64Array([0, y, 10 / unit, y, 105, 105, 2, 0, y, 10 / unit, y, 100, 100, 2]);
        const structures = new Structures({ floors: () => floors } as unknown as Stamps);
        expect(structures.floor(5 / unit, y, 99)).toBe(105);
        expect(structures.floor(5 / unit, y, 106)).toBeUndefined();
        expect(structures.floor(-1 / unit, y, 99)).toBeUndefined();
        expect(structures.floor(5 / unit, y + 3 / unit, 99)).toBeUndefined();
        for (const z of [100, 105]) expect(structures.floor(5 / unit, y, z - 1, z + 1, 100)).toBe(z);
    });

    it('walks a steep approach both ways without picking up the deck above it', () => {
        const y = 2 ** 29, unit = metresPerUnit(y);
        const floors = new Float64Array([0, y, 10 / unit, y, 100, 100, 2, 0, y, 10 / unit, y, 105, 105, 2]);
        const structures = new Structures({ floors: () => floors } as unknown as Stamps);
        for (const sign of [-1, 1]) {
            let feet = 100 + sign * 2;
            for (let i = -80; i <= 80; i++) {
                const past = Math.abs(i) / 20, ground = 100 + sign * past * 0.5;
                const z = structures.floor(-past / unit, y, feet - 1, feet + 1, ground) ?? ground;
                expect(Math.abs(z - feet)).toBeLessThan(0.06);
                if (!past) expect(z).toBe(100);
                feet = z;
            }
        }
    });

    it('follows the Engelberg footway floor through the portal and its short uphill chords in both directions', () => {
        const tile = { level: 13, x: 4287, y: 2887 };
        const bytes = readFileSync(new URL('../../../../tests/browser/trailview/fixture/features/13/4287/2887.bin', import.meta.url));
        const list = decodeFeatures(bytes[0] === 31 ? gunzipSync(bytes) : bytes);
        const [x, y] = worldPoint(tile, [2823, 4095], 0), side = size(OWNER);
        const node = { level: OWNER, x: Math.floor(x / side), y: Math.floor(y / side) };
        const floors = floorsOf(list, tile, node)!, neighbour = floorsOf(list, tile, { ...node, y: node.y + 1 });
        const structures = new Structures({ floors: (n: Node) => n.y === node.y ? floors : neighbour } as unknown as Stamps);
        // The frame is 20 cm north of the owner boundary. Walk from the approach through both bends.
        const start = floors.findIndex((v, k) => k % FLOOR === 0 && v === x && floors[k + 1] === y);
        expect(start).toBeGreaterThanOrEqual(0);
        const steps: [number, number, number, boolean?][] = [], unit = metresPerUnit(y);
        // The last 8.9 m of path fall into the rising bore at an angle. Use that grade as the ground probe.
        for (let j = 20; j > 0; j--) {
            const t = j / 20;
            steps.push([x + 7.66 * t / unit, y + 4.49 * t / unit, 1039.14 + 1.75 * t, true]);
        }
        for (let k = 0; k < 8; k++) {
            const [ax, ay, bx, by, za, zb] = floors.subarray(start + k * FLOOR);
            const n = Math.ceil(Math.hypot(bx - ax, by - ay) * metresPerUnit(ay) / 0.1);
            for (let j = 0; j <= n; j++) {
                const t = j / n;
                steps.push([ax + t * (bx - ax), ay + t * (by - ay), za + t * (zb - za)]);
            }
        }
        let feet = steps[0][2];
        for (const [east, south, height, outside] of [...steps, ...steps.reverse()]) {
            const ground = outside ? height : height + 4;
            const z = structures.floor(east, south, feet - 1, feet + 1, ground) ?? ground;
            expect(Math.abs(z - feet)).toBeLessThan(0.2);
            if (!outside) expect(z).toBeCloseTo(height, 4);
            feet = z;
        }
    });

    it('give the pools the meshes of the nearest owner first, whatever node the terrain draws first', () => {
        const meshes = new Map<number, NodeMeshes>(), side = size(OWNER);
        const stamps = {
            get: ({ x }: Node) => {
                if (!meshes.has(x)) meshes.set(x, { far: { structures: { vertices: new ArrayBuffer(4), indices: new Uint32Array(1) }, anchored: null }, near: { structures: null, anchored: null }, anchors: null, points: null });
                return { meshes: meshes.get(x) };
            },
        } as unknown as Stamps;
        const structures = new Structures(stamps);
        // The eye stands in owner 100's square. The reach of the near casters is tiny at this unit: only that square is added.
        const node = (x: number): Node => ({ level: OWNER, x, y: 0 });
        structures.update([node(120), node(103), node(100)], { x: 100.5 * side, y: 0.5 * side, unit: 1e6 });
        const order = (structures as unknown as { draws: unknown[] }).draws.map(mesh => [...meshes].find(([, m]) => m.far.structures === mesh)?.[0]);
        expect(order).toEqual([100, 103, 120]);
    });
});
