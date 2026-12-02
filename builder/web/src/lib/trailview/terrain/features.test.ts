import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { shaderFunctions } from '../../../../test-support/trailview/shader-functions';

const features = readFileSync(new URL('./features.wgsl', import.meta.url), 'utf8');
const value = (source: string, name: string) => Number(new RegExp(`const ${name}: f32 = ([\\d.]+);`).exec(source)?.[1]);

describe('the feature mask', () => {
    it('keeps a thing off a way by the distance to its core only within the reach of a bin of the records', () => {
        const reach = value(features, 'CORE_REACH_M');
        expect(reach).toBe(value(readFileSync(new URL('./records.wgsl', import.meta.url), 'utf8'), 'M_MARGIN'));
        let mask = {};
        const scope = globalThis as Record<string, unknown>, helpers = { ceil: Math.ceil, lod: () => 18, mask_at: () => mask };
        Object.assign(scope, helpers);
        try {
            const { kept_off: keptOff } = shaderFunctions<{ kept_off: (s: null, clear: number) => boolean }>(features, ['kept_off', 'kept_at']);
            // A way of half-width `half` whose core lies `edge` metres from the point; TAKEN (8) in the flags.
            const kept = (edge: number, clear: number, trodden = false, half = 0.5, flags = 0) => {
                mask = { edge, walk: 0, across: edge + half, trodden, level: 18, kind: { x: 1, y: flags } };
                return keptOff(null, clear);
            };
            for (const trodden of [false, true]) {
                // Past the reach a bin's distance (to a farther edge, or none) decides nothing, whatever crown asks.
                for (const edge of [reach, 4.2, 12.75]) for (const clear of [1, 5, 8]) expect(kept(edge, clear, trodden)).toBe(false);
                expect([kept(2.5, 1, trodden), kept(2.5, 5, trodden)]).toEqual([false, true]);
            }
            // A trodden path measures from its middle: at half-width 0.3 m a core 3.1 m away is still past the reach.
            expect(kept(3.1, 5, true, 0.3)).toBe(false);
            expect(kept(12.75, 0, false, 0.5, 8)).toBe(true);
        } finally {
            for (const name of Object.keys(helpers)) delete scope[name];
        }
    });
});
