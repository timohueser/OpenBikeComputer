import { readFileSync } from 'node:fs';
import { gunzipSync } from 'node:zlib';
import { beforeAll, describe, expect, it } from 'vitest';
import { build, CellRequest, initSync } from '../plan/pkg/obc_ground_plan_bridge.js';
import { strokesOf } from './strokes';

describe('the strokes of a far block', () => {
    beforeAll(() => initSync({ module: readFileSync(new URL('../plan/pkg/obc_ground_plan_bridge_bg.wasm', import.meta.url)) }));

    it('hold each segment of each line once, in the overlay\'s order of keys, with a square end where a way goes on as its next leg', () => {
        // A cell of the fixture's zoom-13 tile 4286/2887 where ways go on as their next legs.
        const request = new CellRequest(4286 * 8, 2887 * 8 + 3);
        request.add_tile(4286, 2887, gunzipSync(readFileSync(new URL('../../../../tests/browser/trailview/fixture/features/13/4286/2887.bin', import.meta.url))));
        const far = build(request, false, false).far(), { instances, count, keys } = strokesOf(far);
        const lines = far[3], line = (l: number, k: number) => far[far[6] + 18 * l + k], sample = (s: number, k: number) => far[far[7] + 12 * s + k];
        let segments = 0;
        for (let l = 0; l < lines; l++) for (let i = 0; i + 1 < line(l, 3); i++) if (sample(line(l, 2) + i, 0) !== sample(line(l, 2) + i + 1, 0) || sample(line(l, 2) + i, 1) !== sample(line(l, 2) + i + 1, 1)) segments++;
        expect([count, instances.length]).toEqual([segments, 4 * segments]);
        expect(segments).toBeGreaterThan(0);
        const key = (l: number) => far[far[8] + l];
        let squares = 0;
        for (let a = 0; a < count; a++) {
            const [l, word, ra, rb] = instances.subarray(4 * a, 4 * a + 4), leg = line(l, 1) >>> 24;
            expect((word & 0xffff) + 1).toBeLessThan(line(l, 3));
            expect(Math.max(ra, rb)).toBeLessThan(keys);
            expect((word & 0x10000) !== 0).toBe(leg > 0);
            expect((word & 0x20000) !== 0).toBe(l + 1 < lines && line(l + 1, 0) === line(l, 0) && line(l + 1, 1) >>> 24 === leg + 1);
            squares += Number((word & 0x30000) !== 0);
            // A line of a lesser key ranks before every sample of a line of a greater key.
            for (let b = 0; b < count; b++) if (key(instances[4 * b]) > key(l)) expect(Math.max(ra, rb)).toBeLessThan(Math.min(instances[4 * b + 2], instances[4 * b + 3]));
        }
        expect(squares).toBeGreaterThan(0);
    });
});
