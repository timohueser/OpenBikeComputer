import { readFileSync } from 'node:fs';
import { gunzipSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { cellMesh, meshBytes, SIDE } from './mesh';
import { build, CellRequest, feature_tiles, initSync } from './pkg/obc_ground_plan_bridge.js';

/** Frame units per grid cell of the mesh level, as `params::GRID`. */
const GRID = 1024;

describe('the mesh reader', () => {
    it('expands runs past padded triangles and keeps the draw indices independent of the packed mesh', () => {
        const packed = (...indices: number[]) => new Uint32Array(new Uint16Array(indices).buffer);
        const corner = [7 << 19 | 31, 23], open = [corner[0], corner[1] + 0x80000000];
        const terrain = [0xfff80000, 0xfff80000];
        const bytes = new Uint32Array([
            // Ground header and corners, one padded triangle, two step runs and the region bits.
            0x4f424d06, 7, 9, 8, 1, 0, 1, 2, 2, 0, 0, 0, ...corner, ...open, ...terrain, ...new Uint32Array(2 * 5),
            1, 4, ...packed(0, 1, 2, 0xffff),
            1, 0, 1, 4, ...packed(0, 1, 2, 3, 3, 2, 1, 0),
            ...new Uint32Array(Math.ceil((130 * 130) / 32)),
            // Storey header and corners, two runs sharing a single pad, then one slot.
            0x4f425306, 7, 9, 8, 3, 2, 1, 1, 0, 1, 2, ...new Uint32Array(10), ...corner, 0, ...open, 0, ...new Uint32Array(3 * 6),
            1, 0, 2, 4, ...packed(0, 1, 2, 2, 1, 0, 0, 2, 3, 0xffff),
            1, 4, ...packed(1, 0, 3, 2),
        ]).buffer;
        const mesh = cellMesh(bytes);
        structuredClone(bytes, { transfer: [bytes] });
        expect(Array.from(mesh.corners.slice(0, 6))).toEqual([...corner, ...open, ...terrain]);
        expect(Array.from(mesh.storeys!.corners.slice(0, 4))).toEqual([...corner, ...open]);
        expect(mesh.runs).toEqual([{ count: 1, base: 4 }]);
        expect(mesh.triangles).toEqual(new Uint16Array([0, 1, 2]));
        expect(new Uint16Array(mesh.triangles.buffer)).toEqual(new Uint16Array([0, 1, 2, 0xffff]));
        expect(mesh.steps).toEqual(new Uint32Array([0, 1, 2, 3, 7, 6, 5, 4]));
        expect(mesh.storeys!.triangles).toEqual(new Uint32Array([0, 1, 2, 6, 5, 4, 4, 6, 7]));
        expect(mesh.storeys!.slots).toEqual(new Uint32Array([5, 4, 7, 6]));
    });

    it('reads a real cell: every index names a corner, and no terrain vertex sinks while points inside R do', () => {
        initSync({ module: readFileSync(new URL('./pkg/obc_ground_plan_bridge_bg.wasm', import.meta.url)) });
        // The north-west cell of zoom-13 tile 4286/2888, the tile of the vector: its roads lie there.
        const request = new CellRequest(4286 * 8, 2888 * 8);
        request.add_tile(4286, 2888, readFileSync(new URL('../../../../../../specs/vectors/trailview-features.bin', import.meta.url)));
        const plan = build(request, false, true), rim = plan.rim(), input = plan.mesh_input();
        plan.free();
        try {
            const mesh = cellMesh(input.mesh(rim).buffer as ArrayBuffer), corners = mesh.corners.length / 2;
            expect(mesh.triangles.length).toBeGreaterThan(0);
            let k = 0;
            for (const { count, base } of mesh.runs) for (let n = 0; n < 3 * count; n++, k++) expect(mesh.triangles[k] + base).toBeLessThan(corners);
            expect(k).toBe(mesh.triangles.length);
            expect(mesh.steps.every(k => k < corners)).toBe(true);
            const sunk = (i: number, j: number) => ((mesh.sunk[(j * SIDE + i) >> 5] >>> ((j * SIDE + i) & 31)) & 1) === 1;
            let terrain = 0, inside = 0;
            for (let k = 0; k < corners; k++) {
                const x = mesh.corners[2 * k] & 0x7ffff, y = mesh.corners[2 * k + 1] & 0x7ffff;
                // On a labelled corner the high bit opens the edge into an adjoining road.
                if (mesh.corners[2 * k] >>> 19 !== 0x1fff || mesh.corners[2 * k + 1] >>> 19 !== 0x1fff) continue;
                terrain++;
                // A terrain vertex is a grid point on R's border: the terrain draws it, so it never sinks.
                expect([x % GRID, y % GRID, +sunk(x / GRID, y / GRID)]).toEqual([0, 0, 0]);
            }
            for (let j = 0; j < SIDE; j++) for (let i = 0; i < SIDE; i++) inside += +sunk(i, j);
            expect(terrain).toBeGreaterThan(0);
            expect(inside).toBeGreaterThan(0);
        } finally {
            input.free();
        }
    });

    it('reads the storeys after a cell mesh: every index names a storey corner, the top comes first, then the shell in its parts, then the track details', () => {
        // A cell of the browser fixture with decks over a road and a track.
        const fixture = new URL('../../../../tests/browser/trailview/fixture/features/13/', import.meta.url), [x, y] = [34294, 23098];
        const request = new CellRequest(x, y), tiles = feature_tiles(x, y);
        for (let t = 0; t < tiles.length; t += 2) {
            const bytes = readFileSync(new URL(`${tiles[t]}/${tiles[t + 1]}.bin`, fixture));
            request.add_tile(tiles[t], tiles[t + 1], bytes[0] === 0x1f && bytes[1] === 0x8b ? gunzipSync(bytes) : bytes);
        }
        const plan = build(request, false, true), rim = plan.rim(), input = plan.mesh_input();
        plan.free();
        try {
            const storeys = cellMesh(meshBytes(input.mesh(rim), input.storeys())).storeys!, corners = storeys.offsets.length;
            expect(storeys.corners.length).toBe(2 * corners);
            expect([...storeys.triangles, ...storeys.slots].every(c => c < corners)).toBe(true);
            expect(storeys.top).toBeGreaterThan(0);
            expect(storeys.top).toBeLessThan(storeys.triangles.length / 3);
            expect(storeys.top <= storeys.railings && storeys.railings <= storeys.piers && storeys.piers <= storeys.triangles.length / 3).toBe(true);
            expect([...new Float32Array(storeys.offsets.buffer)].every(Number.isFinite)).toBe(true);
            // Its track details: each ring names a storey corner, each part its rings, and the ranges hold the parts in order.
            const { details, rings, ranges } = storeys, items = (details.length - 3 * rings) / 2;
            expect(rings).toBeGreaterThan(0);
            for (let r = 0; r < rings; r++) expect(details[3 * r]).toBeLessThan(corners);
            for (let i = 0; i < items; i++) expect(details[3 * rings + 2 * i] & 0xffff).toBeLessThan(rings);
            expect(ranges.map(({ first }) => first)).toEqual(ranges.map((_, k) => ranges.slice(0, k).reduce((n, r) => n + r.count, 0)));
            expect(ranges.reduce((n, { count }) => n + count, 0)).toBe(items);
            expect(ranges.every(({ node, draw }) => node < 16 && draw < 5)).toBe(true);
        } finally {
            input.free();
        }
    });
});
