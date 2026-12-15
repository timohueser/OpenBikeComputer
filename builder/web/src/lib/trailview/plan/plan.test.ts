import { readFileSync } from 'node:fs';
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { size } from '../terrain/lod';
import { DEBUG_WORDS, debugMesh, EDGE_STEP_M, type Vocabulary } from './debug';
import { metresPerUnit } from '../terrain/bins';
import { CELL_LEVEL, Plan } from './plan';
import { build, CellRequest, initSync, vocabulary, wanted } from './pkg/obc_ground_plan_bridge.js';

describe('the bridge', () => {
    let words: Vocabulary;
    beforeAll(() => {
        initSync({ module: readFileSync(new URL('./pkg/obc_ground_plan_bridge_bg.wasm', import.meta.url)) });
        words = JSON.parse(vocabulary());
    });
    // The north-west cell of zoom-13 tile 4286/2888, the tile of the vector: its roads with heights lie there.
    const cell = { x: 4286 * 8, y: 2888 * 8 };

    it('names pages of levels 13 and 14, and builds a cell from a feature tile alone, twice the same', () => {
        const pages = wanted(cell.x, cell.y);
        expect(pages.length).toBeGreaterThan(0);
        for (let i = 0; i < pages.length; i += 7) expect([13, 14]).toContain(pages[i]);
        const plan = () => {
            const request = new CellRequest(cell.x, cell.y);
            request.add_tile(4286, 2888, readFileSync(new URL('../../../../../../specs/vectors/trailview-features.bin', import.meta.url)));
            return build(request, true, true);
        };
        const [a, b] = [plan(), plan()];
        try {
            expect(JSON.parse(a.stats()).inputs).toMatchObject({ pages: 0, tiles: 1 });
            const samples = a.samples().length / 2, ways = a.ways();
            expect(ways.length).toBeGreaterThan(0);
            for (let w = 0; w < ways.length; w += 6) expect(ways[w + 4] + ways[w + 5]).toBeLessThanOrEqual(samples);
            expect(a.digest()).toBe(b.digest());
            expect(a.times().length).toBe(words.stages.length);
            // The debug mesh of the real plan: every vertex in the cell square, every segment within a step.
            const vertices = a.vertices().length / 2, rings = a.rings(), ringVertices = a.ring_vertices();
            expect(a.faces().length).toBeGreaterThan(0);
            for (let r = 0; r < rings.length; r += 2) expect(rings[r] + rings[r + 1]).toBeLessThanOrEqual(ringVertices.length);
            expect(ringVertices.every(v => v < vertices) && a.edges().every((v, i) => i % 6 > 1 || v < vertices)).toBe(true);
            const mesh = debugMesh({ samples: a.samples(), ways, points: a.points(), crossings: a.crossings(), vertices: a.vertices(), faces: a.faces(), rings, ring_vertices: ringVertices, edges: a.edges() }, words, cell);
            expect(mesh.fills.length).toBeGreaterThan(0);
            expect(mesh.unfilled).toBe(0);
            const s = size(CELL_LEVEL), unit = metresPerUnit((cell.y + 0.5) * s);
            expect(mesh.lines.length).toBeGreaterThan(0);
            for (let v = 0; v < mesh.lines.length; v += 2 * DEBUG_WORDS) {
                const [ax, ay, , bx, by] = mesh.lines.subarray(v, v + 2 * DEBUG_WORDS);
                for (const [x, y] of [[ax, ay], [bx, by]]) {
                    expect(x >= cell.x * s && x <= (cell.x + 1) * s && y >= cell.y * s && y <= (cell.y + 1) * s).toBe(true);
                }
                expect(Math.hypot(bx - ax, by - ay) * unit).toBeLessThanOrEqual(EDGE_STEP_M + 0.1);
            }
        } finally {
            a.free();
            b.free();
        }
    });
});

describe('the plan', () => {
    afterEach(() => vi.unstubAllGlobals());

    it('loads no bridge and starts no worker until its debug draw', async () => {
        const worker = vi.fn(), fetched = vi.fn();
        vi.stubGlobal('Worker', worker);
        vi.stubGlobal('fetch', fetched);
        new Plan(async () => new ArrayBuffer(4), async () => undefined, [0, 0, 1, 1], () => {}, new AbortController().signal);
        await new Promise(resolve => setTimeout(resolve, 0));
        expect(worker).not.toHaveBeenCalled();
        expect(fetched).not.toHaveBeenCalled();
    });
});
